mod account;
mod app;
mod auth;
mod cli;
mod config;
mod display;
mod mail;
mod theme;
mod ui;

use anyhow::Result;
use clap::Parser;
use ratatui_image::picker::Picker;

use crate::cli::{Cli, Commands};

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Some(Commands::Account { command }) => cli::account::run(command).await,
        None => run_tui().await,
    }
}

async fn run_tui() -> Result<()> {
    let config = config::load()?;
    anyhow::ensure!(
        !config.accounts.is_empty(),
        "no accounts configured; run `neomail account add` first"
    );
    let active = config.default_index();
    let theme = theme::Theme::from_config(&config.theme)?;

    let terminal = ratatui::init();

    // Query the terminal for graphics support (kitty/sixel/iterm2); fall back to half-blocks.
    let picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::from_fontsize((8, 16)));
    let result = app::run(
        terminal,
        picker,
        config.accounts,
        active,
        config.display,
        theme,
    )
    .await;
    ratatui::restore();
    result
}
