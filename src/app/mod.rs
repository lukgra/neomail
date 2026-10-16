//! Application state and the main event loop.

mod actions;
mod input;
mod temp_files;

use std::time::Duration;

use anyhow::Result;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{self, Event as TermEvent, KeyEventKind},
    widgets::ListState,
};
use ratatui_image::{picker::Picker, protocol::StatefulProtocol};

use crate::mail::{self, Command, Event, Folder, Header, Mail, Role};
use crate::ui::{self, body::Rendered};
use temp_files::TempFiles;

const TICK: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Folders,
    List,
    Read,
    Links,
    Attachments,
    Image,
}

/// A message body rendered for a specific terminal width.
pub struct CachedRender {
    pub width: usize,
    pub body: Rendered,
}

pub struct App {
    pub mode: Mode,
    pub status: String,
    quit: bool,

    pub folders: Vec<Folder>,
    pub folder_state: ListState,
    /// Raw name of the folder whose headers are shown.
    pub loaded: Option<String>,
    pub headers: Vec<Header>,
    pub list: ListState,

    pub mail: Option<Mail>,
    pub rendered: Option<CachedRender>,
    pub scroll: u16,
    /// Selection state shared by the links and attachments popups.
    pub popup: ListState,

    pub picker: Picker,
    pub image: Option<StatefulProtocol>,
    pub image_idx: usize,

    /// Commands waiting to be forwarded to the IMAP worker.
    outbox: Vec<Command>,
    temp_files: TempFiles,
}

impl App {
    pub fn new(picker: Picker) -> Self {
        Self {
            mode: Mode::List,
            status: "connecting...".into(),
            quit: false,
            folders: vec![],
            folder_state: ListState::default(),
            loaded: None,
            headers: vec![],
            list: ListState::default(),
            mail: None,
            rendered: None,
            scroll: 0,
            popup: ListState::default(),
            picker,
            image: None,
            image_idx: 0,
            outbox: vec![Command::ListFolders],
            temp_files: TempFiles::default(),
        }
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
            Event::Headers(folder, headers) => {
                if self.loaded.as_deref() != Some(folder.as_str()) {
                    return; // user already moved to another folder
                }
                self.status = format!("{} messages", headers.len());
                self.list.select((!headers.is_empty()).then_some(0));
                self.headers = headers;
            }
            Event::Mail(m) => self.on_mail(*m),
            Event::Error(e) => self.status = format!("error: {e}"),
        }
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
        self.mail = Some(m);
        self.rendered = None;
        self.scroll = 0;
        self.mode = Mode::Read;
        self.status.clear();
    }
}

pub async fn run(mut term: DefaultTerminal, picker: Picker, mut mail: mail::Handle) -> Result<()> {
    let mut app = App::new(picker);

    while !app.quit {
        while let Ok(e) = mail.events.try_recv() {
            app.on_event(e);
        }
        for c in app.outbox.drain(..) {
            // A closed channel means the worker stopped (e.g. connect failed);
            // its error is already in the status line, so just drop the command.
            let _ = mail.commands.send(c).await;
        }
        term.draw(|f| ui::draw(&mut app, f))?;

        if !event::poll(TICK)? {
            continue;
        }
        if let TermEvent::Key(k) = event::read()?
            && k.kind == KeyEventKind::Press
        {
            app.handle_key(k);
        }
    }
    Ok(())
}
