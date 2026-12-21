use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

pub fn sanitize_folder_name(title: &str) -> String {
    sanitize_component(title, 80)
}

pub fn sanitize_component(title: &str, max: usize) -> String {
    let cleaned: String = title
        .nfc()
        .map(|ch| {
            if ch.is_whitespace() {
                ' '
            } else if ch.is_control() || "<>:\"/\\|?*".contains(ch) {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut used = 0;
    let mut output: String = cleaned
        .graphemes(true)
        .take_while(|cluster| {
            used += cluster.encode_utf16().count();
            used <= max.saturating_sub(1)
        })
        .collect();
    output.truncate(output.trim_end_matches([' ', '.']).len());
    if output.is_empty() {
        return String::from("meeting");
    }
    let stem = output
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let numbered = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|number| {
            matches!(
                number,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        });
    if numbered
        || matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
    {
        output.insert(0, '_');
    }
    output
}

pub fn meeting_date(created_at: u64) -> String {
    chrono::DateTime::from_timestamp_millis(created_at as i64)
        .unwrap_or(chrono::DateTime::UNIX_EPOCH)
        .format("%Y-%m-%d")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_preserve_unicode_and_are_safe_windows_components() {
        assert_eq!(
            sanitize_folder_name("  Tie\u{302}\u{301}ng  Việt/会議? "),
            "Tiếng Việt_会議_"
        );
        assert_eq!(sanitize_folder_name("COM¹.txt"), "_COM¹.txt");
        let family = "👩‍👩‍👧‍👦";
        let truncated = sanitize_folder_name(&family.repeat(40));
        assert!(truncated.encode_utf16().count() <= 80);
        assert_eq!(truncated, family.repeat(truncated.graphemes(true).count()));
    }

    #[test]
    fn folder_names_replace_windows_punctuation_and_neutralize_traversal() {
        assert_eq!(sanitize_folder_name("\\/:*?\"<>|"), "_________");
        assert_eq!(sanitize_folder_name("../議事録"), ".._議事録");
        for title in ["", " \t\n\u{3000}", ".", ".."] {
            assert_eq!(sanitize_folder_name(title), "meeting");
        }
        let long = sanitize_folder_name(&"Họp会議".repeat(70));
        assert_eq!(long.encode_utf16().count(), 79);
        assert!(long.starts_with("Họp会議"));
    }

    #[test]
    fn windows_device_names_and_long_mixed_titles_are_safe() {
        for name in ["CON", "prn", "AUX", "NUL", "COM1", "LPT9"] {
            assert_eq!(
                sanitize_folder_name(&format!("{name}.txt. ")),
                format!("_{name}.txt")
            );
            assert_eq!(
                sanitize_folder_name(&format!("{name} . ")),
                format!("_{name}")
            );
        }
        let tail = " NUL. \\/:*?\"<>|";
        let mut title: String = "Tiếng 日本語 👩‍💻"
            .repeat(24)
            .chars()
            .take(250 - tail.chars().count())
            .collect();
        title.push_str(tail);
        assert_eq!(title.chars().count(), 250);
        let component = sanitize_folder_name(&title);
        assert!(component.starts_with("Tiếng 日本語 👩‍💻"));
        assert!(component.encode_utf16().count() <= 80);
        assert!(!component.ends_with(['.', ' ']));
    }
}
