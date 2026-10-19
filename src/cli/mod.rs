//! Command-line interface. Without a subcommand the TUI starts.

pub mod account;

use clap::{Parser, Subcommand};

use crate::account::Preset;

#[derive(Parser)]
#[command(version, about = "A terminal IMAP email client")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Manage mail accounts
    Account {
        #[command(subcommand)]
        command: AccountCommand,
    },
}

#[derive(Subcommand)]
pub enum AccountCommand {
    /// Add an account (tests the login before saving)
    Add {
        /// Provider preset; asked interactively when omitted
        #[arg(long, value_enum)]
        preset: Option<Preset>,
    },
    /// List configured accounts
    List,
    /// Remove an account and its stored password
    Remove { name: String },
    /// Choose which account opens on start
    Default { name: String },
    /// Set up the outgoing (SMTP) server so the account can send mail
    Smtp { name: String },
}
