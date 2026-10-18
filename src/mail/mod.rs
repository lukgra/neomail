//! IMAP access. Nothing is written to disk: bodies live in memory until dropped.

pub mod client;
mod error;
mod folders;
mod messages;
mod model;
pub mod tls;
mod worker;

pub use model::{Command, Event, Folder, Header, Mail, Role};
pub use worker::spawn;
