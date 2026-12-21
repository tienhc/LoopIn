DROP TABLE IF EXISTS ai_daily_usage;
DROP TABLE IF EXISTS ai_daily_limits;

ALTER TABLE provider_settings RENAME TO provider_settings_repair_old;

CREATE TABLE provider_settings (
    key TEXT NOT NULL PRIMARY KEY CHECK (key IN ('ai_provider', 'whisper_provider')),
    value TEXT NOT NULL CHECK (
        (key = 'ai_provider' AND value IN ('"custom"', '"openai"', '"groq"', '"gemini"'))
        OR (key = 'whisper_provider' AND value IN ('"openai"', '"groq"', '"gemini"'))
    )
) STRICT;

INSERT INTO provider_settings (key, value)
SELECT key, value FROM provider_settings_repair_old;

DROP TABLE provider_settings_repair_old;
