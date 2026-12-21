ALTER TABLE provider_settings RENAME TO provider_settings_old;

CREATE TABLE provider_settings (
    key TEXT NOT NULL PRIMARY KEY CHECK (key IN ('ai_provider', 'whisper_provider')),
    value TEXT NOT NULL CHECK (
        (key = 'ai_provider' AND value IN ('"custom"', '"openai"', '"groq"', '"gemini"'))
        OR (key = 'whisper_provider' AND value IN ('"openai"', '"groq"', '"gemini"'))
    )
) STRICT;

INSERT INTO provider_settings (key, value)
SELECT key, value FROM provider_settings_old;

DROP TABLE provider_settings_old;

UPDATE provider_settings
SET value = '"gemini"'
WHERE key = 'ai_provider'
  AND value = '"custom"'
  AND NOT EXISTS (
      SELECT 1 FROM app_settings
      WHERE key = 'summary_endpoint' AND value != 'null'
  );
