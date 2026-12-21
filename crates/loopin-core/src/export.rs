use crate::{
    db::{self, Database},
    model::*,
    names,
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::Deserialize;
use std::{collections::HashMap, io::Write, path::Path};
#[cfg(feature = "native-pdf")]
use unicode_segmentation::UnicodeSegmentation;
#[cfg(feature = "native-pdf")]
use unicode_width::UnicodeWidthStr;

// Google Noto Sans JP, SIL Open Font License 1.1. The original license is in assets/.
#[cfg(feature = "native-pdf")]
pub const DOCUMENT_FONT: &[u8] = include_bytes!("../assets/NotoSansJP.ttf");
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Copy {
    pub title: String,
    pub date: String,
    pub tags: String,
    pub executive_summary: String,
    pub key_decisions: String,
    pub action_items: String,
    pub assignee: String,
    pub due_date: String,
    pub notes: String,
    #[allow(dead_code)]
    pub bookmarks: String,
    pub transcript: String,
    pub recording_label: String,
    pub recording_summaries: String,
    pub md: String,
    pub txt: String,
    pub pdf: String,
}

pub fn plain_notes(markdown: &str) -> String {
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

pub fn render(meeting: &Meeting, copy: &Copy, markdown: bool) -> String {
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
                    out.push_str(&format!(
                        "- **{}**: {}\n",
                        literal(&label),
                        literal(&item.summary)
                    ));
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

pub fn copy(language: UiLanguage) -> Result<Copy> {
    let mut copies: HashMap<String, Copy> =
        serde_json::from_str(include_str!("i18n/minutes.json")).map_err(|_| ErrorKey::Internal)?;
    copies
        .remove(&db::validation::enum_text(language))
        .ok_or(ErrorKey::Internal.into())
}

pub fn export_text(
    database: &Database,
    meeting_id: String,
    format: ExportFormat,
    path: &Path,
) -> Result<ExportResult> {
    let extension = match format {
        ExportFormat::Md => "md",
        ExportFormat::Txt => "txt",
        ExportFormat::Pdf => "pdf",
    };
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
    let parent = path
        .parent()
        .ok_or(ErrorKey::InvalidInput)?
        .canonicalize()
        .map_err(|_| ErrorKey::DiskIo)?;
    let private = database
        .data_dir()
        .canonicalize()
        .map_err(|_| ErrorKey::DiskIo)?;
    if parent.starts_with(private) {
        return Err(ErrorKey::PermissionDenied.into());
    }
    let path = parent.join(&base);
    let stamp = |path: &Path| -> Result<Option<(u64, std::time::SystemTime)>> {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() && !db::media::is_link(&meta) => Ok(Some((
                meta.len(),
                meta.modified().map_err(|_| ErrorKey::DiskIo)?,
            ))),
            Ok(_) => Err(ErrorKey::PermissionDenied.into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(ErrorKey::DiskIo.into()),
        }
    };
    let original = stamp(&path)?;
    let (meeting, settings) = database.run_blocking(|conn, root| {
        Ok((
            db::snapshot(conn, root, &meeting_id)?,
            Database::get_settings(conn)?,
        ))
    })?;
    let copy = copy(settings.ui_language)?;
    let rendered = if format == ExportFormat::Pdf {
        render_pdf(&meeting, &copy)?
    } else {
        render(&meeting, &copy, format == ExportFormat::Md).into_bytes()
    };
    let mut file = tempfile::Builder::new()
        .prefix(".loopin-")
        .suffix(&format!(".{extension}"))
        .tempfile_in(&parent)
        .map_err(|_| ErrorKey::DiskIo)?;
    file.write_all(&rendered).map_err(|_| ErrorKey::DiskIo)?;
    file.as_file().sync_all().map_err(|_| ErrorKey::DiskIo)?;
    database.run_blocking(|conn, root| {
        if db::snapshot(conn, root, &meeting_id)?.card.updated_at != meeting.card.updated_at
            || stamp(&path)? != original
        {
            return Err(ErrorKey::Conflict.into());
        }
        if original.is_some() {
            file.persist(&path)
        } else {
            file.persist_noclobber(&path)
        }
        .map_err(|_| ErrorKey::DiskIo)?;
        Ok(())
    })?;
    Ok(ExportResult {
        format,
        file_name: base,
    })
}

#[cfg(feature = "native-pdf")]
fn render_pdf(meeting: &Meeting, copy: &Copy) -> Result<Vec<u8>> {
    use printpdf::{
        Mm, Op, ParsedFont, PdfDocument, PdfFontHandle, PdfPage, PdfSaveOptions, Point, Pt,
        TextItem,
    };
    let mut document = PdfDocument::new(&meeting.card.title);
    let parsed_font =
        ParsedFont::from_bytes(DOCUMENT_FONT, 0, &mut Vec::new()).ok_or(ErrorKey::PrintFailed)?;
    let font = document.add_font(&parsed_font);
    let mut operations = Vec::new();
    let mut pages = Vec::new();
    let mut y = 280.0_f32;
    let text = render(meeting, copy, false);
    for paragraph in text.lines() {
        // A conservative glyph budget keeps both full-width Japanese and Latin text inside A4 margins.
        let mut lines = Vec::new();
        let mut line = String::new();
        let mut width = 0;
        for grapheme in paragraph.graphemes(true) {
            let columns = UnicodeWidthStr::width(grapheme);
            if width + columns > 78 && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                width = 0;
            }
            line.push_str(grapheme);
            width += columns;
        }
        lines.push(line);
        for line in lines {
            if y < 17.0 {
                pages.push(PdfPage::new(
                    Mm(210.0),
                    Mm(297.0),
                    std::mem::take(&mut operations),
                ));
                y = 280.0;
            }
            if !line.trim().is_empty() {
                operations.extend([
                    Op::StartTextSection,
                    Op::SetTextCursor {
                        pos: Point::new(Mm(15.0), Mm(y)),
                    },
                    Op::SetFont {
                        font: PdfFontHandle::External(font.clone()),
                        size: Pt(11.0),
                    },
                    Op::ShowText {
                        items: vec![TextItem::Text(line)],
                    },
                    Op::EndTextSection,
                ]);
            }
            y -= 5.6;
        }
    }
    pages.push(PdfPage::new(Mm(210.0), Mm(297.0), operations));
    let bytes = document
        .with_pages(pages)
        .save(&PdfSaveOptions::default(), &mut Vec::new());
    if bytes.starts_with(b"%PDF-") {
        Ok(bytes)
    } else {
        Err(ErrorKey::PrintFailed.into())
    }
}

#[cfg(not(feature = "native-pdf"))]
fn render_pdf(_: &Meeting, _: &Copy) -> Result<Vec<u8>> {
    Err(ErrorKey::PrintFailed.into())
}

#[cfg(all(test, feature = "native-pdf"))]
mod tests {
    use super::*;

    #[test]
    fn native_pdf_exports_selectable_multilingual_text() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("private")).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        db.run_blocking(|connection, root| {
            Database::create_meeting(
                connection,
                root,
                CreateMeetingInput {
                    id: id.clone(),
                    title: "Cuộc họp 日本語".into(),
                    spoken_language: SpokenLanguage::JaJp,
                },
            )?;
            Database::update_meeting(
                connection,
                root,
                UpdateMeetingInput {
                    meeting_id: id.clone(),
                    change: MeetingChange::NotesMarkdown {
                        value: "Quyết định 会議".into(),
                    },
                },
            )?;
            Ok(())
        })
        .unwrap();
        let path = dir.path().join("meeting.pdf");
        export_text(&db, id, ExportFormat::Pdf, &path).unwrap();
        let pdf = lopdf::Document::load(path).unwrap();
        let text = pdf.extract_text(&[1]).unwrap();
        assert!(text.contains("Cuộc họp 日本語"), "{text}");
        assert!(text.contains("Quyết định 会議"), "{text}");
    }
}
