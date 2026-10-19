//! Application state and the main event loop.

mod actions;
pub mod compose;
mod input;
mod temp_files;

use anyhow::Result;
use futures::StreamExt;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{Event as TermEvent, EventStream, KeyEventKind},
    widgets::ListState,
};
use ratatui_image::{picker::Picker, protocol::StatefulProtocol};

use crate::account::Account;
use crate::app::compose::Compose;
use crate::app::temp_files::TempFiles;
use crate::compose::Kind;
use crate::display::ViewOptions;
use crate::keys::{Key, Keymap};
use crate::mail::{self, Command, Event, Folder, Header, Mail, Role};
use crate::theme::Theme;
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
    Compose,
}

/// A message body rendered for a specific terminal width.
pub struct CachedRender {
    pub width: usize,
    pub body: Rendered,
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
    pub options: ViewOptions,
    /// Selection within `view`.
    pub list: ListState,
    /// Whether older messages exist on the server beyond `headers`.
    has_more: bool,
    pages_loaded: u32,
    loading_more: bool,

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
    pub picker: Picker,
    pub image: Option<StatefulProtocol>,
    pub image_idx: usize,

    /// Commands waiting to be forwarded to the IMAP worker.
    outbox: Vec<Command>,
    temp_files: TempFiles,
}

impl App {
    pub fn new(
        picker: Picker,
        accounts: Vec<Account>,
        active: usize,
        options: ViewOptions,
        theme: Theme,
        keymap: Keymap,
    ) -> Self {
        let active = active.min(accounts.len().saturating_sub(1));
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
            options,
            list: ListState::default(),
            has_more: false,
            pages_loaded: 0,
            loading_more: false,
            mail: None,
            rendered: None,
            scroll: 0,
            popup: ListState::default(),
            theme,
            keymap,
            which: None,
            compose: None,
            pending_compose: None,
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
            Event::Appended => {}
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
        self.pages_loaded = page + 1;
        if page == 0 {
            self.headers = headers;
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
        self.status = format!("{}{more} messages", self.headers.len());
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
        if let Some(h) = self.headers.iter_mut().find(|h| h.uid == m.uid)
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
    accounts: Vec<Account>,
    active: usize,
    options: ViewOptions,
    theme: Theme,
    keymap: Keymap,
) -> Result<()> {
    let mut app = App::new(picker, accounts, active, options, theme, keymap);
    let mut mail = mail::spawn(app.account().clone());
    let mut input = EventStream::new();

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

        // Sleep until either the user or the worker has something for us.
        tokio::select! {
            Some(e) = mail.events.recv() => {
                app.on_event(e);
                while let Ok(e) = mail.events.try_recv() {
                    app.on_event(e);
                }
            }
            ev = input.next() => match ev {
                Some(Ok(TermEvent::Key(k))) if k.kind == KeyEventKind::Press => app.handle_key(k),
                Some(Ok(TermEvent::Paste(text))) => app.handle_paste(&text),
                Some(Ok(_)) => {} // resize etc.: just redraw
                Some(Err(e)) => return Err(e.into()),
                None => break,
            },
        }
    }
    Ok(())
}
