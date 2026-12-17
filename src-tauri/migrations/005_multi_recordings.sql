CREATE TABLE meeting_recordings (
    id TEXT NOT NULL PRIMARY KEY CHECK (length(id) = 36),
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL CHECK (sort_order BETWEEN 0 AND 2147483647),
    recording_mode TEXT NOT NULL CHECK (recording_mode IN ('screen', 'wasapi', 'import')),
    media_path TEXT NOT NULL UNIQUE,
    media_mime TEXT NOT NULL CHECK (media_mime IN ('video/webm', 'audio/webm', 'audio/wav', 'audio/mpeg', 'audio/mp4')),
    duration_ms INTEGER NOT NULL CHECK (duration_ms BETWEEN 0 AND 9007199254740991),
    created_at INTEGER NOT NULL CHECK (created_at BETWEEN 0 AND 9007199254740991),
    drive_media_file_id TEXT UNIQUE,
    CHECK (
        (recording_mode = 'screen' AND media_mime = 'video/webm')
        OR (recording_mode = 'wasapi' AND media_mime = 'audio/wav')
        OR (recording_mode = 'import' AND media_mime LIKE 'audio/%')
    )
) STRICT;

CREATE INDEX meeting_recordings_order_idx
    ON meeting_recordings(meeting_id, sort_order ASC, created_at ASC, id ASC);

ALTER TABLE transcript_segments
    ADD COLUMN recording_id TEXT CHECK (recording_id IS NULL OR length(recording_id) = 36);

CREATE INDEX transcript_recording_idx
    ON transcript_segments(meeting_id, recording_id, start_ms, end_ms, id);

ALTER TABLE bookmarks
    ADD COLUMN recording_id TEXT CHECK (recording_id IS NULL OR length(recording_id) = 36);

INSERT INTO meeting_recordings (
    id, meeting_id, sort_order, recording_mode, media_path, media_mime,
    duration_ms, created_at, drive_media_file_id
)
SELECT
    CASE
        WHEN length(replace(replace(m.media_path, 'recordings/', ''), '.' || CASE m.media_mime
            WHEN 'video/webm' THEN 'webm'
            WHEN 'audio/webm' THEN 'webm'
            WHEN 'audio/wav' THEN 'wav'
            WHEN 'audio/mpeg' THEN 'mp3'
            WHEN 'audio/mp4' THEN 'm4a'
            ELSE '' END, '')) = 36
        THEN replace(replace(m.media_path, 'recordings/', ''), '.' || CASE m.media_mime
            WHEN 'video/webm' THEN 'webm'
            WHEN 'audio/webm' THEN 'webm'
            WHEN 'audio/wav' THEN 'wav'
            WHEN 'audio/mpeg' THEN 'mp3'
            WHEN 'audio/mp4' THEN 'm4a'
            ELSE '' END, '')
        ELSE lower(
            hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
            substr(hex(randomblob(2)), 2) || '-' ||
            substr('89ab', (abs(random()) % 4) + 1, 1) ||
            substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6))
        )
    END,
    m.id,
    0,
    m.recording_mode,
    m.media_path,
    m.media_mime,
    m.duration_ms,
    m.updated_at,
    m.drive_media_file_id
FROM meetings AS m
WHERE m.media_path IS NOT NULL
  AND m.media_mime IS NOT NULL
  AND m.recording_mode IN ('screen', 'wasapi', 'import');

UPDATE transcript_segments
SET recording_id = (
    SELECT mr.id FROM meeting_recordings AS mr
    WHERE mr.meeting_id = transcript_segments.meeting_id
    ORDER BY mr.sort_order ASC, mr.id ASC
    LIMIT 1
)
WHERE recording_id IS NULL
  AND EXISTS (
      SELECT 1 FROM meeting_recordings AS mr
      WHERE mr.meeting_id = transcript_segments.meeting_id
  );
