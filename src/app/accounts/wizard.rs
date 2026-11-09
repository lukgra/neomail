//! The account form state machine and its background connection checks.

use anyhow::Context;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use secrecy::SecretString;
use tokio::sync::mpsc;

use super::row::{
    DISPLAY_NAME, EMAIL, HOST, NAME, PASSWORD, PORT, Row, SMTP_HOST, SMTP_PORT, USERNAME,
};
use crate::account::setup::{self, AccountInput};
use crate::account::store::Accounts;
use crate::account::{Account, Preset, Security, Smtp, auth};
use crate::ui::widgets::editor::Editor;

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
        let mut wizard = Self::blank(taken);
        wizard.apply_preset();
        wizard
    }

    pub fn edit(index: usize, account: Account, taken: Vec<String>) -> Self {
        let mut wizard = Self::blank(taken);
        let smtp = account.outgoing();
        wizard.editing = Some(index);
        wizard.preset = if account.pinned_cert_sha256.is_some() {
            Preset::ProtonBridge
        } else {
            Preset::Generic
        };
        wizard.text[NAME].set_text(&account.name);
        wizard.text[USERNAME].set_text(&account.username);
        wizard.text[HOST].set_text(&account.host);
        wizard.text[PORT].set_text(&account.port.to_string());
        wizard.text[DISPLAY_NAME].set_text(account.display_name.as_deref().unwrap_or(""));
        wizard.text[EMAIL].set_text(account.email.as_deref().unwrap_or(""));
        wizard.text[SMTP_HOST].set_text(&smtp.host);
        wizard.text[SMTP_PORT].set_text(&smtp.port.to_string());
        wizard.security = account.security;
        wizard.smtp_security = smtp.security;
        wizard.save_to_sent = smtp.save_to_sent;
        wizard.smtp_touched = true;
        wizard.pinned = account.pinned_cert_sha256.clone();
        wizard.existing = Some(account);
        wizard.focus = 0;
        wizard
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
            Some(account) => format!("Edit account: {}", account.name),
            None => "Add account".into(),
        }
    }

    /// Fills the server fields from the chosen provider.
    fn apply_preset(&mut self) {
        let name = self.text[NAME].text();
        let is_default = name.is_empty()
            || Preset::ALL
                .iter()
                .any(|preset| preset.default_name() == name);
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
        let field_text = |index: usize| self.text[index].text();
        AccountInput {
            name: field_text(NAME),
            username: field_text(USERNAME),
            host: field_text(HOST),
            port: field_text(PORT),
            security: self.security,
            display_name: field_text(DISPLAY_NAME),
            email: field_text(EMAIL),
            smtp_host: field_text(SMTP_HOST),
            smtp_port: field_text(SMTP_PORT),
            smtp_security: self.smtp_security,
            save_to_sent: self.save_to_sent,
        }
    }

    pub fn paste(&mut self, text: &str) {
        let row = self.row();
        if self.stage == Stage::Editing
            && !self.is_locked(row)
            && let Some(index) = row.text_index()
        {
            let one_line = text.replace(['\r', '\n'], "");
            self.text[index].insert_str(&one_line);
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
                let at = all
                    .iter()
                    .position(|&preset| preset == self.preset)
                    .unwrap_or(0);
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
        let count = self.rows().len() as isize;
        self.focus = (self.focus as isize + delta).rem_euclid(count) as usize;
    }

    pub fn key(&mut self, key_event: KeyEvent) -> Outcome {
        match self.stage.clone() {
            Stage::Editing => self.key_editing(key_event),
            Stage::Probing | Stage::Checking(_) => {
                if key_event.code == KeyCode::Esc {
                    self.cancel_checks("cancelled");
                }
                Outcome::Pending
            }
            Stage::ConfirmCert(hex) => {
                if matches!(key_event.code, KeyCode::Char('y' | 'Y')) {
                    self.pinned = Some(hex);
                    self.run_checks();
                } else {
                    self.cancel_checks("certificate not trusted; nothing was saved");
                }
                Outcome::Pending
            }
        }
    }

    fn key_editing(&mut self, key_event: KeyEvent) -> Outcome {
        let ctrl = key_event.modifiers.contains(KeyModifiers::CONTROL);
        match key_event.code {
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
                if let Some(index) = row.text_index() {
                    if !self.is_locked(row) {
                        self.text[index].input(key_event);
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
            Ok(built) => built,
            Err(error) => {
                self.error = Some(format!("{error:#}"));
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
                    .map_err(|error| format!("{error:#}"));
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
                    Some(typed_password) => typed_password,
                    None => {
                        let name = account.name.clone();
                        tokio::task::spawn_blocking(move || auth::get_password(&name))
                            .await?
                            .map_err(|error| anyhow::anyhow!(auth::explain(&error)))?
                    }
                };
                setup::check_imap(&account, &password).await?;
                let _ = tx.send(Msg::Progress(job, "Testing SMTP login...".into()));
                setup::check_smtp(&account, &password).await?;
                anyhow::Ok(password)
            }
            .await;
            let _ = tx.send(Msg::Checked(
                job,
                result.map_err(|error| format!("{error:#}")),
            ));
        });
    }

    pub async fn next_msg(&mut self) -> MsgHandle {
        match self.rx.recv().await {
            Some(message) => MsgHandle(message),
            None => std::future::pending().await,
        }
    }

    pub fn on_msg(&mut self, msg: MsgHandle) -> Outcome {
        match msg.0 {
            Msg::Cert(job, _) | Msg::Progress(job, _) | Msg::Checked(job, _) if job != self.job => {
            }
            Msg::Cert(_, Ok(hex)) => self.stage = Stage::ConfirmCert(hex),
            Msg::Cert(_, Err(error)) => {
                self.stage = Stage::Editing;
                self.error = Some(error);
            }
            Msg::Progress(_, text) => self.stage = Stage::Checking(text),
            Msg::Checked(_, Err(error)) => {
                self.stage = Stage::Editing;
                self.error = Some(format!("{error} (nothing was saved)"));
            }
            Msg::Checked(_, Ok(password)) => match self.save(&password) {
                Ok(account) => return Outcome::Saved(Box::new(account)),
                Err(error) => {
                    self.stage = Stage::Editing;
                    self.error = Some(format!("{error:#}"));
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
                .map_err(|error| anyhow::anyhow!(auth::explain(&error)))?;
        }
        let mut store = Accounts::load()?;
        match store
            .accounts
            .iter_mut()
            .find(|existing| existing.name == account.name)
        {
            Some(slot) => *slot = account.clone(),
            None => store.add(account.clone())?,
        }
        store.save()?;
        Ok(account)
    }
}

/// Opaque wrapper so the message type can stay private.
pub struct MsgHandle(Msg);

enum Msg {
    Cert(u64, Result<String, String>),
    Progress(u64, String),
    Checked(u64, Result<SecretString, String>),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(wizard: &mut Wizard, code: KeyCode) {
        wizard.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn type_text(wizard: &mut Wizard, text: &str) {
        for character in text.chars() {
            press(wizard, KeyCode::Char(character));
        }
    }

    #[test]
    fn provider_fills_in_the_servers() {
        let mut wizard = Wizard::add(vec![]);
        assert_eq!(wizard.preset, Preset::Gmail);
        assert_eq!(wizard.text[HOST].text(), "imap.gmail.com");
        assert_eq!(wizard.text[SMTP_HOST].text(), "smtp.gmail.com");
        assert_eq!(wizard.text[NAME].text(), "gmail");

        press(&mut wizard, KeyCode::Right);
        assert_eq!(wizard.preset, Preset::ProtonBridge);
        assert_eq!(wizard.text[HOST].text(), "127.0.0.1");
        assert_eq!(wizard.text[PORT].text(), "1143");
        assert_eq!(wizard.security, Security::Starttls);
        assert_eq!(wizard.text[SMTP_PORT].text(), "1025");
        assert_eq!(wizard.text[NAME].text(), "proton");
    }

    #[test]
    fn smtp_follows_imap_until_edited() {
        let mut wizard = Wizard::add(vec![]);
        wizard.preset = Preset::Generic;
        wizard.apply_preset();
        wizard.focus = 4; // IMAP host
        wizard.text[HOST].set_text("");
        type_text(&mut wizard, "imap.example.org");
        assert_eq!(wizard.text[SMTP_HOST].text(), "smtp.example.org");

        wizard.focus = 9; // SMTP host
        type_text(&mut wizard, "x");
        type_text(&mut wizard, "y");
        wizard.focus = 4;
        type_text(&mut wizard, "z");
        assert!(wizard.text[SMTP_HOST].text().ends_with("xy"));
    }

    #[test]
    fn toggling_security_moves_default_ports() {
        let mut wizard = Wizard::add(vec![]);
        wizard.preset = Preset::Generic;
        wizard.apply_preset();
        wizard.text[PORT].set_text("993");
        wizard.focus = 6; // IMAP security
        press(&mut wizard, KeyCode::Right);
        assert_eq!(wizard.security, Security::Starttls);
        assert_eq!(wizard.text[PORT].text(), "143");

        wizard.text[PORT].set_text("2143");
        press(&mut wizard, KeyCode::Right);
        assert_eq!(wizard.text[PORT].text(), "2143");
    }

    #[test]
    fn saving_needs_a_password_and_valid_fields() {
        let mut wizard = Wizard::add(vec![]);
        wizard.text[USERNAME].set_text("me@gmail.com");
        wizard.start();
        assert_eq!(wizard.error.as_deref(), Some("password cannot be empty"));
        assert_eq!(wizard.stage, Stage::Editing);

        wizard.text[PASSWORD].set_text("secret");
        wizard.text[PORT].set_text("nope");
        wizard.start();
        assert!(wizard.error.as_deref().unwrap().contains("IMAP port"));
    }

    #[test]
    fn duplicate_names_are_rejected() {
        let mut wizard = Wizard::add(vec!["gmail".into()]);
        wizard.text[USERNAME].set_text("me@gmail.com");
        wizard.text[PASSWORD].set_text("secret");
        wizard.start();
        assert!(wizard.error.as_deref().unwrap().contains("already exists"));
    }

    #[test]
    fn escape_cancels_and_the_name_is_locked_when_editing() {
        let mut wizard = Wizard::add(vec![]);
        assert!(matches!(
            wizard.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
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
        let mut wizard = Wizard::edit(0, account, vec!["work".into()]);
        assert_eq!(wizard.row(), Row::Name);
        type_text(&mut wizard, "x");
        assert_eq!(wizard.text[NAME].text(), "work");
    }
}
