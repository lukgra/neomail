//! Key bindings, dispatched per mode.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Mode};
use crate::config::keys::{Action, Key, Step};
use crate::mail::compose::Kind;

/// Lines moved by page up/down in the reader.
const PAGE: u16 = 15;

impl App {
    pub fn handle_key(&mut self, key_event: KeyEvent) {
        if self.mode == Mode::Compose {
            return self.key_compose(key_event);
        }
        if matches!(self.mode, Mode::Folders | Mode::List | Mode::Read)
            && self.handle_leader(key_event)
        {
            return;
        }
        match self.mode {
            Mode::Compose => {}
            Mode::Search => self.key_search(key_event),
            Mode::ConfirmDelete => {
                self.finish_delete(matches!(
                    key_event.code,
                    KeyCode::Char('y') | KeyCode::Enter
                ));
            }
            Mode::Folders => self.key_folders(key_event.code),
            Mode::List => self.key_list(key_event.code),
            Mode::Read => self.key_read(key_event),
            Mode::Links => self.key_links(key_event.code),
            Mode::Attachments => self.key_attachments(key_event.code),
            Mode::Image => self.key_image(key_event.code),
            Mode::Accounts => self.key_accounts(key_event.code),
            Mode::AccountForm => self.key_wizard(key_event),
            Mode::ConfirmRemove => self.key_confirm_remove(key_event),
        }
    }

    /// Leader menu handling; returns true when the key was consumed.
    fn handle_leader(&mut self, key_event: KeyEvent) -> bool {
        let key = Key::from(key_event);
        let Some(prefix) = self.which.clone() else {
            if key == self.settings.keymap.leader {
                self.which = Some(Vec::new());
                return true;
            }
            return false;
        };
        if key_event.code == KeyCode::Esc {
            self.which = None;
            return true;
        }
        let mut seq = prefix;
        seq.push(key);
        match self.settings.keymap.step(&seq) {
            Step::Run(action) => {
                self.which = None;
                self.run_action(action);
            }
            Step::Pending => self.which = Some(seq),
            Step::Unbound => {
                self.which = None;
                let shown: Vec<_> = seq.iter().map(Key::display).collect();
                self.status = format!("no binding for {}", shown.join(" "));
            }
        }
        true
    }

    fn run_action(&mut self, action: Action) {
        match action {
            Action::Compose => self.start_compose(Kind::New, None),
            Action::Reply => self.compose_from_selection(Kind::Reply),
            Action::ReplyAll => self.compose_from_selection(Kind::ReplyAll),
            Action::Forward => self.compose_from_selection(Kind::Forward),
            Action::Refresh => self.refresh(),
            Action::Accounts => self.open_accounts(),
            Action::Quit => self.quit = true,
            Action::Sort => self.cycle_sort(),
            Action::Reverse => self.reverse_order(),
            Action::Unread => self.toggle_unread_only(),
            Action::Delete => self.delete_message(),
            Action::ForceDelete => self.force_delete(),
            Action::Archive => self.archive_message(),
            Action::Spam => self.spam_message(),
            Action::ToggleRead => self.toggle_read(),
            Action::ToggleStar => self.toggle_star(),
            Action::Starred => self.toggle_starred_only(),
            Action::Search => self.open_search(),
        }
    }

    fn key_search(&mut self, key_event: KeyEvent) {
        match key_event.code {
            KeyCode::Enter => self.run_search(),
            KeyCode::Esc => self.cancel_search_input(),
            _ => {
                if let Some(editor) = &mut self.messages.search_input {
                    editor.input(key_event);
                }
            }
        }
    }

    fn key_folders(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('A') => self.open_accounts(),
            code if is_down(code) => self.folders.cursor.select_next(),
            code if is_up(code) => self.folders.cursor.select_previous(),
            KeyCode::Tab | KeyCode::Char('l') | KeyCode::Right => self.mode = Mode::List,
            KeyCode::Enter => {
                if let Some(index) = self.folders.cursor.selected() {
                    self.open_folder(index);
                }
            }
            KeyCode::F(5) => self.refresh(),
            _ => {}
        }
    }

    fn key_list(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('A') => self.open_accounts(),
            KeyCode::Esc if !self.messages.selected.is_empty() => {
                self.messages.selected.clear();
                self.status.clear();
            }
            KeyCode::Esc if self.messages.search.is_some() => self.clear_search(),
            KeyCode::Tab | KeyCode::Char('h') | KeyCode::Left | KeyCode::Esc => {
                self.mode = Mode::Folders;
            }
            code if is_down(code) => {
                let at_end = self
                    .messages
                    .cursor
                    .selected()
                    .is_some_and(|index| index + 1 >= self.messages.view.len());
                if at_end {
                    self.load_more();
                }
                self.messages.cursor.select_next();
            }
            code if is_up(code) => self.messages.cursor.select_previous(),
            KeyCode::F(5) => self.refresh(),
            KeyCode::Char('s') => self.cycle_sort(),
            KeyCode::Char('S') => self.reverse_order(),
            KeyCode::Char('u') => self.toggle_unread_only(),
            KeyCode::Char('x') => self.toggle_select(),
            KeyCode::Char('X') => self.select_all(),
            KeyCode::Char('/') => self.open_search(),
            KeyCode::Char('m') => self.toggle_read(),
            KeyCode::Char('*') => self.toggle_star(),
            KeyCode::Char('!') => self.spam_message(),
            KeyCode::Char('d') => self.delete_message(),
            KeyCode::Char('D') => self.force_delete(),
            KeyCode::Char('e') => self.archive_message(),
            KeyCode::Enter => self.open_selected_mail(),
            _ => {}
        }
    }

    fn key_read(&mut self, key_event: KeyEvent) {
        let ctrl = key_event.modifiers.contains(KeyModifiers::CONTROL);
        match key_event.code {
            KeyCode::Char('d') if ctrl => {
                self.reader.scroll = self.reader.scroll.saturating_add(PAGE);
            }
            KeyCode::Char('u') if ctrl => {
                self.reader.scroll = self.reader.scroll.saturating_sub(PAGE);
            }
            KeyCode::Esc | KeyCode::Char('q') => self.close_mail(),
            code if is_down(code) => self.reader.scroll = self.reader.scroll.saturating_add(1),
            code if is_up(code) => self.reader.scroll = self.reader.scroll.saturating_sub(1),
            KeyCode::PageDown => self.reader.scroll = self.reader.scroll.saturating_add(PAGE),
            KeyCode::Char('b') | KeyCode::PageUp => {
                self.reader.scroll = self.reader.scroll.saturating_sub(PAGE);
            }
            KeyCode::Char('g') => self.reader.scroll = 0,
            // Clamped to the real maximum when drawn.
            KeyCode::Char('G') => self.reader.scroll = u16::MAX,
            KeyCode::Char('l') => self.open_popup(Mode::Links, self.links().len()),
            KeyCode::Char('a') => {
                let count = self
                    .reader
                    .mail
                    .as_ref()
                    .map_or(0, |mail_item| mail_item.attachments.len());
                self.open_popup(Mode::Attachments, count);
            }
            KeyCode::Char('i') => self.load_image(0),
            KeyCode::Char('o') => self.open_in_browser(),
            KeyCode::Char('m') => self.toggle_read(),
            KeyCode::Char('*') => self.toggle_star(),
            KeyCode::Char('!') => self.spam_message(),
            KeyCode::Char('d') => self.delete_message(),
            KeyCode::Char('D') => self.force_delete(),
            KeyCode::Char('e') => self.archive_message(),
            _ => {}
        }
    }

    fn key_links(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc | KeyCode::Char('q') => self.mode = Mode::Read,
            code if is_down(code) => self.reader.popup.select_next(),
            code if is_up(code) => self.reader.popup.select_previous(),
            KeyCode::Enter => self.open_selected_link(),
            _ => {}
        }
    }

    fn key_attachments(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc | KeyCode::Char('q') => self.mode = Mode::Read,
            code if is_down(code) => self.reader.popup.select_next(),
            code if is_up(code) => self.reader.popup.select_previous(),
            KeyCode::Enter => {
                if let Some(index) = self.reader.popup.selected() {
                    self.save_attachment(index);
                }
                self.mode = Mode::Read;
            }
            KeyCode::Char('v') => {
                if let Some(index) = self.reader.popup.selected() {
                    self.reader.image_idx = index;
                    self.load_image(0);
                }
            }
            _ => {}
        }
    }

    fn key_image(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.reader.image = None;
                self.mode = Mode::Read;
            }
            KeyCode::Char('n') | KeyCode::Right => self.load_image(1),
            KeyCode::Char('p') | KeyCode::Left => self.load_image(-1),
            _ => {}
        }
    }
}

fn is_down(code: KeyCode) -> bool {
    matches!(code, KeyCode::Char('j') | KeyCode::Down)
}

fn is_up(code: KeyCode) -> bool {
    matches!(code, KeyCode::Char('k') | KeyCode::Up)
}
