use crate::{
    db::Database,
    ipc::{check_window, ErrorKey, Result},
    trusted_app_url,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Mutex;
use tauri::{
    window::Color, AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State,
    WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

pub const HUD_LABEL: &str = "hud";
const HUD_WIDTH: f64 = 680.0;
const HUD_COLLAPSED_HEIGHT: f64 = 50.0;
const HUD_EXPANDED_HEIGHT: f64 = 460.0;
const HUD_TOP_MARGIN: f64 = 16.0;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HudSnapshot {
    pub visible: bool,
    #[serde(default)]
    pub force_show: bool,
    pub meeting_id: Option<String>,
    pub meeting_title: String,
    pub session_id: Option<String>,
    pub mode: String,
    pub status: String,
    pub elapsed_ms: u64,
    pub synced_at_ms: u64,
    pub mic_muted: bool,
    pub mic_gain: f64,
    pub mic_level: f64,
    pub system_muted: bool,
    pub system_gain: f64,
    pub system_level: f64,
    pub has_system_audio: bool,
    pub source_label: String,
    pub pending_transport: bool,
    #[serde(default)]
    pub expanded: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HudExpandInput {
    pub expanded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum HudAction {
    TogglePause,
    Stop,
    SetGain {
        channel: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        muted: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<f64>,
    },
    FocusMain,
    Hide,
}

#[derive(Default)]
struct HudInner {
    snapshot: HudSnapshot,
    dismissed_session_id: Option<String>,
    pre_expand_y: Option<(i32, i32)>,
    expanded: bool,
}

#[derive(Default)]
pub struct HudState {
    inner: Mutex<HudInner>,
    window_op: tokio::sync::Mutex<()>,
}

fn check_hud_window(window: &WebviewWindow) -> Result<()> {
    if window.label() != HUD_LABEL {
        return Err(ErrorKey::PermissionDenied.into());
    }
    Ok(())
}

async fn is_dark_theme(app: &AppHandle) -> bool {
    let Some(db) = app.try_state::<Database>() else {
        return false;
    };
    db.run(|conn, _| Database::get_settings(conn))
        .await
        .map(|s| matches!(s.theme, crate::ipc::Theme::Dark))
        .unwrap_or(false)
}

fn position_top_center(anchor: &WebviewWindow, hud: &WebviewWindow) {
    let monitor = anchor
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| anchor.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let scale = monitor.scale_factor();
    let work = monitor.work_area();
    let width_px = (HUD_WIDTH * scale).round() as i32;
    let margin_px = (HUD_TOP_MARGIN * scale).round() as i32;
    let x = work.position.x + ((work.size.width as i32 - width_px) / 2).max(0);
    let y = work.position.y + margin_px;
    let _ = hud.set_position(PhysicalPosition::new(x, y));
}

async fn ensure_hud_window(main: &WebviewWindow) -> Result<WebviewWindow> {
    let app = main.app_handle().clone();
    if let Some(existing) = app.get_webview_window(HUD_LABEL) {
        return Ok(existing);
    }
    let dark = is_dark_theme(&app).await;
    let bg = if dark {
        Color(0x25, 0x25, 0x25, 0xff)
    } else {
        Color(0xff, 0xff, 0xff, 0xff)
    };

    let build_app = app.clone();
    // On Windows WebView2, building a window inside a synchronous command/handler deadlocks;
    // run it on a blocking thread off both the Win32 UI thread and Tokio async worker.
    let hud = tokio::task::spawn_blocking(move || {
        WebviewWindowBuilder::new(
            &build_app,
            HUD_LABEL,
            WebviewUrl::App("index.html?window=hud".into()),
        )
        .title("LoopIn")
        .inner_size(HUD_WIDTH, HUD_COLLAPSED_HEIGHT)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(true)
        .content_protected(true)
        .focused(false)
        .visible(false)
        .background_color(bg)
        .on_navigation(trusted_app_url)
        .build()
    })
    .await
    .map_err(|_| ErrorKey::Internal)?
    .map_err(|err| {
        #[cfg(debug_assertions)]
        eprintln!("loopin_hud_create_error: {err}");
        let _ = err;
        ErrorKey::Internal
    })?;

    let app_handle = app.clone();
    let hud_for_event = hud.clone();
    hud.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let snapshot_to_emit = app_handle.try_state::<HudState>().and_then(|state| {
                state.inner.lock().ok().map(|mut inner| {
                    inner.expanded = false;
                    inner.pre_expand_y = None;
                    inner.dismissed_session_id = inner.snapshot.session_id.clone();
                    inner.snapshot.expanded = false;
                    inner.snapshot.clone()
                })
            });
            if let Some(snapshot) = snapshot_to_emit {
                let _ = app_handle.emit_to(HUD_LABEL, "hud:state", snapshot);
            }
            let _ = hud_for_event.set_size(LogicalSize::new(HUD_WIDTH, HUD_COLLAPSED_HEIGHT));
            let _ = hud_for_event.hide();
        }
    });

    position_top_center(main, &hud);
    Ok(hud)
}

#[tauri::command]
pub async fn hud_sync_state(
    window: WebviewWindow,
    state: State<'_, HudState>,
    input: Option<Value>,
) -> Result<()> {
    check_window(&window)?;
    let mut input: HudSnapshot =
        serde_json::from_value(input.unwrap_or(Value::Null)).map_err(|_| ErrorKey::InvalidInput)?;

    let (visible, should_show, reposition, force_show) = {
        let mut inner = state.inner.lock().map_err(|_| ErrorKey::Internal)?;
        if !input.visible {
            inner.expanded = false;
            inner.pre_expand_y = None;
            inner.dismissed_session_id = None;
            input.expanded = false;
            input.force_show = false;
            inner.snapshot = input;
            (false, false, false, false)
        } else {
            let force_show = input.force_show;
            let session_changed = input.session_id != inner.snapshot.session_id;
            let became_visible = !inner.snapshot.visible;
            if force_show
                || (input.session_id.is_some() && input.session_id != inner.dismissed_session_id)
            {
                inner.dismissed_session_id = None;
            }
            let dismissed_same = inner.dismissed_session_id.is_some()
                && inner.dismissed_session_id == input.session_id;
            let should_show = force_show || !dismissed_same;
            let reposition = became_visible || session_changed;
            if reposition {
                inner.expanded = false;
                inner.pre_expand_y = None;
            }
            input.expanded = inner.expanded;
            input.force_show = false;
            inner.snapshot = input;
            (true, should_show, reposition, force_show)
        }
    };

    if !visible || !should_show {
        let is_hud_visible = window
            .app_handle()
            .get_webview_window(HUD_LABEL)
            .is_some_and(|hud| hud.is_visible().unwrap_or(false));
        if !is_hud_visible {
            return Ok(());
        }
    } else if !reposition && !force_show {
        if let Ok(_guard) = state.window_op.try_lock() {
            if let Some(hud) = window.app_handle().get_webview_window(HUD_LABEL) {
                if hud.is_visible().unwrap_or(false) {
                    let latest = {
                        let inner = state.inner.lock().map_err(|_| ErrorKey::Internal)?;
                        inner.snapshot.clone()
                    };
                    let _ = window.app_handle().emit_to(HUD_LABEL, "hud:state", latest);
                    return Ok(());
                }
            }
        }
    }

    let _guard = state.window_op.lock().await;
    let (latest, latest_should_show) = {
        let inner = state.inner.lock().map_err(|_| ErrorKey::Internal)?;
        let dismissed_same = inner.dismissed_session_id.is_some()
            && inner.dismissed_session_id == inner.snapshot.session_id;
        (inner.snapshot.clone(), !dismissed_same)
    };

    if !latest.visible || !latest_should_show {
        if let Some(hud) = window.app_handle().get_webview_window(HUD_LABEL) {
            if hud.is_visible().unwrap_or(false) {
                if !latest.visible {
                    let _ = window.app_handle().emit_to(HUD_LABEL, "hud:state", latest);
                }
                let _ = hud.set_size(LogicalSize::new(HUD_WIDTH, HUD_COLLAPSED_HEIGHT));
                let _ = hud.hide();
            }
        }
        return Ok(());
    }

    let hud = ensure_hud_window(&window).await?;
    if reposition {
        let _ = hud.set_size(LogicalSize::new(HUD_WIDTH, HUD_COLLAPSED_HEIGHT));
        position_top_center(&window, &hud);
    }
    if force_show || !hud.is_visible().unwrap_or(false) {
        let _ = hud.show();
        let _ = hud.set_always_on_top(true);
    }
    let _ = window.app_handle().emit_to(HUD_LABEL, "hud:state", latest);
    Ok(())
}

#[tauri::command]
pub async fn hud_ready(window: WebviewWindow, state: State<'_, HudState>) -> Result<HudSnapshot> {
    check_hud_window(&window)?;
    let inner = state.inner.lock().map_err(|_| ErrorKey::Internal)?;
    Ok(inner.snapshot.clone())
}

#[tauri::command]
pub async fn hud_set_expanded(
    window: WebviewWindow,
    state: State<'_, HudState>,
    input: Option<Value>,
) -> Result<bool> {
    check_hud_window(&window)?;
    let parsed: HudExpandInput =
        serde_json::from_value(input.unwrap_or(Value::Null)).map_err(|_| ErrorKey::InvalidInput)?;
    let expanded = parsed.expanded;
    let target_h = if expanded {
        HUD_EXPANDED_HEIGHT
    } else {
        HUD_COLLAPSED_HEIGHT
    };

    let _guard = state.window_op.lock().await;

    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());
    let current_pos = window.outer_position().ok();

    let _ = window.set_size(LogicalSize::new(HUD_WIDTH, target_h));

    let mut next_pre_expand_y = None;
    if let (Some(monitor), Some(pos)) = (monitor, current_pos) {
        let scale = monitor.scale_factor();
        let work = monitor.work_area();
        let width_px = (HUD_WIDTH * scale).round() as i32;
        let height_px = (target_h * scale).round() as i32;
        let max_x = work.position.x + (work.size.width as i32 - width_px).max(0);
        let max_y = work.position.y + (work.size.height as i32 - height_px).max(0);
        let clamped_x = pos.x.clamp(work.position.x, max_x);

        if expanded {
            let clamped_y = pos.y.clamp(work.position.y, max_y);
            if clamped_x != pos.x || clamped_y != pos.y {
                let _ = window.set_position(PhysicalPosition::new(clamped_x, clamped_y));
            }
            if clamped_y != pos.y {
                next_pre_expand_y = Some((clamped_y, pos.y));
            }
        } else {
            let saved_pre = state
                .inner
                .lock()
                .ok()
                .and_then(|inner| inner.pre_expand_y);
            let restore_y = match saved_pre {
                Some((clamped_y, orig_y)) if (pos.y - clamped_y).abs() <= 4 => orig_y,
                _ => pos.y,
            };
            let clamped_y = restore_y.clamp(work.position.y, max_y);
            if clamped_x != pos.x || clamped_y != pos.y {
                let _ = window.set_position(PhysicalPosition::new(clamped_x, clamped_y));
            }
        }
    }

    {
        let mut inner = state.inner.lock().map_err(|_| ErrorKey::Internal)?;
        inner.expanded = expanded;
        inner.snapshot.expanded = expanded;
        inner.pre_expand_y = if expanded { next_pre_expand_y } else { None };
    }

    if expanded {
        let _ = window.set_focus();
    }
    Ok(expanded)
}

#[tauri::command]
pub async fn hud_action(
    window: WebviewWindow,
    state: State<'_, HudState>,
    input: Option<Value>,
) -> Result<()> {
    check_hud_window(&window)?;
    let mut action: HudAction =
        serde_json::from_value(input.unwrap_or(Value::Null)).map_err(|_| ErrorKey::InvalidInput)?;

    match &mut action {
        HudAction::FocusMain => {
            if let Some(main) = window.app_handle().get_webview_window("main") {
                let _ = main.unminimize();
                let _ = main.show();
                let _ = main.set_focus();
            }
            return Ok(());
        }
        HudAction::Hide => {
            let _guard = state.window_op.lock().await;
            {
                let mut inner = state.inner.lock().map_err(|_| ErrorKey::Internal)?;
                inner.expanded = false;
                inner.pre_expand_y = None;
                inner.dismissed_session_id = inner.snapshot.session_id.clone();
                inner.snapshot.expanded = false;
            }
            let _ = window.set_size(LogicalSize::new(HUD_WIDTH, HUD_COLLAPSED_HEIGHT));
            let _ = window.hide();
            return Ok(());
        }
        HudAction::SetGain { channel, value, .. } => {
            if channel != "mic" && channel != "system" {
                return Err(ErrorKey::InvalidInput.into());
            }
            if let Some(v) = value {
                if !v.is_finite() {
                    return Err(ErrorKey::InvalidInput.into());
                }
                *v = v.clamp(0.0, 1.0);
            }
        }
        HudAction::TogglePause | HudAction::Stop => {}
    }

    let _ = window.app_handle().emit_to("main", "hud:action", action);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tauri::ipc::Origin;

    #[test]
    fn hud_capability_is_enabled_and_least_privilege_in_runtime_authority() {
        let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json"))
            .expect("valid tauri.conf.json");
        let caps = conf["app"]["security"]["capabilities"]
            .as_array()
            .expect("app.security.capabilities array");
        assert!(caps.iter().any(|c| c == "default"));
        assert!(caps.iter().any(|c| c == "hud"));

        let hud_cap: Value = serde_json::from_str(include_str!("../capabilities/hud.json"))
            .expect("valid hud.json");
        assert_eq!(hud_cap["identifier"], "hud");
        assert_eq!(hud_cap["windows"], json!(["hud"]));
        assert_eq!(hud_cap["local"], json!(true));

        let mut context: tauri::Context<tauri::Wry> = tauri::generate_context!();
        let authority = context.runtime_authority_mut();

        let hud_allowed = [
            "plugin:event|listen",
            "plugin:event|unlisten",
            "plugin:window|start_dragging",
            "get_meeting",
            "update_meeting",
            "upsert_bookmark",
            "get_settings",
            "get_storage_info",
            "save_note_image",
            "pick_note_image",
            "hud_action",
            "hud_set_expanded",
            "hud_ready",
        ];
        for cmd in hud_allowed {
            assert!(
                authority
                    .resolve_access(cmd, "hud", "hud", &Origin::Local)
                    .is_some(),
                "expected {cmd} to be allowed on hud window"
            );
        }

        let hud_denied = [
            "hud_sync_state",
            "set_setting",
            "list_meetings",
            "create_meeting",
            "delete_meeting",
            "google_login",
            "save_api_key",
            "drive_sync_meeting",
            "export_meeting_file",
            "start_recording_session",
            "start_wasapi_recording",
            "plugin:window|internal_toggle_maximize",
            "plugin:event|emit",
        ];
        for cmd in hud_denied {
            assert!(
                authority
                    .resolve_access(cmd, "hud", "hud", &Origin::Local)
                    .is_none(),
                "expected {cmd} to be denied on hud window"
            );
        }

        for cmd in ["hud_ready", "hud_set_expanded", "hud_action"] {
            assert!(
                authority
                    .resolve_access(cmd, "main", "main", &Origin::Local)
                    .is_none(),
                "expected {cmd} to be denied on main window"
            );
        }
        for cmd in ["hud_sync_state", "plugin:event|listen", "plugin:event|unlisten"] {
            assert!(
                authority
                    .resolve_access(cmd, "main", "main", &Origin::Local)
                    .is_some(),
                "expected {cmd} to be allowed on main window"
            );
        }

        let remote = Origin::Remote {
            url: "https://example.com".parse().expect("valid url"),
        };
        for cmd in ["hud_ready", "plugin:window|start_dragging"] {
            assert!(
                authority
                    .resolve_access(cmd, "hud", "hud", &remote)
                    .is_none(),
                "expected {cmd} to be denied on hud for remote origin"
            );
        }
    }

    #[test]
    fn hud_action_and_snapshot_serde_contracts() {
        let snap: HudSnapshot = serde_json::from_value(json!({
            "visible": true,
            "meetingId": "m-1",
            "meetingTitle": "Weekly sync",
            "sessionId": "s-1",
            "mode": "screen",
            "status": "recording",
            "elapsedMs": 12000,
            "syncedAtMs": 999999,
            "micMuted": false,
            "micGain": 0.8,
            "micLevel": 0.25,
            "systemMuted": false,
            "systemGain": 1.0,
            "systemLevel": 0.1,
            "hasSystemAudio": true,
            "sourceLabel": "Zoom",
            "pendingTransport": false
        }))
        .expect("deserialize HudSnapshot without optional fields");
        assert!(snap.visible);
        assert!(!snap.force_show);
        assert!(!snap.expanded);
        assert_eq!(snap.meeting_id.as_deref(), Some("m-1"));

        let mic_mute = HudAction::SetGain {
            channel: "mic".into(),
            muted: Some(true),
            value: None,
        };
        let mic_mute_json = serde_json::to_value(&mic_mute).expect("serialize mic mute");
        assert_eq!(
            mic_mute_json,
            json!({ "type": "set_gain", "channel": "mic", "muted": true })
        );
        assert!(mic_mute_json.get("value").is_none());

        let sys_gain = HudAction::SetGain {
            channel: "system".into(),
            muted: None,
            value: Some(0.5),
        };
        let sys_gain_json = serde_json::to_value(&sys_gain).expect("serialize sys gain");
        assert_eq!(
            sys_gain_json,
            json!({ "type": "set_gain", "channel": "system", "value": 0.5 })
        );
        assert!(sys_gain_json.get("muted").is_none());

        for action in [
            HudAction::TogglePause,
            HudAction::Stop,
            mic_mute,
            sys_gain,
            HudAction::FocusMain,
            HudAction::Hide,
        ] {
            let encoded = serde_json::to_string(&action).expect("serialize HudAction");
            let decoded: HudAction = serde_json::from_str(&encoded).expect("roundtrip HudAction");
            assert_eq!(
                serde_json::to_value(&decoded).unwrap(),
                serde_json::to_value(&action).unwrap()
            );
        }
    }
}
