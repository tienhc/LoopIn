#[cfg(test)]
use loopin_core::recording::containers;
#[cfg(test)]
mod tests;
#[cfg(any(windows, target_os = "macos"))]
mod wasapi;

use crate::{
    db::{
        validation::{id, ms},
        Database,
    },
    ipc::*,
};
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Seek, SeekFrom, Write},
    sync::Arc,
};
#[cfg(test)]
use std::{fs::{self, OpenOptions}, path::{Path, PathBuf}};
use tauri::{
    ipc::{InvokeBody, Request},
    State, WebviewWindow,
};
use tokio::sync::Mutex;

const MAX_CHUNK: usize = 32 * 1024 * 1024;

#[derive(Default)]
struct Active {
    screens: HashMap<String, Arc<std::sync::Mutex<RecordingHandle>>>,
    imports: HashSet<String>,
    #[cfg(any(windows, target_os = "macos"))]
    native: Option<wasapi::Native>,
    recovery: Vec<RecoveryEntry>,
}

#[derive(Default)]
pub struct Recorder(Mutex<Active>);

#[cfg(windows)]
pub async fn retire_webview_captures(app: tauri::AppHandle) {
    use tauri::Manager;
    let state = app.state::<Recorder>();
    let mut active = state.0.lock().await;
    if !active.busy() {
        return;
    }
    active.screens.clear();
    if let Some(native) = active.native.take() {
        native.stop().await;
    }
    let skip = active.imports.iter().cloned().collect::<Vec<_>>();
    let db = app.state::<Database>().inner().clone();
    match worker(move || recover(&db, &skip)).await {
        Ok(entries) => active.recovery.extend(entries),
        Err(_) => eprintln!("loopin_capture_recovery_failed"),
    }
}

struct RecordingHandle {
    meeting_id: String,
    file: File,
}

impl Active {
    fn busy(&self) -> bool {
        !self.screens.is_empty() || self.native_id().is_some()
    }

    fn native_id(&self) -> Option<&str> {
        #[cfg(any(windows, target_os = "macos"))]
        return self
            .native
            .as_ref()
            .map(|native| native.start.session.session_id.as_str());
        #[cfg(not(any(windows, target_os = "macos")))]
        None
    }
}

use loopin_core::recording::*;
#[tauri::command]
pub async fn recover_incomplete_recordings(
    window: WebviewWindow,
    state: State<'_, Recorder>,
    s: State<'_, Database>,
) -> Result<Vec<RecoveryEntry>> {
    check_window(&window)?;
    let mut active = state.0.lock().await;
    if active.busy() {
        return Ok(active.recovery.clone());
    }
    let skip = active.imports.iter().cloned().collect::<Vec<_>>();
    let db = s.inner().clone();
    for entry in worker(move || recover(&db, &skip)).await? {
        let session = |entry: &RecoveryEntry| match entry {
            RecoveryEntry::Recovered { session_id, .. }
            | RecoveryEntry::Failed { session_id, .. }
            | RecoveryEntry::DiscardedEmpty { session_id, .. } => session_id.clone(),
        };
        active
            .recovery
            .retain(|previous| session(previous) != session(&entry));
        active.recovery.push(entry);
    }
    Ok(active.recovery.clone())
}

#[tauri::command]
pub async fn start_recording_session(
    window: WebviewWindow,
    state: State<'_, Recorder>,
    s: State<'_, Database>,
    input: StartScreenInput,
) -> Result<RecordingSession> {
    check_window(&window)?;
    id(&input.session_id)?;
    id(&input.meeting_id)?;
    let mut active = state.0.lock().await;
    let session = RecordingSession {
        session_id: input.session_id,
        meeting_id: input.meeting_id,
        state: SessionState::Recording,
        active_ms: 0,
    };
    if let Some(handle) = active.screens.get(&session.session_id) {
        if handle.lock().map_err(|_| ErrorKey::Internal)?.meeting_id != session.meeting_id {
            return Err(ErrorKey::Conflict.into());
        }
        return Ok(session);
    }
    if active.busy() {
        return Err(ErrorKey::Busy.into());
    }
    let journal = Journal::new(
        session.session_id.clone(),
        session.meeting_id.clone(),
        RecordingMode::Screen,
        MediaMime::VideoWebm,
    );
    let db = s.inner().clone();
    let (file, _) = worker(move || reserve(&db, &journal)).await?;
    active.screens.insert(
        session.session_id.clone(),
        Arc::new(std::sync::Mutex::new(RecordingHandle {
            meeting_id: session.meeting_id.clone(),
            file,
        })),
    );
    Ok(session)
}

pub(crate) fn header<'a>(request: &'a Request<'_>, name: &str) -> Result<&'a str> {
    let mut values = request.headers().get_all(name).iter();
    let value = values
        .next()
        .and_then(|value| value.to_str().ok())
        .ok_or(ErrorKey::InvalidInput)?;
    if values.next().is_some() {
        return Err(ErrorKey::InvalidInput.into());
    }
    Ok(value)
}

pub(crate) fn number(request: &Request<'_>, name: &str) -> Result<u64> {
    let value = header(request, name)?;
    if !value.bytes().all(|b| b.is_ascii_digit()) || value.len() > 1 && value.starts_with('0') {
        return Err(ErrorKey::InvalidInput.into());
    }
    value.parse().map_err(|_| ErrorKey::InvalidInput.into())
}

#[tauri::command]
pub async fn append_recording_chunk(
    window: WebviewWindow,
    state: State<'_, Recorder>,
    s: State<'_, Database>,
    request: Request<'_>,
) -> Result<ChunkAck> {
    check_window(&window)?;
    let session = header(&request, "x-loopin-session-id")?.to_owned();
    id(&session)?;
    let sequence = number(&request, "x-loopin-sequence")?;
    if sequence >= u32::MAX.into() {
        return Err(IpcError::limit(u64::from(u32::MAX - 1)));
    }
    let sequence = sequence as u32;
    let active_ms = number(&request, "x-loopin-active-ms")?;
    ms(active_ms)?;
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(ErrorKey::InvalidInput.into());
    };
    if bytes.is_empty() {
        return Err(ErrorKey::InvalidInput.into());
    }
    if bytes.len() > MAX_CHUNK {
        return Err(IpcError::limit(MAX_CHUNK as u64));
    }
    let active = state.0.try_lock().map_err(|_| ErrorKey::Busy)?;
    let handle = active
        .screens
        .get(&session)
        .cloned()
        .ok_or(ErrorKey::NotFound)?;
    let bytes = bytes.clone();
    let digest = Sha256::digest(&bytes);
    s.run(move |db, _| {
        let mut handle = handle.lock().map_err(|_| ErrorKey::Internal)?;
        append_screen_chunk(
            db,
            &mut handle.file,
            &session,
            sequence,
            active_ms,
            &bytes,
            &digest,
        )
    })
    .await
}

fn append_screen_chunk(
    db: &mut Connection,
    file: &mut File,
    session: &str,
    sequence: u32,
    active_ms: Ms,
    bytes: &[u8],
    digest: &[u8],
) -> Result<ChunkAck> {
    let journal = Journal::read(db, session)?;
    let expected: u32 = db.query_row(
        "SELECT COALESCE(MAX(sequence)+1,0) FROM screen_chunks WHERE session_id=?1",
        [session],
        |row| row.get(0),
    )?;
    if sequence > expected {
        return Err(IpcError::sequence(expected));
    }
    if sequence < expected {
        let (end, time, hash): (i64, i64, Vec<u8>) = db.query_row(
            "SELECT end_offset,active_ms,sha256 FROM screen_chunks WHERE session_id=?1 AND sequence=?2",
            params![session, sequence], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        let start: i64 = if sequence == 0 {
            0
        } else {
            db.query_row(
                "SELECT end_offset FROM screen_chunks WHERE session_id=?1 AND sequence=?2",
                params![session, sequence - 1],
                |row| row.get(0),
            )?
        };
        if end - start != bytes.len() as i64
            || time as u64 != active_ms
            || hash.as_slice() != digest
        {
            return Err(ErrorKey::Conflict.into());
        }
        return Ok(ChunkAck {
            next_sequence: sequence + 1,
            bytes_committed: end as u64,
        });
    }
    if active_ms < journal.duration {
        return Err(ErrorKey::InvalidInput.into());
    }
    if disk(file.metadata())?.len() < journal.bytes {
        return Err(ErrorKey::DiskIo.into());
    }
    let end = journal.bytes + bytes.len() as u64;
    ms(end)?;
    disk(file.set_len(journal.bytes))?;
    disk(file.seek(SeekFrom::Start(journal.bytes)))?;
    disk(file.write_all(bytes).and_then(|()| file.sync_data()))?;
    let tx = db.transaction()?;
    tx.execute(
        "INSERT INTO screen_chunks VALUES (?1,?2,?3,?4,?5)",
        params![session, sequence, end as i64, active_ms as i64, digest],
    )?;
    checkpoint(&tx, session, end, active_ms)?;
    tx.commit()?;
    Ok(ChunkAck {
        next_sequence: sequence + 1,
        bytes_committed: end,
    })
}

#[tauri::command]
pub async fn finalize_recording_session(
    window: WebviewWindow,
    state: State<'_, Recorder>,
    s: State<'_, Database>,
    input: FinalizeScreenInput,
) -> Result<SavedRecording> {
    check_window(&window)?;
    id(&input.session_id)?;
    ms(input.active_ms)?;
    let mut active = state.0.lock().await;
    let db = s.inner().clone();
    let live = active.screens.contains_key(&input.session_id);
    let session = input.session_id.clone();
    let validation = s
        .run(move |db, _| {
            let journal = Journal::read(db, &session).optional_not_found()?;
            let Some(journal) = journal else {
                return Ok(None);
            };
            if journal.kind != RecordingMode::Screen {
                return Err(ErrorKey::Conflict.into());
            }
            let count: u32 = db.query_row(
                "SELECT COALESCE(MAX(sequence)+1,0) FROM screen_chunks WHERE session_id=?1",
                [&session],
                |row| row.get(0),
            )?;
            if input.active_ms < journal.duration && !journal.publishing {
                return Err(ErrorKey::InvalidInput.into());
            }
            Ok(Some((journal, count)))
        })
        .await?;
    let Some((journal, count)) = validation else {
        return worker(move || replay(&db, &input.session_id, RecordingMode::Screen)).await;
    };
    active.screens.remove(&input.session_id);
    if live && count != input.chunk_count {
        return Err(IpcError::sequence(count));
    }
    worker(move || finalize_screen(&db, &journal, count)).await
}

fn finalize_screen(db: &Database, journal: &Journal, count: u32) -> Result<SavedRecording> {
    if count == 0 {
        discard(db, journal)?;
        return Err(ErrorKey::EmptyRecording.into());
    }
    seal(db, journal)
}

#[tauri::command]
pub async fn import_audio_file(
    window: WebviewWindow,
    state: State<'_, Recorder>,
    s: State<'_, Database>,
    input: MeetingRef,
) -> Result<SavedRecording> {
    use tauri_plugin_dialog::DialogExt;
    check_window(&window)?;
    id(&input.meeting_id)?;
    let (send, receive) = tokio::sync::oneshot::channel();
    let dialog = window.dialog().file();
    #[cfg(desktop)]
    let dialog = dialog.set_parent(&window);
    dialog
        .add_filter(
            "MP3 / WAV / WebM / M4A / MP4 / MOV",
            &["mp3", "wav", "webm", "m4a", "mp4", "mov"],
        )
        .pick_file(move |path| {
            let _ = send.send(path);
        });
    let path = receive
        .await
        .map_err(|_| ErrorKey::Internal)?
        .ok_or(ErrorKey::Cancelled)?
        .into_path()
        .map_err(|_| ErrorKey::InvalidInput)?;
    let session = uuid::Uuid::new_v4().to_string();
    state.0.lock().await.imports.insert(session.clone());
    let import_session = session.clone();
    let db = s.inner().clone();
    let result = worker(move || import_path(&db, input.meeting_id, import_session, path)).await;
    state.0.lock().await.imports.remove(&session);
    result
}

#[tauri::command]
pub async fn start_wasapi_recording(
    window: WebviewWindow,
    state: State<'_, Recorder>,
    s: State<'_, Database>,
    input: StartWasapiInput,
) -> Result<WasapiStarted> {
    check_window(&window)?;
    id(&input.session_id)?;
    id(&input.meeting_id)?;
    if !input.loopback && !input.mic {
        return Err(ErrorKey::InvalidInput.into());
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        let mut active = state.0.lock().await;
        if let Some(native) = active
            .native
            .as_ref()
            .filter(|native| native.input.session_id == input.session_id)
        {
            if native.input != input {
                return Err(ErrorKey::Conflict.into());
            }
            return native.status().await;
        }
        if active.busy() {
            return Err(ErrorKey::Busy.into());
        }
        let native = wasapi::start(window, s.inner().clone(), input).await?;
        let started = native.start.clone();
        active.native = Some(native);
        Ok(started)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (state, s);
        Err(ErrorKey::CaptureUnavailable.into())
    }
}

async fn native_pause(
    window: WebviewWindow,
    state: State<'_, Recorder>,
    input: SessionRef,
    pause: bool,
) -> Result<RecordingSession> {
    check_window(&window)?;
    id(&input.session_id)?;
    #[cfg(any(windows, target_os = "macos"))]
    {
        let active = state.0.lock().await;
        let native = active
            .native
            .as_ref()
            .filter(|native| native.input.session_id == input.session_id)
            .ok_or(ErrorKey::NotFound)?;
        Ok(native.pause(pause).await?.session)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (state, pause);
        Err(ErrorKey::CaptureUnavailable.into())
    }
}

#[tauri::command]
pub async fn pause_wasapi_recording(
    window: WebviewWindow,
    state: State<'_, Recorder>,
    input: SessionRef,
) -> Result<RecordingSession> {
    native_pause(window, state, input, true).await
}

#[tauri::command]
pub async fn resume_wasapi_recording(
    window: WebviewWindow,
    state: State<'_, Recorder>,
    input: SessionRef,
) -> Result<RecordingSession> {
    native_pause(window, state, input, false).await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WasapiGains {
    session_id: String,
    mic: f32,
    system: f32,
}

#[tauri::command]
pub async fn set_wasapi_gains(
    window: WebviewWindow,
    state: State<'_, Recorder>,
    input: WasapiGains,
) -> Result<()> {
    check_window(&window)?;
    id(&input.session_id)?;
    if ![input.mic, input.system]
        .into_iter()
        .all(|gain| (0.0..=1.0).contains(&gain))
    {
        return Err(ErrorKey::InvalidInput.into());
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        let active = state.0.lock().await;
        let native = active
            .native
            .as_ref()
            .filter(|native| native.input.session_id == input.session_id)
            .ok_or(ErrorKey::NotFound)?;
        native.gain(input.mic, input.system)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = state;
        Err(ErrorKey::CaptureUnavailable.into())
    }
}

#[tauri::command]
pub async fn stop_wasapi_recording(
    window: WebviewWindow,
    state: State<'_, Recorder>,
    s: State<'_, Database>,
    input: SessionRef,
) -> Result<SavedRecording> {
    check_window(&window)?;
    id(&input.session_id)?;
    let active = state.0.lock().await;
    #[cfg(any(windows, target_os = "macos"))]
    let mut active = active;
    #[cfg(any(windows, target_os = "macos"))]
    if active.native_id() == Some(input.session_id.as_str()) {
        active.native.take().ok_or(ErrorKey::NotFound)?.stop().await;
    }
    let db = s.inner().clone();
    worker(move || {
        let journal =
            db.run_blocking(|db, _| Journal::read(db, &input.session_id).optional_not_found())?;
        let Some(journal) = journal else {
            return replay(&db, &input.session_id, RecordingMode::Wasapi);
        };
        if journal.kind != RecordingMode::Wasapi {
            return Err(ErrorKey::Conflict.into());
        }
        if journal.bytes <= 44 {
            discard(&db, &journal)?;
            return Err(ErrorKey::EmptyRecording.into());
        }
        seal(&db, &journal)
    })
    .await
}

trait OptionalNotFound<T> {
    fn optional_not_found(self) -> Result<Option<T>>;
}

impl<T> OptionalNotFound<T> for Result<T> {
    fn optional_not_found(self) -> Result<Option<T>> {
        match self {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.is_not_found() => Ok(None),
            Err(error) => Err(error),
        }
    }
}
