//! Background task that owns the IMAP session; the UI talks to it over channels.

use secrecy::SecretString;
use tokio::sync::mpsc;

use crate::account::Account;
use crate::account::auth;
use crate::mail::error::{MailError, Result};
use crate::mail::imap::client::{self, Session};
use crate::mail::imap::folders;
use crate::mail::imap::messages::{self, FolderIndex};
use crate::mail::model::{Command, Event, Outgoing};
use crate::mail::smtp;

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
    while let Some(command) = rx.recv().await {
        let event = match command {
            Command::Send(out) => send(&account, &mut session, &mut index, out).await,
            command => {
                let action = matches!(
                    command,
                    Command::Move { .. } | Command::Expunge { .. } | Command::SetFlag { .. }
                );
                execute(&account, &mut session, &mut index, &command)
                    .await
                    .unwrap_or_else(|error| {
                        if action {
                            Event::ActionFailed(error)
                        } else {
                            Event::Error(error)
                        }
                    })
            }
        };
        if tx.send(event).await.is_err() {
            break;
        }
    }
    if let Some(mut session) = session {
        let _ = session.logout().await;
    }
}

/// Submits a message over SMTP, then files a copy in the Sent folder if requested.
async fn send(
    account: &Account,
    session: &mut Option<Session>,
    index: &mut Option<FolderIndex>,
    out: Outgoing,
) -> Event {
    let submitted = async {
        let password = load_password(account).await?;
        smtp::send(account, &password, &out.from, &out.recipients, &out.raw).await
    }
    .await;
    if let Err(error) = submitted {
        let error = match (&error, &account.smtp) {
            (MailError::Smtp(_) | MailError::Connect(_), None) => {
                let outgoing = account.outgoing();
                MailError::Smtp(format!(
                    "{error} (no outgoing server configured, tried {}:{}; set it with `neomail account smtp {}`)",
                    outgoing.host, outgoing.port, account.name
                ))
            }
            _ => error,
        };
        return Event::SendFailed(error);
    }
    let warning = match out.save_to {
        Some(folder) => {
            let command = Command::Append {
                folder,
                raw: out.raw,
            };
            execute(account, session, index, &command)
                .await
                .err()
                .map(|error| format!("sent, but could not save a copy to Sent: {error}"))
        }
        None => None,
    };
    Event::Sent { warning }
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
        .map_err(|error| MailError::Credentials(error.to_string()))?
        .map_err(|error| {
            MailError::Credentials(format!(
                "no usable password for '{}': {}",
                account.name,
                auth::explain(&error)
            ))
        })
}

/// Runs one command, connecting first if needed and reconnecting once if the
/// server dropped an idle session.
async fn execute(
    account: &Account,
    session: &mut Option<Session>,
    index: &mut Option<FolderIndex>,
    command: &Command,
) -> Result<Event> {
    let mut active = match session.take() {
        Some(existing) => existing,
        None => establish(account).await?,
    };
    match handle(&mut active, index, command).await {
        Ok(event) => {
            *session = Some(active);
            Ok(event)
        }
        Err(error) if error.is_connection_lost() => {
            let mut fresh = establish(account).await?;
            let event = handle(&mut fresh, index, command).await?;
            *session = Some(fresh);
            Ok(event)
        }
        Err(error) => {
            *session = Some(active);
            Err(error)
        }
    }
}

/// Drops removed messages from the cached folder index so later pages stay consistent.
fn forget(index: &mut Option<FolderIndex>, folder: &str, uids: &[u32]) {
    if let Some(cached) = index.as_mut().filter(|cached| cached.folder == folder) {
        cached.uids.retain(|uid| !uids.contains(uid));
    }
}

async fn handle(
    session: &mut Session,
    index: &mut Option<FolderIndex>,
    command: &Command,
) -> Result<Event> {
    Ok(match command {
        Command::ListFolders => Event::Folders(folders::list_folders(session).await?),
        Command::FetchHeaders { folder, page } => {
            let header_page = messages::fetch_headers(session, index, folder, *page).await?;
            Event::Headers {
                folder: folder.clone(),
                page: *page,
                headers: header_page.headers,
                has_more: header_page.has_more,
            }
        }
        Command::Send(_) => unreachable!("sends are handled before reaching the IMAP session"),
        Command::Move { folder, uids, dest } => {
            messages::move_messages(session, folder, uids, dest).await?;
            forget(index, folder, uids);
            Event::Done
        }
        Command::Expunge { folder, uids } => {
            messages::delete_messages(session, folder, uids).await?;
            forget(index, folder, uids);
            Event::Done
        }
        Command::SetFlag {
            folder,
            uids,
            flag,
            on,
        } => {
            messages::set_flag(session, folder, uids, *flag, *on).await?;
            Event::Done
        }
        Command::Poll { folder } => {
            let (exists, uid_next, unseen) = messages::poll(session, folder).await?;
            Event::Polled {
                folder: folder.clone(),
                exists,
                uid_next,
                unseen,
            }
        }
        Command::Search { folder, query } => {
            let header_page = messages::search(session, index, folder, query).await?;
            Event::Headers {
                folder: folder.clone(),
                page: 0,
                headers: header_page.headers,
                has_more: header_page.has_more,
            }
        }
        Command::Append { folder, raw } => {
            session.append(folder, Some("(\\Seen)"), None, raw).await?;
            Event::Done
        }
        Command::FetchMail {
            folder,
            uid,
            mark_read,
        } => Event::Mail(Box::new(
            messages::fetch_mail(session, folder, *uid, *mark_read).await?,
        )),
    })
}
