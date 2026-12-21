use crate::ipc::{ErrorKey, Ms, Result};
use chrono::NaiveDate;
use serde::Serialize;
use std::collections::HashSet;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
use uuid::{Uuid, Variant, Version};

pub fn id(value: &str) -> Result<()> {
    let valid = Uuid::parse_str(value).is_ok_and(|uuid| {
        uuid.get_version() == Some(Version::Random)
            && uuid.get_variant() == Variant::RFC4122
            && uuid.hyphenated().to_string() == value
    });
    if !valid {
        return Err(ErrorKey::InvalidInput.into());
    }
    Ok(())
}

pub fn ms(value: Ms) -> Result<()> {
    if value > 9_007_199_254_740_991 {
        return Err(ErrorKey::InvalidInput.into());
    }
    Ok(())
}

pub fn text_len(value: &str, min: usize, max: usize) -> Result<()> {
    if value.contains('\0') || !(min..=max).contains(&value.chars().take(max + 1).count()) {
        return Err(ErrorKey::InvalidInput.into());
    }
    Ok(())
}

pub fn optional_text(value: Option<&str>, max: usize) -> Result<()> {
    value.map_or(Ok(()), |value| text_len(value, 1, max))
}

pub fn notes(value: &str) -> Result<()> {
    if value.len() > 1024 * 1024 || value.contains('\0') {
        return Err(ErrorKey::InvalidInput.into());
    }
    Ok(())
}

pub fn date(value: Option<&str>) -> Result<()> {
    if let Some(value) = value {
        let valid = value.len() == 10
            && !value.starts_with("0000")
            && NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .is_ok_and(|date| date.format("%Y-%m-%d").to_string() == value);
        if !valid {
            return Err(ErrorKey::InvalidInput.into());
        }
    }
    Ok(())
}

pub fn normalize_tags(tags: Vec<String>) -> Result<Vec<String>> {
    if tags.len() > 32 {
        return Err(ErrorKey::InvalidInput.into());
    }
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for tag in tags {
        let trimmed = tag.trim();
        text_len(trimmed, 1, 64)?;
        if seen.insert(trimmed.nfc().collect::<String>()) {
            result.push(trimmed.to_owned());
        }
    }
    Ok(result)
}

pub fn normalize_search(value: &str) -> String {
    let collapsed = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut follows_latin = false;
    collapsed
        .nfkc()
        .flat_map(char::to_lowercase)
        .nfkd()
        .filter_map(|scalar| {
            if is_combining_mark(scalar) {
                return (!follows_latin).then_some(scalar);
            }
            let scalar = if scalar == 'đ' { 'd' } else { scalar };
            follows_latin = scalar.is_ascii_alphabetic();
            Some(scalar)
        })
        .nfc()
        .collect()
}

pub fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| ErrorKey::Internal.into())
}

pub fn enum_text(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(value)) => value,
        _ => unreachable!("wire unit enum must serialize as a string"),
    }
}
