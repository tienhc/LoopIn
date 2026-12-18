use super::validation::id;
use crate::ipc::{MediaMime, Result};
use rusqlite::{Connection, TransactionBehavior};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(crate) fn extension(mime: MediaMime) -> &'static str {
    match mime {
        MediaMime::VideoWebm | MediaMime::AudioWebm => "webm",
        MediaMime::VideoMp4 => "mp4",
        MediaMime::VideoQuicktime => "mov",
        MediaMime::AudioWav => "wav",
        MediaMime::AudioMpeg => "mp3",
        MediaMime::AudioMp4 => "m4a",
    }
}

fn basename(value: &str) -> Option<(&str, &str)> {
    // Accept the app-relative form as well as the stored basename.
    let name = value.strip_prefix("recordings/").unwrap_or(value);
    let (stem, ext) = name.rsplit_once('.')?;
    id(stem).ok()?;
    matches!(ext, "webm" | "wav" | "mp3" | "m4a" | "mp4" | "mov").then_some((name, ext))
}

pub(crate) fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

pub fn checked_root(root: &Path) -> io::Result<PathBuf> {
    let root_meta = fs::symlink_metadata(root)?;
    if !root_meta.is_dir() || is_link(&root_meta) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    root.canonicalize()
}

pub(crate) fn checked_path(root: &Path, name: &str) -> io::Result<PathBuf> {
    let root = checked_root(root)?;
    let path = root.join(name);
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_file() || is_link(&metadata) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let checked = path.canonicalize()?;
    if checked.parent() != Some(root.as_path()) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(checked)
}

pub fn playback_path(root: &Path, stored: &str, mime: MediaMime) -> Option<String> {
    let (name, ext) = basename(stored)?;
    if ext != extension(mime) {
        return None;
    }
    checked_path(root, name).ok()?;
    // The single basename is checked above, so rebuild from the original app-local path
    // to avoid a Windows verbatim path prefix at the WebView asset protocol boundary.
    root.join(name).into_os_string().into_string().ok()
}

pub fn retry_cleanup(db: &mut Connection, root: &Path) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let queued = {
        let mut statement =
            tx.prepare("SELECT media_path FROM media_cleanup ORDER BY media_path")?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    for stored in queued {
        let Some((name, _)) = basename(&stored) else {
            continue;
        };
        let attached: bool = tx.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM meetings WHERE media_path IN (?1, ?2)
                UNION ALL
                SELECT 1 FROM meeting_recordings WHERE media_path IN (?1, ?2)
            )",
            (name, format!("recordings/{name}")),
            |row| row.get(0),
        )?;
        if attached {
            continue;
        }
        let removal = checked_path(root, name).and_then(fs::remove_file);
        if removal.is_ok() || removal.is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
            tx.execute("DELETE FROM media_cleanup WHERE media_path = ?1", [&stored])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn clean_interrupted_downloads(root: &Path) {
    let Ok(root) = checked_root(root) else { return };
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let is_download = name
            .to_str()
            .and_then(|name| name.strip_prefix("restore-"))
            .and_then(|name| name.strip_suffix(".part"))
            .and_then(|name| name.split_at_checked(36))
            .is_some_and(|(key, suffix)| id(key).is_ok() && suffix.starts_with('-'));
        if is_download
            && fs::symlink_metadata(entry.path())
                .is_ok_and(|meta| meta.is_file() && !is_link(&meta))
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}
