//! IMAP access. Nothing is written to disk: bodies live in memory until dropped.

pub mod client;
pub mod compose;
mod error;
mod folders;
mod messages;
mod model;
pub mod smtp;
pub mod tls;
mod worker;

pub use error::MailError;
pub use messages::HEADER_PAGE;
#[cfg(test)]
pub use model::ReplyInfo;
pub use model::{Addr, Attachment, Command, Event, Folder, Header, Mail, MailFlag, Outgoing, Role};
pub use worker::spawn;
