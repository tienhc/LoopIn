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
