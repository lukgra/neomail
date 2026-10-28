//! The add/edit account form, plus account management inside the app.
//!
//! `Wizard` is self-contained (it owns the channel its background checks report
//! on) so it can run inside `App` or on its own before the first account exists.

use anyhow::Context;
use futures::StreamExt;
use ratatui::crossterm::event::{
    Event as TermEvent, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
};
use ratatui::{DefaultTerminal, Frame};
use secrecy::SecretString;
use tokio::sync::mpsc;

use crate::account::setup::{self, AccountInput};
use crate::account::store::Accounts;
use crate::account::{Account, Preset, Security, Smtp, auth};
use crate::app::{App, Mode};
use crate::config::theme::Theme;
use crate::ui::editor::Editor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Preset,
    Name,
    Username,
    Password,
    Host,
    Port,
    Security,
    DisplayName,
    Email,
    SmtpHost,
    SmtpPort,
    SmtpSecurity,
    SaveToSent,
}

impl Row {
    const ADD: [Row; 13] = [
        Row::Preset,
        Row::Name,
        Row::Username,
        Row::Password,
        Row::Host,
        Row::Port,
        Row::Security,
        Row::DisplayName,
        Row::Email,
        Row::SmtpHost,
        Row::SmtpPort,
        Row::SmtpSecurity,
        Row::SaveToSent,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Row::Preset => "Provider",
            Row::Name => "Account name",
            Row::Username => "Username / email",
            Row::Password => "Password",
            Row::Host => "IMAP host",
            Row::Port => "IMAP port",
            Row::Security => "IMAP security",
            Row::DisplayName => "Your name",
            Row::Email => "Email address",
            Row::SmtpHost => "SMTP host",
            Row::SmtpPort => "SMTP port",
            Row::SmtpSecurity => "SMTP security",
            Row::SaveToSent => "Copy to Sent",
        }
    }

    /// Index into `Wizard::text` for rows that take typed text.
    pub fn text_index(self) -> Option<usize> {
        Some(match self {
            Row::Name => 0,
            Row::Username => 1,
            Row::Password => 2,
            Row::Host => 3,
            Row::Port => 4,
            Row::DisplayName => 5,
            Row::Email => 6,
            Row::SmtpHost => 7,
            Row::SmtpPort => 8,
            _ => return None,
        })
    }

    fn is_smtp(self) -> bool {
        matches!(
            self,
            Row::SmtpHost | Row::SmtpPort | Row::SmtpSecurity | Row::SaveToSent
        )
    }
}

const NAME: usize = 0;
const USERNAME: usize = 1;
const PASSWORD: usize = 2;
const HOST: usize = 3;
const PORT: usize = 4;
const DISPLAY_NAME: usize = 5;
const EMAIL: usize = 6;
const SMTP_HOST: usize = 7;
const SMTP_PORT: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Editing,
    /// Fetching the server certificate.
    Probing,
    /// Waiting for the user to approve this fingerprint.
    ConfirmCert(String),
    /// Testing the logins; the text says which one.
    Checking(String),
}

pub enum Outcome {
    Pending,
    Cancelled,
    Saved(Box<Account>),
}

enum Msg {
    Cert(u64, Result<String, String>),
    Progress(u64, String),
    Checked(u64, Result<SecretString, String>),
}

pub struct Wizard {
    /// Index of the account being edited; `None` when adding.
    pub editing: Option<usize>,
    existing: Option<Account>,
    taken: Vec<String>,
    pub preset: Preset,
    pub text: [Editor; 9],
    pub security: Security,
    pub smtp_security: Security,
    pub save_to_sent: bool,
    pub focus: usize,
    pub stage: Stage,
    pub error: Option<String>,
    /// Set once the SMTP fields were changed by hand, so they stop following the IMAP ones.
    smtp_touched: bool,
    pinned: Option<String>,
    draft: Option<Account>,
    password: Option<SecretString>,
    /// Whether a password was typed (otherwise the stored one is reused and kept).
    password_typed: bool,
    job: u64,
    tx: mpsc::UnboundedSender<Msg>,
    rx: mpsc::UnboundedReceiver<Msg>,
}

impl Wizard {
    fn blank(taken: Vec<String>) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Wizard {
            editing: None,
            existing: None,
            taken,
            preset: Preset::ALL[0],
            text: std::array::from_fn(|_| Editor::new(false)),
            security: Security::Tls,
            smtp_security: Security::Tls,
            save_to_sent: true,
            focus: 0,
            stage: Stage::Editing,
            error: None,
            smtp_touched: false,
            pinned: None,
            draft: None,
            password: None,
            password_typed: false,
            job: 0,
            tx,
            rx,
        }
    }

    /// A form for a new account; `taken` are the names already in use.
    pub fn add(taken: Vec<String>) -> Self {
        let mut w = Self::blank(taken);
        w.apply_preset();
        w
    }

    pub fn edit(index: usize, account: Account, taken: Vec<String>) -> Self {
        let mut w = Self::blank(taken);
        let smtp = account.outgoing();
        w.editing = Some(index);
        w.preset = if account.pinned_cert_sha256.is_some() {
            Preset::ProtonBridge
        } else {
            Preset::Generic
        };
        w.text[NAME].set_text(&account.name);
        w.text[USERNAME].set_text(&account.username);
        w.text[HOST].set_text(&account.host);
        w.text[PORT].set_text(&account.port.to_string());
        w.text[DISPLAY_NAME].set_text(account.display_name.as_deref().unwrap_or(""));
        w.text[EMAIL].set_text(account.email.as_deref().unwrap_or(""));
        w.text[SMTP_HOST].set_text(&smtp.host);
        w.text[SMTP_PORT].set_text(&smtp.port.to_string());
        w.security = account.security;
        w.smtp_security = smtp.security;
        w.save_to_sent = smtp.save_to_sent;
        w.smtp_touched = true;
        w.pinned = account.pinned_cert_sha256.clone();
        w.existing = Some(account);
        w.focus = 0;
        w
    }

    pub fn rows(&self) -> &'static [Row] {
        if self.editing.is_some() {
            &Row::ADD[1..]
        } else {
            &Row::ADD
        }
    }

    pub fn row(&self) -> Row {
        self.rows()[self.focus.min(self.rows().len() - 1)]
    }

    /// Editing the account name would orphan its keychain entry.
    pub fn is_locked(&self, row: Row) -> bool {
        row == Row::Name && self.editing.is_some()
    }

    pub fn title(&self) -> String {
        match &self.existing {
            Some(a) => format!("Edit account: {}", a.name),
            None => "Add account".into(),
        }
    }

    /// Fills the server fields from the chosen provider.
    fn apply_preset(&mut self) {
        let name = self.text[NAME].text();
        let is_default = name.is_empty() || Preset::ALL.iter().any(|p| p.default_name() == name);
        if is_default {
            self.text[NAME].set_text(self.preset.default_name());
        }
        if let Some((host, port, security)) = self.preset.server() {
            self.text[HOST].set_text(host);
            self.text[PORT].set_text(&port.to_string());
            self.security = security;
        }
        self.smtp_touched = false;
        self.sync_smtp();
    }

    /// While the SMTP fields are untouched they follow the IMAP ones.
    fn sync_smtp(&mut self) {
        if self.smtp_touched {
            return;
        }
        let smtp = self.preset.smtp().unwrap_or_else(|| {
            let port = self.text[PORT]
                .text()
                .trim()
                .parse()
                .unwrap_or_else(|_| self.security.default_imap_port());
            Smtp::guess(&Account {
                name: String::new(),
                host: self.text[HOST].text().trim().to_owned(),
                port,
                security: self.security,
                username: String::new(),
                pinned_cert_sha256: None,
                display_name: None,
                email: None,
                smtp: None,
            })
        });
        self.text[SMTP_HOST].set_text(&smtp.host);
        self.text[SMTP_PORT].set_text(&smtp.port.to_string());
        self.smtp_security = smtp.security;
        self.save_to_sent = smtp.save_to_sent;
    }

    fn input(&self) -> AccountInput {
        let t = |i: usize| self.text[i].text();
        AccountInput {
            name: t(NAME),
            username: t(USERNAME),
            host: t(HOST),
            port: t(PORT),
            security: self.security,
            display_name: t(DISPLAY_NAME),
            email: t(EMAIL),
            smtp_host: t(SMTP_HOST),
            smtp_port: t(SMTP_PORT),
            smtp_security: self.smtp_security,
            save_to_sent: self.save_to_sent,
        }
    }

    pub fn paste(&mut self, text: &str) {
        let row = self.row();
        if self.stage == Stage::Editing
            && !self.is_locked(row)
            && let Some(i) = row.text_index()
        {
            let one_line = text.replace(['\r', '\n'], "");
            self.text[i].insert_str(&one_line);
            self.after_edit(row);
        }
    }

    fn after_edit(&mut self, row: Row) {
        if row.is_smtp() {
            self.smtp_touched = true;
        } else if matches!(row, Row::Host | Row::Port | Row::Security | Row::Preset) {
            self.sync_smtp();
        }
    }

    fn cycle(&mut self, forward: bool) {
        match self.row() {
            Row::Preset => {
                let all = Preset::ALL;
                let at = all.iter().position(|&p| p == self.preset).unwrap_or(0);
                let next = if forward {
                    (at + 1) % all.len()
                } else {
                    (at + all.len() - 1) % all.len()
                };
                self.preset = all[next];
                self.apply_preset();
            }
            Row::Security => {
                let old = self.security;
                self.security = old.toggled();
                if self.text[PORT].text().trim() == old.default_imap_port().to_string() {
                    self.text[PORT].set_text(&self.security.default_imap_port().to_string());
                }
                self.after_edit(Row::Security);
            }
            Row::SmtpSecurity => {
                let old = self.smtp_security;
                self.smtp_security = old.toggled();
                if self.text[SMTP_PORT].text().trim() == old.default_smtp_port().to_string() {
                    self.text[SMTP_PORT]
                        .set_text(&self.smtp_security.default_smtp_port().to_string());
                }
                self.smtp_touched = true;
            }
            Row::SaveToSent => {
                self.save_to_sent = !self.save_to_sent;
                self.smtp_touched = true;
            }
            _ => {}
        }
    }

    fn move_focus(&mut self, delta: isize) {
        let n = self.rows().len() as isize;
        self.focus = (self.focus as isize + delta).rem_euclid(n) as usize;
    }

    pub fn key(&mut self, k: KeyEvent) -> Outcome {
        match self.stage.clone() {
            Stage::Editing => self.key_editing(k),
            Stage::Probing | Stage::Checking(_) => {
                if k.code == KeyCode::Esc {
                    self.cancel_checks("cancelled");
                }
                Outcome::Pending
            }
            Stage::ConfirmCert(hex) => {
                if matches!(k.code, KeyCode::Char('y' | 'Y')) {
                    self.pinned = Some(hex);
                    self.run_checks();
                } else {
                    self.cancel_checks("certificate not trusted; nothing was saved");
                }
                Outcome::Pending
            }
        }
    }

    fn key_editing(&mut self, k: KeyEvent) -> Outcome {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Esc => return Outcome::Cancelled,
            KeyCode::Char('s') if ctrl => self.start(),
            KeyCode::Tab | KeyCode::Down => self.move_focus(1),
            KeyCode::BackTab | KeyCode::Up => self.move_focus(-1),
            KeyCode::Enter => {
                if self.focus + 1 == self.rows().len() {
                    self.start();
                } else {
                    self.move_focus(1);
                }
            }
            code => {
                let row = self.row();
                if let Some(i) = row.text_index() {
                    if !self.is_locked(row) {
                        self.text[i].input(k);
                        self.after_edit(row);
                    }
                } else {
                    match code {
                        KeyCode::Left => self.cycle(false),
                        KeyCode::Right | KeyCode::Char(' ') => self.cycle(true),
                        _ => {}
                    }
                }
            }
        }
        Outcome::Pending
    }

    fn cancel_checks(&mut self, why: &str) {
        self.job += 1;
        self.stage = Stage::Editing;
        self.error = Some(why.into());
    }

    /// Validates the form, then checks the certificate (Proton Bridge) and logins.
    fn start(&mut self) {
        self.error = None;
        let mut account = match setup::build(&self.input(), self.existing.as_ref(), &self.taken) {
            Ok(a) => a,
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                return;
            }
        };
        let typed = self.text[PASSWORD].text();
        self.password_typed = !typed.is_empty();
        self.password = if typed.is_empty() {
            if self.existing.is_none() {
                self.error = Some("password cannot be empty".into());
                return;
            }
            None
        } else {
            Some(setup::clean_password(self.preset, &typed))
        };
        if account.pinned_cert_sha256.is_none() {
            self.pinned = None;
        }
        let needs_pin = self.preset == Preset::ProtonBridge && account.pinned_cert_sha256.is_none();
        self.job += 1;
        if needs_pin {
            self.stage = Stage::Probing;
            let (tx, job) = (self.tx.clone(), self.job);
            let probe = account.clone();
            self.draft = Some(account);
            tokio::spawn(async move {
                let result = setup::probe_certificate(&probe)
                    .await
                    .map_err(|e| format!("{e:#}"));
                let _ = tx.send(Msg::Cert(job, result));
            });
        } else {
            account.pinned_cert_sha256 = self.pinned.clone().or(account.pinned_cert_sha256);
            self.draft = Some(account);
            self.run_checks();
        }
    }

    fn run_checks(&mut self) {
        let Some(mut account) = self.draft.take() else {
            return;
        };
        if self.pinned.is_some() {
            account.pinned_cert_sha256 = self.pinned.clone();
        }
        self.draft = Some(account.clone());
        self.stage = Stage::Checking("Testing IMAP login...".into());
        let (tx, job) = (self.tx.clone(), self.job);
        let typed = self.password.take();
        tokio::spawn(async move {
            let result = async {
                let password = match typed {
                    Some(p) => p,
                    None => {
                        let name = account.name.clone();
                        tokio::task::spawn_blocking(move || auth::get_password(&name))
                            .await?
                            .context("could not read the password from the system keychain")?
                    }
                };
                setup::check_imap(&account, &password).await?;
                let _ = tx.send(Msg::Progress(job, "Testing SMTP login...".into()));
                setup::check_smtp(&account, &password).await?;
                anyhow::Ok(password)
            }
            .await;
            let _ = tx.send(Msg::Checked(job, result.map_err(|e| format!("{e:#}"))));
        });
    }

    pub async fn next_msg(&mut self) -> MsgHandle {
        match self.rx.recv().await {
            Some(m) => MsgHandle(m),
            None => std::future::pending().await,
        }
    }

    pub fn on_msg(&mut self, msg: MsgHandle) -> Outcome {
        match msg.0 {
            Msg::Cert(job, _) | Msg::Progress(job, _) | Msg::Checked(job, _) if job != self.job => {
            }
            Msg::Cert(_, Ok(hex)) => self.stage = Stage::ConfirmCert(hex),
            Msg::Cert(_, Err(e)) => {
                self.stage = Stage::Editing;
                self.error = Some(e);
            }
            Msg::Progress(_, text) => self.stage = Stage::Checking(text),
            Msg::Checked(_, Err(e)) => {
                self.stage = Stage::Editing;
                self.error = Some(format!("{e} (nothing was saved)"));
            }
            Msg::Checked(_, Ok(password)) => match self.save(&password) {
                Ok(account) => return Outcome::Saved(Box::new(account)),
                Err(e) => {
                    self.stage = Stage::Editing;
                    self.error = Some(format!("{e:#}"));
                }
            },
        }
        Outcome::Pending
    }

    /// Stores the password in the keychain and the account in `accounts.toml`.
    fn save(&mut self, password: &SecretString) -> anyhow::Result<Account> {
        let account = self.draft.clone().context("nothing to save")?;
        if self.password_typed {
            auth::set_password(&account.name, password)
                .context("could not store the password in the system keychain")?;
        }
        let mut store = Accounts::load()?;
        match store.accounts.iter_mut().find(|a| a.name == account.name) {
            Some(slot) => *slot = account.clone(),
            None => store.add(account.clone())?,
        }
        store.save()?;
        Ok(account)
    }
}

/// Opaque wrapper so the message type can stay private.
pub struct MsgHandle(Msg);

impl App {
    pub(super) fn key_accounts(&mut self, code: KeyCode) {
        let names: Vec<String> = self.accounts.iter().map(|a| a.name.clone()).collect();
        let selected = self.popup.selected().unwrap_or(self.active);
        match code {
            KeyCode::Esc | KeyCode::Char('q') => self.mode = Mode::List,
            KeyCode::Down | KeyCode::Char('j') => self.popup.select_next(),
            KeyCode::Up | KeyCode::Char('k') => self.popup.select_previous(),
            KeyCode::Enter => self.switch_account(selected),
            KeyCode::Char('a') => {
                self.wizard = Some(Wizard::add(names));
                self.mode = Mode::AccountForm;
            }
            KeyCode::Char('e') => {
                if let Some(account) = self.accounts.get(selected).cloned() {
                    self.wizard = Some(Wizard::edit(selected, account, names));
                    self.mode = Mode::AccountForm;
                }
            }
            KeyCode::Char('d') => {
                if self.accounts.len() <= 1 {
                    self.status = "can't remove the only account; add another first".into();
                } else {
                    self.pending_remove = Some(selected);
                    self.mode = Mode::ConfirmRemove;
                }
            }
            KeyCode::Char('*') => self.set_default(selected),
            _ => {}
        }
    }

    pub(super) fn key_wizard(&mut self, k: KeyEvent) {
        let Some(w) = &mut self.wizard else {
            self.mode = Mode::Accounts;
            return;
        };
        let outcome = w.key(k);
        self.finish_wizard(outcome);
    }

    pub(super) fn on_wizard_msg(&mut self, msg: MsgHandle) {
        let Some(w) = &mut self.wizard else { return };
        let outcome = w.on_msg(msg);
        self.finish_wizard(outcome);
    }

    pub(super) fn finish_wizard(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Pending => {}
            Outcome::Cancelled => {
                self.wizard = None;
                self.mode = Mode::Accounts;
            }
            Outcome::Saved(account) => {
                let account = *account;
                let editing = self.wizard.take().and_then(|w| w.editing);
                let name = account.name.clone();
                if self.default_account.is_none() {
                    self.default_account = Some(name.clone());
                }
                match editing {
                    Some(i) if i < self.accounts.len() => {
                        self.accounts[i] = account;
                        self.status = format!("saved '{name}'");
                        self.mode = Mode::Accounts;
                        if i == self.active {
                            self.reconnect();
                        }
                    }
                    _ => {
                        self.accounts.push(account);
                        let idx = self.accounts.len() - 1;
                        self.switch_account(idx);
                        self.status = format!("added '{name}'");
                    }
                }
            }
        }
    }

    pub(super) fn key_confirm_remove(&mut self, k: KeyEvent) {
        let target = self.pending_remove.take();
        self.mode = Mode::Accounts;
        if matches!(k.code, KeyCode::Char('y' | 'Y') | KeyCode::Enter)
            && let Some(i) = target
        {
            self.remove_account(i);
        }
    }

    fn remove_account(&mut self, index: usize) {
        let Some(name) = self.accounts.get(index).map(|a| a.name.clone()) else {
            return;
        };
        let result = Accounts::load().and_then(|mut store| {
            store.remove(&name)?;
            store.save()?;
            Ok(store.default)
        });
        let default = match result {
            Ok(d) => d,
            Err(e) => {
                self.status = format!("could not remove '{name}': {e:#}");
                return;
            }
        };
        let keychain = auth::delete_password(&name);
        self.accounts.remove(index);
        self.default_account = default;
        self.status = match keychain {
            Ok(()) => format!("removed '{name}'"),
            Err(e) => format!("removed '{name}', but its keychain entry remains: {e}"),
        };
        let was_active = index == self.active;
        if index < self.active {
            self.active -= 1;
        }
        self.popup
            .select(Some(self.active.min(self.accounts.len().saturating_sub(1))));
        if was_active {
            self.active = 0;
            self.reconnect();
            self.mode = Mode::Accounts;
        }
    }

    fn set_default(&mut self, index: usize) {
        let Some(name) = self.accounts.get(index).map(|a| a.name.clone()) else {
            return;
        };
        let saved = Accounts::load().and_then(|mut store| {
            store.default = Some(name.clone());
            store.save()
        });
        match saved {
            Ok(()) => {
                self.status = format!("'{name}' will open on start");
                self.default_account = Some(name);
            }
            Err(e) => self.status = format!("could not save: {e:#}"),
        }
    }

    pub(super) fn handle_wizard_paste(&mut self, text: &str) {
        if self.mode == Mode::AccountForm
            && let Some(w) = &mut self.wizard
        {
            w.paste(text);
        }
    }
}

/// Runs the form on its own, for the very first account. Returns whether one was saved.
pub async fn onboarding(term: &mut DefaultTerminal, theme: &Theme) -> anyhow::Result<bool> {
    let mut wizard = Wizard::add(Vec::new());
    let mut input = EventStream::new();
    loop {
        term.draw(|f: &mut Frame| {
            crate::ui::accounts::draw_form(f, &mut wizard, theme, f.area());
        })?;
        let outcome = tokio::select! {
            msg = wizard.next_msg() => wizard.on_msg(msg),
            ev = input.next() => match ev {
                Some(Ok(TermEvent::Key(k))) if k.kind == KeyEventKind::Press => wizard.key(k),
                Some(Ok(TermEvent::Paste(text))) => { wizard.paste(&text); Outcome::Pending }
                Some(Ok(_)) => Outcome::Pending,
                Some(Err(e)) => return Err(e.into()),
                None => Outcome::Cancelled,
            },
        };
        match outcome {
            Outcome::Pending => {}
            Outcome::Cancelled => return Ok(false),
            Outcome::Saved(_) => return Ok(true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(w: &mut Wizard, code: KeyCode) {
        w.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn type_text(w: &mut Wizard, text: &str) {
        for c in text.chars() {
            press(w, KeyCode::Char(c));
        }
    }

    #[test]
    fn provider_fills_in_the_servers() {
        let mut w = Wizard::add(vec![]);
        assert_eq!(w.preset, Preset::Gmail);
        assert_eq!(w.text[HOST].text(), "imap.gmail.com");
        assert_eq!(w.text[SMTP_HOST].text(), "smtp.gmail.com");
        assert_eq!(w.text[NAME].text(), "gmail");

        press(&mut w, KeyCode::Right);
        assert_eq!(w.preset, Preset::ProtonBridge);
        assert_eq!(w.text[HOST].text(), "127.0.0.1");
        assert_eq!(w.text[PORT].text(), "1143");
        assert_eq!(w.security, Security::Starttls);
        assert_eq!(w.text[SMTP_PORT].text(), "1025");
        assert_eq!(w.text[NAME].text(), "proton");
    }

    #[test]
    fn smtp_follows_imap_until_edited() {
        let mut w = Wizard::add(vec![]);
        w.preset = Preset::Generic;
        w.apply_preset();
        w.focus = 4; // IMAP host
        w.text[HOST].set_text("");
        type_text(&mut w, "imap.example.org");
        assert_eq!(w.text[SMTP_HOST].text(), "smtp.example.org");

        w.focus = 9; // SMTP host
        type_text(&mut w, "x");
        type_text(&mut w, "y");
        w.focus = 4;
        type_text(&mut w, "z");
        assert!(w.text[SMTP_HOST].text().ends_with("xy"));
    }

    #[test]
    fn toggling_security_moves_default_ports() {
        let mut w = Wizard::add(vec![]);
        w.preset = Preset::Generic;
        w.apply_preset();
        w.text[PORT].set_text("993");
        w.focus = 6; // IMAP security
        press(&mut w, KeyCode::Right);
        assert_eq!(w.security, Security::Starttls);
        assert_eq!(w.text[PORT].text(), "143");

        w.text[PORT].set_text("2143");
        press(&mut w, KeyCode::Right);
        assert_eq!(w.text[PORT].text(), "2143");
    }

    #[test]
    fn saving_needs_a_password_and_valid_fields() {
        let mut w = Wizard::add(vec![]);
        w.text[USERNAME].set_text("me@gmail.com");
        w.start();
        assert_eq!(w.error.as_deref(), Some("password cannot be empty"));
        assert_eq!(w.stage, Stage::Editing);

        w.text[PASSWORD].set_text("secret");
        w.text[PORT].set_text("nope");
        w.start();
        assert!(w.error.as_deref().unwrap().contains("IMAP port"));
    }

    #[test]
    fn duplicate_names_are_rejected() {
        let mut w = Wizard::add(vec!["gmail".into()]);
        w.text[USERNAME].set_text("me@gmail.com");
        w.text[PASSWORD].set_text("secret");
        w.start();
        assert!(w.error.as_deref().unwrap().contains("already exists"));
    }

    #[test]
    fn escape_cancels_and_the_name_is_locked_when_editing() {
        let mut w = Wizard::add(vec![]);
        assert!(matches!(
            w.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            Outcome::Cancelled
        ));

        let account = setup::build(
            &AccountInput {
                name: "work".into(),
                username: "me@example.org".into(),
                host: "imap.example.org".into(),
                port: "993".into(),
                security: Security::Tls,
                display_name: String::new(),
                email: String::new(),
                smtp_host: "smtp.example.org".into(),
                smtp_port: "465".into(),
                smtp_security: Security::Tls,
                save_to_sent: true,
            },
            None,
            &[],
        )
        .unwrap();
        let mut w = Wizard::edit(0, account, vec!["work".into()]);
        assert_eq!(w.row(), Row::Name);
        type_text(&mut w, "x");
        assert_eq!(w.text[NAME].text(), "work");
    }
}
