PRAGMA legacy_alter_table = ON;

ALTER TABLE meetings RENAME TO meetings_old;

CREATE TABLE meetings (
    id TEXT NOT NULL PRIMARY KEY CHECK (length(id) = 36),
    title TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 256),
    created_at INTEGER NOT NULL CHECK (created_at BETWEEN 0 AND 9007199254740991),
    updated_at INTEGER NOT NULL CHECK (updated_at BETWEEN created_at AND 9007199254740991),
    duration_ms INTEGER NOT NULL DEFAULT 0 CHECK (duration_ms BETWEEN 0 AND 9007199254740991),
    recording_mode TEXT NOT NULL DEFAULT 'none'
        CHECK (recording_mode IN ('none', 'screen', 'wasapi', 'import')),
    media_path TEXT UNIQUE,
    media_mime TEXT CHECK (media_mime IN ('video/webm', 'video/mp4', 'video/quicktime', 'audio/webm', 'audio/wav', 'audio/mpeg', 'audio/mp4')),
    spoken_language TEXT NOT NULL CHECK (spoken_language IN ('vi-VN', 'en-US', 'ja-JP')),
    notes_markdown TEXT NOT NULL DEFAULT '',
    ai_summary_json TEXT CHECK (
        ai_summary_json IS NULL OR CASE WHEN json_valid(ai_summary_json)
            THEN json_type(ai_summary_json) = 'object' ELSE 0 END
    ),
    sync_status TEXT NOT NULL DEFAULT 'local_only'
        CHECK (sync_status IN ('local_only', 'syncing', 'synced', 'sync_error')),
    drive_folder_id TEXT UNIQUE,
    drive_meta_file_id TEXT UNIQUE,
    drive_media_file_id TEXT UNIQUE,
    last_synced_at INTEGER CHECK (last_synced_at BETWEEN 0 AND 9007199254740991),
    tags_json TEXT NOT NULL DEFAULT '[]' CHECK (
        CASE WHEN json_valid(tags_json) THEN json_type(tags_json) = 'array' ELSE 0 END
    ),
    CHECK (
        (recording_mode = 'none' AND media_path IS NULL AND media_mime IS NULL AND duration_ms = 0)
        OR (media_path IS NOT NULL AND media_mime IS NOT NULL AND (
            (recording_mode = 'screen' AND media_mime = 'video/webm')
            OR (recording_mode = 'wasapi' AND media_mime = 'audio/wav')
            OR (recording_mode = 'import' AND (media_mime LIKE 'audio/%' OR media_mime LIKE 'video/%'))
        ))
    ),
    CHECK (drive_folder_id IS NOT NULL OR (
        drive_meta_file_id IS NULL AND drive_media_file_id IS NULL AND last_synced_at IS NULL
    ))
) STRICT;

INSERT INTO meetings (
    id, title, created_at, updated_at, duration_ms, recording_mode,
    media_path, media_mime, spoken_language, notes_markdown, ai_summary_json,
    sync_status, drive_folder_id, drive_meta_file_id, drive_media_file_id,
    last_synced_at, tags_json
)
SELECT
    id, title, created_at, updated_at, duration_ms, recording_mode,
    media_path, media_mime, spoken_language, notes_markdown, ai_summary_json,
    sync_status, drive_folder_id, drive_meta_file_id, drive_media_file_id,
    last_synced_at, tags_json
FROM meetings_old;

DROP TABLE meetings_old;

CREATE INDEX meetings_recent_idx ON meetings(updated_at DESC, id ASC);

ALTER TABLE media_staging RENAME TO media_staging_old;

CREATE TABLE media_staging (
    session_id TEXT NOT NULL PRIMARY KEY CHECK (length(session_id) = 36),
    meeting_id TEXT NOT NULL UNIQUE REFERENCES meetings(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('screen', 'wasapi', 'import', 'restore')),
    phase TEXT NOT NULL CHECK (phase IN ('writing', 'publishing')),
    mime TEXT NOT NULL CHECK (mime IN ('video/webm', 'video/mp4', 'video/quicktime', 'audio/webm', 'audio/wav', 'audio/mpeg', 'audio/mp4')),
    bytes_committed INTEGER NOT NULL CHECK (bytes_committed BETWEEN 0 AND 9007199254740991),
    duration_ms INTEGER NOT NULL CHECK (duration_ms BETWEEN 0 AND 9007199254740991),
    drive_metadata_id TEXT,
    CHECK ((kind = 'restore') = (drive_metadata_id IS NOT NULL))
) STRICT;

INSERT INTO media_staging (
    session_id, meeting_id, kind, phase, mime,
    bytes_committed, duration_ms, drive_metadata_id
)
SELECT
    session_id, meeting_id, kind, phase, mime,
    bytes_committed, duration_ms, drive_metadata_id
FROM media_staging_old;

DROP TABLE media_staging_old;

ALTER TABLE meeting_recordings RENAME TO meeting_recordings_old;

CREATE TABLE meeting_recordings (
    id TEXT NOT NULL PRIMARY KEY CHECK (length(id) = 36),
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL CHECK (sort_order BETWEEN 0 AND 2147483647),
    recording_mode TEXT NOT NULL CHECK (recording_mode IN ('screen', 'wasapi', 'import')),
    media_path TEXT NOT NULL UNIQUE,
    media_mime TEXT NOT NULL CHECK (media_mime IN ('video/webm', 'video/mp4', 'video/quicktime', 'audio/webm', 'audio/wav', 'audio/mpeg', 'audio/mp4')),
    duration_ms INTEGER NOT NULL CHECK (duration_ms BETWEEN 0 AND 9007199254740991),
    created_at INTEGER NOT NULL CHECK (created_at BETWEEN 0 AND 9007199254740991),
    drive_media_file_id TEXT UNIQUE,
    CHECK (
        (recording_mode = 'screen' AND media_mime = 'video/webm')
        OR (recording_mode = 'wasapi' AND media_mime = 'audio/wav')
        OR (recording_mode = 'import' AND (media_mime LIKE 'audio/%' OR media_mime LIKE 'video/%'))
    )
) STRICT;

INSERT INTO meeting_recordings (
    id, meeting_id, sort_order, recording_mode, media_path, media_mime,
    duration_ms, created_at, drive_media_file_id
)
SELECT
    id, meeting_id, sort_order, recording_mode, media_path, media_mime,
    duration_ms, created_at, drive_media_file_id
FROM meeting_recordings_old;

DROP TABLE meeting_recordings_old;

CREATE INDEX meeting_recordings_order_idx
    ON meeting_recordings(meeting_id, sort_order ASC, created_at ASC, id ASC);

PRAGMA legacy_alter_table = OFF;
