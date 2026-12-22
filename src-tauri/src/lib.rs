mod ai_client;
use loopin_core::db;
mod export;
mod google_auth;
mod google_drive;
#[cfg(desktop)]
mod hud;
#[cfg(mobile)]
mod hud {
    pub const HUD_LABEL: &str = "hud";
}
mod images;
mod ipc;
use loopin_core::names;
mod recording;

use std::fs::OpenOptions;
use tauri::{Emitter, Manager};

pub(crate) fn trusted_app_url(url: &tauri::Url) -> bool {
    url.username().is_empty()
        && url.password().is_none()
        && (matches!(
            (url.scheme(), url.host_str(), url.port()),
            ("http" | "https", Some("tauri.localhost"), None)
                | ("tauri", Some("localhost"), None)
        ) || (tauri::is_dev()
            && matches!(
                (url.scheme(), url.host_str(), url.port()),
                ("http", Some("127.0.0.1"), Some(1420))
            )))
}

#[cfg(windows)]
fn setup_capture(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
    use windows_core::{Interface, PWSTR};

    fn trusted(value: PWSTR) -> bool {
        let value = take_pwstr(value);
        tauri::Url::parse(&value).is_ok_and(|url| trusted_app_url(&url))
    }

    let window_for_failure = window.app_handle().clone();
    window.with_webview(move |webview| unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let microphone = PermissionRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
            args.PermissionKind(&mut kind)?;
            if kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE {
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                if !trusted(uri) {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                // Trusted requests retain WebView2/Windows microphone consent.
            }
            Ok(())
        }));
        let mut token = 0;
        if core
            .add_PermissionRequested(&microphone, &mut token)
            .is_err()
        {
            eprintln!("loopin_microphone_handler_unavailable");
        }
        if let Ok(screen) = core.cast::<ICoreWebView2_27>() {
            let handler = ScreenCaptureStartingEventHandler::create(Box::new(|sender, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let main_frame = sender
                    .and_then(|sender| sender.cast::<ICoreWebView2_20>().ok())
                    .and_then(|webview| {
                        let mut id = 0;
                        webview.FrameId(&mut id).ok().map(|()| id)
                    });
                let mut source = PWSTR::null();
                let frame = args.OriginalSourceFrameInfo()?;
                frame.Source(&mut source)?;
                let is_trusted = trusted(source)
                    && frame.cast::<ICoreWebView2FrameInfo2>().is_ok_and(|frame| {
                        let mut kind = COREWEBVIEW2_FRAME_KIND::default();
                        let mut id = 0;
                        frame.FrameKind(&mut kind).is_ok()
                            && kind == COREWEBVIEW2_FRAME_KIND_MAIN_FRAME
                            && main_frame
                                .is_none_or(|main| frame.FrameId(&mut id).is_ok() && main == id)
                    });
                if !is_trusted {
                    args.SetCancel(true)?;
                }
                Ok(())
            }));
            if screen
                .add_ScreenCaptureStarting(&handler, &mut token)
                .is_err()
            {
                eprintln!("loopin_screen_handler_unavailable");
            }
        }
        let app = window_for_failure;
        let failure = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            args.ProcessFailedKind(&mut kind)?;
            if matches!(
                kind,
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    | COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
            ) {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    recording::retire_webview_captures(app).await;
                });
            }
            Ok(())
        }));
        if core.add_ProcessFailed(&failure, &mut token).is_err() {
            eprintln!("loopin_capture_failure_handler_unavailable");
        }
    })
}

pub(crate) fn app_context() -> tauri::Context<tauri::Wry> {
    tauri::generate_context!()
}

fn acquire_instance_lock(
    path: &std::path::Path,
    attempts: usize,
    delay: std::time::Duration,
) -> std::io::Result<std::fs::File> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    let total = attempts.max(1);
    for attempt in 0..total {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(std::fs::TryLockError::WouldBlock) if attempt + 1 < total => {
                std::thread::sleep(delay);
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WouldBlock,
                    "another LoopIn instance is running",
                ));
            }
            Err(std::fs::TryLockError::Error(err)) => return Err(err),
        }
    }
    unreachable!()
}

#[cfg(mobile)]
#[tauri::mobile_entry_point]
fn run_mobile() {
    if run().is_err() {
        eprintln!("loopin_startup_failed");
    }
}

pub fn run() -> tauri::Result<()> {
    #[cfg(debug_assertions)]
    {
        let _ = dotenvy::dotenv()
            .map(|_| ())
            .or_else(|_| dotenvy::from_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../.env")));
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            #[cfg(desktop)]
            app.handle()
                .plugin(tauri_plugin_updater::Builder::new().build())?;
            let directory = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&directory)?;
            let lock = acquire_instance_lock(
                &directory.join("loopin.lock"),
                20,
                std::time::Duration::from_millis(100),
            )?;
            app.manage(lock);
            let database = db::Database::open(directory)?;
            let event_handle = app.handle().clone();
            app.manage(loopin_core::services::Services::new(database.clone(), move |event, payload| {
                let _ = event_handle.emit_to("main", event, payload);
            }));
            app.manage(database);
            app.manage(recording::Recorder::default());
            #[cfg(desktop)]
            app.manage(hud::HudState::default());
            app.manage(export::ExportGate::default());
            let config = &app.config().app.windows[0];
            let window = tauri::WebviewWindowBuilder::from_config(app.handle(), config)?
                .on_navigation(trusted_app_url)
                .build()?;
            #[cfg(desktop)]
            {
                let app_handle = app.handle().clone();
                window.on_window_event(move |event| {
                    if matches!(event, tauri::WindowEvent::Destroyed) {
                        if let Some(hud_window) = app_handle.get_webview_window(hud::HUD_LABEL) {
                            let _ = hud_window.destroy();
                        }
                    }
                });
            }
            #[cfg(windows)]
            setup_capture(&window)?;
            #[cfg(not(windows))]
            let _ = window;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ipc::list_meetings,
            ipc::get_meeting,
            ipc::create_meeting,
            ipc::update_meeting,
            ipc::delete_meeting,
            ipc::delete_recording,
            ipc::search_meetings,
            ipc::save_transcript_segments,
            ipc::upsert_bookmark,
            ipc::delete_bookmark,
            ipc::upsert_action_item,
            ipc::delete_action_item,
            ipc::get_settings,
            ipc::set_setting,
            recording::start_recording_session,
            recording::append_recording_chunk,
            recording::finalize_recording_session,
            recording::recover_incomplete_recordings,
            recording::start_wasapi_recording,
            recording::pause_wasapi_recording,
            recording::resume_wasapi_recording,
            recording::stop_wasapi_recording,
            recording::set_wasapi_gains,
            recording::import_audio_file,
            google_auth::google_login,
            google_auth::google_cancel_login,
            google_auth::google_logout,
            google_auth::google_get_auth_state,
            google_drive::drive_sync_meeting,
            google_drive::drive_pull_meetings,
            google_drive::drive_list_folders,
            google_drive::drive_create_folder,
            google_drive::drive_get_target_folder,
            google_drive::drive_set_target_folder,
            ai_client::save_api_key,
            ai_client::has_api_key,
            ai_client::delete_api_key,
            ai_client::transcribe_meeting_whisper,
            ai_client::transcribe_live_chunk,
            ai_client::transcribe_live_wasapi,
            ai_client::generate_meeting_summary,
            export::export_meeting_file,
            ipc::get_storage_info,
            ipc::open_local_storage,
            images::save_note_image,
            images::pick_note_image,
            #[cfg(desktop)]
            hud::hud_sync_state,
            #[cfg(desktop)]
            hud::hud_ready,
            #[cfg(desktop)]
            hud::hud_set_expanded,
            #[cfg(desktop)]
            hud::hud_action,
        ])
        .run(app_context())
}

#[cfg(test)]
mod tests {
    use super::trusted_app_url;
    use serde_json::Value;

    fn merge_json_patch(target: &mut Value, patch: Value) {
        match (target, patch) {
            (Value::Object(dst), Value::Object(src)) => {
                for (k, v) in src {
                    if v.is_null() {
                        dst.remove(&k);
                    } else {
                        merge_json_patch(dst.entry(k).or_insert(Value::Null), v);
                    }
                }
            }
            (dst, src) => *dst = src,
        }
    }

    #[test]
    fn trusted_app_url_accepts_windows_and_macos_app_origins() {
        for ok in [
            "http://tauri.localhost/",
            "https://tauri.localhost/",
            "tauri://localhost/",
            "tauri://localhost/index.html?window=hud",
        ] {
            let url = tauri::Url::parse(ok).expect("valid url");
            assert!(trusted_app_url(&url), "expected {ok} to be trusted");
        }
        for bad in [
            "https://example.com/",
            "tauri://evil.com/",
            "tauri://user@localhost/",
            "tauri://localhost:8080/",
        ] {
            let url = tauri::Url::parse(bad).expect("valid url");
            assert!(!trusted_app_url(&url), "expected {bad} to be rejected");
        }
    }

    #[test]
    fn macos_bundle_config_and_assets_are_valid() {
        let mut merged: Value = serde_json::from_str(include_str!("../tauri.conf.json"))
            .expect("valid base tauri.conf.json");
        let mac_overlay: Value = serde_json::from_str(include_str!("../tauri.macos.conf.json"))
            .expect("valid tauri.macos.conf.json");
        merge_json_patch(&mut merged, mac_overlay);

        let parsed: tauri::utils::config::Config =
            serde_json::from_value(merged.clone()).expect("merged macOS config conforms to Tauri v2 schema");
        let targets = merged["bundle"]["targets"]
            .as_array()
            .expect("bundle.targets array");
        assert!(targets.iter().any(|t| t == "app"));
        assert!(targets.iter().any(|t| t == "dmg"));
        assert!(!targets.iter().any(|t| t == "nsis" || t == "msi"));

        let mac = &parsed.bundle.macos;
        assert_eq!(mac.minimum_system_version.as_deref(), Some("14.2"));
        assert_eq!(
            mac.info_plist.as_deref().and_then(|p| p.to_str()),
            Some("Info.macos.plist")
        );
        assert_eq!(mac.entitlements.as_deref(), Some("Entitlements.plist"));
        assert!(mac.hardened_runtime);

        let info_plist = include_str!("../Info.macos.plist");
        for key in [
            "NSMicrophoneUsageDescription",
            "NSAudioCaptureUsageDescription",
            "NSScreenCaptureUsageDescription",
        ] {
            assert!(info_plist.contains(key), "Info.macos.plist missing {key}");
        }

        let entitlements = include_str!("../Entitlements.plist");
        for key in [
            "com.apple.security.device.audio-input",
            "com.apple.security.network.client",
            "com.apple.security.network.server",
            "com.apple.security.files.user-selected.read-write",
        ] {
            assert!(entitlements.contains(key), "Entitlements.plist missing {key}");
        }

        assert!(include_bytes!("../icons/icon.icns").starts_with(b"icns"));
        let png_sig: &[u8] = b"\x89PNG\r\n\x1a\n";
        assert!(include_bytes!("../icons/32x32.png").starts_with(png_sig));
        assert!(include_bytes!("../icons/128x128.png").starts_with(png_sig));
        assert!(include_bytes!("../icons/128x128@2x.png").starts_with(png_sig));
    }

    #[test]
    fn updater_config_and_instance_lock_retry_are_valid() {
        use base64::Engine;

        let base: Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("valid tauri.conf.json");
        assert_eq!(
            base["bundle"]["createUpdaterArtifacts"].as_bool(),
            Some(true),
            "bundle.createUpdaterArtifacts must be enabled"
        );

        let updater = &base["plugins"]["updater"];
        let pubkey = updater["pubkey"]
            .as_str()
            .expect("plugins.updater.pubkey string")
            .to_owned();
        assert!(
            !pubkey.is_empty() && !pubkey.contains('<') && !pubkey.contains("placeholder"),
            "plugins.updater.pubkey must be populated"
        );
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(&pubkey)
            .expect("plugins.updater.pubkey must be valid base64");
        assert!(
            decoded.starts_with(b"untrusted comment:"),
            "plugins.updater.pubkey must decode to a minisign public key"
        );

        let endpoints = updater["endpoints"]
            .as_array()
            .expect("plugins.updater.endpoints array");
        assert!(
            endpoints.iter().any(|entry| {
                entry.as_str() == Some("https://github.com/tienhc/LoopIn/releases/latest/download/latest.json")
            }),
            "plugins.updater.endpoints must include the GitHub latest.json URL"
        );
        assert_eq!(
            updater["windows"]["installMode"].as_str(),
            Some("passive"),
            "Windows updater installMode should be passive"
        );

        let mut merged = base;
        let mac_overlay: Value = serde_json::from_str(include_str!("../tauri.macos.conf.json"))
            .expect("valid tauri.macos.conf.json");
        merge_json_patch(&mut merged, mac_overlay);
        assert_eq!(
            merged["bundle"]["createUpdaterArtifacts"].as_bool(),
            Some(true),
            "macOS config must preserve createUpdaterArtifacts"
        );
        assert_eq!(
            merged["plugins"]["updater"]["pubkey"].as_str(),
            Some(pubkey.as_str()),
            "macOS config must preserve plugins.updater.pubkey"
        );

        let capabilities: Value = serde_json::from_str(include_str!("../capabilities/default.json"))
            .expect("valid capabilities/default.json");
        let perms = capabilities["permissions"]
            .as_array()
            .expect("permissions array");
        for required in ["updater:default", "process:allow-restart", "core:app:allow-version"] {
            assert!(
                perms.iter().any(|p| p.as_str() == Some(required)),
                "capabilities/default.json missing {required}"
            );
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let lock_path = dir.path().join("loopin.lock");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .expect("open held lock");
        held.try_lock().expect("acquire initial lock");

        let err = super::acquire_instance_lock(
            &lock_path,
            2,
            std::time::Duration::from_millis(10),
        )
        .expect_err("held lock should fail with WouldBlock");
        assert_eq!(err.kind(), std::io::ErrorKind::WouldBlock);

        let release_handle = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            drop(held);
        });
        let reacquired = super::acquire_instance_lock(
            &lock_path,
            10,
            std::time::Duration::from_millis(20),
        )
        .expect("lock should be acquired once previous instance releases it");
        drop(reacquired);
        release_handle.join().expect("join releaser thread");
    }
}
