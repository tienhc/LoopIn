pub use loopin_core::recording::wasapi::Native;
use loopin_core::recording::wasapi::{self, RecordingEvent};
use crate::{db::Database, ipc::*};
use std::sync::Arc;
use tauri::{Emitter, Manager, WebviewWindow};

pub async fn start(window: WebviewWindow, db: Database, input: StartWasapiInput) -> Result<Native> {
    let events = Arc::new(move |event| match event {
        RecordingEvent::Error(payload) => { let _ = window.emit_to("main", "recording:error", payload); }
        RecordingEvent::Level(payload) => {
            let _ = window.emit_to("main", "recording:wasapi-level", payload.clone());
            if window.app_handle().get_webview_window(crate::hud::HUD_LABEL).is_some() {
                let _ = window.app_handle().emit_to(crate::hud::HUD_LABEL, "recording:wasapi-level", payload);
            }
        }
    });
    wasapi::start(events, db, input).await
}
