//! Moving, deleting and flagging messages, and the new-mail poll.

use futures::TryStreamExt;

use crate::mail::error::Result;
use crate::mail::imap::client::Session;
use crate::mail::model::MailFlag;

/// Moves messages with `MOVE` when the server has it, else copy + delete.
pub async fn move_messages(
    session: &mut Session,
    folder: &str,
    uids: &[u32],
    dest: &str,
) -> Result<()> {
    session.select(folder).await?;
    let caps = session.capabilities().await?;
    let set = uid_set(uids);
    if caps.has_str("MOVE") {
        session.uid_mv(&set, dest).await?;
        return Ok(());
    }
    session.uid_copy(&set, dest).await?;
    remove_selected(session, &set, caps.has_str("UIDPLUS")).await
}

pub async fn delete_messages(session: &mut Session, folder: &str, uids: &[u32]) -> Result<()> {
    session.select(folder).await?;
    let caps = session.capabilities().await?;
    remove_selected(session, &uid_set(uids), caps.has_str("UIDPLUS")).await
}

pub async fn set_flag(
    session: &mut Session,
    folder: &str,
    uids: &[u32],
    flag: MailFlag,
    on: bool,
) -> Result<()> {
    session.select(folder).await?;
    let name = match flag {
        MailFlag::Seen => "\\Seen",
        MailFlag::Flagged => "\\Flagged",
    };
    let sign = if on { '+' } else { '-' };
    let _: Vec<_> = session
        .uid_store(uid_set(uids), format!("{sign}FLAGS ({name})"))
        .await?
        .try_collect()
        .await?;
    Ok(())
}

/// Message counts without selecting the folder.
pub async fn poll(session: &mut Session, folder: &str) -> Result<(u32, u32, u32)> {
    let mailbox = session.status(folder, "(MESSAGES UIDNEXT UNSEEN)").await?;
    Ok((
        mailbox.exists,
        mailbox.uid_next.unwrap_or(0),
        mailbox.unseen.unwrap_or(0),
    ))
}

pub(super) fn uid_set(uids: &[u32]) -> String {
    uids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Flags messages in the selected folder as deleted and expunges them.
async fn remove_selected(session: &mut Session, set: &str, uid_plus: bool) -> Result<()> {
    let _: Vec<_> = session
        .uid_store(set, "+FLAGS (\\Deleted)")
        .await?
        .try_collect()
        .await?;
    if uid_plus {
        let _: Vec<_> = session.uid_expunge(set).await?.try_collect().await?;
    } else {
        let _: Vec<_> = session.expunge().await?.try_collect().await?;
    }
    Ok(())
}
