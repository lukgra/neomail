//! Cursor movement.

use super::Editor;

impl Editor {
    pub(super) fn moved(&mut self) {
        self.typing = false;
        self.want_x = None;
    }

    pub(super) fn left(&mut self) {
        if self.col > 0 {
            self.col -= 1;
        } else if self.row > 0 && self.multiline {
            self.row -= 1;
            self.col = self.line_len();
        }
        self.moved();
    }

    pub(super) fn right(&mut self) {
        if self.col < self.line_len() {
            self.col += 1;
        } else if self.row + 1 < self.lines.len() && self.multiline {
            self.row += 1;
            self.col = 0;
        }
        self.moved();
    }

    pub(super) fn word_left(&mut self) {
        if self.col == 0 {
            return self.left();
        }
        self.col = self.word_start_before();
        self.moved();
    }

    pub(super) fn word_right(&mut self) {
        if self.col >= self.line_len() {
            return self.right();
        }
        self.col = self.word_end_after();
        self.moved();
    }

    pub(super) fn vertical(&mut self, delta: isize) {
        if !self.multiline {
            return;
        }
        let visual_rows = self.visual();
        let (index, cursor_x) = self.cursor_visual(&visual_rows);
        let want = self.want_x.unwrap_or(cursor_x);
        let target = index as isize + delta;
        if target < 0 {
            self.col = 0;
            self.row = 0;
            self.want_x = None;
        } else if target as usize >= visual_rows.len() {
            self.row = self.lines.len() - 1;
            self.col = self.line_len();
            self.want_x = None;
        } else {
            let target_row = target as usize;
            self.row = visual_rows[target_row].0;
            self.col = self.col_for_x(&visual_rows, target_row, want);
            self.want_x = Some(want);
        }
        self.typing = false;
    }

    pub(super) fn home(&mut self) {
        if self.multiline {
            let visual_rows = self.visual();
            let (index, _) = self.cursor_visual(&visual_rows);
            self.col = visual_rows[index].1;
        } else {
            self.col = 0;
        }
        self.moved();
    }

    pub(super) fn end(&mut self) {
        if self.multiline {
            let visual_rows = self.visual();
            let (index, _) = self.cursor_visual(&visual_rows);
            self.col = Self::max_col(&visual_rows, index);
        } else {
            self.col = self.line_len();
        }
        self.moved();
    }
}
