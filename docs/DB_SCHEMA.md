# MeetLite SQLite schema

Baseline migration `1`. The database is `app_local_data_dir()/meetlite.db`. Rust owns all connections and runs blocking SQLite work off the UI thread through a serialized database worker. Set `foreign_keys=ON` and `busy_timeout=5000` on every connection, and verify that `journal_mode=WAL` and `synchronous=FULL` are in effect before opening the service. Use explicit `BEGIN IMMEDIATE` transactions for mutations. Run migrations before recovery or IPC. Create the schema and insert the migration row with the current UTC millisecond timestamp in the same transaction. Refuse a newer schema version.

## Migration 1

```sql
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
```

## Migration 2

[Migration 2](../src-tauri/migrations/002_foundation.sql) persists two provider preferences and records the initial title and spoken language for newly created meetings. The stored initial values allow a creation request to be replayed after the meeting has been edited. The initial provider preferences are `ai_provider="custom"` and `whisper_provider="openai"`.

## Storage invariants

- IDs are canonical lowercase RFC 9562 UUID v4 strings. The service validates format, routes by meeting ownership, and rejects embedded NUL in text. Dates passed by clients or restored from Drive must also pass Gregorian calendar validation. All timestamps are Unix UTC milliseconds and all offsets use the recording's active timeline. UTC date-only fields use `YYYY-MM-DD`.
- Media paths are app-relative ASCII basenames under `recordings/` with an exact UUID stem and MIME-derived extension. `.webm` covers both WebM MIME types, `.wav` covers PCM WAV, `.mp3` covers MPEG audio and `.m4a` covers MP4 audio. Rust validates containment and symlink/reparse boundaries before reading, writing or deleting. Only a checked absolute playback path crosses IPC. Drive IDs are opaque identifiers scoped to the active account. The DB stores no credentials.
- Tags are a JSON array of 0–32 nonempty strings, each trimmed and limited to 64 Unicode scalars. Keep the first occurrence of each NFC-identical tag. The summary column stores the serialized `AiSummary` contract. Action items have their own table. Notes are limited to 1 MiB UTF-8. Validate typed values in Rust on writes and on reads before serialization.
- Each semantic meeting or child edit that changes stored content bumps the parent `updated_at` to `max(now_ms, old + 1)` in the same transaction and sets `sync_status='local_only'`. Replaying identical data leaves both fields alone. Drive bookkeeping leaves `updated_at` alone. On cold start turn leftover `syncing` rows into `sync_error`. UI save operations for one field serialize locally and updates carry only the fields being changed.
- Drive restore with media stages an empty meeting shell and its journal atomically for a new meeting. All normal reads exclude rows with a `kind='restore'` staging row. After a verified download, insert the validated snapshot and children and remove the journal in one transaction. If interrupted before committing, delete the shell and its staged files and pull again. For a metadata-only restore, insert the meeting and children atomically without staging. An existing meeting UUID is skipped during pull. Recovery never overwrites a local meeting.
- A meeting owns at most one attached file and one staging operation. Recording and import require a meeting without media. Delete refuses an active staging operation or active upload and queues the attached basename in `media_cleanup` in the same transaction as the cascading delete. Retry the checked filesystem removal at startup or after any release of a sharing lock, removing the queue row on success or `NotFound`. Delete is local. Drive copies can subsequently be restored.
- Defaults are `theme="light"`, UI language from the OS primary language subtag on first launch (fallback `vi`), `spoken_language="vi-VN"`, `whisper_language="auto"`, `summary_language="match_ui"`, and `summary_endpoint=null`. Insert all six settings transactionally on first launch. `value` contains the JSON encoding of the specific value in the IPC setting union, including JSON string quotes. Summary endpoint settings contain HTTPS configuration and an explicit model name. BYOK and OAuth material are separately owned by Rust keyring.

## Unicode substring search

Register deterministic UTF-8 scalar function `ml_search(text)` on the worker using `rusqlite/functions`. For both stored fields and the query, map each Unicode whitespace run to a single ASCII space and trim. Apply NFKC, Unicode lowercase via Rust `char::to_lowercase` and NFKD, then strip combining marks only when attached to a Latin ASCII letter (after decomposition). Map `đ` to `d` and finish with NFC. Iterate decomposed scalars, carrying the previous starter across combining marks. Other scripts retain their marks. This matches Vietnamese with or without accents, folded English case, half-width/full-width compatibility forms and canonically equivalent Japanese. Hiragana and Katakana retain their respective forms. Normalize the query in Rust, reject NUL and inputs over 256 scalars before and after normalization, and return an empty result page for an empty normalized query. Keep query terms literal.

FTS5 `unicode61` indexes contiguous token runs. A two-character Japanese query such as `会議` can sit inside a longer token such as `定例会議資料`. Trigram FTS can accelerate longer substring queries but cannot match full-text query strings shorter than three characters. The baseline uses SQLite `instr` on normalized text for every length, including a single Kanji or kana and literal percent signs. Rank by first matching field and return one row per meeting. This scans candidate text, so run it off the UI thread, debounce by 150 ms after IME commit, and discard stale responses by request generation. [SQLite FTS5 tokenizers](https://www.sqlite.org/fts5.html#tokenizers)

```sql
WITH hits AS MATERIALIZED (
    SELECT m.id, m.updated_at,
           CASE
               WHEN instr(ml_search(m.title), :needle) > 0 THEN 0
               WHEN EXISTS (
                   SELECT 1 FROM json_each(m.tags_json) AS tag
                   WHERE tag.type = 'text' AND instr(ml_search(tag.value), :needle) > 0
               ) THEN 1
               WHEN instr(ml_search(m.notes_markdown), :needle) > 0 THEN 2
               WHEN EXISTS (
                   SELECT 1 FROM transcript_segments AS s
                   WHERE s.meeting_id = m.id AND instr(ml_search(s.text), :needle) > 0
               ) THEN 3
           END AS rank
    FROM meetings AS m
    WHERE NOT EXISTS (
        SELECT 1 FROM media_staging AS st WHERE st.meeting_id = m.id AND st.kind = 'restore'
    )
)
SELECT m.id, m.title, m.created_at, m.updated_at, m.duration_ms,
       m.recording_mode, m.spoken_language, m.sync_status, m.tags_json, h.rank
FROM hits AS h
JOIN meetings AS m ON m.id = h.id
WHERE h.rank IS NOT NULL AND (
    :after_rank IS NULL OR h.rank > :after_rank
    OR (h.rank = :after_rank AND (
        h.updated_at < :after_time OR (h.updated_at = :after_time AND h.id > :after_id)
    ))
)
ORDER BY h.rank ASC, h.updated_at DESC, h.id ASC
LIMIT :page_limit_plus_one;
```

`list_meetings` uses the same restore exclusion and card columns without rank. Filter with `(:after_time IS NULL OR updated_at < :after_time OR (updated_at = :after_time AND id > :after_id))` and order by `updated_at DESC, id ASC`. All cursor fields travel together, or all bind as NULL. Both queries fetch one extra row to detect continuation. Use the last returned row for the next cursor. Invalidate pagination after edits or changes to the search text. The DB worker uses a single read transaction for a meeting detail and its children.
