//! The compose screen's state and key handling.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Mode};
use crate::compose::{self, Draft, Kind, Sender};
use crate::editor::Editor;
use crate::mail::{Command, Mail, Outgoing, Role};

pub const LABELS: [&str; 4] = ["To:", "Cc:", "Bcc:", "Subject:"];
pub const BODY: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Editing,
    ConfirmSend,
    ConfirmDiscard,
    Sending,
}

pub struct Compose {
    /// To, Cc, Bcc, Subject.
    pub fields: [Editor; 4],
    pub body: Editor,
    /// 0-3 header fields, `BODY` for the message.
    pub focus: usize,
    pub stage: Stage,
    pub kind: Kind,
    pub return_to: Mode,
    /// Lines shown in the send confirmation.
    pub summary: Vec<String>,
    in_reply_to: Option<String>,
    references: Vec<String>,
    ready: Option<Outgoing>,
    initial: String,
}

impl Compose {
    fn new(draft: Draft, kind: Kind, return_to: Mode) -> Self {
        let fields = [
            Editor::new(false).with_text(&draft.to),
            Editor::new(false).with_text(&draft.cc),
            Editor::new(false).with_text(&draft.bcc),
            Editor::new(false).with_text(&draft.subject),
        ];
        let focus = match kind {
            Kind::New | Kind::Forward => 0,
            Kind::Reply | Kind::ReplyAll => BODY,
        };
        let mut c = Compose {
            fields,
            body: Editor::new(true).with_text(&draft.body),
            focus,
            stage: Stage::Editing,
            kind,
            return_to,
            summary: Vec::new(),
            in_reply_to: draft.in_reply_to,
            references: draft.references,
            ready: None,
            initial: String::new(),
        };
        c.initial = c.fingerprint();
        c
    }

    fn fingerprint(&self) -> String {
        let mut s = String::new();
        for f in &self.fields {
            s.push_str(&f.text());
            s.push('\u{1}');
        }
        s.push_str(&self.body.text());
        s
    }

    fn is_dirty(&self) -> bool {
        self.fingerprint() != self.initial
    }

    fn draft(&self) -> Draft {
        Draft {
            to: self.fields[0].text(),
            cc: self.fields[1].text(),
            bcc: self.fields[2].text(),
            subject: self.fields[3].text(),
            body: self.body.text(),
            in_reply_to: self.in_reply_to.clone(),
            references: self.references.clone(),
        }
    }

    pub fn editor(&mut self, i: usize) -> &mut Editor {
        if i == BODY {
            &mut self.body
        } else {
            &mut self.fields[i]
        }
    }
}

impl App {
    fn sender(&self) -> Sender {
        let a = self.account();
        Sender {
            name: a.display_name.clone().filter(|n| !n.trim().is_empty()),
            email: a.sender_email().to_owned(),
        }
    }

    pub(super) fn start_compose(&mut self, kind: Kind, mail: Option<&Mail>) {
        let draft = match (kind, mail) {
            (Kind::New, _) | (_, None) => Draft::default(),
            (k, Some(m)) => {
                let a = self.account();
                compose::draft_for(k, m, &[a.sender_email(), &a.username])
            }
        };
        let kind = if mail.is_none() { Kind::New } else { kind };
        let return_to = if self.mode == Mode::Compose {
            Mode::List
        } else {
            self.mode
        };
        self.compose = Some(Compose::new(draft, kind, return_to));
        self.status.clear();
        self.mode = Mode::Compose;
    }

    /// Replies to / forwards the open message, or the one under the list cursor.
    pub(super) fn compose_from_selection(&mut self, kind: Kind) {
        match self.mode {
            Mode::Read if self.mail.is_some() => {
                let mail = self.mail.clone();
                self.start_compose(kind, mail.as_ref());
            }
            Mode::List if self.selected_header().is_some() => {
                self.pending_compose = Some(kind);
                self.open_selected_mail();
            }
            _ => self.status = "select a message first".into(),
        }
    }

    pub(super) fn handle_paste(&mut self, text: &str) {
        if let Some(c) = &mut self.compose
            && self.mode == Mode::Compose
            && c.stage == Stage::Editing
        {
            let focus = c.focus;
            c.editor(focus).insert_str(text);
        }
    }

    pub(super) fn key_compose(&mut self, k: KeyEvent) {
        let Some(stage) = self.compose.as_ref().map(|c| c.stage) else {
            self.mode = Mode::List;
            return;
        };
        match stage {
            Stage::Editing => self.key_compose_editing(k),
            Stage::ConfirmSend => match k.code {
                KeyCode::Enter | KeyCode::Char('y') => self.send_composed(),
                _ => self.set_stage(Stage::Editing),
            },
            Stage::ConfirmDiscard => match k.code {
                KeyCode::Char('y') | KeyCode::Enter => self.close_compose(),
                _ => self.set_stage(Stage::Editing),
            },
            Stage::Sending => {}
        }
    }

    fn set_stage(&mut self, stage: Stage) {
        if let Some(c) = &mut self.compose {
            c.stage = stage;
        }
    }

    fn key_compose_editing(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let Some(c) = &mut self.compose else { return };
        let in_header = c.focus < BODY;
        match k.code {
            KeyCode::Char('s') if ctrl => self.confirm_send(),
            KeyCode::Esc => {
                if c.is_dirty() {
                    c.stage = Stage::ConfirmDiscard;
                } else {
                    self.close_compose();
                }
            }
            KeyCode::BackTab => c.focus = c.focus.saturating_sub(1),
            KeyCode::Tab | KeyCode::Enter | KeyCode::Down if in_header => c.focus += 1,
            KeyCode::Up if in_header => c.focus = c.focus.saturating_sub(1),
            _ => {
                let focus = c.focus;
                c.editor(focus).input(k);
            }
        }
    }

    fn confirm_send(&mut self) {
        let sender = self.sender();
        let Some(c) = &mut self.compose else { return };
        let draft = c.draft();
        match compose::build(&draft, &sender) {
            Ok(out) => {
                let mut summary = vec![format!("To: {}", out.recipients.join(", "))];
                if draft.subject.trim().is_empty() {
                    summary.push("Subject: (none)".into());
                } else {
                    summary.push(format!("Subject: {}", draft.subject.trim()));
                }
                if c.body.is_blank() {
                    summary.push("The message is empty.".into());
                }
                c.summary = summary;
                c.ready = Some(out);
                c.stage = Stage::ConfirmSend;
            }
            Err(e) => self.status = e,
        }
    }

    fn send_composed(&mut self) {
        let save_to = self
            .account()
            .outgoing()
            .save_to_sent
            .then(|| self.folders.iter().find(|f| f.role == Role::Sent))
            .flatten()
            .map(|f| f.name.clone());
        let Some(c) = &mut self.compose else { return };
        let Some(mut out) = c.ready.take() else {
            c.stage = Stage::Editing;
            return;
        };
        out.save_to = save_to;
        c.stage = Stage::Sending;
        self.outbox.push(Command::Send(out));
        self.status = "sending...".into();
    }

    pub(super) fn close_compose(&mut self) {
        if let Some(c) = self.compose.take() {
            self.mode = c.return_to;
        } else {
            self.mode = Mode::List;
        }
    }

    pub(super) fn on_sent(&mut self, warning: Option<String>) {
        self.close_compose();
        self.status = warning.unwrap_or_else(|| "message sent".into());
    }

    pub(super) fn on_send_failed(&mut self, error: &crate::mail::MailError) {
        self.set_stage(Stage::Editing);
        self.status = format!("send failed: {error}");
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend, crossterm::event::KeyModifiers};
    use ratatui_image::picker::Picker;

    use super::*;
    use crate::account::{Account, Preset, Security};
    use crate::display::ViewOptions;
    use crate::keys::{Keymap, KeysConfig};
    use crate::theme::{Theme, ThemeConfig};

    fn app() -> App {
        let account = Account {
            name: "me".into(),
            host: "imap.example.org".into(),
            port: 993,
            security: Security::Tls,
            username: "me@example.org".into(),
            pinned_cert_sha256: None,
            display_name: Some("Me".into()),
            email: None,
            smtp: Preset::Gmail.smtp(),
        };
        App::new(
            Picker::from_fontsize((8, 16)),
            vec![account],
            0,
            ViewOptions::default(),
            Theme::from_config(&ThemeConfig::default()).unwrap(),
            Keymap::from_config(&KeysConfig::default()).unwrap(),
        )
    }

    fn screen(app: &mut App) -> String {
        let mut term = Terminal::new(TestBackend::new(80, 20)).unwrap();
        term.draw(|f| crate::ui::draw(app, f)).unwrap();
        let buf = term.backend().buffer().clone();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn press(app: &mut App, code: KeyCode) {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn type_text(app: &mut App, s: &str) {
        for c in s.chars() {
            press(app, KeyCode::Char(c));
        }
    }

    #[test]
    fn leader_menu_opens_compose_and_sends() {
        let mut app = app();
        press(&mut app, KeyCode::Char(' '));
        assert!(screen(&mut app).contains("reply all"));
        press(&mut app, KeyCode::Char('c'));
        assert_eq!(app.mode, Mode::Compose);
        assert!(screen(&mut app).contains("New message"));

        type_text(&mut app, "bob@example.com");
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Tab);
        type_text(&mut app, "Hi there");
        press(&mut app, KeyCode::Tab);
        type_text(&mut app, "Hello Bob");
        let shown = screen(&mut app);
        assert!(shown.contains("bob@example.com") && shown.contains("Hello Bob"));

        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        assert!(screen(&mut app).contains("Send this message?"));
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.compose.as_ref().unwrap().stage, Stage::Sending);
        let sent = app.outbox.iter().find_map(|c| match c {
            Command::Send(o) => Some(o.clone()),
            _ => None,
        });
        let sent = sent.expect("send command queued");
        assert_eq!(sent.recipients, vec!["bob@example.com"]);
        assert_eq!(sent.from, "me@example.org");

        app.on_sent(None);
        assert_eq!(app.mode, Mode::List);
        assert!(app.compose.is_none());
    }

    #[test]
    fn escape_asks_before_discarding_edits() {
        let mut app = app();
        app.start_compose(Kind::New, None);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.mode, Mode::List, "untouched draft closes at once");

        app.start_compose(Kind::New, None);
        type_text(&mut app, "x");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.compose.as_ref().unwrap().stage, Stage::ConfirmDiscard);
        press(&mut app, KeyCode::Char('n'));
        assert_eq!(app.compose.as_ref().unwrap().stage, Stage::Editing);
    }

    #[test]
    fn composes_without_explicit_smtp_settings() {
        let mut app = app();
        app.accounts[0].smtp = None;
        app.start_compose(Kind::New, None);
        assert_eq!(app.mode, Mode::Compose);
        assert_eq!(app.account().outgoing().host, "smtp.example.org");
    }

    #[test]
    fn a_failed_send_keeps_the_text() {
        let mut app = app();
        app.start_compose(Kind::New, None);
        type_text(&mut app, "bob@example.com");
        app.set_stage(Stage::Sending);
        app.on_send_failed(&crate::mail::MailError::Smtp("550 nope".into()));
        assert_eq!(app.compose.as_ref().unwrap().stage, Stage::Editing);
        assert!(app.status.contains("550 nope"));
        assert!(screen(&mut app).contains("bob@example.com"));
    }

    #[test]
    fn reply_from_the_list_opens_compose_when_the_mail_arrives() {
        use crate::mail::{Addr, Mail, ReplyInfo};
        let mut app = app();
        app.loaded = Some("INBOX".into());
        app.pending_compose = Some(Kind::Reply);
        app.on_mail(Mail {
            folder: "INBOX".into(),
            uid: 7,
            from: "Ann <ann@x.org>".into(),
            to: "me@example.org".into(),
            subject: "Lunch?".into(),
            date: "today".into(),
            html: None,
            text: Some("hi".into()),
            attachments: vec![],
            reply: ReplyInfo {
                message_id: Some("m1@x.org".into()),
                from: vec![Addr {
                    name: Some("Ann".into()),
                    email: "ann@x.org".into(),
                }],
                ..Default::default()
            },
        });
        assert_eq!(app.mode, Mode::Compose);
        let c = app.compose.as_ref().unwrap();
        assert_eq!(c.fields[0].text(), "Ann <ann@x.org>");
        assert_eq!(c.fields[3].text(), "Re: Lunch?");
        assert_eq!(c.focus, BODY);
        assert!(c.body.text().contains("> hi"));
    }
}
