//! A small text editor widget with soft wrapping, used by the compose screen.
//!
//! The document is a list of logical lines; wrapping only exists in the view, so
//! the text you get back has no line breaks you didn't type.

mod edit;
mod motion;
mod view;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use edit::Snapshot;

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
            .map(|character| {
                if character.is_control() {
                    ' '
                } else {
                    character
                }
            })
            .collect();
        self.col = line.chars().count();
        self.row = 0;
        self.lines = vec![line];
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn is_blank(&self) -> bool {
        self.lines.iter().all(|line| line.trim().is_empty())
    }

    fn line_chars(&self) -> Vec<char> {
        self.lines[self.row].chars().collect()
    }

    fn line_len(&self) -> usize {
        self.lines[self.row].chars().count()
    }

    // ---- layout ----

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
            KeyCode::Char(character)
                if (!ctrl && !alt) || (ctrl && alt) || !character.is_ascii() =>
            {
                self.insert_char(character);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn type_str(editor: &mut Editor, text: &str) {
        for character in text.chars() {
            editor.input(key(KeyCode::Char(character)));
        }
    }

    #[test]
    fn types_splits_and_joins_lines() {
        let mut editor = Editor::new(true);
        type_str(&mut editor, "ab");
        editor.input(key(KeyCode::Enter));
        type_str(&mut editor, "cd");
        assert_eq!(editor.text(), "ab\ncd");
        editor.input(key(KeyCode::Left));
        editor.input(key(KeyCode::Left));
        editor.input(key(KeyCode::Backspace));
        assert_eq!(editor.text(), "abcd");
    }

    #[test]
    fn wraps_at_spaces_without_changing_text() {
        let mut editor = Editor::new(true).with_text("hello big world");
        let visible = editor.view(8, 5);
        assert_eq!(visible.lines, vec!["hello ", "big ", "world"]);
        assert_eq!(editor.text(), "hello big world");
        assert_eq!(visible.cursor, (5, 2));
    }

    #[test]
    fn moves_over_wrapped_lines_keeping_column() {
        let mut editor = Editor::new(true).with_text("aaaa bbbb cccc");
        editor.view(5, 5);
        for _ in 0..2 {
            editor.input(key(KeyCode::Up));
        }
        assert_eq!((editor.row, editor.col), (0, 4));
        editor.input(key(KeyCode::Down));
        let visible = editor.view(5, 5);
        assert_eq!(visible.cursor.1, 1);
    }

    #[test]
    fn undo_groups_words() {
        let mut editor = Editor::new(true);
        type_str(&mut editor, "one two");
        editor.undo();
        assert_eq!(editor.text(), "one ");
        editor.undo();
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn deletes_words_and_lines() {
        let mut editor = Editor::new(true).with_text("one two three");
        editor.input(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(editor.text(), "one two ");
        editor.input(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn single_line_ignores_enter_and_scrolls() {
        let mut editor = Editor::new(false);
        type_str(&mut editor, "abcdefghij");
        editor.input(key(KeyCode::Enter));
        assert_eq!(editor.text(), "abcdefghij");
        let visible = editor.view(5, 1);
        assert_eq!(visible.lines.len(), 1);
        assert!(visible.cursor.0 < 5);
    }

    #[test]
    fn handles_wide_and_accented_chars() {
        let mut editor = Editor::new(true);
        type_str(&mut editor, "zażółć 日本");
        editor.input(key(KeyCode::Backspace));
        assert_eq!(editor.text(), "zażółć 日");
    }

    #[test]
    fn accepts_letters_typed_with_option_or_altgr() {
        let mut editor = Editor::new(false);
        editor.input(KeyEvent::new(KeyCode::Char('ą'), KeyModifiers::ALT));
        editor.input(KeyEvent::new(
            KeyCode::Char('ł'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ));
        editor.input(KeyEvent::new(
            KeyCode::Char('@'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ));
        assert_eq!(editor.text(), "ął@");
    }

    #[test]
    fn ascii_with_alt_or_ctrl_stays_a_shortcut() {
        let mut editor = Editor::new(false).with_text("one two");
        editor.input(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::ALT));
        editor.input(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT));
        editor.input(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
        assert_eq!(editor.text(), "one two");
        editor.input(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert_eq!(editor.text(), "one ");
    }

    #[test]
    fn paste_inserts_newlines_when_multiline() {
        let mut editor = Editor::new(true);
        editor.insert_str("a\r\nb");
        assert_eq!(editor.text(), "a\nb");
        let mut single_line = Editor::new(false);
        single_line.insert_str("a\nb");
        assert_eq!(single_line.text(), "a b");
    }
}
