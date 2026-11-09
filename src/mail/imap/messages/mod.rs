//! Message operations on a selected folder: listing, reading, searching and changing messages.

mod actions;
mod format;
mod headers;
mod read;
mod search;

pub use actions::{delete_messages, move_messages, poll, set_flag};
pub use headers::{FolderIndex, HEADER_PAGE, fetch_headers};
pub use read::fetch_mail;
pub use search::search;
