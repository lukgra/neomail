//! IMAP access. Nothing is written to disk: bodies live in memory until dropped.

mod client;
mod error;
mod folders;
mod messages;
mod model;
mod worker;

pub use model::{Command, Event, Folder, Header, Mail, Role};
pub use worker::{Handle, spawn};
