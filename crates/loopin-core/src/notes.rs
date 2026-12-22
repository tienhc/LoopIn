use pulldown_cmark::{Event, Options, Parser, Tag};
use std::ops::Range;

fn parser_options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH
}

/// Source ranges of top-level Markdown blocks. Whitespace and all original
/// syntax between and around these ranges remain in the document.
pub fn blocks(source: &str) -> Vec<Range<usize>> {
    let mut blocks = Vec::<Range<usize>>::new();
    let mut depth = 0;
    let mut start = 0;
    for (event, range) in Parser::new_ext(source, parser_options()).into_offset_iter() {
        match event {
            Event::Start(_) => {
                if depth == 0 {
                    start = range.start;
                }
                depth += 1;
            }
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    blocks.push(start..range.end);
                }
            }
            _ if depth == 0 && !range.is_empty() => blocks.push(range),
            _ => {}
        }
    }
    // Some HTML events have touching/overlapping ranges. Keep a single
    // editable block when the parser associates them with the same bytes.
    let mut normalized = Vec::<Range<usize>>::new();
    for mut range in blocks {
        while range.end > range.start && source.as_bytes()[range.end - 1].is_ascii_whitespace() {
            range.end -= 1;
        }
        if range.is_empty() {
            continue;
        }
        if let Some(previous) = normalized.last_mut() {
            if range.start < previous.end {
                previous.end = previous.end.max(range.end);
                continue;
            }
        }
        normalized.push(range);
    }
    normalized
}

pub fn task_markers(source: &str) -> Vec<usize> {
    Parser::new_ext(source, parser_options())
        .into_offset_iter()
        .filter_map(|(event, range)| {
            matches!(event, Event::TaskListMarker(_)).then_some(range.start)
        })
        .collect()
}

pub fn set_task(source: &str, offset: usize, done: bool) -> Option<String> {
    if !task_markers(source).contains(&offset) {
        return None;
    }
    let end = offset.checked_add(3)?;
    let marker = source.get(offset..end)?;
    if !matches!(marker, "[ ]" | "[x]" | "[X]") {
        return None;
    }
    let mut updated = source.to_owned();
    updated.replace_range(offset..end, if done { "[x]" } else { "[ ]" });
    Some(updated)
}

pub fn parse_timestamp(value: &str) -> Option<u64> {
    if let Some(value) = value.strip_prefix("loopin-timestamp:") {
        return value.parse().ok();
    }
    let value = value
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(value);
    let parts = value
        .split(':')
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let seconds = match parts.as_slice() {
        [m, s] if *s < 60 => m.checked_mul(60)?.checked_add(*s)?,
        [h, m, s] if *m < 60 && *s < 60 => {
            h.checked_mul(3600)?.checked_add(m * 60)?.checked_add(*s)?
        }
        _ => return None,
    };
    seconds.checked_mul(1000)
}

/// The stored Markdown remains unchanged. The preview gets a local URI only
/// for timestamp tokens occurring in ordinary text (not links, images, HTML,
/// fenced code or inline code).
pub fn linked_preview(source: &str) -> String {
    let mut protected = Vec::new();
    for (event, range) in Parser::new_ext(source, parser_options()).into_offset_iter() {
        if matches!(
            event,
            Event::Start(Tag::CodeBlock(_) | Tag::Link { .. } | Tag::Image { .. } | Tag::HtmlBlock)
                | Event::Code(_)
                | Event::Html(_)
                | Event::InlineHtml(_)
        ) {
            protected.push(range);
        }
    }
    let mut result = String::with_capacity(source.len());
    let mut copied = 0;
    let mut scan = 0;
    let bytes = source.as_bytes();
    while let Some(relative) = source[scan..].find('[') {
        let start = scan + relative;
        scan = start + 1;
        let escapes = bytes[..start]
            .iter()
            .rev()
            .take_while(|&&byte| byte == b'\\')
            .count();
        if escapes % 2 == 1 || protected.iter().any(|range| range.contains(&start)) {
            continue;
        }
        let Some(relative_end) = source[scan..].find(']') else {
            break;
        };
        let end = scan + relative_end;
        // A timestamp is short, ASCII, and cannot span another bracket.
        if end - start > 24
            || !source[scan..end]
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b':')
        {
            continue;
        }
        if let Some(ms) = parse_timestamp(&source[start..=end]) {
            result.push_str(&source[copied..start]);
            result.push_str(&format!(
                "[\\[{}\\]](loopin-timestamp:{ms})",
                &source[scan..end]
            ));
            copied = end + 1;
            scan = copied;
        }
    }
    result.push_str(&source[copied..]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_original_unicode_and_markdown_block_boundaries() {
        let source = "# Tiếng Việt\n\n日本語 **重要**\n\n- [ ] task\n- [x] done\n\n```rust\nfn main() {}\n```\n";
        let actual = blocks(source);
        let text = actual
            .iter()
            .map(|range| &source[range.clone()])
            .collect::<Vec<_>>();
        assert_eq!(
            text,
            [
                "# Tiếng Việt",
                "日本語 **重要**",
                "- [ ] task\n- [x] done",
                "```rust\nfn main() {}\n```"
            ]
        );
        for range in actual {
            assert!(source.is_char_boundary(range.start) && source.is_char_boundary(range.end));
        }
    }

    #[test]
    fn links_plain_timestamps_without_changing_code_or_existing_links() {
        let notes = "At [01:23] and [01:02:03]. `[00:01]` [00:02](https://example.com) ![00:03](loopin-image:abc.png) \\[00:04]\n\n```\n[00:05]\n```";
        let expected = "At [\\[01:23\\]](loopin-timestamp:83000) and [\\[01:02:03\\]](loopin-timestamp:3723000). `[00:01]` [00:02](https://example.com) ![00:03](loopin-image:abc.png) \\[00:04]\n\n```\n[00:05]\n```";
        assert_eq!(linked_preview(notes), expected);
        assert!(parse_timestamp("18446744073709551615:59").is_none());
    }

    #[test]
    fn toggles_only_a_parsed_task_marker() {
        let original = "日本語\n\n- [ ] Việc cần làm\n\n`[ ]`";
        let markers = task_markers(original);
        assert_eq!(markers.len(), 1);
        assert_eq!(
            set_task(original, markers[0], true).unwrap(),
            "日本語\n\n- [x] Việc cần làm\n\n`[ ]`"
        );
        assert!(set_task(original, original.rfind("[ ]").unwrap(), true).is_none());
    }
}
