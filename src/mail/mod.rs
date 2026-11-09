//! Mail transport and composition. `imap` reads and changes mail, `smtp` sends it, `net`
//! and `tls` are the shared connection layer, and `worker` runs it all on a background
//! task behind `Command` / `Event` messages. Nothing is written to disk: bodies live in
//! memory until dropped.

pub mod compose;
mod error;
pub mod imap;
mod model;
mod net;
pub mod smtp;
pub mod tls;
mod worker;

pub use error::MailError;
pub use imap::messages::HEADER_PAGE;
#[cfg(test)]
pub use model::ReplyInfo;
pub use model::{Addr, Attachment, Command, Event, Folder, Header, Mail, MailFlag, Outgoing, Role};
pub use worker::spawn;
