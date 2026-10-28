//! Key bindings, dispatched per mode.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Mode};
use crate::config::keys::{Action, Key, Step};
use crate::mail::compose::Kind;

/// Lines moved by page up/down in the reader.
const PAGE: u16 = 15;

impl App {
    pub fn handle_key(&mut self, k: KeyEvent) {
        if self.mode == Mode::Compose {
            return self.key_compose(k);
        }
        if matches!(self.mode, Mode::Folders | Mode::List | Mode::Read) && self.handle_leader(k) {
            return;
        }
        match self.mode {
            Mode::Compose => {}
            Mode::Search => self.key_search(k),
            Mode::ConfirmDelete => {
                self.finish_delete(matches!(k.code, KeyCode::Char('y') | KeyCode::Enter));
            }
            Mode::Folders => self.key_folders(k.code),
            Mode::List => self.key_list(k.code),
            Mode::Read => self.key_read(k),
            Mode::Links => self.key_links(k.code),
            Mode::Attachments => self.key_attachments(k.code),
            Mode::Image => self.key_image(k.code),
            Mode::Accounts => self.key_accounts(k.code),
        }
    }

    /// Leader menu handling; returns true when the key was consumed.
    fn handle_leader(&mut self, k: KeyEvent) -> bool {
        let key = Key::from(k);
        let Some(prefix) = self.which.clone() else {
            if key == self.keymap.leader {
                self.which = Some(Vec::new());
                return true;
            }
            return false;
        };
        if k.code == KeyCode::Esc {
            self.which = None;
            return true;
        }
        let mut seq = prefix;
        seq.push(key);
        match self.keymap.step(&seq) {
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

    fn key_search(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Enter => self.run_search(),
            KeyCode::Esc => self.cancel_search_input(),
            _ => {
                if let Some(e) = &mut self.search_input {
                    e.input(k);
                }
            }
        }
    }

    fn key_folders(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('A') => self.open_accounts(),
            c if is_down(c) => self.folder_state.select_next(),
            c if is_up(c) => self.folder_state.select_previous(),
            KeyCode::Tab | KeyCode::Char('l') | KeyCode::Right => self.mode = Mode::List,
            KeyCode::Enter => {
                if let Some(i) = self.folder_state.selected() {
                    self.open_folder(i);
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
            KeyCode::Esc if !self.selected.is_empty() => {
                self.selected.clear();
                self.status.clear();
            }
            KeyCode::Esc if self.search.is_some() => self.clear_search(),
            KeyCode::Tab | KeyCode::Char('h') | KeyCode::Left | KeyCode::Esc => {
                self.mode = Mode::Folders;
            }
            c if is_down(c) => {
                let at_end = self
                    .list
                    .selected()
                    .is_some_and(|i| i + 1 >= self.view.len());
                if at_end {
                    self.load_more();
                }
                self.list.select_next();
            }
            c if is_up(c) => self.list.select_previous(),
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

    fn key_read(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Char('d') if ctrl => self.scroll = self.scroll.saturating_add(PAGE),
            KeyCode::Char('u') if ctrl => self.scroll = self.scroll.saturating_sub(PAGE),
            KeyCode::Esc | KeyCode::Char('q') => self.close_mail(),
            c if is_down(c) => self.scroll = self.scroll.saturating_add(1),
            c if is_up(c) => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_add(PAGE),
            KeyCode::Char('b') | KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(PAGE),
            KeyCode::Char('g') => self.scroll = 0,
            // Clamped to the real maximum when drawn.
            KeyCode::Char('G') => self.scroll = u16::MAX,
            KeyCode::Char('l') => self.open_popup(Mode::Links, self.links().len()),
            KeyCode::Char('a') => {
                let n = self.mail.as_ref().map_or(0, |m| m.attachments.len());
                self.open_popup(Mode::Attachments, n);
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
            c if is_down(c) => self.popup.select_next(),
            c if is_up(c) => self.popup.select_previous(),
            KeyCode::Enter => self.open_selected_link(),
            _ => {}
        }
    }

    fn key_attachments(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc | KeyCode::Char('q') => self.mode = Mode::Read,
            c if is_down(c) => self.popup.select_next(),
            c if is_up(c) => self.popup.select_previous(),
            KeyCode::Enter => {
                if let Some(i) = self.popup.selected() {
                    self.save_attachment(i);
                }
                self.mode = Mode::Read;
            }
            KeyCode::Char('v') => {
                if let Some(i) = self.popup.selected() {
                    self.image_idx = i;
                    self.load_image(0);
                }
            }
            _ => {}
        }
    }

    fn key_accounts(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc | KeyCode::Char('q') => self.mode = Mode::List,
            c if is_down(c) => self.popup.select_next(),
            c if is_up(c) => self.popup.select_previous(),
            KeyCode::Enter => {
                let idx = self.popup.selected().unwrap_or(self.active);
                self.switch_account(idx);
            }
            _ => {}
        }
    }

    fn key_image(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.image = None;
                self.mode = Mode::Read;
            }
            KeyCode::Char('n') | KeyCode::Right => self.load_image(1),
            KeyCode::Char('p') | KeyCode::Left => self.load_image(-1),
            _ => {}
        }
    }
}

fn is_down(c: KeyCode) -> bool {
    matches!(c, KeyCode::Char('j') | KeyCode::Down)
}

fn is_up(c: KeyCode) -> bool {
    matches!(c, KeyCode::Char('k') | KeyCode::Up)
}
