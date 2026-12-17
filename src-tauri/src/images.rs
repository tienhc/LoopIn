use crate::{
    db::{media, Database},
    ipc::{check_editor_window, ErrorKey, IpcError, Result, SavedImage},
};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};
use tauri::{
    ipc::{InvokeBody, Request},
    State, WebviewWindow,
};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;

pub fn detect_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

pub fn write_image(images_dir: &Path, bytes: &[u8]) -> Result<SavedImage> {
    if bytes.is_empty() {
        return Err(ErrorKey::InvalidInput.into());
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(IpcError::limit(MAX_IMAGE_BYTES as u64));
    }
    let ext = detect_image_ext(bytes).ok_or(ErrorKey::UnsupportedMedia)?;
    let root = media::checked_root(images_dir).map_err(|_| ErrorKey::DiskIo)?;
    let file_name = format!("{}.{ext}", Uuid::new_v4());
    let path = root.join(&file_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| ErrorKey::DiskIo)?;
    if file.write_all(bytes).is_err() || file.sync_data().is_err() {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(ErrorKey::DiskIo.into());
    }
    Ok(SavedImage {
        markdown_url: format!("loopin-image:{file_name}"),
        file_name,
    })
}

#[tauri::command]
pub async fn save_note_image(
    window: WebviewWindow,
    s: State<'_, Database>,
    request: Request<'_>,
) -> Result<SavedImage> {
    check_editor_window(&window)?;
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(ErrorKey::InvalidInput.into());
    };
    if bytes.is_empty() {
        return Err(ErrorKey::InvalidInput.into());
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(IpcError::limit(MAX_IMAGE_BYTES as u64));
    }
    let bytes = bytes.clone();
    let images_dir = s.images_dir().to_path_buf();
    tokio::task::spawn_blocking(move || write_image(&images_dir, &bytes))
        .await
        .map_err(|_| ErrorKey::Internal)?
}

#[tauri::command]
pub async fn pick_note_image(
    window: WebviewWindow,
    s: State<'_, Database>,
) -> Result<SavedImage> {
    check_editor_window(&window)?;
    let (send, receive) = tokio::sync::oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter("PNG / JPEG / WebP / GIF", &["png", "jpg", "jpeg", "webp", "gif"])
        .pick_file(move |path| {
            let _ = send.send(path);
        });
    let path = receive
        .await
        .map_err(|_| ErrorKey::Internal)?
        .ok_or(ErrorKey::Cancelled)?
        .into_path()
        .map_err(|_| ErrorKey::InvalidInput)?;
    let images_dir = s.images_dir().to_path_buf();
    tokio::task::spawn_blocking(move || {
        let metadata = fs::symlink_metadata(&path).map_err(|_| ErrorKey::DiskIo)?;
        if !metadata.is_file() || media::is_link(&metadata) {
            return Err(ErrorKey::InvalidInput.into());
        }
        if metadata.len() > MAX_IMAGE_BYTES as u64 {
            return Err(IpcError::limit(MAX_IMAGE_BYTES as u64));
        }
        let file = File::open(&path).map_err(|_| ErrorKey::DiskIo)?;
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        file.take(MAX_IMAGE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| ErrorKey::DiskIo)?;
        write_image(&images_dir, &bytes)
    })
    .await
    .map_err(|_| ErrorKey::Internal)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_supported_image_magic_bytes_and_rejects_others() {
        assert_eq!(detect_image_ext(b"\x89PNG\r\n\x1a\nxxxx"), Some("png"));
        assert_eq!(detect_image_ext(b"\xFF\xD8\xFF\xE0data"), Some("jpg"));
        assert_eq!(detect_image_ext(b"GIF89a..."), Some("gif"));
        assert_eq!(detect_image_ext(b"RIFF1234WEBPdata"), Some("webp"));
        assert_eq!(detect_image_ext(b"<svg></svg>"), None);
        assert_eq!(detect_image_ext(b"<html></html>"), None);
        assert_eq!(detect_image_ext(b"RIFF1234WAVEfmt "), None);
    }

    #[test]
    fn write_image_validates_payload_and_persists_with_uuid_filename() {
        let dir = tempfile::tempdir().unwrap();
        let images = dir.path().join("images");
        fs::create_dir_all(&images).unwrap();

        let png = b"\x89PNG\r\n\x1a\nfake-png-payload";
        let saved = write_image(&images, png).unwrap();
        assert!(saved.file_name.ends_with(".png"));
        assert_eq!(saved.markdown_url, format!("loopin-image:{}", saved.file_name));
        assert_eq!(fs::read(images.join(&saved.file_name)).unwrap(), png);

        let err = write_image(&images, b"<svg/>").unwrap_err();
        assert_eq!(json!(err)["messageKey"], "unsupported_media");

        let big = vec![0xFF; MAX_IMAGE_BYTES + 1];
        let err = write_image(&images, &big).unwrap_err();
        assert_eq!(json!(err)["messageKey"], "limit_exceeded");
    }
}
