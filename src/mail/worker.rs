//! Background task that owns the IMAP session; the UI talks to it over channels.

use tokio::sync::mpsc;

use super::client::{Session, connect};
use super::error::Result;
use super::folders::list_folders;
use super::messages::{fetch_headers, fetch_mail};
use super::model::{Command, Event};
use crate::config::Config;

const CHANNEL_CAPACITY: usize = 32;

/// UI-side ends of the worker channels.
pub struct Handle {
    pub commands: mpsc::Sender<Command>,
    pub events: mpsc::Receiver<Event>,
}

/// Spawns the worker on the current tokio runtime.
pub fn spawn(config: Config) -> Handle {
    let (commands, cmd_rx) = mpsc::channel(CHANNEL_CAPACITY);
    let (evt_tx, events) = mpsc::channel(CHANNEL_CAPACITY);
    tokio::spawn(run(config, cmd_rx, evt_tx));
    Handle { commands, events }
}

async fn run(config: Config, mut rx: mpsc::Receiver<Command>, tx: mpsc::Sender<Event>) {
    let mut session = match connect(&config).await {
        Ok(s) => s,
        Err(e) => {
            let _ = tx.send(Event::Error(e)).await;
            return;
        }
    };
    while let Some(cmd) = rx.recv().await {
        let evt = handle(&mut session, cmd).await.unwrap_or_else(Event::Error);
        if tx.send(evt).await.is_err() {
            break; // UI is gone
        }
    }
    let _ = session.logout().await;
}

async fn handle(session: &mut Session, cmd: Command) -> Result<Event> {
    Ok(match cmd {
        Command::ListFolders => Event::Folders(list_folders(session).await?),
        Command::FetchHeaders { folder, page } => {
            let p = fetch_headers(session, &folder, page).await?;
            Event::Headers {
                folder,
                page,
                headers: p.headers,
                has_more: p.has_more,
            }
        }
        Command::FetchMail { folder, uid } => {
            Event::Mail(Box::new(fetch_mail(session, &folder, uid).await?))
        }
    })
}
