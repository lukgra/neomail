//! The date-ordered folder index and paged header fetching.

use async_imap::types::Flag;
use futures::TryStreamExt;
use mail_parser::{DateTime, MessageParser};
use std::collections::HashMap;

use super::format::{first_name, fmt_date};
use crate::mail::error::Result;
use crate::mail::imap::client::Session;
use crate::mail::model::{Header, HeaderPage};

/// Messages fetched per page.
pub const HEADER_PAGE: usize = 50;

/// Every UID in a folder, newest first by the server's `INTERNALDATE`.
///
/// Sequence numbers and UIDs follow the order the server stored messages in,
/// which is not date order (e.g. after Proton Bridge's initial sync), so pages
/// must be cut from a date-sorted list rather than from the end of the mailbox.
pub struct FolderIndex {
    pub folder: String,
    pub uids: Vec<u32>,
}

/// One page of headers, newest first. Page 0 (or a folder change) rebuilds the
/// index so new mail shows up; later pages reuse it.
pub async fn fetch_headers(
    session: &mut Session,
    index: &mut Option<FolderIndex>,
    folder: &str,
    page: u32,
) -> Result<HeaderPage> {
    let stale = page == 0
        || index
            .as_ref()
            .is_none_or(|existing| existing.folder != folder);
    if stale {
        *index = Some(index_folder(session, folder).await?);
    }
    index_page(session, index.as_ref(), folder, page).await
}

pub(super) async fn index_page(
    session: &mut Session,
    index: Option<&FolderIndex>,
    folder: &str,
    page: u32,
) -> Result<HeaderPage> {
    let Some(index) = index else {
        return Ok(HeaderPage {
            headers: vec![],
            has_more: false,
        });
    };

    let start = (page as usize).saturating_mul(HEADER_PAGE);
    let end = start.saturating_add(HEADER_PAGE).min(index.uids.len());
    let Some(uids) = index.uids.get(start..end).filter(|uids| !uids.is_empty()) else {
        return Ok(HeaderPage {
            headers: vec![],
            has_more: false,
        });
    };
    let has_more = end < index.uids.len();

    // Another command may have selected a different mailbox since indexing.
    session.select(folder).await?;
    let set = uids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let fetches: Vec<_> = session
        .uid_fetch(set, "(UID FLAGS INTERNALDATE BODY.PEEK[HEADER])")
        .await?
        .try_collect()
        .await?;

    let parser = MessageParser::default();
    let mut headers = Vec::with_capacity(fetches.len());
    for fetch in &fetches {
        let (Some(uid), Some(raw)) = (fetch.uid, fetch.header()) else {
            continue;
        };
        let Some(msg) = parser.parse(raw) else {
            continue;
        };
        // A missing or unparsable Date header falls back to the server's receive time.
        let timestamp = msg
            .date()
            .map(DateTime::to_timestamp)
            .or_else(|| fetch.internal_date().map(|date| date.timestamp()))
            .unwrap_or(0);
        headers.push(Header {
            uid,
            seen: fetch.flags().any(|flag| matches!(flag, Flag::Seen)),
            flagged: fetch.flags().any(|flag| matches!(flag, Flag::Flagged)),
            from: first_name(msg.from()),
            to: first_name(msg.to()),
            subject: msg.subject().unwrap_or("(no subject)").to_owned(),
            date: fmt_date(msg.date()),
            timestamp,
        });
    }
    // The server answers in UID order; restore the date order of the index.
    let position: HashMap<u32, usize> = uids
        .iter()
        .enumerate()
        .map(|(index, &uid)| (uid, index))
        .collect();
    headers.sort_by_key(|header| position.get(&header.uid).copied().unwrap_or(usize::MAX));
    Ok(HeaderPage { headers, has_more })
}

async fn index_folder(session: &mut Session, folder: &str) -> Result<FolderIndex> {
    let mailbox = session.select(folder).await?;
    let mut uids = Vec::new();
    if mailbox.exists > 0 {
        let fetches: Vec<_> = session
            .fetch("1:*", "(UID INTERNALDATE)")
            .await?
            .try_collect()
            .await?;
        let mut entries: Vec<(i64, u32)> = fetches
            .iter()
            .filter_map(|fetch| {
                Some((
                    fetch.internal_date().map_or(0, |date| date.timestamp()),
                    fetch.uid?,
                ))
            })
            .collect();
        entries.sort_unstable_by_key(|&entry| std::cmp::Reverse(entry));
        uids = entries.into_iter().map(|(_, uid)| uid).collect();
    }
    Ok(FolderIndex {
        folder: folder.to_owned(),
        uids,
    })
}
