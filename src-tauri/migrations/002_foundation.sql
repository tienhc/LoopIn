CREATE TABLE provider_settings (
    key TEXT NOT NULL PRIMARY KEY CHECK (key IN ('ai_provider', 'whisper_provider')),
    value TEXT NOT NULL CHECK (
        (key = 'ai_provider' AND value IN ('"custom"', '"openai"', '"groq"', '"gemini"'))
        OR (key = 'whisper_provider' AND value IN ('"openai"', '"groq"'))
    )
) STRICT;

INSERT INTO provider_settings (key, value)
VALUES ('ai_provider', '"custom"'), ('whisper_provider', '"openai"');

CREATE TABLE meeting_create_requests (
    meeting_id TEXT NOT NULL PRIMARY KEY REFERENCES meetings(id) ON DELETE CASCADE,
    title TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 256),
    spoken_language TEXT NOT NULL CHECK (spoken_language IN ('vi-VN', 'en-US', 'ja-JP'))
) STRICT;
