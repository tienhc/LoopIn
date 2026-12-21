use crate::ipc::*;
use loopin_core::services::Services;
use tauri::{Manager, WebviewWindow};
use serde_json::Value;
use loopin_core::ai_client::LiveWasapiResult;
use tauri::ipc::{InvokeBody, Request};
fn context(window: &WebviewWindow) -> Services { window.state::<Services>().inner().clone() }

#[tauri::command]
pub async fn save_api_key(window: WebviewWindow, input: Option<Value>) -> Result<()> {
    check_window(&window)?;
    loopin_core::ai_client::save_api_key(context(&window), input).await
}

#[tauri::command]
pub async fn has_api_key(window: WebviewWindow, input: Option<Value>) -> Result<bool> {
    check_window(&window)?;
    loopin_core::ai_client::has_api_key(context(&window), input).await
}

#[tauri::command]
pub async fn delete_api_key(window: WebviewWindow, input: Option<Value>) -> Result<()> {
    check_window(&window)?;
    loopin_core::ai_client::delete_api_key(context(&window), input).await
}

#[tauri::command]
pub async fn transcribe_meeting_whisper(window: WebviewWindow, input: Option<Value>) -> Result<Vec<TranscriptSegment>> {
    check_window(&window)?;
    loopin_core::ai_client::transcribe_meeting_whisper(context(&window), input).await
}

#[tauri::command]
pub async fn transcribe_live_wasapi(window: WebviewWindow, input: Option<Value>) -> Result<LiveWasapiResult> {
    check_window(&window)?;
    loopin_core::ai_client::transcribe_live_wasapi(context(&window), input).await
}

#[tauri::command]
pub async fn generate_meeting_summary(window: WebviewWindow, input: Option<Value>) -> Result<Meeting> {
    check_window(&window)?;
    loopin_core::ai_client::generate_meeting_summary(context(&window), input).await
}

#[tauri::command]
pub async fn transcribe_live_chunk(
    window: WebviewWindow,
    request: Request<'_>,
) -> Result<Vec<TranscriptSegment>> {
    check_window(&window)?;
    let meeting_id = crate::recording::header(&request, "x-loopin-meeting-id")?.to_owned();
    let session_id = crate::recording::header(&request, "x-loopin-session-id")?.to_owned();
    loopin_core::db::validation::id(&meeting_id)?;
    loopin_core::db::validation::id(&session_id)?;
    let start_ms = crate::recording::number(&request, "x-loopin-start-ms")?;
    let end_ms = crate::recording::number(&request, "x-loopin-end-ms")?;
    loopin_core::db::validation::ms(start_ms)?;
    loopin_core::db::validation::ms(end_ms)?;
    if start_ms > end_ms {
        return Err(ErrorKey::InvalidInput.into());
    }
    let mime = match crate::recording::header(&request, "x-loopin-mime")? {
        "audio/webm" => MediaMime::AudioWebm,
        "audio/wav" => MediaMime::AudioWav,
        _ => return Err(ErrorKey::InvalidInput.into()),
    };
    let language = match crate::recording::header(&request, "x-loopin-language")? {
        "vi-VN" => SpokenLanguage::ViVn,
        "en-US" => SpokenLanguage::EnUs,
        "ja-JP" => SpokenLanguage::JaJp,
        _ => return Err(ErrorKey::InvalidInput.into()),
    };
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(ErrorKey::InvalidInput.into());
    };
    if bytes.len() as u64 > loopin_core::ai_client::LIVE_AUDIO_LIMIT {
        return Err(IpcError::limit(loopin_core::ai_client::LIVE_AUDIO_LIMIT));
    }
    loopin_core::ai_client::transcribe_live_bytes(
        &context(&window),
        bytes.clone(),
        mime,
        language,
        start_ms,
        end_ms,
        &meeting_id,
        &session_id,
    )
    .await
}
