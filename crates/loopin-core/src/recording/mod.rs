pub mod containers;
#[cfg(all(feature = "native-screen", any(windows, target_os = "macos")))]
pub mod screen;
#[cfg(any(windows, target_os = "macos"))]
pub mod wasapi;
use crate::{
    db::{
        media, touch,
        validation::{enum_text, id, ms},
        Database,
    },
    model::*,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
#[derive(Debug, Clone, Serialize)]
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingErrorEvent {
    pub session_id: String,
    pub error: IpcError,
    pub recoverable: bool,
}

#[derive(Debug)]
pub struct Journal {
    pub session: String,
    pub meeting: String,
    pub kind: RecordingMode,
    pub mime: MediaMime,
    pub publishing: bool,
    pub bytes: u64,
    pub duration: u64,
}

impl Journal {
    pub fn new(session: String, meeting: String, kind: RecordingMode, mime: MediaMime) -> Self {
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

    pub fn read(db: &Connection, session: &str) -> Result<Self> {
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

    pub fn part(&self) -> String {
        format!("{}.capture.part", self.session)
    }
    pub fn candidate(&self) -> String {
        format!("{}.publish.part", self.session)
    }
    pub fn basename(&self) -> String {
        format!("{}.{}", self.session, media::extension(self.mime))
    }
}

pub fn disk<T>(result: io::Result<T>) -> Result<T> {
    result.map_err(|_| ErrorKey::DiskIo.into())
}

pub(crate) fn screen_name(session: &str) -> String {
    format!("{session}.screen.part")
}

pub async fn worker<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| ErrorKey::Internal)?
}

pub fn reserve(db: &Database, journal: &Journal) -> Result<(File, PathBuf)> {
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

pub fn checkpoint(db: &Connection, session: &str, bytes: u64, duration: u64) -> Result<()> {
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

pub fn remove_part(root: &Path, name: &str) -> Result<()> {
    match media::checked_path(root, name) {
        Ok(path) => disk(fs::remove_file(path)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ErrorKey::DiskIo.into()),
    }
}

pub fn discard(db: &Database, journal: &Journal) -> Result<()> {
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

pub fn saved_clip(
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

pub fn replay(db: &Database, session: &str, kind: RecordingMode) -> Result<SavedRecording> {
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

pub fn seal(db: &Database, journal: &Journal) -> Result<SavedRecording> {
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
    if journal.kind == RecordingMode::Screen {
        let _ = remove_part(&root, &screen_name(&journal.session));
    }
    Ok(result)
}

pub fn recover(db: &Database, skip: &[String]) -> Result<Vec<RecoveryEntry>> {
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
        // A native screen capture uses the WAV journal while video is being
        // encoded. Preserve the pair if the legacy application is opened
        // before the native app has finished recovery.
        if journal.kind == RecordingMode::Wasapi {
            if let Ok(path) = media::checked_path(db.recordings_dir(), &screen_name(&session_id)) {
                if disk(fs::metadata(path))?.len() > 0 {
                    entries.push(RecoveryEntry::Failed {
                        session_id,
                        meeting_id,
                        error: ErrorKey::CaptureUnavailable.into(),
                    });
                    continue;
                }
                let _ = remove_part(db.recordings_dir(), &screen_name(&session_id));
            }
        }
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

pub fn import_path(
    db: &Database,
    meeting_id: String,
    import_session: String,
    path: PathBuf,
) -> Result<SavedRecording> {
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
    let mut journal = Journal::new(import_session, meeting_id, RecordingMode::Import, mime);
    let (mut target, path) = reserve(db, &journal)?;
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
        db.run_blocking(|db, _| checkpoint(db, &journal.session, journal.bytes, journal.duration))
    })();
    if let Err(error) = staged {
        discard(db, &journal)?;
        return Err(error);
    }
    seal(db, &journal)
}

pub fn read_wasapi_live_wav(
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
