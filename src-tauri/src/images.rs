use crate::{
    db::Database,
    ipc::{check_editor_window, ErrorKey, IpcError, Result, SavedImage},
};
use loopin_core::images::{self, MAX_IMAGE_BYTES};
use tauri::{
    ipc::{InvokeBody, Request},
    State, WebviewWindow,
};
use tauri_plugin_dialog::DialogExt;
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
    tokio::task::spawn_blocking(move || images::write_image(&images_dir, &bytes))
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
    let dialog = window.dialog().file();
    #[cfg(desktop)]
    let dialog = dialog.set_parent(&window);
    dialog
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
    tokio::task::spawn_blocking(move || images::import_path(&images_dir, &path))
    .await
    .map_err(|_| ErrorKey::Internal)?
}
