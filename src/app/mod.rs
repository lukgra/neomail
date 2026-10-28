//! Application state and the main event loop.

pub mod accounts;
mod actions;
pub mod compose;
mod input;
mod temp_files;
mod triage;

use std::io::Write;
use std::time::Duration;

use anyhow::Result;
use futures::StreamExt;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{Event as TermEvent, EventStream, KeyEventKind},
    widgets::ListState,
};
use ratatui_image::{picker::Picker, protocol::StatefulProtocol};
use tokio::time::MissedTickBehavior;

use crate::account::Account;
use crate::account::store::Accounts;
use crate::app::compose::Compose;
use crate::app::temp_files::TempFiles;
use std::collections::HashSet;

use crate::config::Settings;
use crate::config::behavior::Behavior;
use crate::config::display::ViewOptions;
use crate::config::keys::{Key, Keymap};
use crate::config::theme::Theme;
use crate::mail::compose::Kind;
use crate::mail::{self, Command, Event, Folder, Header, Mail, Role};
use crate::ui::editor::Editor;
use crate::ui::{self, body::Rendered};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Folders,
    List,
    Read,
    Links,
    Attachments,
    Image,
    Accounts,
    AccountForm,
    ConfirmRemove,
    Compose,
    ConfirmDelete,
    Search,
}

/// A message body rendered for a specific terminal width.
pub struct CachedRender {
    pub width: usize,
    pub body: Rendered,
}

/// A delete waiting for the user's confirmation.
pub struct PendingDelete {
    pub folder: String,
    pub uids: Vec<u32>,
    /// The Trash folder to move to; `None` means delete for good.
    pub dest: Option<String>,
    /// The subject, or "3 messages".
    pub label: String,
    pub return_to: Mode,
}

pub struct App {
    pub accounts: Vec<Account>,
    pub active: usize,
    switch_pending: bool,

    pub mode: Mode,
    pub status: String,
    quit: bool,

    pub folders: Vec<Folder>,
    pub folder_state: ListState,
    /// Raw name of the folder whose headers are shown.
    pub loaded: Option<String>,
    pub headers: Vec<Header>,
    /// Indices into `headers` in display order (sorted and filtered).
    pub view: Vec<usize>,
    /// Name of the account opened on start.
    pub default_account: Option<String>,
    pub wizard: Option<accounts::Wizard>,
    pub pending_remove: Option<usize>,
    pub options: ViewOptions,
    pub behavior: Behavior,
    /// Selection within `view`.
    pub list: ListState,
    /// Whether older messages exist on the server beyond `headers`.
    has_more: bool,
    loading_more: bool,
    /// UIDs marked for a bulk action.
    pub selected: HashSet<u32>,
    /// The active search, shown in place of the plain folder listing.
    pub search: Option<String>,
    pub search_input: Option<Editor>,
    /// (messages, next UID) of the open folder at the last poll.
    poll_baseline: Option<(u32, u32)>,
    /// Shown after the next list reload instead of the usual count.
    notice: Option<String>,
    /// Set when the terminal bell should ring once.
    pub ring: bool,

    pub mail: Option<Mail>,
    pub rendered: Option<CachedRender>,
    pub scroll: u16,
    /// Selection state shared by the links and attachments popups.
    pub popup: ListState,

    pub theme: Theme,
    pub keymap: Keymap,
    /// Keys typed after the leader, while the menu is open.
    pub which: Option<Vec<Key>>,
    pub compose: Option<Compose>,
    /// Reply/forward waiting for the selected message to be fetched.
    pending_compose: Option<Kind>,
    pub pending_delete: Option<PendingDelete>,
    pub picker: Picker,
    pub image: Option<StatefulProtocol>,
    pub image_idx: usize,

    /// Commands waiting to be forwarded to the IMAP worker.
    outbox: Vec<Command>,
    temp_files: TempFiles,
}

impl App {
    pub fn new(picker: Picker, store: Accounts, settings: Settings) -> Self {
        let active = store.default_index();
        let default_account = store.default;
        let accounts = store.accounts;
        Self {
            accounts,
            active,
            switch_pending: false,
            mode: Mode::List,
            status: "connecting...".into(),
            quit: false,
            folders: vec![],
            folder_state: ListState::default(),
            loaded: None,
            headers: vec![],
            view: vec![],
            default_account,
            wizard: None,
            pending_remove: None,
            options: settings.view,
            behavior: settings.behavior,
            list: ListState::default(),
            has_more: false,
            loading_more: false,
            selected: HashSet::new(),
            search: None,
            search_input: None,
            poll_baseline: None,
            notice: None,
            ring: false,
            mail: None,
            rendered: None,
            scroll: 0,
            popup: ListState::default(),
            theme: settings.theme,
            keymap: settings.keymap,
            which: None,
            compose: None,
            pending_compose: None,
            pending_delete: None,
            picker,
            image: None,
            image_idx: 0,
            outbox: vec![Command::ListFolders],
            temp_files: TempFiles::default(),
        }
    }

    pub fn account(&self) -> &Account {
        &self.accounts[self.active]
    }

    /// True once after the user picked another account; the caller must then
    /// replace the worker with `mail::spawn(app.account().clone())`.
    fn take_switch(&mut self) -> bool {
        std::mem::take(&mut self.switch_pending)
    }

    /// The header under the list cursor.
    pub fn selected_header(&self) -> Option<&Header> {
        let i = *self.view.get(self.list.selected()?)?;
        self.headers.get(i)
    }

    /// Recomputes the display order, keeping the cursor on message `keep` if it is still shown.
    fn rebuild_view(&mut self, keep: Option<u32>) {
        self.view = self.options.apply(&self.headers);
        let idx = keep
            .and_then(|uid| self.view.iter().position(|&i| self.headers[i].uid == uid))
            .or((!self.view.is_empty()).then_some(0));
        self.list.select(idx);
    }

    pub fn loaded_folder(&self) -> Option<&Folder> {
        let name = self.loaded.as_ref()?;
        self.folders.iter().find(|f| &f.name == name)
    }

    pub fn loaded_role(&self) -> Role {
        self.loaded_folder().map_or(Role::Other, |f| f.role)
    }

    /// Links found in the currently rendered message body.
    pub fn links(&self) -> &[String] {
        self.rendered.as_ref().map_or(&[], |r| &r.body.links)
    }

    fn on_event(&mut self, e: Event) {
        match e {
            Event::Folders(fs) => self.on_folders(fs),
            Event::Headers {
                folder,
                page,
                headers,
                has_more,
            } => {
                if self.loaded.as_deref() != Some(folder.as_str()) {
                    return; // user already moved to another folder
                }
                self.on_headers(page, headers, has_more);
            }
            Event::Mail(m) => self.on_mail(*m),
            Event::Sent { warning } => self.on_sent(warning),
            Event::SendFailed(e) => self.on_send_failed(&e),
            Event::Done => {}
            Event::Polled {
                folder,
                exists,
                uid_next,
                unseen,
            } => self.on_polled(folder, exists, uid_next, unseen),
            Event::ActionFailed(e) => {
                self.refresh();
                self.status = format!("failed: {e}");
            }
            Event::Error(e) => {
                self.loading_more = false;
                self.pending_compose = None;
                self.status = if e.is_fatal() {
                    e.to_string()
                } else {
                    format!("error: {e}")
                };
            }
        }
    }

    fn on_headers(&mut self, page: u32, headers: Vec<Header>, has_more: bool) {
        let keep = self.selected_header().map(|h| h.uid);
        self.loading_more = false;
        self.has_more = has_more;
        if page == 0 {
            self.headers = headers;
            let present: HashSet<u32> = self.headers.iter().map(|h| h.uid).collect();
            self.selected.retain(|u| present.contains(u));
        } else {
            // Sequence numbers shift when mail arrives, so pages can overlap.
            for h in headers {
                if !self.headers.iter().any(|x| x.uid == h.uid) {
                    self.headers.push(h);
                }
            }
        }
        self.rebuild_view(keep);
        let more = if self.has_more { "+" } else { "" };
        let n = self.headers.len();
        self.status = match (&self.search, self.notice.take()) {
            (_, Some(notice)) => notice,
            (Some(q), None) if n == 0 => format!("no results for \"{q}\""),
            (Some(q), None) => format!("{n}{more} results for \"{q}\""),
            (None, None) => format!("{n}{more} messages"),
        };
    }

    fn on_folders(&mut self, folders: Vec<Folder>) {
        let keep = self
            .folder_state
            .selected()
            .and_then(|i| self.folders.get(i))
            .map(|f| f.name.clone());
        self.folders = folders;
        let idx = keep
            .and_then(|n| self.folders.iter().position(|f| f.name == n))
            .or_else(|| self.folders.iter().position(|f| f.role == Role::Inbox))
            .or((!self.folders.is_empty()).then_some(0));
        self.folder_state.select(idx);
        if self.loaded.is_none()
            && let Some(i) = idx
        {
            self.open_folder(i);
        }
    }

    fn on_mail(&mut self, m: Mail) {
        if self.loaded.as_deref() != Some(m.folder.as_str()) {
            return;
        }
        if self.behavior.mark_read_on_open
            && let Some(h) = self.headers.iter_mut().find(|h| h.uid == m.uid)
            && !h.seen
        {
            h.seen = true;
            if let Some(n) = self
                .folders
                .iter_mut()
                .find(|f| f.name == m.folder)
                .and_then(|f| f.unseen.as_mut())
            {
                *n = n.saturating_sub(1);
            }
        }
        self.status.clear();
        if let Some(kind) = self.pending_compose.take() {
            self.start_compose(kind, Some(&m));
            return;
        }
        self.mail = Some(m);
        self.rendered = None;
        self.scroll = 0;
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
    let mut ticker = match app.behavior.refresh_interval {
        0 => None,
        secs => {
            let period = Duration::from_secs(secs);
            let mut t = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
            t.set_missed_tick_behavior(MissedTickBehavior::Delay);
            Some(t)
        }
    };

    while !app.quit {
        if app.take_switch() {
            // Dropping the old handle stops its worker; late events from it are discarded.
            mail = mail::spawn(app.account().clone());
        }
        for c in app.outbox.drain(..) {
            // A closed channel means the worker stopped (e.g. connect failed);
            // its error is already in the status line, so just drop the command.
            let _ = mail.commands.send(c).await;
        }
        term.draw(|f| ui::draw(&mut app, f))?;
        if std::mem::take(&mut app.ring) {
            let mut out = std::io::stdout();
            let _ = out.write_all(b"\x07").and_then(|()| out.flush());
        }

        // Sleep until either the user or the worker has something for us.
        tokio::select! {
            () = async {
                match &mut ticker {
                    Some(t) => { t.tick().await; }
                    None => std::future::pending::<()>().await,
                }
            } => app.poll(),
            msg = async {
                match &mut app.wizard {
                    Some(w) => w.next_msg().await,
                    None => std::future::pending().await,
                }
            } => app.on_wizard_msg(msg),
            Some(e) = mail.events.recv() => {
                app.on_event(e);
                while let Ok(e) = mail.events.try_recv() {
                    app.on_event(e);
                }
            }
            ev = input.next() => match ev {
                Some(Ok(TermEvent::Key(k))) if k.kind == KeyEventKind::Press => app.handle_key(k),
                Some(Ok(TermEvent::Paste(text))) => {
                    app.handle_paste(&text);
                    app.handle_wizard_paste(&text);
                }
                Some(Ok(_)) => {} // resize etc.: just redraw
                Some(Err(e)) => return Err(e.into()),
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
