//! Single-line text editing state shared by the search box and dialog inputs.
//!
//! GPUI does not provide a ready-made text field, so the UI tracks the caret
//! and selection here and maps key events onto these operations. Keeping the
//! buffer logic pure lets it be unit tested without a window.

/// A caret motion requested by a key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Home,
    End,
}

/// The editable text, a character-indexed caret, and an optional selection
/// anchor. All indices are characters, not bytes, so multi-byte input keeps a
/// correct caret position.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEdit {
    text: String,
    cursor: usize,
    anchor: Option<usize>,
}

impl TextEdit {
    /// Start editing `text` with the caret at the end.
    #[cfg(test)]
    pub fn from_text(text: &str) -> Self {
        Self {
            text: text.to_string(),
            cursor: text.chars().count(),
            anchor: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replace the buffer, moving the caret to the end and clearing selection.
    pub fn set_text(&mut self, text: &str) {
        self.text.clear();
        self.text.push_str(text);
        self.cursor = text.chars().count();
        self.anchor = None;
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Place the caret at a character boundary, optionally preserving an anchor.
    pub fn set_cursor(&mut self, cursor: usize, extend: bool) {
        let cursor = cursor.min(self.char_len());
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor = cursor;
        if self.selection().is_none() {
            self.anchor = None;
        }
    }

    /// Convert a UTF-16 code-unit offset to a character boundary.
    pub fn char_index_for_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        for (index, character) in self.text.chars().enumerate() {
            if units >= offset {
                return index;
            }
            units += character.len_utf16();
            if units > offset {
                return index + 1;
            }
        }
        self.char_len()
    }

    /// Convert a character boundary to a UTF-16 code-unit offset.
    pub fn utf16_index(&self, char_index: usize) -> usize {
        self.text
            .chars()
            .take(char_index)
            .map(char::len_utf16)
            .sum()
    }

    /// Selection as an ordered `(start, end)` character range.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        if anchor == self.cursor {
            return None;
        }
        Some(if anchor < self.cursor {
            (anchor, self.cursor)
        } else {
            (self.cursor, anchor)
        })
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.char_len();
    }

    /// Select a character range, retaining its direction for shift-extension.
    pub fn set_selection(&mut self, start: usize, end: usize) {
        let len = self.char_len();
        let start = start.min(len);
        let end = end.min(len);
        self.cursor = end;
        self.anchor = (start != end).then_some(start);
    }

    /// Replace the selected range (or current caret) with text.
    pub fn replace_selection(&mut self, text: &str, capacity: usize) -> bool {
        self.insert(text, capacity)
    }

    /// Move the caret. With `extend`, drag the selection anchor along. Without
    /// it, a plain motion first collapses any selection to that edge.
    pub fn move_cursor(&mut self, motion: Motion, extend: bool) {
        if !extend {
            if let Some((start, end)) = self.selection() {
                self.cursor = match motion {
                    Motion::Left => start,
                    Motion::Right => end,
                    Motion::Home => 0,
                    Motion::End => self.char_len(),
                };
                self.anchor = None;
                return;
            }
            self.anchor = None;
        } else if self.anchor.is_none() {
            self.anchor = Some(self.cursor);
        }
        self.cursor = match motion {
            Motion::Left => self.cursor.saturating_sub(1),
            Motion::Right => (self.cursor + 1).min(self.char_len()),
            Motion::Home => 0,
            Motion::End => self.char_len(),
        };
        if self.selection().is_none() {
            self.anchor = None;
        }
    }

    /// Insert pasted or typed text, replacing the selection and respecting the
    /// character capacity. Returns whether the buffer changed.
    pub fn insert(&mut self, text: &str, capacity: usize) -> bool {
        let text = sanitize_paste(text);
        let mut changed = self.delete_selection();
        if text.is_empty() {
            return changed;
        }
        let available = capacity.saturating_sub(self.char_len());
        let to_insert: String = text.chars().take(available).collect();
        if to_insert.is_empty() {
            return changed;
        }
        let byte = self.byte_index(self.cursor);
        self.text.insert_str(byte, &to_insert);
        self.cursor += to_insert.chars().count();
        changed = true;
        changed
    }

    /// Remove the character before the caret, or the selected range.
    pub fn backspace(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let byte = self.byte_index(self.cursor - 1);
        self.text.remove(byte);
        self.cursor -= 1;
        true
    }

    /// Remove the character after the caret, or the selected range.
    pub fn delete(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor >= self.char_len() {
            return false;
        }
        let byte = self.byte_index(self.cursor);
        self.text.remove(byte);
        true
    }

    /// The selected text, if any, for copy/cut.
    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        let start = self.byte_index(start);
        let end = self.byte_index(end);
        Some(self.text[start..end].to_string())
    }

    /// Remove the selected range and clear the anchor.
    pub fn delete_selection(&mut self) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        let start_byte = self.byte_index(start);
        let end_byte = self.byte_index(end);
        self.text.replace_range(start_byte..end_byte, "");
        self.cursor = start;
        self.anchor = None;
        true
    }

    fn char_len(&self) -> usize {
        self.text.chars().count()
    }

    fn byte_index(&self, char_index: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_index)
            .map(|(byte, _)| byte)
            .unwrap_or(self.text.len())
    }
}

/// Collapse pasted line breaks so a single-line field cannot receive a
/// multi-line blob (a copied URL frequently ends with a newline).
pub fn sanitize_paste(text: &str) -> String {
    let trimmed = text.trim_end_matches(['\r', '\n']);
    let mut result = String::with_capacity(trimmed.len());
    let mut in_break = false;
    for character in trimmed.chars() {
        if character == '\r' || character == '\n' {
            if !in_break {
                result.push(' ');
                in_break = true;
            }
        } else {
            in_break = false;
            result.push(character);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_appends_and_moves_the_caret() {
        let mut edit = TextEdit::default();
        assert!(edit.insert("https://", 64));
        assert!(edit.insert("example.com", 64));
        assert_eq!(edit.text(), "https://example.com");
        assert_eq!(edit.cursor(), 19);
    }

    #[test]
    fn capacity_counts_characters_and_stops_inserting() {
        let mut edit = TextEdit::default();
        assert!(edit.insert("abcd", 3));
        assert_eq!(edit.text(), "abc");
        assert!(!edit.insert("d", 3));
        assert_eq!(edit.text(), "abc");
    }

    #[test]
    fn backspace_and_delete_respect_the_caret() {
        let mut edit = TextEdit::from_text("abc");
        edit.move_cursor(Motion::Left, false);
        assert!(edit.backspace());
        assert_eq!(edit.text(), "ac");
        assert_eq!(edit.cursor(), 1);

        assert!(edit.delete());
        assert_eq!(edit.text(), "a");
        assert!(!edit.delete());
    }

    #[test]
    fn insertion_replaces_the_selection() {
        let mut edit = TextEdit::from_text("https://old.example/file.zip");
        edit.select_all();
        assert_eq!(
            edit.selected_text().as_deref(),
            Some("https://old.example/file.zip")
        );
        assert!(edit.insert("https://new.example/file.zip", 2048));
        assert_eq!(edit.text(), "https://new.example/file.zip");
        assert!(edit.selection().is_none());
    }

    #[test]
    fn shift_motion_extends_and_plain_motion_clears_selection() {
        let mut edit = TextEdit::from_text("abcd");
        edit.move_cursor(Motion::Home, false);
        edit.move_cursor(Motion::Right, true);
        edit.move_cursor(Motion::Right, true);
        assert_eq!(edit.selection(), Some((0, 2)));

        edit.move_cursor(Motion::End, false);
        assert_eq!(edit.selection(), None);
        assert_eq!(edit.cursor(), 4);
    }

    #[test]
    fn plain_motion_collapses_a_selection_to_its_edge() {
        let mut edit = TextEdit::from_text("abcd");
        edit.set_selection(1, 3);
        edit.move_cursor(Motion::Right, false);
        assert_eq!(edit.selection(), None);
        assert_eq!(edit.cursor(), 3);

        edit.set_selection(1, 3);
        edit.move_cursor(Motion::Left, false);
        assert_eq!(edit.selection(), None);
        assert_eq!(edit.cursor(), 1);
    }

    #[test]
    fn multi_byte_text_keeps_character_indices() {
        let mut edit = TextEdit::from_text("añb");
        edit.move_cursor(Motion::Left, false);
        assert!(edit.backspace());
        assert_eq!(edit.text(), "ab");
        assert_eq!(edit.cursor(), 1);
        assert!(edit.insert("ñ", 8));
        assert_eq!(edit.text(), "añb");
        assert_eq!(edit.cursor(), 2);
    }

    #[test]
    fn sanitize_paste_flattens_newlines_and_trims_the_tail() {
        assert_eq!(sanitize_paste("https://a/b\n"), "https://a/b");
        assert_eq!(sanitize_paste("  a\r\nb  "), "  a b  ");
        assert_eq!(sanitize_paste("a\n\nb"), "a b");
        assert_eq!(sanitize_paste(""), "");
    }

    #[test]
    fn utf16_offsets_round_trip_for_multibyte_text() {
        let edit = TextEdit::from_text("añ😀b");
        assert_eq!(edit.char_index_for_utf16(0), 0);
        assert_eq!(edit.char_index_for_utf16(2), 2);
        assert_eq!(edit.char_index_for_utf16(4), 3);
        assert_eq!(edit.utf16_index(3), 4);
        assert_eq!(edit.utf16_index(4), 5);
    }

    #[test]
    fn native_replace_handles_empty_text_and_selection() {
        let mut edit = TextEdit::from_text("abcd");
        edit.set_selection(1, 3);
        assert!(edit.replace_selection("", 10));
        assert_eq!(edit.text(), "ad");
        assert_eq!(edit.cursor(), 1);
    }

    #[test]
    fn deletion_of_a_selection_updates_both_ends() {
        let mut edit = TextEdit::from_text("abcdef");
        edit.move_cursor(Motion::Home, false);
        edit.move_cursor(Motion::Right, true);
        edit.move_cursor(Motion::Right, true);
        assert!(edit.delete());
        assert_eq!(edit.text(), "cdef");
        assert_eq!(edit.cursor(), 0);
    }
}
