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
        "start_recording_session",
        "append_recording_chunk",
        "finalize_recording_session",
        "recover_incomplete_recordings",
        "start_wasapi_recording",
        "pause_wasapi_recording",
        "resume_wasapi_recording",
        "stop_wasapi_recording",
        "set_wasapi_gains",
        "import_audio_file",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("failed to generate MeetLite build metadata");
}
