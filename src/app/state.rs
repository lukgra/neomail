//! The pieces of UI state `App` is made of, one per area of the screen.

use std::collections::HashSet;

use ratatui::widgets::ListState;
use ratatui_image::protocol::StatefulProtocol;

use crate::account::Account;
use crate::account::store::Accounts;
use crate::app::accounts::Wizard;
use crate::config::display::ViewOptions;
use crate::mail::{Folder, Header, Mail};
use crate::ui::widgets::body::Rendered;
use crate::ui::widgets::editor::Editor;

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
    pub dest: Option<String>,
    pub label: String,
    pub return_to: Mode,
}

/// The configured accounts and which one is open.
pub struct AccountsState {
    pub list: Vec<Account>,
    pub active: usize,
    pub default: Option<String>,
    pub wizard: Option<Wizard>,
    pub pending_remove: Option<usize>,
    pub(super) switch_pending: bool,
}

/// The folder sidebar.
#[derive(Default)]
pub struct FolderPane {
    pub items: Vec<Folder>,
    pub cursor: ListState,
    pub loaded: Option<String>,
}

/// The message list of the open folder, or of the active search.
pub struct MessageList {
    pub headers: Vec<Header>,
    pub view: Vec<usize>,
    pub cursor: ListState,
    pub selected: HashSet<u32>,
    pub options: ViewOptions,
    pub search: Option<String>,
    pub search_input: Option<Editor>,
    pub(super) has_more: bool,
    pub(super) loading_more: bool,
    pub(super) poll_baseline: Option<(u32, u32)>,
    pub(super) notice: Option<String>,
}

/// The open message: its rendered body, scrolling, and the popups opened from it.
#[derive(Default)]
pub struct Reader {
    pub mail: Option<Mail>,
    pub rendered: Option<CachedRender>,
    pub scroll: u16,
    pub popup: ListState,
    pub image: Option<StatefulProtocol>,
    pub image_idx: usize,
}

impl AccountsState {
    pub fn from_store(store: Accounts) -> Self {
        Self {
            active: store.default_index(),
            default: store.default,
            list: store.accounts,
            wizard: None,
            pending_remove: None,
            switch_pending: false,
        }
    }
}

impl MessageList {
    pub fn new(options: ViewOptions) -> Self {
        Self {
            headers: Vec::new(),
            view: Vec::new(),
            cursor: ListState::default(),
            selected: HashSet::new(),
            options,
            search: None,
            search_input: None,
            has_more: false,
            loading_more: false,
            poll_baseline: None,
            notice: None,
        }
    }
}
