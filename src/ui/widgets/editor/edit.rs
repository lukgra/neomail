//! Text changes: typing, deleting, killing words and lines, and undo.

use super::view::byte_index;
use super::{Editor, UNDO_LIMIT};

#[derive(Clone)]
pub(super) struct Snapshot {
    lines: Vec<String>,
    row: usize,
    col: usize,
}

impl Editor {
    pub(super) fn checkpoint(&mut self, typing: bool) {
        if !(typing && self.typing) {
            self.undo.push(Snapshot {
                lines: self.lines.clone(),
                row: self.row,
                col: self.col,
            });
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.typing = typing;
        self.want_x = None;
    }

    pub fn undo(&mut self) {
        if let Some(snapshot) = self.undo.pop() {
            self.lines = snapshot.lines;
            self.row = snapshot.row;
            self.col = snapshot.col;
            self.typing = false;
            self.want_x = None;
        }
    }

    pub fn insert_char(&mut self, character: char) {
        if character.is_control() {
            return;
        }
        self.checkpoint(true);
        let byte_offset = byte_index(&self.lines[self.row], self.col);
        self.lines[self.row].insert(byte_offset, character);
        self.col += 1;
        if character == ' ' {
            self.typing = false;
        }
    }

    pub fn insert_str(&mut self, text: &str) {
        self.checkpoint(false);
        for character in text.replace("\r\n", "\n").chars() {
            match character {
                '\n' if self.multiline => self.split_line(),
                '\n' | '\t' => self.raw_insert(' '),
                character if character.is_control() => {}
                character => self.raw_insert(character),
            }
        }
    }

    pub(super) fn raw_insert(&mut self, character: char) {
        let byte_offset = byte_index(&self.lines[self.row], self.col);
        self.lines[self.row].insert(byte_offset, character);
        self.col += 1;
    }

    pub(super) fn split_line(&mut self) {
        let byte_offset = byte_index(&self.lines[self.row], self.col);
        let rest = self.lines[self.row].split_off(byte_offset);
        self.lines.insert(self.row + 1, rest);
        self.row += 1;
        self.col = 0;
    }

    pub(super) fn newline(&mut self) {
        if self.multiline {
            self.checkpoint(false);
            self.split_line();
        }
    }

    pub(super) fn remove_range(&mut self, from: usize, to: usize) {
        let line = &mut self.lines[self.row];
        let (start_byte, end_byte) = (byte_index(line, from), byte_index(line, to));
        line.replace_range(start_byte..end_byte, "");
        self.col = from;
    }

    pub(super) fn join_with_next(&mut self) {
        if self.row + 1 < self.lines.len() {
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].push_str(&next);
        }
    }

    pub(super) fn backspace(&mut self) {
        if self.col > 0 {
            self.checkpoint(false);
            self.remove_range(self.col - 1, self.col);
        } else if self.row > 0 && self.multiline {
            self.checkpoint(false);
            self.row -= 1;
            self.col = self.line_len();
            self.join_with_next();
        }
    }

    pub(super) fn delete(&mut self) {
        if self.col < self.line_len() {
            self.checkpoint(false);
            self.remove_range(self.col, self.col + 1);
        } else if self.multiline && self.row + 1 < self.lines.len() {
            self.checkpoint(false);
            self.join_with_next();
        }
    }

    pub(super) fn word_start_before(&self) -> usize {
        let chars = self.line_chars();
        let mut position = self.col;
        while position > 0 && chars[position - 1].is_whitespace() {
            position -= 1;
        }
        while position > 0 && !chars[position - 1].is_whitespace() {
            position -= 1;
        }
        position
    }

    pub(super) fn word_end_after(&self) -> usize {
        let chars = self.line_chars();
        let mut position = self.col;
        while position < chars.len() && chars[position].is_whitespace() {
            position += 1;
        }
        while position < chars.len() && !chars[position].is_whitespace() {
            position += 1;
        }
        position
    }

    pub(super) fn delete_word_back(&mut self) {
        let start = self.word_start_before();
        if start < self.col {
            self.checkpoint(false);
            self.remove_range(start, self.col);
        } else {
            self.backspace();
        }
    }

    pub(super) fn kill_to_end(&mut self) {
        if self.col < self.line_len() {
            self.checkpoint(false);
            self.remove_range(self.col, self.line_len());
        } else {
            self.delete();
        }
    }

    pub(super) fn kill_to_start(&mut self) {
        if self.col > 0 {
            self.checkpoint(false);
            self.remove_range(0, self.col);
        }
    }

    // ---- movement ----
}
