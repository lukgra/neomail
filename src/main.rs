mod account;
mod app;
mod config;
mod mail;
mod ui;

use anyhow::Result;
use clap::Parser;
use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{DisableBracketedPaste, EnableBracketedPaste},
        execute,
    },
};
use ratatui_image::picker::Picker;

use crate::account::store::Accounts;
use crate::config::Settings;

/// Accounts are managed inside the app; there is nothing to pass on the command line.
#[derive(Parser)]
#[command(version, about = "A terminal IMAP email client")]
struct Cli {}

#[tokio::main]
async fn main() -> Result<()> {
    Cli::parse();
    let settings: Settings = config::load()?;
    let store: Accounts = Accounts::load()?;

    let terminal = ratatui::init();
    let _ = execute!(std::io::stdout(), EnableBracketedPaste);
    let result = run(terminal, settings, store).await;
    let _ = execute!(std::io::stdout(), DisableBracketedPaste);
    ratatui::restore();
    result
}

async fn run(mut terminal: DefaultTerminal, settings: Settings, mut store: Accounts) -> Result<()> {
    if store.accounts.is_empty() {
        // First start: the account form runs on its own until one account is saved.
        if !app::accounts::onboarding(&mut terminal, &settings.theme).await? {
            return Ok(());
        }
        store = Accounts::load()?;
    }

    // Query the terminal for graphics support (kitty/sixel/iterm2); fall back to half-blocks.
    let picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::from_fontsize((8, 16)));
    app::run(terminal, picker, store, settings).await
}
