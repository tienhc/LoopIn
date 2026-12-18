use crate::{
    db::{self, Database},
    ipc::*,
    names,
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::Deserialize;
use std::{
    collections::HashMap,
    io::Write,
    path::{Path, PathBuf},
};
use tauri::{Manager, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

#[derive(Default)]
pub struct ExportGate(tokio::sync::Mutex<()>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Copy {
    title: String,
    date: String,
    tags: String,
    executive_summary: String,
    key_decisions: String,
    action_items: String,
    assignee: String,
    due_date: String,
    notes: String,
    #[allow(dead_code)]
    bookmarks: String,
    transcript: String,
    recording_label: String,
    recording_summaries: String,
    md: String,
    txt: String,
    pdf: String,
}

fn plain_notes(markdown: &str) -> String {
    let mut text = String::new();
    for event in Parser::new_ext(
        markdown,
        Options::ENABLE_GFM
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH,
    ) {
        match event {
            Event::Text(value) | Event::Code(value) => text.push_str(&value),
            Event::SoftBreak | Event::HardBreak => text.push('\n'),
            Event::Start(Tag::Item) => text.push_str("- "),
            Event::TaskListMarker(checked) => text.push_str(if checked { "[x] " } else { "[ ] " }),
            Event::End(TagEnd::Item | TagEnd::TableRow) => text.push('\n'),
            Event::End(TagEnd::TableCell) => text.push('\t'),
            Event::End(TagEnd::Heading(_) | TagEnd::Paragraph | TagEnd::CodeBlock) => {
                text.push_str("\n\n")
            }
            _ => {}
        }
    }
    text
}

fn markdown_literal(value: &str, markdown: bool) -> String {
    if !markdown {
        return value.to_owned();
    }
    let mut escaped = String::new();
    for ch in value.chars() {
        if "\\`*_{}[]<>()#+-.!|&".contains(ch) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

fn timestamp(ms: Ms) -> String {
    let seconds = ms / 1000;
    if seconds >= 3600 {
        format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

fn render(meeting: &Meeting, copy: &Copy, markdown: bool) -> String {
    let literal = |value: &str| markdown_literal(value, markdown);
    let heading = if markdown { "## " } else { "" };
    let title = literal(&meeting.card.title);
    let prefix = if markdown { "# " } else { "" };
    let mut out = format!(
        "{prefix}{title}\n\n{}: {}\n{}: {}\n\n",
        copy.date,
        names::meeting_date(meeting.card.created_at),
        copy.tags,
        literal(&meeting.card.tags.join(", "))
    );
    if let Some(summary) = &meeting.ai_summary {
        out.push_str(&format!(
            "{heading}{}\n\n{}\n\n{heading}{}\n\n",
            copy.executive_summary,
            literal(&summary.executive_summary),
            copy.key_decisions
        ));
        for decision in &summary.key_decisions {
            out.push_str(&format!("- {}\n", literal(decision)));
        }
        if !summary.recording_summaries.is_empty() {
            out.push_str(&format!("\n{heading}{}\n\n", copy.recording_summaries));
            for item in &summary.recording_summaries {
                let index = meeting
                    .recordings
                    .iter()
                    .position(|rec| rec.id == item.recording_id)
                    .map(|idx| idx + 1);
                if let Some(num) = index {
                    let label = copy.recording_label.replace("{n}", &num.to_string());
                    out.push_str(&format!("- **{}**: {}\n", literal(&label), literal(&item.summary)));
                } else {
                    out.push_str(&format!("- {}\n", literal(&item.summary)));
                }
            }
        }
        out.push('\n');
    }
    out.push_str(&format!("{heading}{}\n\n", copy.action_items));
    for item in &meeting.action_items {
        let marker = if item.completed { 'x' } else { ' ' };
        out.push_str(&format!("- [{marker}] {}", literal(&item.text)));
        if let Some(assignee) = &item.assignee {
            out.push_str(&format!(" · {}: {}", copy.assignee, literal(assignee)));
        }
        if let Some(due_date) = &item.due_date {
            out.push_str(&format!(" · {}: {due_date}", copy.due_date));
        }
        out.push('\n');
    }
    let notes = if markdown {
        meeting.notes_markdown.clone()
    } else {
        plain_notes(&meeting.notes_markdown)
    };
    out.push_str(&format!("\n{heading}{}\n\n{}\n", copy.notes, notes));
    out.push_str(&format!("\n{heading}{}\n\n", copy.transcript));
    let show_recording = meeting.recordings.len() > 1;
    let mut current_recording: Option<&str> = None;
    for segment in &meeting.transcript_segments {
        if show_recording && segment.recording_id.as_deref() != current_recording {
            current_recording = segment.recording_id.as_deref();
            if let Some(idx) = current_recording
                .and_then(|rid| meeting.recordings.iter().position(|rec| rec.id == rid))
            {
                let label = copy.recording_label.replace("{n}", &(idx + 1).to_string());
                out.push_str(&format!("### {}\n\n", literal(&label)));
            }
        }
        out.push_str(&format!(
            "[{}] {}\n",
            timestamp(segment.start_ms),
            literal(&segment.text)
        ));
        if let Some(vi) = segment
            .translated_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            out.push_str(&format!("{}\n", literal(vi)));
        }
        out.push('\n');
    }
    out
}

#[cfg(windows)]
async fn print_pdf(window: &WebviewWindow, path: PathBuf) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use webview2_com::{Microsoft::Web::WebView2::Win32::*, PrintToPdfCompletedHandler};
    use windows_core::{Interface, PCWSTR};

    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .with_webview(move |webview| unsafe {
            let handler = PrintToPdfCompletedHandler::create(Box::new(move |result, success| {
                let _ = tx.send(result.is_ok() && success);
                Ok(())
            }));
            let result = (|| {
                let core = webview.controller().CoreWebView2()?;
                let printer = core.cast::<ICoreWebView2_7>()?;
                let settings = core
                    .cast::<ICoreWebView2_2>()?
                    .Environment()?
                    .cast::<ICoreWebView2Environment6>()?
                    .CreatePrintSettings()?;
                settings.SetPageWidth(210.0 / 25.4)?;
                settings.SetPageHeight(297.0 / 25.4)?;
                settings.SetMarginTop(15.0 / 25.4)?;
                settings.SetMarginBottom(15.0 / 25.4)?;
                settings.SetMarginLeft(15.0 / 25.4)?;
                settings.SetMarginRight(15.0 / 25.4)?;
                settings.SetShouldPrintHeaderAndFooter(false)?;
                printer.PrintToPdf(PCWSTR(path.as_ptr()), &settings, &handler)
            })();
            if result.is_err() {
                drop(handler);
            }
        })
        .map_err(|_| ErrorKey::PrintFailed)?;
    match tokio::time::timeout(std::time::Duration::from_secs(120), rx).await {
        Ok(Ok(true)) => Ok(()),
        _ => Err(ErrorKey::PrintFailed.into()),
    }
}

#[cfg(not(windows))]
async fn print_pdf(_: &WebviewWindow, _: PathBuf) -> Result<()> {
    Err(ErrorKey::PrintFailed.into())
}

#[derive(PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: std::time::SystemTime,
    created: std::time::SystemTime,
}

fn stamp(path: &Path) -> Result<Option<Stamp>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !db::media::is_link(&meta) => Ok(Some(Stamp {
            len: meta.len(),
            modified: meta.modified().map_err(|_| ErrorKey::DiskIo)?,
            created: meta.created().map_err(|_| ErrorKey::DiskIo)?,
        })),
        Ok(_) => Err(ErrorKey::PermissionDenied.into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(ErrorKey::DiskIo.into()),
    }
}

#[tauri::command]
pub async fn export_meeting_file(
    window: WebviewWindow,
    input: Option<serde_json::Value>,
) -> Result<ExportResult> {
    check_window(&window)?;
    let gate = window.state::<ExportGate>();
    let _operation = gate.0.try_lock().map_err(|_| ErrorKey::Busy)?;
    let input: ExportInput =
        serde_json::from_value(input.unwrap_or_default()).map_err(|_| ErrorKey::InvalidInput)?;
    db::validation::id(&input.meeting_id)?;
    let db = window.state::<Database>();
    let key = input.meeting_id.clone();
    let (meeting, settings) = db
        .run(move |db, root| Ok((db::snapshot(db, root, &key)?, Database::get_settings(db)?)))
        .await?;
    if meeting.card.updated_at != input.expected_updated_at {
        return Err(ErrorKey::Conflict.into());
    }
    let locale = db::validation::enum_text(settings.ui_language);
    let copies: HashMap<String, Copy> =
        serde_json::from_str(include_str!("../../src/i18n/minutes.json"))
            .map_err(|_| ErrorKey::Internal)?;
    let copy = &copies[&locale];
    let (extension, filter) = match input.format {
        ExportFormat::Md => ("md", &copy.md),
        ExportFormat::Txt => ("txt", &copy.txt),
        ExportFormat::Pdf => ("pdf", &copy.pdf),
    };
    let default = format!(
        "{}_{}.{extension}",
        names::meeting_date(meeting.card.created_at),
        names::sanitize_folder_name(&meeting.card.title)
    );
    let (sender, receiver) = tokio::sync::oneshot::channel();
    window
        .dialog()
        .file()
        .set_title(&copy.title)
        .set_file_name(default)
        .add_filter(filter, &[extension])
        .save_file(move |path| {
            let _ = sender.send(path);
        });
    let path = receiver
        .await
        .map_err(|_| ErrorKey::Internal)?
        .ok_or(ErrorKey::Cancelled)?
        .into_path()
        .map_err(|_| ErrorKey::InvalidInput)?;
    if !path.is_absolute()
        || !path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case(extension))
    {
        return Err(ErrorKey::InvalidInput.into());
    }
    let base = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(ErrorKey::InvalidInput)?
        .to_owned();
    let directory = path
        .parent()
        .ok_or(ErrorKey::InvalidInput)?
        .canonicalize()
        .map_err(|_| ErrorKey::DiskIo)?;
    let private = window
        .path()
        .app_local_data_dir()
        .map_err(|_| ErrorKey::DiskIo)?
        .canonicalize()
        .map_err(|_| ErrorKey::DiskIo)?;
    if directory.starts_with(private) {
        return Err(ErrorKey::PermissionDenied.into());
    }
    let path = directory.join(&base);
    let original = stamp(&path)?;
    let mut output = tempfile::Builder::new()
        .prefix(".loopin-")
        .suffix(&format!(".{extension}"))
        .tempfile_in(&directory)
        .map_err(|_| ErrorKey::DiskIo)?;
    if input.format == ExportFormat::Pdf {
        let temp_path = output.into_temp_path();
        print_pdf(&window, temp_path.to_path_buf()).await?;
        output = tempfile::NamedTempFile::from_parts(
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&temp_path)
                .map_err(|_| ErrorKey::PrintFailed)?,
            temp_path,
        );
    } else {
        output
            .write_all(render(&meeting, copy, input.format == ExportFormat::Md).as_bytes())
            .map_err(|_| ErrorKey::DiskIo)?;
    }
    output.as_file().sync_all().map_err(|_| ErrorKey::DiskIo)?;
    db.run(move |db, root| {
        if db::snapshot(db, root, &input.meeting_id)?.card.updated_at != input.expected_updated_at
            || stamp(&path)? != original
        {
            return Err(ErrorKey::Conflict.into());
        }
        if original.is_some() {
            output.persist(path)
        } else {
            output.persist_noclobber(path)
        }
        .map_err(|_| ErrorKey::DiskIo)?;
        Ok(())
    })
    .await?;
    Ok(ExportResult {
        format: input.format,
        file_name: base,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_text_export(extension: &str, markdown: bool) {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(directory.path().to_path_buf()).unwrap();
        let id = "00000000-0000-4000-8000-000000000001".to_owned();
        let mut meeting = database
            .run_blocking(|conn, root| {
                Database::create_meeting(
                    conn,
                    root,
                    CreateMeetingInput {
                        id: id.clone(),
                        title: "Biên bản 議事録".into(),
                        spoken_language: SpokenLanguage::ViVn,
                    },
                )
            })
            .unwrap();
        meeting.notes_markdown =
            "**Đã xác nhận** [00:00] — ミーティング\n\n- [x] Đã duyệt\n- [ ] 未確認".into();
        meeting.bookmarks = vec![Bookmark {
            id: "00000000-0000-4000-8000-000000000002".into(),
            meeting_id: id.clone(),
            recording_id: None,
            timestamp_ms: 258_000,
            label: Some("Quyết định 決定".into()),
            created_at: 0,
        }];
        meeting.transcript_segments = vec![TranscriptSegment {
            id: "00000000-0000-4000-8000-000000000003".into(),
            meeting_id: id.clone(),
            recording_id: None,
            start_ms: 3_661_000,
            end_ms: 3_662_000,
            text: "Họp khách hàngとの打ち合わせ".into(),
            translated_text: Some("Họp trao đổi với khách hàng".into()),
            source: SegmentSource::Live,
            language: SegmentLanguage::Ja,
        }];
        meeting.action_items = [(true, "Gửi biên bản"), (false, "資料を確認")]
            .into_iter()
            .enumerate()
            .map(|(index, (completed, text))| ActionItem {
                id: format!("00000000-0000-4000-8000-00000000000{}", index + 4),
                meeting_id: id.clone(),
                text: text.into(),
                assignee: None,
                due_date: None,
                completed,
                sort_order: index as u32,
            })
            .collect();
        let copy: HashMap<String, Copy> =
            serde_json::from_str(include_str!("../../src/i18n/minutes.json")).unwrap();
        let path = directory.path().join(format!("minutes.{extension}"));
        std::fs::write(&path, render(&meeting, &copy["vi"], markdown).as_bytes()).unwrap();
        let output = std::fs::read_to_string(path).unwrap();
        let title = if markdown {
            "# Biên bản 議事録"
        } else {
            "Biên bản 議事録"
        };
        let notes = if markdown {
            "**Đã xác nhận** [00:00] — ミーティング"
        } else {
            "Đã xác nhận [00:00] — ミーティング"
        };
        assert_eq!(output.lines().next(), Some(title));
        for line in [
            notes,
            "- [x] Gửi biên bản",
            "- [ ] 資料を確認",
            "- [x] Đã duyệt",
            "- [ ] 未確認",
            "[01:01:01] Họp khách hàngとの打ち合わせ",
            "Họp trao đổi với khách hàng",
        ] {
            assert!(
                output.lines().any(|actual| actual == line),
                "Expected {line:?} in {output:?}"
            );
        }
        assert!(!output.contains("Quyết định 決定"));
    }

    #[test]
    fn markdown_export_preserves_multilingual_content_and_action_states() {
        check_text_export("md", true);
    }

    #[test]
    fn plain_text_export_preserves_multilingual_content_and_action_states() {
        check_text_export("txt", false);
    }
}
