pub(crate) mod containers;
#[cfg(test)]
mod tests;
#[cfg(any(windows, target_os = "macos"))]
mod wasapi;

use crate::{
    db::{
        media, touch,
        validation::{enum_text, id, ms},
        Database,
    },
    ipc::*,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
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

#[derive(Clone, Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum RecoveryEntry {
    Recovered {
        session_id: String,
        saved: SavedRecording,
    },
    DiscardedEmpty {
        session_id: String,
        meeting_id: String,
    },
    Failed {
        session_id: String,
        meeting_id: String,
        error: IpcError,
    },
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordingErrorEvent {
    session_id: String,
    error: IpcError,
    recoverable: bool,
}

#[derive(Debug)]
struct Journal {
    session: String,
    meeting: String,
    kind: RecordingMode,
    mime: MediaMime,
    publishing: bool,
    bytes: u64,
    duration: u64,
}

impl Journal {
    fn new(session: String, meeting: String, kind: RecordingMode, mime: MediaMime) -> Self {
        Self {
            session,
            meeting,
            kind,
            mime,
            publishing: false,
            bytes: 0,
            duration: 0,
        }
    }

    fn read(db: &Connection, session: &str) -> Result<Self> {
        db.query_row(
            "SELECT meeting_id, kind, mime, phase, bytes_committed, duration_ms
             FROM media_staging WHERE session_id=?1 AND kind!='restore'",
            [session],
            |row| {
                let kind = match row.get::<_, String>(1)?.as_str() {
                    "screen" => RecordingMode::Screen,
                    "wasapi" => RecordingMode::Wasapi,
                    "import" => RecordingMode::Import,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                };
                let mime = match row.get::<_, String>(2)?.as_str() {
                    "video/webm" => MediaMime::VideoWebm,
                    "video/mp4" => MediaMime::VideoMp4,
                    "video/quicktime" => MediaMime::VideoQuicktime,
                    "audio/webm" => MediaMime::AudioWebm,
                    "audio/wav" => MediaMime::AudioWav,
                    "audio/mpeg" => MediaMime::AudioMpeg,
                    "audio/mp4" => MediaMime::AudioMp4,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                };
                Ok(Self {
                    session: session.to_owned(),
                    meeting: row.get(0)?,
                    kind,
                    mime,
                    publishing: row.get::<_, String>(3)? == "publishing",
                    bytes: row.get::<_, i64>(4)? as u64,
                    duration: row.get::<_, i64>(5)? as u64,
                })
            },
        )
        .optional()?
        .ok_or_else(|| ErrorKey::NotFound.into())
    }

    fn part(&self) -> String {
        format!("{}.capture.part", self.session)
    }
    fn candidate(&self) -> String {
        format!("{}.publish.part", self.session)
    }
    fn basename(&self) -> String {
        format!("{}.{}", self.session, media::extension(self.mime))
    }
}

fn disk<T>(result: io::Result<T>) -> Result<T> {
    result.map_err(|_| ErrorKey::DiskIo.into())
}

async fn worker<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| ErrorKey::Internal)?
}

fn reserve(db: &Database, journal: &Journal) -> Result<(File, PathBuf)> {
    id(&journal.session)?;
    id(&journal.meeting)?;
    db.run_blocking(|db, root| {
        let syncing = db
            .query_row(
                "SELECT sync_status='syncing' FROM meetings WHERE id=?1",
                [&journal.meeting],
                |row| row.get::<_, bool>(0),
            )
            .optional()?
            .ok_or(ErrorKey::NotFound)?;
        if syncing {
            return Err(ErrorKey::Busy.into());
        }
        let occupied: bool = db.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM media_staging WHERE session_id=?1 OR meeting_id=?2
                UNION ALL
                SELECT 1 FROM meeting_recordings
                    WHERE id=?1 OR media_path GLOB (?1 || '.*') OR media_path GLOB ('recordings/' || ?1 || '.*')
                UNION ALL
                SELECT 1 FROM meetings
                    WHERE media_path GLOB (?1 || '.*') OR media_path GLOB ('recordings/' || ?1 || '.*')
            )",
            params![journal.session, journal.meeting],
            |row| row.get(0),
        )?;
        if occupied {
            return Err(ErrorKey::Conflict.into());
        }
        let root = disk(media::checked_root(root))?;
        let path = root.join(journal.part());
        let file = disk(OpenOptions::new().read(true).write(true).create_new(true).open(&path))?;
        let result = db.execute(
            "INSERT INTO media_staging(session_id,meeting_id,kind,phase,mime,bytes_committed,duration_ms)
             VALUES (?1,?2,?3,'writing',?4,0,0)",
            params![journal.session, journal.meeting, enum_text(journal.kind), enum_text(journal.mime)]);
        if let Err(error) = result {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(error.into());
        }
        Ok((file, path))
    })
}

fn checkpoint(db: &Connection, session: &str, bytes: u64, duration: u64) -> Result<()> {
    ms(bytes)?;
    ms(duration)?;
    if db.execute(
        "UPDATE media_staging SET bytes_committed=?2,duration_ms=?3
         WHERE session_id=?1 AND phase='writing'",
        params![session, bytes as i64, duration as i64],
    )? != 1
    {
        return Err(ErrorKey::Conflict.into());
    }
    Ok(())
}

fn remove_part(root: &Path, name: &str) -> Result<()> {
    match media::checked_path(root, name) {
        Ok(path) => disk(fs::remove_file(path)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ErrorKey::DiskIo.into()),
    }
}

fn discard(db: &Database, journal: &Journal) -> Result<()> {
    db.run_blocking(|db, root| {
        remove_part(root, &journal.part())?;
        remove_part(root, &journal.candidate())?;
        db.execute(
            "UPDATE transcript_segments SET recording_id=NULL WHERE meeting_id=?1 AND recording_id=?2",
            params![journal.meeting, journal.session],
        )?;
        db.execute(
            "UPDATE bookmarks SET recording_id=NULL WHERE meeting_id=?1 AND recording_id=?2",
            params![journal.meeting, journal.session],
        )?;
        db.execute(
            "DELETE FROM media_staging WHERE session_id=?1",
            [&journal.session],
        )?;
        Ok(())
    })
}

fn saved_clip(
    db: &mut Connection,
    root: &Path,
    meeting_id: String,
    session_id: String,
) -> Result<SavedRecording> {
    let meeting = Database::get_meeting(db, root, MeetingRef { meeting_id })?;
    let recording = meeting
        .recordings
        .into_iter()
        .find(|clip| clip.id == session_id && clip.media.playback_path.is_some())
        .ok_or(ErrorKey::NotFound)?;
    let media = recording.media.clone();
    Ok(SavedRecording {
        meeting: meeting.card,
        media,
        recording,
    })
}

fn replay(db: &Database, session: &str, kind: RecordingMode) -> Result<SavedRecording> {
    db.run_blocking(|db, root| {
        let meeting = db
            .query_row(
                "SELECT meeting_id FROM meeting_recordings WHERE id=?1 AND recording_mode=?2",
                params![session, enum_text(kind)],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .ok_or(ErrorKey::NotFound)?;
        saved_clip(db, root, meeting, session.to_owned())
    })
}

fn seal(db: &Database, journal: &Journal) -> Result<SavedRecording> {
    id(&journal.session)?;
    let root = db.run_blocking(|_, root| disk(media::checked_root(root)))?;
    let final_name = journal.basename();
    let final_path = root.join(&final_name);
    let staged_name = if journal.kind == RecordingMode::Screen {
        journal.candidate()
    } else {
        journal.part()
    };
    let mut duration = journal.duration;
    let rebuild = journal.publishing
        && journal.kind == RecordingMode::Screen
        && !root.join(&staged_name).try_exists().unwrap_or(true)
        && !final_path.try_exists().unwrap_or(true);
    if !journal.publishing || rebuild {
        let part = disk(media::checked_path(&root, &journal.part()))?;
        let actual = disk(fs::metadata(&part))?.len();
        if actual < journal.bytes {
            return Err(ErrorKey::DiskIo.into());
        }
        match journal.kind {
            RecordingMode::Screen => {
                if journal.bytes == 0 {
                    return Err(ErrorKey::EmptyRecording.into());
                }
                remove_part(&root, &staged_name)?;
                duration =
                    containers::make_seekable_webm(&part, &root.join(&staged_name), journal.bytes)?;
            }
            RecordingMode::Wasapi => {
                if journal.bytes <= 44 {
                    return Err(ErrorKey::EmptyRecording.into());
                }
                duration = containers::repair_wav(&part, journal.bytes)?;
            }
            RecordingMode::Import => {}
            RecordingMode::None => return Err(ErrorKey::Internal.into()),
        }
        if duration == 0 {
            return Err(ErrorKey::EmptyRecording.into());
        }
        let candidate = disk(media::checked_path(&root, &staged_name))?;
        disk(
            OpenOptions::new()
                .write(true)
                .open(candidate)
                .and_then(|file| file.sync_all()),
        )?;
        db.run_blocking(|db, _| {
            db.execute(
                "UPDATE media_staging SET phase='publishing', duration_ms=?2 WHERE session_id=?1",
                params![journal.session, duration as i64],
            )?;
            Ok(())
        })?;
    }
    match fs::symlink_metadata(&final_path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let candidate = disk(media::checked_path(&root, &staged_name))?;
            disk(fs::rename(candidate, &final_path))?;
        }
        Ok(_) if journal.publishing => {
            disk(media::checked_path(&root, &final_name))?;
        }
        _ => return Err(ErrorKey::Conflict.into()),
    }
    let result = db.run_blocking(|db, root| {
        let tx = db.transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM meetings WHERE id=?1)",
            [&journal.meeting],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(ErrorKey::NotFound.into());
        }
        let duplicate: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM meeting_recordings WHERE id=?1)",
            [&journal.session],
            |row| row.get(0),
        )?;
        if duplicate {
            return Err(ErrorKey::Conflict.into());
        }
        let next_order: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM meeting_recordings WHERE meeting_id=?1",
            [&journal.meeting],
            |row| row.get(0),
        )?;
        let created_at = chrono::Utc::now().timestamp_millis().max(0);
        tx.execute(
            "INSERT INTO meeting_recordings (id, meeting_id, sort_order, recording_mode, media_path, media_mime, duration_ms, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                journal.session,
                journal.meeting,
                next_order,
                enum_text(journal.kind),
                final_name,
                enum_text(journal.mime),
                duration as i64,
                created_at
            ],
        )?;
        crate::db::sync_meeting_media_summary(&tx, &journal.meeting)?;
        touch(&tx, &journal.meeting)?;
        tx.execute(
            "DELETE FROM media_staging WHERE session_id=?1",
            [&journal.session],
        )?;
        tx.commit()?;
        saved_clip(db, root, journal.meeting.clone(), journal.session.clone())
    })?;
    let _ = remove_part(&root, &journal.part());
    Ok(result)
}

fn recover(db: &Database, skip: &[String]) -> Result<Vec<RecoveryEntry>> {
    let sessions = db.run_blocking(|db, _| {
        let mut query = db.prepare(
            "SELECT session_id FROM media_staging WHERE kind!='restore' ORDER BY session_id",
        )?;
        let rows = query.query_map([], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })?;
    let mut entries = Vec::new();
    for session_id in sessions {
        if skip.contains(&session_id) {
            continue;
        }
        let journal = db.run_blocking(|db, _| Journal::read(db, &session_id))?;
        let meeting_id = journal.meeting.clone();
        if journal.kind == RecordingMode::Import && !journal.publishing {
            discard(db, &journal)?;
            continue;
        }
        let result = if !journal.publishing
            && (journal.bytes == 0 || journal.kind == RecordingMode::Wasapi && journal.bytes <= 44)
        {
            discard(db, &journal).map(|()| RecoveryEntry::DiscardedEmpty {
                session_id: session_id.clone(),
                meeting_id: meeting_id.clone(),
            })
        } else {
            seal(db, &journal).map(|saved| RecoveryEntry::Recovered {
                session_id: session_id.clone(),
                saved,
            })
        };
        entries.push(result.unwrap_or_else(|error| RecoveryEntry::Failed {
            session_id,
            meeting_id,
            error,
        }));
    }
    // Only remove recognized files for sessions that no longer have a journal.
    db.run_blocking(|db, root| {
        let root = disk(media::checked_root(root))?;
        for entry in disk(fs::read_dir(&root))?.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(session) = name
                .strip_suffix(".capture.part")
                .or_else(|| name.strip_suffix(".publish.part"))
            else {
                continue;
            };
            if id(session).is_ok()
                && !db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM media_staging WHERE session_id=?1)",
                    [session],
                    |row| row.get::<_, bool>(0),
                )?
            {
                let _ = remove_part(&root, name);
            }
        }
        Ok(())
    })?;
    Ok(entries)
}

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
    window
        .dialog()
        .file()
        .set_parent(&window)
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
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    if !matches!(
        ext.as_deref(),
        Some("wav" | "mp3" | "m4a" | "webm" | "mp4" | "mov")
    ) {
        return Err(ErrorKey::UnsupportedMedia.into());
    }
    let session = uuid::Uuid::new_v4().to_string();
    state.0.lock().await.imports.insert(session.clone());
    let import_session = session.clone();
    let db = s.inner().clone();
    let result = worker(move || {
        let metadata = disk(fs::symlink_metadata(&path))?;
        if !metadata.is_file() || media::is_link(&metadata) {
            return Err(ErrorKey::InvalidInput.into());
        }
        let mut source = disk(File::open(path))?;
        let mime = match ext.as_deref() {
            Some("wav") => MediaMime::AudioWav,
            Some("mp3") => MediaMime::AudioMpeg,
            Some("m4a") => MediaMime::AudioMp4,
            Some("mp4") => MediaMime::VideoMp4,
            Some("mov") => MediaMime::VideoQuicktime,
            Some("webm") => {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    containers::webm_has_video(&mut source)
                }))
                .map_err(|_| ErrorKey::UnsupportedMedia)??
                {
                    MediaMime::VideoWebm
                } else {
                    MediaMime::AudioWebm
                }
            }
            _ => return Err(ErrorKey::UnsupportedMedia.into()),
        };
        let mut journal = Journal::new(
            import_session,
            input.meeting_id,
            RecordingMode::Import,
            mime,
        );
        let (mut target, path) = reserve(&db, &journal)?;
        let staged = (|| {
            journal.bytes = disk(io::copy(&mut source, &mut target))?;
            disk(target.sync_all())?;
            drop(target);
            let staged = disk(File::open(path))?;
            journal.duration = if mime == MediaMime::VideoWebm {
                let bytes = journal.bytes;
                std::panic::catch_unwind(|| containers::webm_video_duration(staged, bytes))
                    .map_err(|_| ErrorKey::UnsupportedMedia)??
            } else {
                std::panic::catch_unwind(|| containers::audio_duration(staged, mime))
                    .map_err(|_| ErrorKey::UnsupportedMedia)??
            };
            db.run_blocking(|db, _| {
                checkpoint(db, &journal.session, journal.bytes, journal.duration)
            })
        })();
        if let Err(error) = staged {
            discard(&db, &journal)?;
            return Err(error);
        }
        seal(&db, &journal)
    })
    .await;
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

pub(crate) fn read_wasapi_live_wav(
    db: &Database,
    meeting_id: &str,
    session_id: &str,
    from_ms: u64,
    min_ms: u64,
    max_ms: u64,
) -> Result<Option<(Vec<u8>, u64, u64)>> {
    id(meeting_id)?;
    id(session_id)?;
    let raw = db.run_blocking(|conn, root| {
        let journal = match Journal::read(conn, session_id) {
            Ok(journal) => journal,
            Err(err) if err.is_not_found() => return Ok(None),
            Err(err) => return Err(err),
        };
        if journal.meeting != meeting_id
            || journal.kind != RecordingMode::Wasapi
            || journal.publishing
        {
            return Ok(None);
        }
        let committed_bytes = journal.bytes.saturating_sub(44) & !1;
        let committed_frames = committed_bytes / 2;
        let start_frame = (from_ms.saturating_mul(48_000)) / 1000;
        let min_frames = (min_ms.max(1).saturating_mul(48_000)) / 1000;
        let max_frames = (max_ms.clamp(1_000, 15_000).saturating_mul(48_000)) / 1000;
        if committed_frames <= start_frame || committed_frames - start_frame < min_frames {
            return Ok(None);
        }
        let end_frame = committed_frames.min(start_frame.saturating_add(max_frames));
        let actual_end_ms = (end_frame.saturating_mul(1000)) / 48_000;
        let byte_offset = 44 + start_frame * 2;
        let byte_len = ((end_frame - start_frame) * 2) as usize;
        let path = disk(media::checked_root(root))?.join(journal.part());
        let mut file = match File::open(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(ErrorKey::DiskIo.into()),
        };
        disk(file.seek(SeekFrom::Start(byte_offset)))?;
        let mut buf = vec![0u8; byte_len];
        match file.read_exact(&mut buf) {
            Ok(()) => Ok(Some((buf, actual_end_ms))),
            Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
            Err(_) => Err(ErrorKey::DiskIo.into()),
        }
    })?;

    let Some((raw_bytes, actual_end_ms)) = raw else {
        return Ok(None);
    };

    let sample_count = raw_bytes.len() / 2;
    if sample_count == 0 {
        return Ok(Some((Vec::new(), from_ms, actual_end_ms)));
    }

    let mut sum_sq = 0.0_f64;
    let mut downsampled = Vec::with_capacity(sample_count / 3);
    let mut acc = 0_i32;
    let mut acc_count = 0_usize;
    for pair in raw_bytes.chunks_exact(2) {
        let sample = i16::from_le_bytes([pair[0], pair[1]]);
        let norm = f64::from(sample) / 32_768.0;
        sum_sq += norm * norm;
        acc += i32::from(sample);
        acc_count += 1;
        if acc_count == 3 {
            downsampled.push((acc / 3) as i16);
            acc = 0;
            acc_count = 0;
        }
    }
    let rms = (sum_sq / sample_count as f64).sqrt();
    if rms < 0.002 || downsampled.is_empty() {
        return Ok(Some((Vec::new(), from_ms, actual_end_ms)));
    }

    let mut wav = Vec::with_capacity(44 + downsampled.len() * 2);
    {
        let mut writer = hound::WavWriter::new(
            std::io::Cursor::new(&mut wav),
            hound::WavSpec {
                channels: 1,
                sample_rate: 16_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .map_err(|_| ErrorKey::DiskIo)?;
        for sample in &downsampled {
            writer.write_sample(*sample).map_err(|_| ErrorKey::DiskIo)?;
        }
        writer.finalize().map_err(|_| ErrorKey::DiskIo)?;
    }
    Ok(Some((wav, from_ms, actual_end_ms)))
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
