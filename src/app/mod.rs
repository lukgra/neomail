//! Application state and the main event loop.

pub mod accounts;
mod actions;
pub mod compose;
mod input;
mod state;
mod temp_files;
mod triage;

use std::collections::HashSet;
use std::io::Write;
use std::time::Duration;

use anyhow::Result;
use futures::StreamExt;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{Event as TermEvent, EventStream, KeyEventKind},
};
use ratatui_image::picker::Picker;
use tokio::time::MissedTickBehavior;

use crate::account::Account;
use crate::account::store::Accounts;
use crate::app::compose::Compose;
use crate::app::temp_files::TempFiles;
use crate::config::Settings;
use crate::config::keys::Key;
use crate::mail::compose::Kind;
use crate::mail::{self, Command, Event, Folder, Header, Mail, Role};
use crate::ui;

pub use state::{
    AccountsState, CachedRender, FolderPane, MessageList, Mode, PendingDelete, Reader,
};

/// All UI state. Behaviour is added in the sibling modules (`input`, `actions`, `triage`,
/// `accounts::manage`, `compose`), each as its own `impl App`.
pub struct App {
    pub accounts: AccountsState,
    pub folders: FolderPane,
    pub messages: MessageList,
    pub reader: Reader,
    pub settings: Settings,

    pub mode: Mode,
    pub status: String,
    /// Set when the terminal bell should ring once.
    pub ring: bool,
    /// Keys typed after the leader, while the menu is open.
    pub which: Option<Vec<Key>>,
    pub compose: Option<Compose>,
    /// Reply/forward waiting for the selected message to be fetched.
    pending_compose: Option<Kind>,
    pub pending_delete: Option<PendingDelete>,
    pub picker: Picker,

    quit: bool,
    /// Commands waiting to be forwarded to the IMAP worker.
    outbox: Vec<Command>,
    temp_files: TempFiles,
}

impl App {
    pub fn new(picker: Picker, store: Accounts, settings: Settings) -> Self {
        Self {
            accounts: AccountsState::from_store(store),
            folders: FolderPane::default(),
            messages: MessageList::new(settings.view),
            reader: Reader::default(),
            settings,
            mode: Mode::List,
            status: "connecting...".into(),
            ring: false,
            which: None,
            compose: None,
            pending_compose: None,
            pending_delete: None,
            picker,
            quit: false,
            outbox: vec![Command::ListFolders],
            temp_files: TempFiles::default(),
        }
    }

    pub fn account(&self) -> &Account {
        &self.accounts.list[self.accounts.active]
    }

    /// True once after the user picked another account; the caller must then
    /// replace the worker with `mail::spawn(app.account().clone())`.
    fn take_switch(&mut self) -> bool {
        std::mem::take(&mut self.accounts.switch_pending)
    }

    /// The header under the list cursor.
    pub fn selected_header(&self) -> Option<&Header> {
        let position = *self.messages.view.get(self.messages.cursor.selected()?)?;
        self.messages.headers.get(position)
    }

    /// Recomputes the display order, keeping the cursor on message `keep` if it is still shown.
    fn rebuild_view(&mut self, keep: Option<u32>) {
        self.messages.view = self.messages.options.apply(&self.messages.headers);
        let idx = keep
            .and_then(|uid| {
                self.messages
                    .view
                    .iter()
                    .position(|&position| self.messages.headers[position].uid == uid)
            })
            .or((!self.messages.view.is_empty()).then_some(0));
        self.messages.cursor.select(idx);
    }

    pub fn loaded_folder(&self) -> Option<&Folder> {
        let name = self.folders.loaded.as_ref()?;
        self.folders
            .items
            .iter()
            .find(|folder| &folder.name == name)
    }

    pub fn loaded_role(&self) -> Role {
        self.loaded_folder()
            .map_or(Role::Other, |folder| folder.role)
    }

    /// Links found in the currently rendered message body.
    pub fn links(&self) -> &[String] {
        self.reader
            .rendered
            .as_ref()
            .map_or(&[], |rendered| &rendered.body.links)
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Folders(folders) => self.on_folders(folders),
            Event::Headers {
                folder,
                page,
                headers,
                has_more,
            } => {
                if self.folders.loaded.as_deref() != Some(folder.as_str()) {
                    return; // user already moved to another folder
                }
                self.on_headers(page, headers, has_more);
            }
            Event::Mail(mail_item) => self.on_mail(*mail_item),
            Event::Sent { warning } => self.on_sent(warning),
            Event::SendFailed(error) => self.on_send_failed(&error),
            Event::Done => {}
            Event::Polled {
                folder,
                exists,
                uid_next,
                unseen,
            } => self.on_polled(folder, exists, uid_next, unseen),
            Event::ActionFailed(error) => {
                self.refresh();
                self.status = format!("failed: {error}");
            }
            Event::Error(error) => {
                self.messages.loading_more = false;
                self.pending_compose = None;
                self.status = if error.is_fatal() {
                    error.to_string()
                } else {
                    format!("error: {error}")
                };
            }
        }
    }

    fn on_headers(&mut self, page: u32, headers: Vec<Header>, has_more: bool) {
        let keep = self.selected_header().map(|header| header.uid);
        self.messages.loading_more = false;
        self.messages.has_more = has_more;
        if page == 0 {
            self.messages.headers = headers;
            let present: HashSet<u32> = self
                .messages
                .headers
                .iter()
                .map(|header| header.uid)
                .collect();
            self.messages.selected.retain(|uid| present.contains(uid));
        } else {
            // Sequence numbers shift when mail arrives, so pages can overlap.
            for header in headers {
                if !self
                    .messages
                    .headers
                    .iter()
                    .any(|existing| existing.uid == header.uid)
                {
                    self.messages.headers.push(header);
                }
            }
        }
        self.rebuild_view(keep);
        let more = if self.messages.has_more { "+" } else { "" };
        let count = self.messages.headers.len();
        self.status = match (&self.messages.search, self.messages.notice.take()) {
            (_, Some(notice)) => notice,
            (Some(query), None) if count == 0 => format!("no results for \"{query}\""),
            (Some(query), None) => format!("{count}{more} results for \"{query}\""),
            (None, None) => format!("{count}{more} messages"),
        };
    }

    fn on_folders(&mut self, folders: Vec<Folder>) {
        let keep = self
            .folders
            .cursor
            .selected()
            .and_then(|position| self.folders.items.get(position))
            .map(|folder| folder.name.clone());
        self.folders.items = folders;
        let idx = keep
            .and_then(|name| {
                self.folders
                    .items
                    .iter()
                    .position(|folder| folder.name == name)
            })
            .or_else(|| {
                self.folders
                    .items
                    .iter()
                    .position(|folder| folder.role == Role::Inbox)
            })
            .or((!self.folders.items.is_empty()).then_some(0));
        self.folders.cursor.select(idx);
        if self.folders.loaded.is_none()
            && let Some(position) = idx
        {
            self.open_folder(position);
        }
    }

    fn on_mail(&mut self, mail_item: Mail) {
        if self.folders.loaded.as_deref() != Some(mail_item.folder.as_str()) {
            return;
        }
        if self.settings.behavior.mark_read_on_open
            && let Some(header) = self
                .messages
                .headers
                .iter_mut()
                .find(|header| header.uid == mail_item.uid)
            && !header.seen
        {
            header.seen = true;
            if let Some(unseen) = self
                .folders
                .items
                .iter_mut()
                .find(|folder| folder.name == mail_item.folder)
                .and_then(|folder| folder.unseen.as_mut())
            {
                *unseen = unseen.saturating_sub(1);
            }
        }
        self.status.clear();
        if let Some(kind) = self.pending_compose.take() {
            self.start_compose(kind, Some(&mail_item));
            return;
        }
        self.reader.mail = Some(mail_item);
        self.reader.rendered = None;
        self.reader.scroll = 0;
        self.mode = Mode::Read;
    }
}

pub async fn run(
    mut term: DefaultTerminal,
    picker: Picker,
    store: Accounts,
    settings: Settings,
) -> Result<()> {
    let mut app = App::new(picker, store, settings);
    let mut mail = mail::spawn(app.account().clone());
    let mut input = EventStream::new();
    let mut ticker = match app.settings.behavior.refresh_interval {
        0 => None,
        secs => {
            let period = Duration::from_secs(secs);
            let mut interval =
                tokio::time::interval_at(tokio::time::Instant::now() + period, period);
            interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
            Some(interval)
        }
    };

    while !app.quit {
        if app.take_switch() {
            // Dropping the old handle stops its worker; late events from it are discarded.
            mail = mail::spawn(app.account().clone());
        }
        for command in app.outbox.drain(..) {
            // A closed channel means the worker stopped (e.g. connect failed);
            // its error is already in the status line, so just drop the command.
            let _ = mail.commands.send(command).await;
        }
        term.draw(|frame| ui::draw(&mut app, frame))?;
        if std::mem::take(&mut app.ring) {
            let mut out = std::io::stdout();
            let _ = out.write_all(b"\x07").and_then(|()| out.flush());
        }

        // Sleep until either the user or the worker has something for us.
        tokio::select! {
            () = async {
                match &mut ticker {
                    Some(interval) => { interval.tick().await; }
                    None => std::future::pending::<()>().await,
                }
            } => app.poll(),
            msg = async {
                match &mut app.accounts.wizard {
                    Some(wizard) => wizard.next_msg().await,
                    None => std::future::pending().await,
                }
            } => app.on_wizard_msg(msg),
            Some(event) = mail.events.recv() => {
                app.on_event(event);
                while let Ok(event) = mail.events.try_recv() {
                    app.on_event(event);
                }
            }
            ev = input.next() => match ev {
                Some(Ok(TermEvent::Key(key_event))) if key_event.kind == KeyEventKind::Press => app.handle_key(key_event),
                Some(Ok(TermEvent::Paste(text))) => {
                    app.handle_paste(&text);
                    app.handle_wizard_paste(&text);
                }
                Some(Ok(_)) => {} // resize etc.: just redraw
                Some(Err(error)) => return Err(error.into()),
                None => break,
            },
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn test_app() -> App {
    use crate::account::{Preset, Security};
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
        Accounts {
            default: None,
            accounts: vec![account],
        },
        Settings::default(),
    )
}
