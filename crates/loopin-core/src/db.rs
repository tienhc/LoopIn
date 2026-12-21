pub mod media;
pub mod phase5;
mod settings;
#[cfg(test)]
mod tests;
pub mod validation;

use crate::ipc::*;
use chrono::Utc;
use rusqlite::{
    functions::FunctionFlags, named_params, params, Connection, OptionalExtension, Row,
    TransactionBehavior,
};
use serde::de::DeserializeOwned;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use validation::*;

const CARD: &str = "m.id, m.title, m.created_at, m.updated_at, m.duration_ms,
    m.recording_mode, m.spoken_language, m.sync_status, m.tags_json";
const VISIBLE: &str = "NOT EXISTS (
    SELECT 1 FROM media_staging AS st WHERE st.meeting_id = m.id AND st.kind = 'restore'
)";
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/001_initial.sql"),
    include_str!("../migrations/002_foundation.sql"),
    include_str!("../migrations/003_drive.sql"),
    include_str!("../migrations/004_drive_target.sql"),
    include_str!("../migrations/005_multi_recordings.sql"),
    include_str!("../migrations/006_gemini_google_auth.sql"),
    include_str!("../migrations/007_gemini_provider_repair.sql"),
    include_str!("../migrations/008_transcript_translation.sql"),
    include_str!("../migrations/009_import_video.sql"),
];

#[derive(Clone)]
pub struct Database {
    connection: Arc<Mutex<Connection>>,
    data_dir: PathBuf,
    recordings: PathBuf,
    images: PathBuf,
}

impl Database {
    pub fn open(directory: PathBuf) -> Result<Self> {
        fs::create_dir_all(&directory).map_err(|_| ErrorKey::DiskIo)?;
        let recordings = directory.join("recordings");
        fs::create_dir_all(&recordings).map_err(|_| ErrorKey::DiskIo)?;
        media::checked_root(&recordings).map_err(|_| ErrorKey::DiskIo)?;
        let images = directory.join("images");
        fs::create_dir_all(&images).map_err(|_| ErrorKey::DiskIo)?;
        media::checked_root(&images).map_err(|_| ErrorKey::DiskIo)?;
        let mut connection = Connection::open(directory.join("loopin.db"))?;
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        let journal: String =
            connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        connection.pragma_update(None, "synchronous", "FULL")?;
        if !journal.eq_ignore_ascii_case("wal")
            || connection.pragma_query_value(None, "synchronous", |row| row.get::<_, i64>(0))? != 2
            || !connection.pragma_query_value(None, "foreign_keys", |row| row.get::<_, bool>(0))?
        {
            return Err(ErrorKey::Database.into());
        }
        connection.create_scalar_function(
            "ml_search",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| Ok(normalize_search(ctx.get_raw(0).as_str()?)),
        )?;
        let needs_migration = !connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'schema_migrations')",
            [],
            |row| row.get::<_, bool>(0),
        )? || connection.query_row(
            "SELECT COUNT(*) < ?1 FROM schema_migrations",
            [MIGRATIONS.len() as i64],
            |row| row.get::<_, bool>(0),
        )?;
        if needs_migration {
            connection.pragma_update(None, "foreign_keys", "OFF")?;
        }
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'schema_migrations')",
            [], |row| row.get(0),
        )?;
        let mut applied = Vec::new();
        if exists {
            let mut statement =
                tx.prepare("SELECT version FROM schema_migrations ORDER BY version")?;
            applied = statement
                .query_map([], |row| row.get::<_, u32>(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
        if applied.len() > MIGRATIONS.len() || applied.iter().copied().ne(1..=applied.len() as u32)
        {
            return Err(ErrorKey::Database.into());
        }
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(applied.len()) {
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT INTO schema_migrations VALUES (?1, ?2)",
                params![index as u32 + 1, now()],
            )?;
        }
        if applied.len() < MIGRATIONS.len() {
            tx.pragma_update(None, "legacy_alter_table", "OFF")?;
            let fk_violation = {
                let mut check = tx.prepare("PRAGMA foreign_key_check")?;
                check.exists([])?
            };
            if fk_violation {
                return Err(ErrorKey::Database.into());
            }
        }
        settings::initialize(&tx)?;
        tx.execute(
            "UPDATE meetings SET sync_status = 'sync_error' WHERE sync_status = 'syncing'",
            [],
        )?;
        tx.commit()?;
        if needs_migration {
            connection.pragma_update(None, "foreign_keys", "ON")?;
            if !connection.pragma_query_value(None, "foreign_keys", |row| row.get::<_, bool>(0))? {
                return Err(ErrorKey::Database.into());
            }
        }
        media::retry_cleanup(&mut connection, &recordings)?;
        media::clean_interrupted_downloads(&recordings);

        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
            data_dir: directory,
            recordings,
            images,
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn recordings_dir(&self) -> &Path {
        &self.recordings
    }

    pub fn images_dir(&self) -> &Path {
        &self.images
    }

    pub async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection, &Path) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let connection = Arc::clone(&self.connection);
        let recordings = self.recordings.clone();
        tokio::task::spawn_blocking(move || {
            let mut connection = connection.lock().map_err(|_| ErrorKey::Internal)?;
            work(&mut connection, &recordings)
        })
        .await
        .map_err(|_| ErrorKey::Internal)?
    }

    pub fn run_blocking<T>(
        &self,
        work: impl FnOnce(&mut Connection, &Path) -> Result<T>,
    ) -> Result<T> {
        let mut connection = self.connection.lock().map_err(|_| ErrorKey::Internal)?;
        work(&mut connection, &self.recordings)
    }

    pub fn list_meetings(db: &mut Connection, _: &Path, input: ListInput) -> Result<MeetingPage> {
        page_input(
            input.limit,
            input.cursor.as_ref().map(|c| (c.updated_at, c.id.as_str())),
        )?;
        let after_time = input.cursor.as_ref().map(|c| c.updated_at as i64);
        let after_id = input.cursor.as_ref().map(|c| c.id.as_str());
        let mut statement = db.prepare(&format!(
            "SELECT {CARD} FROM meetings m WHERE {VISIBLE} AND
             (?1 IS NULL OR m.updated_at < ?1 OR (m.updated_at = ?1 AND m.id > ?2))
             ORDER BY m.updated_at DESC, m.id ASC LIMIT ?3"
        ))?;
        let mut items = statement
            .query_map(params![after_time, after_id, input.limit + 1], card)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let next_cursor = trim_page(&mut items, input.limit).map(|item| ListCursor {
            updated_at: item.updated_at,
            id: item.id.clone(),
        });
        Ok(MeetingPage { items, next_cursor })
    }

    pub fn search_meetings(
        db: &mut Connection,
        _: &Path,
        input: SearchInput,
    ) -> Result<SearchPage> {
        page_input(
            input.limit,
            input.cursor.as_ref().map(|c| (c.updated_at, c.id.as_str())),
        )?;
        text_len(&input.query, 0, 256)?;
        let needle = normalize_search(&input.query);
        text_len(&needle, 0, 256)?;
        if needle.is_empty() {
            return Ok(SearchPage {
                items: vec![],
                next_cursor: None,
            });
        }
        let fields = [
            SearchField::Title,
            SearchField::Tags,
            SearchField::Notes,
            SearchField::Transcript,
        ];
        let after_rank = input
            .cursor
            .as_ref()
            .and_then(|c| fields.iter().position(|f| *f == c.field))
            .map(|rank| rank as u32);
        let after_time = input.cursor.as_ref().map(|c| c.updated_at as i64);
        let after_id = input.cursor.as_ref().map(|c| c.id.as_str());
        let mut statement = db.prepare(include_str!("../migrations/search.sql"))?;
        let mut items = statement
            .query_map(
                named_params! {
                    ":needle": needle, ":after_rank": after_rank, ":after_time": after_time,
                    ":after_id": after_id, ":page_limit_plus_one": input.limit + 1,
                },
                |row| {
                    let rank: u32 = row.get(9)?;
                    Ok(SearchHit {
                        meeting: card(row)?,
                        field: *fields
                            .get(rank as usize)
                            .ok_or(rusqlite::Error::InvalidQuery)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let next_cursor = trim_page(&mut items, input.limit).map(|item| SearchCursor {
            updated_at: item.meeting.updated_at,
            id: item.meeting.id.clone(),
            field: item.field,
        });
        Ok(SearchPage { items, next_cursor })
    }

    pub fn get_meeting(
        db: &mut Connection,
        recordings: &Path,
        input: MeetingRef,
    ) -> Result<Meeting> {
        id(&input.meeting_id)?;
        let tx = db.transaction()?;
        let meeting = snapshot(&tx, recordings, &input.meeting_id)?;
        tx.commit()?;
        Ok(meeting)
    }

    pub fn create_meeting(
        db: &mut Connection,
        recordings: &Path,
        input: CreateMeetingInput,
    ) -> Result<Meeting> {
        id(&input.id)?;
        let title = input.title.trim();
        text_len(title, 1, 256)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "INSERT INTO meetings (id, title, created_at, updated_at, spoken_language)
             VALUES (?1, ?2, ?3, ?3, ?4) ON CONFLICT(id) DO NOTHING",
            params![input.id, title, now(), enum_text(input.spoken_language)],
        )?;
        if changed != 0 {
            tx.execute(
                "INSERT INTO meeting_create_requests (meeting_id, title, spoken_language) VALUES (?1, ?2, ?3)",
                params![input.id, title, enum_text(input.spoken_language)],
            )?;
        } else {
            let matches: bool = tx.query_row(
                &format!(
                    "SELECT EXISTS(SELECT 1 FROM meetings m
                    JOIN meeting_create_requests AS request ON request.meeting_id = m.id
                    WHERE {VISIBLE} AND m.id = ?1 AND request.title = ?2 AND request.spoken_language = ?3)"
                ),
                params![input.id, title, enum_text(input.spoken_language)],
                |r| r.get(0),
            )?;
            if !matches {
                return Err(ErrorKey::Conflict.into());
            }
        }
        let meeting = snapshot(&tx, recordings, &input.id)?;
        tx.commit()?;
        Ok(meeting)
    }

    pub fn update_meeting(
        db: &mut Connection,
        recordings: &Path,
        input: UpdateMeetingInput,
    ) -> Result<Meeting> {
        let (column, value) = match input.change {
            MeetingChange::Title { value } => {
                let title = value.trim();
                text_len(title, 1, 256)?;
                ("title", title.to_owned())
            }
            MeetingChange::SpokenLanguage { value } => ("spoken_language", enum_text(value)),
            MeetingChange::NotesMarkdown { value } => {
                notes(&value)?;
                ("notes_markdown", value)
            }
            MeetingChange::Tags { value } => ("tags_json", json(&normalize_tags(value)?)?),
        };
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_parent(&tx, &input.meeting_id)?;
        let changed = tx.execute(
            &format!("UPDATE meetings SET {column} = ?1 WHERE id = ?2 AND {column} IS NOT ?1"),
            params![value, input.meeting_id],
        )?;
        if changed != 0 {
            touch(&tx, &input.meeting_id)?;
        }
        let meeting = snapshot(&tx, recordings, &input.meeting_id)?;
        tx.commit()?;
        Ok(meeting)
    }

    pub fn delete_meeting(db: &mut Connection, recordings: &Path, input: MeetingRef) -> Result<()> {
        id(&input.meeting_id)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let busy: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM media_staging WHERE meeting_id = ?1
             UNION ALL SELECT 1 FROM meetings WHERE id = ?1 AND sync_status = 'syncing')",
            [&input.meeting_id],
            |row| row.get(0),
        )?;
        if busy {
            return Err(ErrorKey::Busy.into());
        }
        tx.execute(
            "INSERT OR IGNORE INTO media_cleanup
             SELECT media_path FROM meetings WHERE id = ?1 AND media_path IS NOT NULL
             UNION
             SELECT media_path FROM meeting_recordings WHERE meeting_id = ?1",
            [&input.meeting_id],
        )?;
        tx.execute("DELETE FROM meetings WHERE id = ?1", [&input.meeting_id])?;
        tx.commit()?;
        media::retry_cleanup(db, recordings)?;
        Ok(())
    }

    pub fn delete_recording(
        db: &mut Connection,
        recordings: &Path,
        input: ChildRef,
    ) -> Result<Meeting> {
        id(&input.meeting_id)?;
        id(&input.id)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_parent(&tx, &input.meeting_id)?;
        let busy: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM media_staging WHERE meeting_id = ?1
             UNION ALL SELECT 1 FROM meetings WHERE id = ?1 AND sync_status = 'syncing')",
            [&input.meeting_id],
            |row| row.get(0),
        )?;
        if busy {
            return Err(ErrorKey::Busy.into());
        }
        let media_path: String = tx
            .query_row(
                "SELECT media_path FROM meeting_recordings WHERE id = ?1 AND meeting_id = ?2",
                params![input.id, input.meeting_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(ErrorKey::NotFound)?;
        tx.execute(
            "INSERT OR IGNORE INTO media_cleanup VALUES (?1)",
            [&media_path],
        )?;
        tx.execute(
            "DELETE FROM transcript_segments WHERE meeting_id = ?1 AND recording_id = ?2 AND source = 'whisper'",
            params![input.meeting_id, input.id],
        )?;
        tx.execute(
            "UPDATE transcript_segments SET recording_id = NULL WHERE meeting_id = ?1 AND recording_id = ?2",
            params![input.meeting_id, input.id],
        )?;
        tx.execute(
            "UPDATE bookmarks SET recording_id = NULL WHERE meeting_id = ?1 AND recording_id = ?2",
            params![input.meeting_id, input.id],
        )?;
        tx.execute(
            "DELETE FROM meeting_recordings WHERE id = ?1 AND meeting_id = ?2",
            params![input.id, input.meeting_id],
        )?;
        sync_meeting_media_summary(&tx, &input.meeting_id)?;
        touch(&tx, &input.meeting_id)?;
        let meeting = snapshot(&tx, recordings, &input.meeting_id)?;
        tx.commit()?;
        media::retry_cleanup(db, recordings)?;
        Ok(meeting)
    }

    pub fn save_transcript_segments(
        db: &mut Connection,
        _: &Path,
        input: SaveSegmentsInput,
    ) -> Result<Vec<TranscriptSegment>> {
        if !(1..=100).contains(&input.segments.len()) {
            return Err(ErrorKey::InvalidInput.into());
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_parent(&tx, &input.meeting_id)?;
        let mut seen = HashSet::new();
        let mut changed = false;
        let mut saved = Vec::with_capacity(input.segments.len());
        for segment in input.segments {
            id(&segment.id)?;
            if let Some(recording_id) = segment.recording_id.as_deref() {
                id(recording_id)?;
            }
            ms(segment.end_ms)?;
            if segment.start_ms > segment.end_ms {
                return Err(ErrorKey::InvalidInput.into());
            }
            text_len(&segment.text, 1, 16384)?;
            let translated_text = segment
                .translated_text
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            optional_text(translated_text.as_deref(), 16384)?;
            if !seen.insert(segment.id.clone()) {
                return Err(ErrorKey::Conflict.into());
            }
            let segment = TranscriptSegment {
                id: segment.id,
                meeting_id: input.meeting_id.clone(),
                recording_id: segment.recording_id,
                start_ms: segment.start_ms,
                end_ms: segment.end_ms,
                text: segment.text,
                translated_text,
                language: segment.language.into(),
                source: SegmentSource::Live,
            };
            let existing = tx
                .query_row(
                    "SELECT id, meeting_id, recording_id, start_ms, end_ms, text, source, language, translated_text
                 FROM transcript_segments WHERE id = ?1",
                    [&segment.id],
                    transcript,
                )
                .optional()?;
            match existing {
                Some(existing) if existing != segment => return Err(ErrorKey::Conflict.into()),
                Some(_) => (),
                None => {
                    tx.execute(
                        "INSERT INTO transcript_segments (id, meeting_id, recording_id, start_ms, end_ms, text, source, language, translated_text)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'live', ?7, ?8)",
                        params![
                            segment.id,
                            segment.meeting_id,
                            segment.recording_id,
                            segment.start_ms as i64,
                            segment.end_ms as i64,
                            segment.text,
                            enum_text(segment.language),
                            segment.translated_text
                        ],
                    )?;
                    changed = true;
                }
            }
            saved.push(segment);
        }
        if changed {
            touch(&tx, &input.meeting_id)?;
        }
        tx.commit()?;
        Ok(saved)
    }

    pub fn upsert_bookmark(
        db: &mut Connection,
        _: &Path,
        input: BookmarkInput,
    ) -> Result<Bookmark> {
        if let Some(recording_id) = input.recording_id.as_deref() {
            id(recording_id)?;
        }
        ms(input.timestamp_ms)?;
        optional_text(input.label.as_deref(), 256)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_child_scope(&tx, "bookmarks", &input.meeting_id, &input.id)?;
        let changed = tx.execute(
            "INSERT INTO bookmarks (id, meeting_id, recording_id, timestamp_ms, label, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                 recording_id = excluded.recording_id,
                 timestamp_ms = excluded.timestamp_ms,
                 label = excluded.label
             WHERE recording_id IS NOT excluded.recording_id
                OR timestamp_ms IS NOT excluded.timestamp_ms
                OR label IS NOT excluded.label",
            params![
                input.id,
                input.meeting_id,
                input.recording_id,
                input.timestamp_ms as i64,
                input.label,
                now()
            ],
        )?;
        if changed != 0 {
            touch(&tx, &input.meeting_id)?;
        }
        let saved = tx.query_row(
            "SELECT id, meeting_id, recording_id, timestamp_ms, label, created_at FROM bookmarks WHERE id = ?1",
            [&input.id],
            bookmark,
        )?;
        tx.commit()?;
        Ok(saved)
    }

    pub fn delete_bookmark(db: &mut Connection, _: &Path, input: ChildRef) -> Result<()> {
        delete_child(db, "bookmarks", input)
    }

    pub fn upsert_action_item(
        db: &mut Connection,
        _: &Path,
        input: ActionItem,
    ) -> Result<ActionItem> {
        text_len(&input.text, 1, 4096)?;
        optional_text(input.assignee.as_deref(), 256)?;
        date(input.due_date.as_deref())?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_child_scope(&tx, "action_items", &input.meeting_id, &input.id)?;
        let changed = tx.execute(
            "INSERT INTO action_items (id, meeting_id, text, assignee, due_date, completed, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET text = excluded.text, assignee = excluded.assignee,
                 due_date = excluded.due_date, completed = excluded.completed, sort_order = excluded.sort_order
             WHERE text IS NOT excluded.text OR assignee IS NOT excluded.assignee OR due_date IS NOT excluded.due_date
                OR completed IS NOT excluded.completed OR sort_order IS NOT excluded.sort_order",
            params![input.id, input.meeting_id, input.text, input.assignee, input.due_date,
                    input.completed, input.sort_order],
        )?;
        if changed != 0 {
            touch(&tx, &input.meeting_id)?;
        }
        tx.commit()?;
        Ok(input)
    }

    pub fn delete_action_item(db: &mut Connection, _: &Path, input: ChildRef) -> Result<()> {
        delete_child(db, "action_items", input)
    }
}

fn now() -> i64 {
    Utc::now().timestamp_millis().max(0)
}

fn page_input(limit: u32, cursor: Option<(Ms, &str)>) -> Result<()> {
    if !(1..=100).contains(&limit) {
        return Err(ErrorKey::InvalidInput.into());
    }
    if let Some((time, key)) = cursor {
        ms(time)?;
        id(key)?;
    }
    Ok(())
}

fn trim_page<T>(items: &mut Vec<T>, limit: u32) -> Option<&T> {
    if items.len() <= limit as usize {
        return None;
    }
    items.pop();
    items.last()
}

fn require_parent(db: &Connection, key: &str) -> Result<()> {
    id(key)?;
    let exists: bool = db.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM meetings m WHERE m.id = ?1 AND {VISIBLE})"),
        [key],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(ErrorKey::NotFound.into());
    }
    Ok(())
}

fn require_child_scope(db: &Connection, table: &str, parent: &str, key: &str) -> Result<()> {
    id(key)?;
    require_parent(db, parent)?;
    let owner: Option<String> = db
        .query_row(
            &format!("SELECT meeting_id FROM {table} WHERE id = ?1"),
            [key],
            |row| row.get(0),
        )
        .optional()?;
    if owner.is_some_and(|owner| owner != parent) {
        return Err(ErrorKey::Conflict.into());
    }
    Ok(())
}

fn delete_child(db: &mut Connection, table: &str, input: ChildRef) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    require_child_scope(&tx, table, &input.meeting_id, &input.id)?;
    let changed = tx.execute(
        &format!("DELETE FROM {table} WHERE id = ?1 AND meeting_id = ?2"),
        params![input.id, input.meeting_id],
    )?;
    if changed != 0 {
        touch(&tx, &input.meeting_id)?;
    }
    tx.commit()?;
    Ok(())
}

pub fn touch(db: &Connection, key: &str) -> Result<()> {
    db.execute(
        "UPDATE meetings SET updated_at = MAX(?2, updated_at + 1),
         sync_status = CASE WHEN sync_status = 'syncing' THEN 'syncing' ELSE 'local_only' END
         WHERE id = ?1",
        params![key, now()],
    )?;
    Ok(())
}

pub fn sync_meeting_media_summary(db: &Connection, meeting_id: &str) -> Result<()> {
    let mut statement = db.prepare(
        "SELECT recording_mode, media_path, media_mime, duration_ms, drive_media_file_id
         FROM meeting_recordings
         WHERE meeting_id = ?1
         ORDER BY sort_order ASC, created_at ASC, id ASC",
    )?;
    let rows = statement
        .query_map([meeting_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if let Some((latest_mode, latest_path, latest_mime, _, latest_drive_id)) = rows.last() {
        let mut total_duration: Ms = 0;
        for (_, _, _, duration, _) in &rows {
            let value = Ms::try_from(*duration).map_err(|_| ErrorKey::Database)?;
            total_duration = total_duration
                .checked_add(value)
                .ok_or(ErrorKey::InvalidInput)?;
            ms(total_duration)?;
        }
        db.execute(
            "UPDATE meetings
             SET recording_mode = ?2, media_path = ?3, media_mime = ?4, duration_ms = ?5, drive_media_file_id = ?6
             WHERE id = ?1",
            params![
                meeting_id,
                latest_mode,
                latest_path,
                latest_mime,
                total_duration as i64,
                latest_drive_id,
            ],
        )?;
    } else {
        db.execute(
            "UPDATE meetings
             SET recording_mode = 'none', media_path = NULL, media_mime = NULL, duration_ms = 0, drive_media_file_id = NULL
             WHERE id = ?1",
            [meeting_id],
        )?;
    }
    Ok(())
}

fn parse_json<T: DeserializeOwned>(index: usize, value: &str) -> rusqlite::Result<T> {
    serde_json::from_str(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

fn enum_col<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    let value: String = row.get(index)?;
    let encoded = serde_json::Value::String(value).to_string();
    parse_json(index, &encoded)
}

fn checked<T>(value: T, validate: impl FnOnce(&T) -> Result<()>) -> rusqlite::Result<T> {
    validate(&value).map_err(|_| rusqlite::Error::InvalidQuery)?;
    Ok(value)
}

fn decode_ms(value: i64) -> rusqlite::Result<Ms> {
    let value = Ms::try_from(value).map_err(|_| rusqlite::Error::InvalidQuery)?;
    checked(value, |value| ms(*value))
}

fn card(row: &Row<'_>) -> rusqlite::Result<MeetingCard> {
    Ok(MeetingCard {
        id: checked(row.get::<_, String>(0)?, |value| id(value))?,
        title: checked(row.get::<_, String>(1)?, |value| text_len(value, 1, 256))?,
        created_at: decode_ms(row.get(2)?)?,
        updated_at: decode_ms(row.get(3)?)?,
        duration_ms: decode_ms(row.get(4)?)?,
        recording_mode: enum_col(row, 5)?,
        spoken_language: enum_col(row, 6)?,
        sync_status: enum_col(row, 7)?,
        tags: checked(
            parse_json::<Vec<String>>(8, &row.get::<_, String>(8)?)?,
            |tags| {
                if normalize_tags(tags.clone())? != *tags {
                    return Err(ErrorKey::Database.into());
                }
                Ok(())
            },
        )?,
    })
}

fn transcript(row: &Row<'_>) -> rusqlite::Result<TranscriptSegment> {
    let recording_id = row
        .get::<_, Option<String>>(2)?
        .map(|value| checked(value, |value| id(value)))
        .transpose()?;
    let translated_text = row
        .get::<_, Option<String>>(8)?
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    optional_text(translated_text.as_deref(), 16384).map_err(|_| {
        rusqlite::Error::InvalidColumnType(8, "translated_text".into(), rusqlite::types::Type::Text)
    })?;
    Ok(TranscriptSegment {
        id: checked(row.get::<_, String>(0)?, |value| id(value))?,
        meeting_id: row.get(1)?,
        recording_id,
        start_ms: decode_ms(row.get(3)?)?,
        end_ms: decode_ms(row.get(4)?)?,
        text: checked(row.get::<_, String>(5)?, |value| text_len(value, 1, 16384))?,
        translated_text,
        source: enum_col(row, 6)?,
        language: enum_col(row, 7)?,
    })
}

fn bookmark(row: &Row<'_>) -> rusqlite::Result<Bookmark> {
    let recording_id = row
        .get::<_, Option<String>>(2)?
        .map(|value| checked(value, |value| id(value)))
        .transpose()?;
    Ok(Bookmark {
        id: checked(row.get::<_, String>(0)?, |value| id(value))?,
        meeting_id: row.get(1)?,
        recording_id,
        timestamp_ms: decode_ms(row.get(3)?)?,
        label: checked(row.get::<_, Option<String>>(4)?, |label| {
            optional_text(label.as_deref(), 256)
        })?,
        created_at: decode_ms(row.get(5)?)?,
    })
}

fn action_item(row: &Row<'_>) -> rusqlite::Result<ActionItem> {
    Ok(ActionItem {
        id: checked(row.get::<_, String>(0)?, |value| id(value))?,
        meeting_id: row.get(1)?,
        text: checked(row.get::<_, String>(2)?, |value| text_len(value, 1, 4096))?,
        assignee: checked(row.get::<_, Option<String>>(3)?, |value| {
            optional_text(value.as_deref(), 256)
        })?,
        due_date: checked(row.get::<_, Option<String>>(4)?, |value| {
            date(value.as_deref())
        })?,
        completed: row.get(5)?,
        sort_order: row.get(6)?,
    })
}

fn children<T>(
    db: &Connection,
    sql: &str,
    key: &str,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut statement = db.prepare(sql)?;
    let rows = statement
        .query_map([key], map)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn snapshot(db: &Connection, recordings_root: &Path, key: &str) -> Result<Meeting> {
    let (card, path, mime, notes_markdown, ai_summary, last_synced_at) = db
        .query_row(
            &format!(
                "SELECT {CARD}, m.media_path, m.media_mime, m.notes_markdown, m.ai_summary_json,
                  m.last_synced_at FROM meetings m WHERE m.id = ?1 AND {VISIBLE}"
            ),
            [key],
            |row| {
                let mime = row
                    .get::<_, Option<String>>(10)?
                    .map(|_| enum_col(row, 10))
                    .transpose()?;
                let summary = row
                    .get::<_, Option<String>>(12)?
                    .map(|value| parse_json(12, &value))
                    .transpose()?;
                Ok((
                    card(row)?,
                    row.get::<_, Option<String>>(9)?,
                    mime,
                    checked(row.get::<_, String>(11)?, |value| notes(value))?,
                    summary,
                    row.get::<_, Option<i64>>(13)?.map(decode_ms).transpose()?,
                ))
            },
        )
        .optional()?
        .ok_or(ErrorKey::NotFound)?;

    let recordings = {
        let mut statement = db.prepare(
            "SELECT id, meeting_id, sort_order, recording_mode, media_path, media_mime, duration_ms, created_at
             FROM meeting_recordings
             WHERE meeting_id = ?1
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let rows = statement
            .query_map([key], |row| {
                let clip_id = checked(row.get::<_, String>(0)?, |value| id(value))?;
                let meeting_id = row.get::<_, String>(1)?;
                let sort_order: u32 = row.get(2)?;
                let recording_mode: RecordingMode = enum_col(row, 3)?;
                let clip_path: String = row.get(4)?;
                let clip_mime: MediaMime = enum_col(row, 5)?;
                let duration_ms = decode_ms(row.get(6)?)?;
                let created_at = decode_ms(row.get(7)?)?;
                Ok(RecordingClip {
                    id: clip_id,
                    meeting_id,
                    sort_order,
                    recording_mode,
                    media: Media {
                        playback_path: media::playback_path(recordings_root, &clip_path, clip_mime),
                        mime: clip_mime,
                    },
                    duration_ms,
                    created_at,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    let media = path
        .zip(mime)
        .map(|(path, mime)| Media {
            playback_path: media::playback_path(recordings_root, &path, mime),
            mime,
        })
        .or_else(|| recordings.last().map(|clip| clip.media.clone()));
    Ok(Meeting {
        card,
        media,
        recordings,
        notes_markdown,
        ai_summary,
        last_synced_at,
        transcript_segments: children(
            db,
            "SELECT ts.id, ts.meeting_id, ts.recording_id, ts.start_ms, ts.end_ms, ts.text, ts.source, ts.language, ts.translated_text
            FROM transcript_segments AS ts
            LEFT JOIN meeting_recordings AS mr ON mr.id = ts.recording_id AND mr.meeting_id = ts.meeting_id
            WHERE ts.meeting_id = ?1
            ORDER BY COALESCE(mr.sort_order, 2147483647) ASC, ts.start_ms ASC, ts.end_ms ASC, ts.id ASC",
            key,
            transcript,
        )?,
        bookmarks: children(
            db,
            "SELECT id, meeting_id, recording_id, timestamp_ms, label, created_at
            FROM bookmarks WHERE meeting_id = ?1 ORDER BY timestamp_ms, id",
            key,
            bookmark,
        )?,
        action_items: children(
            db,
            "SELECT id, meeting_id, text, assignee, due_date, completed, sort_order
            FROM action_items WHERE meeting_id = ?1 ORDER BY sort_order, id",
            key,
            action_item,
        )?,
    })
}
