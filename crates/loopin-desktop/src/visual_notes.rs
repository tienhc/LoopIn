use iced::widget::{markdown, text_editor};
use loopin_core::notes;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteMode {
    Visual,
    Markdown,
    Preview,
}

pub fn preview(source: &str) -> Vec<markdown::Item> {
    markdown::parse(&notes::linked_preview(source)).collect()
}

pub struct Block {
    pub range: Range<usize>,
    pub preview: Vec<markdown::Item>,
    pub tasks: Vec<usize>,
}

pub struct ActiveBlock {
    pub index: usize,
    pub content: text_editor::Content,
    prefix: String,
}

#[derive(Default)]
pub struct VisualNotes {
    pub blocks: Vec<Block>,
    pub active: Option<ActiveBlock>,
}

impl VisualNotes {
    pub fn rebuild(&mut self, source: &str) {
        self.blocks = notes::blocks(source)
            .into_iter()
            .map(|range| {
                let raw = &source[range.clone()];
                Block {
                    preview: preview(raw),
                    tasks: notes::task_markers(raw)
                        .into_iter()
                        .map(|offset| range.start + offset)
                        .collect(),
                    range,
                }
            })
            .collect();
        self.active = None;
    }

    pub fn begin(&mut self, source: &str, index: usize) {
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.index == index)
        {
            return;
        }
        // Capture the requested byte range before re-parsing. An edit can
        // split a previous block into several new ones.
        let Some(range) = self.blocks.get(index).map(|block| block.range.clone()) else {
            return;
        };
        self.rebuild(source);
        let Some(index) = self
            .blocks
            .iter()
            .position(|block| block.range.start == range.start)
        else {
            return;
        };
        let range = self.blocks[index].range.clone();
        self.active = Some(ActiveBlock {
            index,
            content: text_editor::Content::with_text(&source[range]),
            prefix: String::new(),
        });
    }

    pub fn add(&mut self, source: &str) {
        self.rebuild(source);
        let index = self.blocks.len();
        let prefix = if source.trim().is_empty() || source.ends_with("\n\n") {
            String::new()
        } else if source.ends_with('\n') {
            "\n".into()
        } else {
            "\n\n".into()
        };
        self.blocks.push(Block {
            range: source.len()..source.len(),
            preview: vec![],
            tasks: vec![],
        });
        self.active = Some(ActiveBlock {
            index,
            content: text_editor::Content::new(),
            prefix,
        });
    }

    pub fn edit(&mut self, source: &str, action: text_editor::Action) -> Option<String> {
        let active = self.active.as_mut()?;
        let is_edit = action.is_edit();
        active.content.perform(action);
        if !is_edit {
            return None;
        }
        let block = self.blocks.get_mut(active.index)?;
        let text = active.content.text();
        let previous = block.range.clone();
        let mut updated = source.to_owned();
        let prefix = std::mem::take(&mut active.prefix);
        let replacement = format!("{prefix}{text}");
        updated.replace_range(previous.clone(), &replacement);
        let old_len = previous.len();
        let new_len = replacement.len();
        block.range = previous.start + prefix.len()..previous.start + new_len;
        for following in &mut self.blocks[active.index + 1..] {
            following.range.start = following.range.start - old_len + new_len;
            following.range.end = following.range.end - old_len + new_len;
            for marker in &mut following.tasks {
                *marker = *marker - old_len + new_len;
            }
        }
        Some(updated)
    }

    pub fn remove(&mut self, source: &str, index: usize) -> Option<String> {
        let range = self.blocks.get(index)?.range.clone();
        let mut updated = source.to_owned();
        updated.replace_range(range, "");
        self.rebuild(&updated);
        Some(updated)
    }

    pub fn move_block(&mut self, source: &str, index: usize, up: bool) -> Option<String> {
        let other = if up {
            index.checked_sub(1)?
        } else {
            index.checked_add(1)?
        };
        let left = self.blocks.get(index.min(other))?.range.clone();
        let right = self.blocks.get(index.max(other))?.range.clone();
        let replacement = format!(
            "{}{}{}",
            &source[right.clone()],
            &source[left.end..right.start],
            &source[left.clone()]
        );
        let mut updated = source.to_owned();
        updated.replace_range(left.start..right.end, &replacement);
        self.rebuild(&updated);
        Some(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_edits_and_moves_keep_unedited_markdown() {
        let original = "# Tiếng Việt\n\n日本語\n\n- [ ] Việc";
        let mut notes = VisualNotes::default();
        notes.rebuild(original);
        let moved = notes.move_block(original, 1, true).unwrap();
        assert_eq!(moved, "日本語\n\n# Tiếng Việt\n\n- [ ] Việc");
        let removed = notes.remove(&moved, 1).unwrap();
        assert_eq!(removed, "日本語\n\n\n\n- [ ] Việc");
    }
}
