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
        let vis = self.visual();
        let (idx, cursor_x) = self.cursor_visual(&vis);
        let want = self.want_x.unwrap_or(cursor_x);
        let target = idx as isize + delta;
        if target < 0 {
            self.col = 0;
            self.row = 0;
            self.want_x = None;
        } else if target as usize >= vis.len() {
            self.row = self.lines.len() - 1;
            self.col = self.line_len();
            self.want_x = None;
        } else {
            let target_row = target as usize;
            self.row = vis[target_row].0;
            self.col = self.col_for_x(&vis, target_row, want);
            self.want_x = Some(want);
        }
        self.typing = false;
    }

    pub(super) fn home(&mut self) {
        if self.multiline {
            let vis = self.visual();
            let (idx, _) = self.cursor_visual(&vis);
            self.col = vis[idx].1;
        } else {
            self.col = 0;
        }
        self.moved();
    }

    pub(super) fn end(&mut self) {
        if self.multiline {
            let vis = self.visual();
            let (idx, _) = self.cursor_visual(&vis);
            self.col = Self::max_col(&vis, idx);
        } else {
            self.col = self.line_len();
        }
        self.moved();
    }
}
