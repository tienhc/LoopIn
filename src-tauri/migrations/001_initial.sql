CREATE TABLE schema_migrations (
    version INTEGER NOT NULL PRIMARY KEY CHECK (version > 0),
    applied_at INTEGER NOT NULL CHECK (applied_at BETWEEN 0 AND 9007199254740991)
) STRICT;

CREATE TABLE meetings (
    id TEXT NOT NULL PRIMARY KEY CHECK (length(id) = 36),
    title TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 256),
    created_at INTEGER NOT NULL CHECK (created_at BETWEEN 0 AND 9007199254740991),
    updated_at INTEGER NOT NULL CHECK (updated_at BETWEEN created_at AND 9007199254740991),
    duration_ms INTEGER NOT NULL DEFAULT 0 CHECK (duration_ms BETWEEN 0 AND 9007199254740991),
    recording_mode TEXT NOT NULL DEFAULT 'none'
        CHECK (recording_mode IN ('none', 'screen', 'wasapi', 'import')),
    media_path TEXT UNIQUE,
    media_mime TEXT CHECK (media_mime IN ('video/webm', 'audio/webm', 'audio/wav', 'audio/mpeg', 'audio/mp4')),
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
            OR (recording_mode = 'import' AND media_mime LIKE 'audio/%')
        ))
    ),
    CHECK (drive_folder_id IS NOT NULL OR (
        drive_meta_file_id IS NULL AND drive_media_file_id IS NULL AND last_synced_at IS NULL
    ))
) STRICT;

CREATE TABLE transcript_segments (
    id TEXT NOT NULL PRIMARY KEY CHECK (length(id) = 36),
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    start_ms INTEGER NOT NULL CHECK (start_ms BETWEEN 0 AND 9007199254740991),
    end_ms INTEGER NOT NULL CHECK (end_ms BETWEEN start_ms AND 9007199254740991),
    text TEXT NOT NULL CHECK (length(text) BETWEEN 1 AND 16384),
    source TEXT NOT NULL CHECK (source IN ('live', 'whisper')),
    language TEXT NOT NULL CHECK (language IN ('vi', 'en', 'ja', 'und'))
) STRICT;

CREATE TABLE bookmarks (
    id TEXT NOT NULL PRIMARY KEY CHECK (length(id) = 36),
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    timestamp_ms INTEGER NOT NULL CHECK (timestamp_ms BETWEEN 0 AND 9007199254740991),
    label TEXT CHECK (length(label) BETWEEN 1 AND 256),
    created_at INTEGER NOT NULL CHECK (created_at BETWEEN 0 AND 9007199254740991)
) STRICT;

CREATE TABLE action_items (
    id TEXT NOT NULL PRIMARY KEY CHECK (length(id) = 36),
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    text TEXT NOT NULL CHECK (length(text) BETWEEN 1 AND 4096),
    assignee TEXT CHECK (length(assignee) BETWEEN 1 AND 256),
    due_date TEXT CHECK (due_date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    completed INTEGER NOT NULL DEFAULT 0 CHECK (completed IN (0, 1)),
    sort_order INTEGER NOT NULL CHECK (sort_order BETWEEN 0 AND 4294967295)
) STRICT;

CREATE TABLE app_settings (
    key TEXT NOT NULL PRIMARY KEY CHECK (key IN (
        'theme', 'ui_language', 'spoken_language', 'whisper_language',
        'summary_language', 'summary_endpoint'
    )),
    value TEXT NOT NULL CHECK (json_valid(value))
) STRICT;

-- Internal crash journal. Relative paths are derived from session UUID and kind.
CREATE TABLE media_staging (
    session_id TEXT NOT NULL PRIMARY KEY CHECK (length(session_id) = 36),
    meeting_id TEXT NOT NULL UNIQUE REFERENCES meetings(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('screen', 'wasapi', 'import', 'restore')),
    phase TEXT NOT NULL CHECK (phase IN ('writing', 'publishing')),
    mime TEXT NOT NULL CHECK (mime IN ('video/webm', 'audio/webm', 'audio/wav', 'audio/mpeg', 'audio/mp4')),
    bytes_committed INTEGER NOT NULL CHECK (bytes_committed BETWEEN 0 AND 9007199254740991),
    duration_ms INTEGER NOT NULL CHECK (duration_ms BETWEEN 0 AND 9007199254740991),
    drive_metadata_id TEXT,
    CHECK ((kind = 'restore') = (drive_metadata_id IS NOT NULL))
) STRICT;

CREATE TABLE screen_chunks (
    session_id TEXT NOT NULL REFERENCES media_staging(session_id) ON DELETE CASCADE,
    sequence INTEGER NOT NULL CHECK (sequence BETWEEN 0 AND 4294967295),
    end_offset INTEGER NOT NULL CHECK (end_offset BETWEEN 1 AND 9007199254740991),
    active_ms INTEGER NOT NULL CHECK (active_ms BETWEEN 0 AND 9007199254740991),
    sha256 BLOB NOT NULL CHECK (length(sha256) = 32),
    PRIMARY KEY (session_id, sequence)
) STRICT, WITHOUT ROWID;

CREATE TABLE media_cleanup (
    media_path TEXT NOT NULL PRIMARY KEY
) STRICT;

CREATE TABLE drive_account (
    singleton INTEGER NOT NULL PRIMARY KEY CHECK (singleton = 1),
    account_sub TEXT NOT NULL,
    root_folder_id TEXT
) STRICT;

CREATE INDEX meetings_recent_idx ON meetings(updated_at DESC, id ASC);
CREATE INDEX transcript_timeline_idx ON transcript_segments(meeting_id, start_ms, end_ms, id);
CREATE INDEX transcript_source_idx ON transcript_segments(meeting_id, source);
CREATE INDEX bookmarks_timeline_idx ON bookmarks(meeting_id, timestamp_ms, id);
CREATE INDEX action_items_order_idx ON action_items(meeting_id, sort_order, id);
