//! A small text editor widget with soft wrapping, used by the compose screen.
//!
//! The document is a list of logical lines; wrapping only exists in the view, so
//! the text you get back has no line breaks you didn't type.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_width::UnicodeWidthChar;

const TAB: &str = "    ";
const PAGE: usize = 10;
const UNDO_LIMIT: usize = 200;

pub struct Editor {
    lines: Vec<String>,
    row: usize,
    /// Cursor column as a character index into the current line.
    col: usize,
    multiline: bool,
    /// Visual column the cursor tries to keep while moving up and down.
    want_x: Option<usize>,
    /// First visible visual line (multiline) or character (single line).
    scroll: usize,
    width: usize,
    undo: Vec<Snapshot>,
    /// Whether the previous edit was typing, so a run of letters is one undo step.
    typing: bool,
}

impl Editor {
    pub fn new(multiline: bool) -> Self {
        Self {
            lines: vec![String::new()],
            row: 0,
            col: 0,
            multiline,
            want_x: None,
            scroll: 0,
            width: 80,
            undo: Vec::new(),
            typing: false,
        }
    }

    /// Replaces the content and puts the cursor at the end.
    pub fn with_text(mut self, text: &str) -> Self {
        self.lines = text
            .replace('\r', "")
            .split('\n')
            .map(str::to_owned)
            .collect();
        if !self.multiline {
            self.lines = vec![self.lines.join(" ")];
        }
        self.row = self.lines.len() - 1;
        self.col = self.lines[self.row].chars().count();
        self
    }

    /// Replaces the content of a single-line editor, cursor at the end.
    pub fn set_text(&mut self, text: &str) {
        self.checkpoint(false);
        let line: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        self.col = line.chars().count();
        self.row = 0;
        self.lines = vec![line];
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn is_blank(&self) -> bool {
        self.lines.iter().all(|l| l.trim().is_empty())
    }

    fn line_chars(&self) -> Vec<char> {
        self.lines[self.row].chars().collect()
    }

    fn line_len(&self) -> usize {
        self.lines[self.row].chars().count()
    }

    // ---- layout ----

    fn visual(&self) -> Vec<(usize, usize, usize)> {
        let width = if self.multiline {
            self.width
        } else {
            usize::MAX / 2
        };
        self.lines
            .iter()
            .enumerate()
            .flat_map(|(row, l)| {
                segments(l, width)
                    .into_iter()
                    .map(move |(s, e)| (row, s, e))
            })
            .collect()
    }

    /// Index of the visual line holding the cursor and the cursor's x within it.
    fn cursor_visual(&self, vis: &[(usize, usize, usize)]) -> (usize, usize) {
        let idx = vis
            .iter()
            .rposition(|&(r, s, _)| r == self.row && s <= self.col)
            .unwrap_or(0);
        let start = vis[idx].1;
        let chars = self.line_chars();
        (idx, text_width(&chars[start..self.col.min(chars.len())]))
    }

    /// Rightmost cursor column on a visual line: before the break, except on a line's last row.
    fn max_col(vis: &[(usize, usize, usize)], idx: usize) -> usize {
        let (row, start, end) = vis[idx];
        let last = vis.get(idx + 1).is_none_or(|n| n.0 != row);
        if last {
            end
        } else {
            end.saturating_sub(1).max(start)
        }
    }

    fn col_for_x(&self, vis: &[(usize, usize, usize)], idx: usize, x: usize) -> usize {
        let (row, start, _) = vis[idx];
        let chars: Vec<char> = self.lines[row].chars().collect();
        let max = Self::max_col(vis, idx);
        let mut col = start;
        let mut w = 0;
        while col < max {
            let cw = char_width(chars[col]);
            if w + cw > x {
                break;
            }
            w += cw;
            col += 1;
        }
        col
    }

    /// Lays the text out for `width` x `height` cells and keeps the cursor visible.
    pub fn view(&mut self, width: u16, height: u16) -> View {
        let (width, height) = (usize::from(width.max(1)), usize::from(height.max(1)));
        if !self.multiline {
            return self.view_single(width);
        }
        self.width = width;
        let vis = self.visual();
        let (idx, x) = self.cursor_visual(&vis);
        if idx < self.scroll {
            self.scroll = idx;
        } else if idx >= self.scroll + height {
            self.scroll = idx + 1 - height;
        }
        self.scroll = self.scroll.min(vis.len().saturating_sub(1));
        let lines = vis
            .iter()
            .skip(self.scroll)
            .take(height)
            .map(|&(r, s, e)| self.lines[r].chars().skip(s).take(e - s).collect())
            .collect();
        View {
            lines,
            cursor: (x.min(width - 1) as u16, (idx - self.scroll) as u16),
        }
    }

    fn view_single(&mut self, width: usize) -> View {
        let chars = self.line_chars();
        if self.col < self.scroll {
            self.scroll = self.col;
        }
        // Slide right until the cursor fits (keeping one cell free for it).
        while self.scroll < self.col && text_width(&chars[self.scroll..self.col]) >= width {
            self.scroll += 1;
        }
        let mut shown = String::new();
        let mut w = 0;
        for &c in &chars[self.scroll.min(chars.len())..] {
            if w + char_width(c) > width {
                break;
            }
            w += char_width(c);
            shown.push(c);
        }
        let x = text_width(&chars[self.scroll.min(self.col)..self.col]);
        View {
            lines: vec![shown],
            cursor: (x.min(width - 1) as u16, 0),
        }
    }

    // ---- editing ----

    fn checkpoint(&mut self, typing: bool) {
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
        if let Some(s) = self.undo.pop() {
            self.lines = s.lines;
            self.row = s.row;
            self.col = s.col;
            self.typing = false;
            self.want_x = None;
        }
    }

    pub fn insert_char(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        self.checkpoint(true);
        let i = byte_index(&self.lines[self.row], self.col);
        self.lines[self.row].insert(i, c);
        self.col += 1;
        if c == ' ' {
            self.typing = false;
        }
    }

    pub fn insert_str(&mut self, s: &str) {
        self.checkpoint(false);
        for c in s.replace("\r\n", "\n").chars() {
            match c {
                '\n' if self.multiline => self.split_line(),
                '\n' | '\t' => self.raw_insert(' '),
                c if c.is_control() => {}
                c => self.raw_insert(c),
            }
        }
    }

    fn raw_insert(&mut self, c: char) {
        let i = byte_index(&self.lines[self.row], self.col);
        self.lines[self.row].insert(i, c);
        self.col += 1;
    }

    fn split_line(&mut self) {
        let i = byte_index(&self.lines[self.row], self.col);
        let rest = self.lines[self.row].split_off(i);
        self.lines.insert(self.row + 1, rest);
        self.row += 1;
        self.col = 0;
    }

    fn newline(&mut self) {
        if self.multiline {
            self.checkpoint(false);
            self.split_line();
        }
    }

    fn remove_range(&mut self, from: usize, to: usize) {
        let line = &mut self.lines[self.row];
        let (a, b) = (byte_index(line, from), byte_index(line, to));
        line.replace_range(a..b, "");
        self.col = from;
    }

    fn join_with_next(&mut self) {
        if self.row + 1 < self.lines.len() {
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].push_str(&next);
        }
    }

    fn backspace(&mut self) {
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

    fn delete(&mut self) {
        if self.col < self.line_len() {
            self.checkpoint(false);
            self.remove_range(self.col, self.col + 1);
        } else if self.multiline && self.row + 1 < self.lines.len() {
            self.checkpoint(false);
            self.join_with_next();
        }
    }

    fn word_start_before(&self) -> usize {
        let chars = self.line_chars();
        let mut i = self.col;
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    fn word_end_after(&self) -> usize {
        let chars = self.line_chars();
        let mut i = self.col;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        i
    }

    fn delete_word_back(&mut self) {
        let start = self.word_start_before();
        if start < self.col {
            self.checkpoint(false);
            self.remove_range(start, self.col);
        } else {
            self.backspace();
        }
    }

    fn kill_to_end(&mut self) {
        if self.col < self.line_len() {
            self.checkpoint(false);
            self.remove_range(self.col, self.line_len());
        } else {
            self.delete();
        }
    }

    fn kill_to_start(&mut self) {
        if self.col > 0 {
            self.checkpoint(false);
            self.remove_range(0, self.col);
        }
    }

    // ---- movement ----

    fn moved(&mut self) {
        self.typing = false;
        self.want_x = None;
    }

    fn left(&mut self) {
        if self.col > 0 {
            self.col -= 1;
        } else if self.row > 0 && self.multiline {
            self.row -= 1;
            self.col = self.line_len();
        }
        self.moved();
    }

    fn right(&mut self) {
        if self.col < self.line_len() {
            self.col += 1;
        } else if self.row + 1 < self.lines.len() && self.multiline {
            self.row += 1;
            self.col = 0;
        }
        self.moved();
    }

    fn word_left(&mut self) {
        if self.col == 0 {
            return self.left();
        }
        self.col = self.word_start_before();
        self.moved();
    }

    fn word_right(&mut self) {
        if self.col >= self.line_len() {
            return self.right();
        }
        self.col = self.word_end_after();
        self.moved();
    }

    fn vertical(&mut self, delta: isize) {
        if !self.multiline {
            return;
        }
        let vis = self.visual();
        let (idx, x) = self.cursor_visual(&vis);
        let want = self.want_x.unwrap_or(x);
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
            let t = target as usize;
            self.row = vis[t].0;
            self.col = self.col_for_x(&vis, t, want);
            self.want_x = Some(want);
        }
        self.typing = false;
    }

    fn home(&mut self) {
        if self.multiline {
            let vis = self.visual();
            let (idx, _) = self.cursor_visual(&vis);
            self.col = vis[idx].1;
        } else {
            self.col = 0;
        }
        self.moved();
    }

    fn end(&mut self) {
        if self.multiline {
            let vis = self.visual();
            let (idx, _) = self.cursor_visual(&vis);
            self.col = Self::max_col(&vis, idx);
        } else {
            self.col = self.line_len();
        }
        self.moved();
    }

    pub fn input(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('a') if ctrl => self.home(),
            KeyCode::Char('e') if ctrl => self.end(),
            KeyCode::Char('b') if alt => self.word_left(),
            KeyCode::Char('f') if alt => self.word_right(),
            KeyCode::Char('b') if ctrl => self.left(),
            KeyCode::Char('f') if ctrl => self.right(),
            KeyCode::Char('p') if ctrl => self.vertical(-1),
            KeyCode::Char('n') if ctrl => self.vertical(1),
            KeyCode::Char('w') if ctrl => self.delete_word_back(),
            KeyCode::Char('k') if ctrl => self.kill_to_end(),
            KeyCode::Char('u') if ctrl => self.kill_to_start(),
            KeyCode::Char('d') if ctrl => self.delete(),
            KeyCode::Char('z') if ctrl => self.undo(),
            // Letters typed with Option/AltGr (e.g. Polish ą, ł) can arrive with modifier
            // flags set; Windows reports AltGr as Ctrl+Alt. ASCII with only Alt or Ctrl
            // stays a shortcut.
            KeyCode::Char(c) if (!ctrl && !alt) || (ctrl && alt) || !c.is_ascii() => {
                self.insert_char(c);
            }
            KeyCode::Left if ctrl || alt => self.word_left(),
            KeyCode::Right if ctrl || alt => self.word_right(),
            KeyCode::Left => self.left(),
            KeyCode::Right => self.right(),
            KeyCode::Up => self.vertical(-1),
            KeyCode::Down => self.vertical(1),
            KeyCode::PageUp => self.vertical(-(PAGE as isize)),
            KeyCode::PageDown => self.vertical(PAGE as isize),
            KeyCode::Home => self.home(),
            KeyCode::End => self.end(),
            KeyCode::Backspace if alt || ctrl => self.delete_word_back(),
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::Enter => self.newline(),
            KeyCode::Tab if self.multiline => self.insert_str(TAB),
            _ => {}
        }
    }
}

/// What to draw: the visible lines and where the cursor is inside the area.
pub struct View {
    pub lines: Vec<String>,
    pub cursor: (u16, u16),
}

#[derive(Clone)]
struct Snapshot {
    lines: Vec<String>,
    row: usize,
    col: usize,
}

fn char_width(c: char) -> usize {
    c.width().unwrap_or(0)
}

fn text_width(chars: &[char]) -> usize {
    chars.iter().map(|&c| char_width(c)).sum()
}

fn byte_index(line: &str, col: usize) -> usize {
    line.char_indices().nth(col).map_or(line.len(), |(i, _)| i)
}

/// Splits a line into display rows as character ranges, breaking after spaces.
fn segments(line: &str, width: usize) -> Vec<(usize, usize)> {
    let chars: Vec<char> = line.chars().collect();
    let width = width.max(2);
    let mut segs = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let (mut w, mut i, mut last_space) = (0, start, None);
        while i < chars.len() {
            let cw = char_width(chars[i]);
            if w + cw > width {
                break;
            }
            w += cw;
            if chars[i] == ' ' {
                last_space = Some(i);
            }
            i += 1;
        }
        if i >= chars.len() {
            segs.push((start, chars.len()));
            return segs;
        }
        let brk = match last_space {
            Some(s) if s + 1 > start => s + 1,
            _ if i == start => i + 1,
            _ => i,
        };
        segs.push((start, brk));
        start = brk;
    }
    if segs.is_empty() {
        segs.push((0, 0));
    }
    segs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn type_str(e: &mut Editor, s: &str) {
        for c in s.chars() {
            e.input(key(KeyCode::Char(c)));
        }
    }

    #[test]
    fn types_splits_and_joins_lines() {
        let mut e = Editor::new(true);
        type_str(&mut e, "ab");
        e.input(key(KeyCode::Enter));
        type_str(&mut e, "cd");
        assert_eq!(e.text(), "ab\ncd");
        e.input(key(KeyCode::Left));
        e.input(key(KeyCode::Left));
        e.input(key(KeyCode::Backspace));
        assert_eq!(e.text(), "abcd");
    }

    #[test]
    fn wraps_at_spaces_without_changing_text() {
        let mut e = Editor::new(true).with_text("hello big world");
        let v = e.view(8, 5);
        assert_eq!(v.lines, vec!["hello ", "big ", "world"]);
        assert_eq!(e.text(), "hello big world");
        assert_eq!(v.cursor, (5, 2));
    }

    #[test]
    fn moves_over_wrapped_lines_keeping_column() {
        let mut e = Editor::new(true).with_text("aaaa bbbb cccc");
        e.view(5, 5);
        for _ in 0..2 {
            e.input(key(KeyCode::Up));
        }
        assert_eq!((e.row, e.col), (0, 4));
        e.input(key(KeyCode::Down));
        let v = e.view(5, 5);
        assert_eq!(v.cursor.1, 1);
    }

    #[test]
    fn undo_groups_words() {
        let mut e = Editor::new(true);
        type_str(&mut e, "one two");
        e.undo();
        assert_eq!(e.text(), "one ");
        e.undo();
        assert_eq!(e.text(), "");
    }

    #[test]
    fn deletes_words_and_lines() {
        let mut e = Editor::new(true).with_text("one two three");
        e.input(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(e.text(), "one two ");
        e.input(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(e.text(), "");
    }

    #[test]
    fn single_line_ignores_enter_and_scrolls() {
        let mut e = Editor::new(false);
        type_str(&mut e, "abcdefghij");
        e.input(key(KeyCode::Enter));
        assert_eq!(e.text(), "abcdefghij");
        let v = e.view(5, 1);
        assert_eq!(v.lines.len(), 1);
        assert!(v.cursor.0 < 5);
    }

    #[test]
    fn handles_wide_and_accented_chars() {
        let mut e = Editor::new(true);
        type_str(&mut e, "zażółć 日本");
        e.input(key(KeyCode::Backspace));
        assert_eq!(e.text(), "zażółć 日");
    }

    #[test]
    fn accepts_letters_typed_with_option_or_altgr() {
        let mut e = Editor::new(false);
        e.input(KeyEvent::new(KeyCode::Char('ą'), KeyModifiers::ALT));
        e.input(KeyEvent::new(
            KeyCode::Char('ł'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ));
        e.input(KeyEvent::new(
            KeyCode::Char('@'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ));
        assert_eq!(e.text(), "ął@");
    }

    #[test]
    fn ascii_with_alt_or_ctrl_stays_a_shortcut() {
        let mut e = Editor::new(false).with_text("one two");
        e.input(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::ALT));
        e.input(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT));
        e.input(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
        assert_eq!(e.text(), "one two");
        e.input(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert_eq!(e.text(), "one ");
    }

    #[test]
    fn paste_inserts_newlines_when_multiline() {
        let mut e = Editor::new(true);
        e.insert_str("a\r\nb");
        assert_eq!(e.text(), "a\nb");
        let mut s = Editor::new(false);
        s.insert_str("a\nb");
        assert_eq!(s.text(), "a b");
    }
}
