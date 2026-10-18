//! Background task that owns the IMAP session; the UI talks to it over channels.

use secrecy::SecretString;
use tokio::sync::mpsc;

use crate::account::Account;
use crate::auth;
use crate::mail::client::{self, Session};
use crate::mail::error::{MailError, Result};
use crate::mail::folders;
use crate::mail::messages::{self, FolderIndex};
use crate::mail::model::{Command, Event};

const CHANNEL_CAPACITY: usize = 32;

/// UI-side ends of the worker channels. Dropping it stops the worker.
pub struct Handle {
    pub commands: mpsc::Sender<Command>,
    pub events: mpsc::Receiver<Event>,
}

/// Spawns a worker for `account` on the current tokio runtime. It connects
/// lazily on the first command, so an unreachable server never blocks the UI
/// and a later command (e.g. refresh) simply tries again.
pub fn spawn(account: Account) -> Handle {
    let (commands, cmd_rx) = mpsc::channel(CHANNEL_CAPACITY);
    let (evt_tx, events) = mpsc::channel(CHANNEL_CAPACITY);
    tokio::spawn(run(account, cmd_rx, evt_tx));
    Handle { commands, events }
}

async fn run(account: Account, mut rx: mpsc::Receiver<Command>, tx: mpsc::Sender<Event>) {
    let mut session: Option<Session> = None;
    let mut index: Option<FolderIndex> = None;
    while let Some(cmd) = rx.recv().await {
        let evt = execute(&account, &mut session, &mut index, &cmd)
            .await
            .unwrap_or_else(Event::Error);
        if tx.send(evt).await.is_err() {
            break; // UI is gone
        }
    }
    if let Some(mut s) = session {
        let _ = s.logout().await;
    }
}

async fn establish(account: &Account) -> Result<Session> {
    let password = load_password(account).await?;
    client::connect(account, &password).await
}

// The keychain API is blocking (and may show an OS prompt), so keep it off the runtime threads.
async fn load_password(account: &Account) -> Result<SecretString> {
    let name = account.name.clone();
    tokio::task::spawn_blocking(move || auth::get_password(&name))
        .await
        .map_err(|e| MailError::Credentials(e.to_string()))?
        .map_err(|e| {
            MailError::Credentials(format!(
                "no usable password for '{}' ({e}); run `neomail account add`",
                account.name
            ))
        })
}

/// Runs one command, connecting first if needed and reconnecting once if the
/// server dropped an idle session.
async fn execute(
    account: &Account,
    session: &mut Option<Session>,
    index: &mut Option<FolderIndex>,
    cmd: &Command,
) -> Result<Event> {
    let mut s = match session.take() {
        Some(s) => s,
        None => establish(account).await?,
    };
    match handle(&mut s, index, cmd).await {
        Ok(evt) => {
            *session = Some(s);
            Ok(evt)
        }
        Err(e) if e.is_connection_lost() => {
            let mut fresh = establish(account).await?;
            let evt = handle(&mut fresh, index, cmd).await?;
            *session = Some(fresh);
            Ok(evt)
        }
        Err(e) => {
            *session = Some(s);
            Err(e)
        }
    }
}

async fn handle(
    session: &mut Session,
    index: &mut Option<FolderIndex>,
    cmd: &Command,
) -> Result<Event> {
    Ok(match cmd {
        Command::ListFolders => Event::Folders(folders::list_folders(session).await?),
        Command::FetchHeaders { folder, page } => {
            let p = messages::fetch_headers(session, index, folder, *page).await?;
            Event::Headers {
                folder: folder.clone(),
                page: *page,
                headers: p.headers,
                has_more: p.has_more,
            }
        }
        Command::FetchMail { folder, uid } => {
            Event::Mail(Box::new(messages::fetch_mail(session, folder, *uid).await?))
        }
    })
}
