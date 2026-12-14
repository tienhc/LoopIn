#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod db;
mod ipc;

use tauri::Manager;

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .setup(|app| {
            app.manage(db::Database::open(app.path().app_local_data_dir()?)?);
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
            ipc::set_setting
        ])
        .run(tauri::generate_context!());
    if app.is_err() {
        eprintln!("meetlite_startup_failed");
        std::process::exit(1);
    }
}
