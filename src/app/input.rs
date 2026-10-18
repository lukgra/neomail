//! Key bindings, dispatched per mode.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::app::{App, Mode};

/// Lines moved by page up/down in the reader.
const PAGE: u16 = 15;

impl App {
    pub fn handle_key(&mut self, k: KeyEvent) {
        match self.mode {
            Mode::Folders => self.key_folders(k.code),
            Mode::List => self.key_list(k.code),
            Mode::Read => self.key_read(k.code),
            Mode::Links => self.key_links(k.code),
            Mode::Attachments => self.key_attachments(k.code),
            Mode::Image => self.key_image(k.code),
            Mode::Accounts => self.key_accounts(k.code),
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
            KeyCode::Char('r') => self.refresh(),
            _ => {}
        }
    }

    fn key_list(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('A') => self.open_accounts(),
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
            KeyCode::Char('r') => self.refresh(),
            KeyCode::Char('s') => self.cycle_sort(),
            KeyCode::Char('S') => self.reverse_order(),
            KeyCode::Char('u') => self.toggle_unread_only(),
            KeyCode::Enter => self.open_selected_mail(),
            _ => {}
        }
    }

    fn key_read(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_mail(),
            c if is_down(c) => self.scroll = self.scroll.saturating_add(1),
            c if is_up(c) => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Char(' ') | KeyCode::PageDown => {
                self.scroll = self.scroll.saturating_add(PAGE)
            }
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
