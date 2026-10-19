//! IMAP access. Nothing is written to disk: bodies live in memory until dropped.

pub mod client;
mod error;
mod folders;
mod messages;
mod model;
pub mod smtp;
pub mod tls;
mod worker;

pub use error::MailError;
#[cfg(test)]
pub use model::ReplyInfo;
pub use model::{Addr, Command, Event, Folder, Header, Mail, Outgoing, Role};
pub use worker::spawn;
