mod account;
mod app;
mod cli;
mod config;
mod mail;
mod ui;

use anyhow::Result;
use clap::Parser;
use ratatui::crossterm::{
    event::{DisableBracketedPaste, EnableBracketedPaste},
    execute,
};
use ratatui_image::picker::Picker;

use crate::account::store::Accounts;
use crate::cli::{Cli, Commands};

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Some(Commands::Account { command }) => cli::account::run(command).await,
        None => run_tui().await,
    }
}

async fn run_tui() -> Result<()> {
    let settings = config::load()?;
    let store = Accounts::load()?;
    anyhow::ensure!(
        !store.accounts.is_empty(),
        "no accounts configured; run `neomail account add` first"
    );
    let active = store.default_index();

    let terminal = ratatui::init();
    let _ = execute!(std::io::stdout(), EnableBracketedPaste);

    // Query the terminal for graphics support (kitty/sixel/iterm2); fall back to half-blocks.
    let picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::from_fontsize((8, 16)));
    let result = app::run(terminal, picker, store.accounts, active, settings).await;
    let _ = execute!(std::io::stdout(), DisableBracketedPaste);
    ratatui::restore();
    result
}
