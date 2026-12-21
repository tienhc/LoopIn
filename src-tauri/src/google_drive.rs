use crate::ipc::*;
use loopin_core::services::Services;
use tauri::{Manager, WebviewWindow};
use serde_json::Value;
use loopin_core::google_drive::{DriveSyncResult, DrivePullResult};
fn context(window: &WebviewWindow) -> Services { window.state::<Services>().inner().clone() }

#[tauri::command]
pub async fn drive_sync_meeting(window: WebviewWindow, input: Option<Value>) -> Result<DriveSyncResult> {
    check_window(&window)?;
    loopin_core::google_drive::drive_sync_meeting(context(&window), input).await
}

#[tauri::command]
pub async fn drive_pull_meetings(window: WebviewWindow) -> Result<DrivePullResult> {
    check_window(&window)?;
    loopin_core::google_drive::drive_pull_meetings(context(&window)).await
}

#[tauri::command]
pub async fn drive_list_folders(window: WebviewWindow, input: Option<Value>) -> Result<DriveFolderList> {
    check_window(&window)?;
    loopin_core::google_drive::drive_list_folders(context(&window), input).await
}

#[tauri::command]
pub async fn drive_create_folder(window: WebviewWindow, input: Option<Value>) -> Result<DriveFolder> {
    check_window(&window)?;
    loopin_core::google_drive::drive_create_folder(context(&window), input).await
}

#[tauri::command]
pub async fn drive_get_target_folder(window: WebviewWindow) -> Result<Option<DriveFolder>> {
    check_window(&window)?;
    loopin_core::google_drive::drive_get_target_folder(context(&window)).await
}

#[tauri::command]
pub async fn drive_set_target_folder(window: WebviewWindow, input: Option<Value>) -> Result<Option<DriveFolder>> {
    check_window(&window)?;
    loopin_core::google_drive::drive_set_target_folder(context(&window), input).await
}
