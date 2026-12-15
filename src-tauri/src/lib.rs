mod ai_client;
mod cloud;
mod db;
mod export;
mod google_auth;
mod google_drive;
mod ipc;
mod names;
mod recording;
mod secrets;

use std::fs::OpenOptions;
use tauri::Manager;

fn trusted_app_url(url: &tauri::Url) -> bool {
    url.username().is_empty()
        && url.password().is_none()
        && (matches!(
            (url.scheme(), url.host_str(), url.port()),
            ("http" | "https", Some("tauri.localhost"), None)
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
            eprintln!("meetlite_microphone_handler_unavailable");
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
                eprintln!("meetlite_screen_handler_unavailable");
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
            eprintln!("meetlite_capture_failure_handler_unavailable");
        }
    })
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
        .setup(|app| {
            let directory = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&directory)?;
            let lock = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(directory.join("meetlite.lock"))?;
            lock.try_lock()?;
            app.manage(lock);
            app.manage(db::Database::open(directory)?);
            app.manage(recording::Recorder::default());
            app.manage(google_auth::GoogleAuth::default());
            app.manage(ai_client::AiJobs::default());
            app.manage(export::ExportGate::default());
            let config = &app.config().app.windows[0];
            let window = tauri::WebviewWindowBuilder::from_config(app.handle(), config)?
                .on_navigation(trusted_app_url)
                .build()?;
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
            ai_client::save_api_key,
            ai_client::has_api_key,
            ai_client::delete_api_key,
            ai_client::transcribe_meeting_whisper,
            ai_client::generate_meeting_summary,
            export::export_meeting_file,
        ])
        .run(tauri::generate_context!())
}
