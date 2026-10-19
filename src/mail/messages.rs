//! Fetching and parsing message headers and bodies.

use std::collections::HashMap;

use async_imap::types::Flag;
use futures::TryStreamExt;
use mail_parser::{Address, DateTime, MessageParser, MimeHeaders};

use crate::mail::client::Session;
use crate::mail::error::{MailError, Result};
use crate::mail::model::{Addr, Attachment, Header, HeaderPage, Mail, ReplyInfo};

/// Messages fetched per page.
const HEADER_PAGE: usize = 50;

fn fmt_date(d: Option<&DateTime>) -> String {
    d.map(|d| {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            d.year, d.month, d.day, d.hour, d.minute
        )
    })
    .unwrap_or_default()
}

/// "Name <addr>" for every address, joined by commas.
fn fmt_addrs(a: Option<&Address>) -> String {
    let Some(a) = a else { return String::new() };
    a.iter()
        .map(|x| match (x.name(), x.address()) {
            (Some(n), Some(addr)) => format!("{n} <{addr}>"),
            (None, Some(addr)) => addr.to_string(),
            (Some(n), None) => n.to_string(),
            _ => String::new(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn addr_list(a: Option<&Address>) -> Vec<Addr> {
    a.map(|a| {
        a.iter()
            .filter_map(|x| {
                Some(Addr {
                    name: x.name().map(str::to_owned).filter(|n| !n.is_empty()),
                    email: x.address()?.to_owned(),
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

/// Display name (or bare address) of the first entry, for compact list rows.
fn first_name(a: Option<&Address>) -> String {
    a.and_then(|a| a.first())
        .and_then(|a| a.name().or_else(|| a.address()))
        .unwrap_or_default()
        .to_owned()
}

/// Every UID in a folder, newest first by the server's `INTERNALDATE`.
///
/// Sequence numbers and UIDs follow the order the server stored messages in,
/// which is not date order (e.g. after Proton Bridge's initial sync), so pages
/// must be cut from a date-sorted list rather than from the end of the mailbox.
pub struct FolderIndex {
    folder: String,
    uids: Vec<u32>,
}

async fn index_folder(s: &mut Session, folder: &str) -> Result<FolderIndex> {
    let mb = s.select(folder).await?;
    let mut uids = Vec::new();
    if mb.exists > 0 {
        let fetches: Vec<_> = s
            .fetch("1:*", "(UID INTERNALDATE)")
            .await?
            .try_collect()
            .await?;
        let mut entries: Vec<(i64, u32)> = fetches
            .iter()
            .filter_map(|f| Some((f.internal_date().map_or(0, |d| d.timestamp()), f.uid?)))
            .collect();
        entries.sort_unstable_by_key(|&e| std::cmp::Reverse(e));
        uids = entries.into_iter().map(|(_, uid)| uid).collect();
    }
    Ok(FolderIndex {
        folder: folder.to_owned(),
        uids,
    })
}

/// One page of headers, newest first. Page 0 (or a folder change) rebuilds the
/// index so new mail shows up; later pages reuse it.
pub async fn fetch_headers(
    s: &mut Session,
    index: &mut Option<FolderIndex>,
    folder: &str,
    page: u32,
) -> Result<HeaderPage> {
    let stale = page == 0 || index.as_ref().is_none_or(|i| i.folder != folder);
    if stale {
        *index = Some(index_folder(s, folder).await?);
    }
    let Some(index) = index.as_ref() else {
        return Ok(HeaderPage {
            headers: vec![],
            has_more: false,
        });
    };

    let start = (page as usize).saturating_mul(HEADER_PAGE);
    let end = start.saturating_add(HEADER_PAGE).min(index.uids.len());
    let Some(uids) = index.uids.get(start..end).filter(|u| !u.is_empty()) else {
        return Ok(HeaderPage {
            headers: vec![],
            has_more: false,
        });
    };
    let has_more = end < index.uids.len();

    // Another command may have selected a different mailbox since indexing.
    s.select(folder).await?;
    let set = uids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let fetches: Vec<_> = s
        .uid_fetch(set, "(UID FLAGS INTERNALDATE BODY.PEEK[HEADER])")
        .await?
        .try_collect()
        .await?;

    let parser = MessageParser::default();
    let mut headers = Vec::with_capacity(fetches.len());
    for f in &fetches {
        let (Some(uid), Some(raw)) = (f.uid, f.header()) else {
            continue;
        };
        let Some(msg) = parser.parse(raw) else {
            continue;
        };
        // A missing or unparsable Date header falls back to the server's receive time.
        let timestamp = msg
            .date()
            .map(DateTime::to_timestamp)
            .or_else(|| f.internal_date().map(|d| d.timestamp()))
            .unwrap_or(0);
        headers.push(Header {
            uid,
            seen: f.flags().any(|fl| matches!(fl, Flag::Seen)),
            from: first_name(msg.from()),
            to: first_name(msg.to()),
            subject: msg.subject().unwrap_or("(no subject)").to_owned(),
            date: fmt_date(msg.date()),
            timestamp,
        });
    }
    // The server answers in UID order; restore the date order of the index.
    let position: HashMap<u32, usize> = uids.iter().enumerate().map(|(i, &u)| (u, i)).collect();
    headers.sort_by_key(|h| position.get(&h.uid).copied().unwrap_or(usize::MAX));
    Ok(HeaderPage { headers, has_more })
}

pub async fn fetch_mail(s: &mut Session, folder: &str, uid: u32) -> Result<Mail> {
    s.select(folder).await?;
    // PEEK: don't set \Seen implicitly; we do it explicitly below.
    let fetches: Vec<_> = s
        .uid_fetch(uid.to_string(), "BODY.PEEK[]")
        .await?
        .try_collect()
        .await?;
    let raw = fetches
        .first()
        .and_then(|f| f.body())
        .ok_or(MailError::EmptyResponse)?;
    let msg = MessageParser::default()
        .parse(raw)
        .ok_or(MailError::Parse)?;

    // Only use a real HTML part; otherwise fall back to plain text.
    let html = (msg.html_body_count() > 0 && msg.html_part(0).is_some_and(|p| p.is_text_html()))
        .then(|| msg.body_html(0).map(|h| h.into_owned()))
        .flatten();
    let text = (msg.text_body_count() > 0)
        .then(|| msg.body_text(0).map(|t| t.into_owned()))
        .flatten();

    let attachments = msg
        .attachments()
        .enumerate()
        .map(|(i, p)| {
            let mime = p
                .content_type()
                .map(|ct| match ct.subtype() {
                    Some(sub) => format!("{}/{}", ct.ctype(), sub),
                    None => ct.ctype().to_string(),
                })
                .unwrap_or_else(|| "application/octet-stream".into());
            Attachment {
                name: p
                    .attachment_name()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("attachment-{}", i + 1)),
                mime,
                cid: p
                    .content_id()
                    .map(|c| c.trim_matches(['<', '>']).to_owned()),
                data: p.contents().to_vec(),
            }
        })
        .collect();

    let mail = Mail {
        folder: folder.to_owned(),
        uid,
        from: fmt_addrs(msg.from()),
        to: fmt_addrs(msg.to()),
        subject: msg.subject().unwrap_or("(no subject)").to_owned(),
        date: fmt_date(msg.date()),
        html,
        text,
        attachments,
        reply: ReplyInfo {
            message_id: msg.message_id().map(str::to_owned),
            references: msg
                .references()
                .as_text_list()
                .map(|l| l.into_iter().map(str::to_owned).collect())
                .unwrap_or_default(),
            from: addr_list(msg.from()),
            reply_to: addr_list(msg.reply_to()),
            to: addr_list(msg.to()),
            cc: addr_list(msg.cc()),
        },
    };

    // Mark as read now that the user actually opened it.
    let _: Vec<_> = s
        .uid_store(uid.to_string(), "+FLAGS (\\Seen)")
        .await?
        .try_collect()
        .await?;
    Ok(mail)
}
