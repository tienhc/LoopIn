use crate::ipc::*;
use loopin_core::services::Services;
use tauri::{Manager, WebviewWindow};
use serde_json::Value;
use loopin_core::google_auth::AuthState;
fn context(window: &WebviewWindow) -> Services { window.state::<Services>().inner().clone() }

#[tauri::command]
pub async fn google_login(window: WebviewWindow, input: Option<Value>) -> Result<AuthState> {
    check_window(&window)?;
    loopin_core::google_auth::google_login(context(&window), input).await
}

#[tauri::command]
pub fn google_cancel_login(window: WebviewWindow) -> Result<()> {
    check_window(&window)?;
    loopin_core::google_auth::google_cancel_login(context(&window))
}

#[tauri::command]
pub async fn google_get_auth_state(window: WebviewWindow) -> Result<AuthState> {
    check_window(&window)?;
    loopin_core::google_auth::google_get_auth_state(context(&window)).await
}

#[tauri::command]
pub async fn google_logout(window: WebviewWindow) -> Result<AuthState> {
    check_window(&window)?;
    loopin_core::google_auth::google_logout(context(&window)).await
}
