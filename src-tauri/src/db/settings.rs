use super::{parse_json, validation::*, Database};
use crate::ipc::*;
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{de::DeserializeOwned, Serialize};
use std::path::Path;

fn os_language() -> UiLanguage {
    let locale = sys_locale::get_locale()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match locale.split(['-', '_']).next() {
        Some("ja") => UiLanguage::Ja,
        Some("en") => UiLanguage::En,
        _ => UiLanguage::Vi,
    }
}

pub fn initialize(db: &Connection) -> Result<()> {
    for (key, value) in [
        ("theme", json(&Theme::Light)?),
        ("ui_language", json(&os_language())?),
        ("spoken_language", json(&SpokenLanguage::ViVn)?),
        ("whisper_language", json(&WhisperLanguage::Auto)?),
        ("summary_language", json(&SummaryLanguage::MatchUi)?),
        ("summary_endpoint", json(&Option::<SummaryEndpoint>::None)?),
        ("summary_model", json(&Option::<String>::None)?),
    ] {
        db.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO NOTHING",
            params![key, value],
        )?;
    }
    Ok(())
}

fn read<T: DeserializeOwned>(db: &Connection, table: &str, key: &str) -> Result<T> {
    Ok(db.query_row(
        &format!("SELECT value FROM {table} WHERE key = ?1"),
        [key],
        |row| parse_json(0, &row.get::<_, String>(0)?),
    )?)
}

fn endpoint(value: &Option<SummaryEndpoint>) -> Result<()> {
    if let Some(value) = value {
        text_len(&value.model, 1, 256)?;
        text_len(&value.base_url, 1, 2048)?;
        let url = tauri::Url::parse(&value.base_url).map_err(|_| ErrorKey::InvalidInput)?;
        if url.scheme() != "https"
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || value.base_url.contains(char::is_whitespace)
            || value.model.trim().is_empty()
        {
            return Err(ErrorKey::InvalidInput.into());
        }
    }
    Ok(())
}

fn write(db: &Connection, table: &str, key: &str, value: &impl Serialize) -> Result<()> {
    db.execute(
        &format!("UPDATE {table} SET value = ?1 WHERE key = ?2"),
        params![json(value)?, key],
    )?;
    Ok(())
}

impl Database {
    pub fn get_settings(db: &Connection) -> Result<Settings> {
        let summary_endpoint = read(db, "app_settings", "summary_endpoint")?;
        endpoint(&summary_endpoint).map_err(|_| ErrorKey::Database)?;
        Ok(Settings {
            theme: read(db, "app_settings", "theme")?,
            ui_language: read(db, "app_settings", "ui_language")?,
            spoken_language: read(db, "app_settings", "spoken_language")?,
            whisper_language: read(db, "app_settings", "whisper_language")?,
            summary_language: read(db, "app_settings", "summary_language")?,
            summary_endpoint,
            summary_model: read(db, "app_settings", "summary_model")?,
            ai_provider: read(db, "provider_settings", "ai_provider")?,
            whisper_provider: read(db, "provider_settings", "whisper_provider")?,
        })
    }

    pub fn set_setting(db: &mut Connection, _: &Path, input: SettingInput) -> Result<Settings> {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match input {
            SettingInput::Theme { value } => write(&tx, "app_settings", "theme", &value)?,
            SettingInput::UiLanguage { value } => {
                write(&tx, "app_settings", "ui_language", &value)?
            }
            SettingInput::SpokenLanguage { value } => {
                write(&tx, "app_settings", "spoken_language", &value)?
            }
            SettingInput::WhisperLanguage { value } => {
                write(&tx, "app_settings", "whisper_language", &value)?
            }
            SettingInput::SummaryLanguage { value } => {
                write(&tx, "app_settings", "summary_language", &value)?
            }
            SettingInput::SummaryEndpoint { value } => {
                endpoint(&value)?;
                write(&tx, "app_settings", "summary_endpoint", &value)?;
            }
            SettingInput::AiProvider { value } => {
                write(&tx, "provider_settings", "ai_provider", &value)?
            }
            SettingInput::SummaryModel { value } => {
                if let Some(model) = &value {
                    text_len(model, 1, 256)?;
                    if model.trim() != model || model.chars().any(char::is_control) {
                        return Err(ErrorKey::InvalidInput.into());
                    }
                }
                write(&tx, "app_settings", "summary_model", &value)?;
            }
            SettingInput::WhisperProvider { value } => {
                write(&tx, "provider_settings", "whisper_provider", &value)?
            }
        }
        let settings = Self::get_settings(&tx)?;
        tx.commit()?;
        Ok(settings)
    }
}
