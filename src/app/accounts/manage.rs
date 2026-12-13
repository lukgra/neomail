//! Account management inside the running app: the list, the form and removal.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{MsgHandle, Outcome, Wizard};
use crate::account::auth;
use crate::account::store::Accounts;
use crate::app::{App, Mode};

impl App {
    pub(in crate::app) fn key_accounts(&mut self, code: KeyCode) {
        let names: Vec<String> = self
            .accounts
            .list
            .iter()
            .map(|account| account.name.clone())
            .collect();
        let selected = self.reader.popup.selected().unwrap_or(self.accounts.active);
        match code {
            KeyCode::Esc | KeyCode::Char('q') => self.mode = Mode::List,
            KeyCode::Down | KeyCode::Char('j') => self.reader.popup.select_next(),
            KeyCode::Up | KeyCode::Char('k') => self.reader.popup.select_previous(),
            KeyCode::Enter => self.switch_account(selected),
            KeyCode::Char('a') => {
                self.accounts.wizard = Some(Wizard::add(names));
                self.mode = Mode::AccountForm;
            }
            KeyCode::Char('e') => {
                if let Some(account) = self.accounts.list.get(selected).cloned() {
                    self.accounts.wizard = Some(Wizard::edit(selected, account, names));
                    self.mode = Mode::AccountForm;
                }
            }
            KeyCode::Char('d') => {
                if self.accounts.list.len() <= 1 {
                    self.status = "can't remove the only account; add another first".into();
                } else {
                    self.accounts.pending_remove = Some(selected);
                    self.mode = Mode::ConfirmRemove;
                }
            }
            KeyCode::Char('*') => self.set_default(selected),
            _ => {}
        }
    }

    pub(in crate::app) fn key_wizard(&mut self, key_event: KeyEvent) {
        let Some(wizard) = &mut self.accounts.wizard else {
            self.mode = Mode::Accounts;
            return;
        };
        let outcome = wizard.key(key_event);
        self.finish_wizard(outcome);
    }

    pub(in crate::app) fn on_wizard_msg(&mut self, message: MsgHandle) {
        let Some(wizard) = &mut self.accounts.wizard else {
            return;
        };
        let outcome = wizard.on_msg(message);
        self.finish_wizard(outcome);
    }

    pub(in crate::app) fn finish_wizard(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Pending => {}
            Outcome::Cancelled => {
                self.accounts.wizard = None;
                self.mode = Mode::Accounts;
            }
            Outcome::Saved(account) => {
                let account = *account;
                let editing = self
                    .accounts
                    .wizard
                    .take()
                    .and_then(|wizard| wizard.editing);
                let name = account.name.clone();
                if self.accounts.default.is_none() {
                    self.accounts.default = Some(name.clone());
                }
                match editing {
                    Some(index) if index < self.accounts.list.len() => {
                        self.accounts.list[index] = account;
                        self.status = format!("saved '{name}'");
                        self.mode = Mode::Accounts;
                        if index == self.accounts.active {
                            self.reconnect();
                        }
                    }
                    _ => {
                        self.accounts.list.push(account);
                        let index = self.accounts.list.len() - 1;
                        self.switch_account(index);
                        self.status = format!("added '{name}'");
                    }
                }
            }
        }
    }

    pub(in crate::app) fn key_confirm_remove(&mut self, key_event: KeyEvent) {
        let target = self.accounts.pending_remove.take();
        self.mode = Mode::Accounts;
        if matches!(key_event.code, KeyCode::Char('y' | 'Y') | KeyCode::Enter)
            && let Some(index) = target
        {
            self.remove_account(index);
        }
    }

    fn remove_account(&mut self, index: usize) {
        let Some(name) = self
            .accounts
            .list
            .get(index)
            .map(|account| account.name.clone())
        else {
            return;
        };
        let result = Accounts::load().and_then(|mut store| {
            store.remove(&name)?;
            store.save()?;
            Ok(store.default)
        });
        let default = match result {
            Ok(default_name) => default_name,
            Err(error) => {
                self.status = format!("could not remove '{name}': {error:#}");
                return;
            }
        };
        let keychain = auth::delete_password(&name);
        self.accounts.list.remove(index);
        self.accounts.default = default;
        self.status = match keychain {
            Ok(()) => format!("removed '{name}'"),
            Err(error) => format!("removed '{name}', but its keychain entry remains: {error}"),
        };
        let was_active = index == self.accounts.active;
        if index < self.accounts.active {
            self.accounts.active -= 1;
        }
        self.reader.popup.select(Some(
            self.accounts
                .active
                .min(self.accounts.list.len().saturating_sub(1)),
        ));
        if was_active {
            self.accounts.active = 0;
            self.reconnect();
            self.mode = Mode::Accounts;
        }
    }

    fn set_default(&mut self, index: usize) {
        let Some(name) = self
            .accounts
            .list
            .get(index)
            .map(|account| account.name.clone())
        else {
            return;
        };
        let saved = Accounts::load().and_then(|mut store| {
            store.default = Some(name.clone());
            store.save()
        });
        match saved {
            Ok(()) => {
                self.status = format!("'{name}' will open on start");
                self.accounts.default = Some(name);
            }
            Err(error) => self.status = format!("could not save: {error:#}"),
        }
    }

    pub(in crate::app) fn handle_wizard_paste(&mut self, text: &str) {
        if self.mode == Mode::AccountForm
            && let Some(wizard) = &mut self.accounts.wizard
        {
            wizard.paste(text);
        }
    }
}
