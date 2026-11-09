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
    /// The Trash folder to move to; `None` means delete for good.
    pub dest: Option<String>,
    /// The subject, or "3 messages".
    pub label: String,
    pub return_to: Mode,
}

/// The configured accounts and which one is open.
pub struct AccountsState {
    pub list: Vec<Account>,
    /// Index into `list` of the open account.
    pub active: usize,
    /// Name of the account opened on start.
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
    /// Raw name of the folder whose headers are shown.
    pub loaded: Option<String>,
}

/// The message list of the open folder, or of the active search.
pub struct MessageList {
    pub headers: Vec<Header>,
    /// Indices into `headers` in display order (sorted and filtered).
    pub view: Vec<usize>,
    /// Selection within `view`.
    pub cursor: ListState,
    /// UIDs marked for a bulk action.
    pub selected: HashSet<u32>,
    pub options: ViewOptions,
    /// The active search, shown in place of the plain folder listing.
    pub search: Option<String>,
    pub search_input: Option<Editor>,
    /// Whether older messages exist on the server beyond `headers`.
    pub(super) has_more: bool,
    pub(super) loading_more: bool,
    /// (messages, next UID) of the open folder at the last poll.
    pub(super) poll_baseline: Option<(u32, u32)>,
    /// Shown after the next list reload instead of the usual count.
    pub(super) notice: Option<String>,
}

/// The open message: its rendered body, scrolling, and the popups opened from it.
#[derive(Default)]
pub struct Reader {
    pub mail: Option<Mail>,
    pub rendered: Option<CachedRender>,
    pub scroll: u16,
    /// Selection state shared by the links and attachments popups.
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
