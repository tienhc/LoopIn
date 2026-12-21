use crate::db::Database;
use serde::Serialize;
use serde_json::Value;
use tauri::{Emitter, Manager, State, WebviewWindow};
pub use loopin_core::model::*;

pub fn check_window(window: &WebviewWindow) -> Result<()> {
    if window.label() != "main" {
        return Err(ErrorKey::PermissionDenied.into());
    }
    Ok(())
}

pub fn check_editor_window(window: &WebviewWindow) -> Result<()> {
    let label = window.label();
    if label != "main" && label != crate::hud::HUD_LABEL {
        return Err(ErrorKey::PermissionDenied.into());
    }
    Ok(())
}

fn emit_other_window<S: Serialize + Clone>(window: &WebviewWindow, event: &str, payload: S) {
    let target = if window.label() == crate::hud::HUD_LABEL {
        "main"
    } else {
        crate::hud::HUD_LABEL
    };
    if window.app_handle().get_webview_window(target).is_some() {
        let _ = window.app_handle().emit_to(target, event, payload);
    }
}

macro_rules! command {
    ($name:ident, $input:ty, $out:ty) => {
        #[tauri::command]
        pub async fn $name(
            window: WebviewWindow,
            s: State<'_, Database>,
            input: Option<Value>,
        ) -> Result<$out> {
            check_window(&window)?;
            let input: $input = serde_json::from_value(input.unwrap_or(Value::Null))
                .map_err(|_| ErrorKey::InvalidInput)?;
            s.run(move |connection, recordings| Database::$name(connection, recordings, input))
                .await
        }
    };
}

command!(list_meetings, ListInput, MeetingPage);
command!(create_meeting, CreateMeetingInput, Meeting);
command!(delete_meeting, MeetingRef, ());
command!(delete_recording, ChildRef, Meeting);
command!(search_meetings, SearchInput, SearchPage);
command!(
    save_transcript_segments,
    SaveSegmentsInput,
    Vec<TranscriptSegment>
);
command!(delete_bookmark, ChildRef, ());
command!(upsert_action_item, ActionItem, ActionItem);
command!(delete_action_item, ChildRef, ());

#[tauri::command]
pub async fn get_meeting(
    window: WebviewWindow,
    s: State<'_, Database>,
    input: Option<Value>,
) -> Result<Meeting> {
    check_editor_window(&window)?;
    let input: MeetingRef =
        serde_json::from_value(input.unwrap_or(Value::Null)).map_err(|_| ErrorKey::InvalidInput)?;
    s.run(move |connection, recordings| Database::get_meeting(connection, recordings, input))
        .await
}

#[tauri::command]
pub async fn update_meeting(
    window: WebviewWindow,
    s: State<'_, Database>,
    input: Option<Value>,
) -> Result<Meeting> {
    check_editor_window(&window)?;
    let input: UpdateMeetingInput =
        serde_json::from_value(input.unwrap_or(Value::Null)).map_err(|_| ErrorKey::InvalidInput)?;
    if window.label() == crate::hud::HUD_LABEL
        && !matches!(input.change, MeetingChange::NotesMarkdown { .. })
    {
        return Err(ErrorKey::PermissionDenied.into());
    }
    let result = s
        .run(move |connection, recordings| Database::update_meeting(connection, recordings, input))
        .await?;
    emit_other_window(&window, "meeting:updated", result.clone());
    Ok(result)
}

#[tauri::command]
pub async fn upsert_bookmark(
    window: WebviewWindow,
    s: State<'_, Database>,
    input: Option<Value>,
) -> Result<Bookmark> {
    check_editor_window(&window)?;
    let input: BookmarkInput =
        serde_json::from_value(input.unwrap_or(Value::Null)).map_err(|_| ErrorKey::InvalidInput)?;
    let result = s
        .run(move |connection, recordings| Database::upsert_bookmark(connection, recordings, input))
        .await?;
    emit_other_window(&window, "meeting:bookmark-updated", result.clone());
    Ok(result)
}

#[tauri::command]
pub async fn set_setting(
    window: WebviewWindow,
    s: State<'_, Database>,
    input: Option<Value>,
) -> Result<Settings> {
    check_window(&window)?;
    let input: SettingInput =
        serde_json::from_value(input.unwrap_or(Value::Null)).map_err(|_| ErrorKey::InvalidInput)?;
    let result = s
        .run(move |connection, recordings| Database::set_setting(connection, recordings, input))
        .await?;
    emit_other_window(&window, "settings:updated", result.clone());
    Ok(result)
}

#[tauri::command]
pub async fn get_settings(window: WebviewWindow, s: State<'_, Database>) -> Result<Settings> {
    check_editor_window(&window)?;
    s.run(|connection, _| {
        let tx = connection.transaction()?;
        let settings = Database::get_settings(&tx)?;
        tx.commit()?;
        Ok(settings)
    })
    .await
}

#[tauri::command]
pub async fn get_storage_info(window: WebviewWindow, s: State<'_, Database>) -> Result<StorageInfo> {
    check_editor_window(&window)?;
    Ok(StorageInfo {
        data_dir: s.data_dir().to_string_lossy().into_owned(),
        recordings_dir: s.recordings_dir().to_string_lossy().into_owned(),
        images_dir: s.images_dir().to_string_lossy().into_owned(),
    })
}

fn is_macos_bundle_dir(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app") || ext.eq_ignore_ascii_case("bundle"))
}

fn storage_open_target(
    data_dir: &std::path::Path,
    recordings_dir: &std::path::Path,
    is_macos: bool,
) -> std::path::PathBuf {
    if is_macos && is_macos_bundle_dir(data_dir) {
        recordings_dir.to_path_buf()
    } else {
        data_dir.to_path_buf()
    }
}

#[cfg(any(target_os = "macos", test))]
fn macos_finder_command(path: &std::path::Path, reveal: bool) -> std::process::Command {
    let mut command = std::process::Command::new("/usr/bin/open");
    if reveal {
        command.arg("-R");
    } else {
        command.args(["-b", "com.apple.finder"]);
    }
    command.arg(path);
    command
}

#[cfg(target_os = "macos")]
fn open_in_finder(path: &std::path::Path, reveal: bool) -> Result<()> {
    // Wait for the native open request, not for Finder to close.
    let output = macos_finder_command(path, reveal)
        .output()
        .map_err(|_| ErrorKey::DiskIo)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(ErrorKey::DiskIo.into())
    }
}

fn open_directory_in_viewer(dir: &std::path::Path) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(|_| ErrorKey::DiskIo)?;
    #[cfg(target_os = "macos")]
    {
        // Explicit Finder dispatch avoids LaunchServices treating storage as an app.
        open_in_finder(dir, false).or_else(|_| open_in_finder(dir, true))
    }
    #[cfg(not(target_os = "macos"))]
    {
        tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|_| ErrorKey::DiskIo.into())
    }
}

fn reveal_storage_file(path: &std::path::Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let result = open_in_finder(path, true);
    #[cfg(not(target_os = "macos"))]
    let result: Result<()> =
        tauri_plugin_opener::reveal_item_in_dir(path).map_err(|_| ErrorKey::DiskIo.into());

    result.or_else(|_| {
        let parent = path.parent().ok_or(ErrorKey::DiskIo)?;
        open_directory_in_viewer(parent)
    })
}

#[tauri::command]
pub async fn open_local_storage(
    window: WebviewWindow,
    s: State<'_, Database>,
    input: Option<Value>,
) -> Result<String> {
    use crate::db::{media, validation};
    use rusqlite::OptionalExtension;

    check_window(&window)?;
    let input: OpenStorageInput =
        serde_json::from_value(input.unwrap_or(Value::Null)).map_err(|_| ErrorKey::InvalidInput)?;
    if let Some(meeting_id) = input.meeting_id {
        validation::id(&meeting_id)?;
        let recording_id = input.recording_id;
        if let Some(rid) = recording_id.as_deref() {
            validation::id(rid)?;
        }
        let target = s
            .run(move |db, root| {
                let row: Option<(Option<String>, Option<String>)> = if let Some(rid) = recording_id {
                    db.query_row(
                        "SELECT media_path, media_mime FROM meeting_recordings WHERE id = ?1 AND meeting_id = ?2",
                        rusqlite::params![rid, meeting_id],
                        |row| Ok((Some(row.get(0)?), Some(row.get(1)?))),
                    )
                    .optional()?
                } else {
                    db.query_row(
                        "SELECT media_path, media_mime FROM meeting_recordings WHERE meeting_id = ?1 ORDER BY sort_order DESC, created_at DESC, id DESC LIMIT 1",
                        [&meeting_id],
                        |row| Ok((Some(row.get(0)?), Some(row.get(1)?))),
                    )
                    .optional()?
                    .or_else(|| {
                        db.query_row(
                            "SELECT media_path, media_mime FROM meetings WHERE id = ?1",
                            [&meeting_id],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .optional()
                        .ok()
                        .flatten()
                    })
                };
                let Some((Some(path), Some(mime_text))) = row else {
                    return Ok(None);
                };
                let Ok(mime) = serde_json::from_value::<MediaMime>(Value::String(mime_text)) else {
                    return Ok(None);
                };
                Ok(media::playback_path(root, &path, mime))
            })
            .await?;
        if let Some(path) = target {
            let path_buf = std::path::PathBuf::from(&path);
            tauri::async_runtime::spawn_blocking(move || reveal_storage_file(&path_buf))
                .await
                .map_err(|_| ErrorKey::DiskIo)??;
            return Ok(path);
        }
    }
    let dir = storage_open_target(s.data_dir(), s.recordings_dir(), cfg!(target_os = "macos"));
    let dir_text = dir.to_string_lossy().into_owned();
    tauri::async_runtime::spawn_blocking(move || open_directory_in_viewer(&dir))
        .await
        .map_err(|_| ErrorKey::DiskIo)??;
    Ok(dir_text)
}

#[cfg(test)]
mod tests {
    use super::{macos_finder_command, storage_open_target};
    use std::{ffi::OsStr, path::Path};

    #[test]
    fn finder_opens_directory_and_reveals_recording_with_literal_paths() {
        let dir = Path::new("/Users/tester/Library/Application Support/com.loopin.app/recordings");
        let file = dir.join("Cuộc họp 日本語.webm");
        let open = macos_finder_command(dir, false);
        assert_eq!(open.get_program(), OsStr::new("/usr/bin/open"));
        assert_eq!(
            open.get_args().collect::<Vec<_>>(),
            [OsStr::new("-b"), OsStr::new("com.apple.finder"), dir.as_os_str()]
        );
        let reveal = macos_finder_command(&file, true);
        assert_eq!(reveal.get_program(), OsStr::new("/usr/bin/open"));
        assert_eq!(
            reveal.get_args().collect::<Vec<_>>(),
            [OsStr::new("-R"), file.as_os_str()]
        );
    }

    #[test]
    fn macos_bundle_data_dir_opens_recordings_subdir() {
        let data = Path::new("/Users/tester/Library/Application Support/com.loopin.app");
        let recordings =
            Path::new("/Users/tester/Library/Application Support/com.loopin.app/recordings");
        assert_eq!(storage_open_target(data, recordings, true), recordings);

        let upper_app = Path::new("/Users/tester/Library/Application Support/com.loopin.APP");
        let upper_rec =
            Path::new("/Users/tester/Library/Application Support/com.loopin.APP/recordings");
        assert_eq!(storage_open_target(upper_app, upper_rec, true), upper_rec);

        let bundle = Path::new("/Users/tester/Library/Application Support/com.loopin.bundle");
        let bundle_rec =
            Path::new("/Users/tester/Library/Application Support/com.loopin.bundle/recordings");
        assert_eq!(storage_open_target(bundle, bundle_rec, true), bundle_rec);

        let plain = Path::new("/Users/tester/Library/Application Support/LoopIn");
        let plain_rec = Path::new("/Users/tester/Library/Application Support/LoopIn/recordings");
        assert_eq!(storage_open_target(plain, plain_rec, true), plain);

        let win_data = Path::new(r"C:\Users\tester\AppData\Local\com.loopin.app");
        let win_rec = Path::new(r"C:\Users\tester\AppData\Local\com.loopin.app\recordings");
        assert_eq!(storage_open_target(win_data, win_rec, false), win_data);
    }
}
