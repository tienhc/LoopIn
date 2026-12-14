fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "list_meetings",
        "get_meeting",
        "create_meeting",
        "update_meeting",
        "delete_meeting",
        "search_meetings",
        "save_transcript_segments",
        "upsert_bookmark",
        "delete_bookmark",
        "upsert_action_item",
        "delete_action_item",
        "get_settings",
        "set_setting",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("failed to generate MeetLite build metadata");
}
