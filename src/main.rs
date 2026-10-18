mod app;
mod config;
mod mail;
mod ui;

use anyhow::Result;
use ratatui_image::picker::Picker;

use crate::config::Config;

#[tokio::main]
async fn main() -> Result<()> {
    let config = Config::from_env()?;
    let mail = mail::spawn(config);

    let terminal = ratatui::init();
    let picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::from_fontsize((8, 16)));
    let result = app::run(terminal, picker, mail).await;
    ratatui::restore();
    result
}
