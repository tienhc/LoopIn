ALTER TABLE app_settings RENAME TO app_settings_old;
CREATE TABLE app_settings (
    key TEXT NOT NULL PRIMARY KEY CHECK (key IN (
        'theme', 'ui_language', 'spoken_language', 'whisper_language',
        'summary_language', 'summary_endpoint', 'summary_model', 'drive_root_folder_id'
    )),
    value TEXT NOT NULL CHECK (json_valid(value))
) STRICT;
INSERT INTO app_settings SELECT * FROM app_settings_old;
DROP TABLE app_settings_old;
INSERT INTO app_settings (key, value)
SELECT 'drive_root_folder_id', json_quote(root_folder_id) FROM drive_account WHERE root_folder_id IS NOT NULL;
