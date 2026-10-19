//! Fetching and parsing message headers and bodies.

use std::collections::HashMap;

use async_imap::types::Flag;
use futures::TryStreamExt;
use mail_parser::{Address, DateTime, MessageParser, MimeHeaders};

use crate::mail::client::Session;
use crate::mail::error::{MailError, Result};
use crate::mail::model::{Addr, Attachment, Header, HeaderPage, Mail, MailFlag, ReplyInfo};

/// Messages fetched per page.
pub const HEADER_PAGE: usize = 50;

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
    pub folder: String,
    pub uids: Vec<u32>,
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
    index_page(s, index.as_ref(), folder, page).await
}

async fn index_page(
    s: &mut Session,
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
            flagged: f.flags().any(|fl| matches!(fl, Flag::Flagged)),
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

fn uid_set(uids: &[u32]) -> String {
    uids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Moves messages with `MOVE` when the server has it, else copy + delete.
pub async fn move_messages(s: &mut Session, folder: &str, uids: &[u32], dest: &str) -> Result<()> {
    s.select(folder).await?;
    let caps = s.capabilities().await?;
    let set = uid_set(uids);
    if caps.has_str("MOVE") {
        s.uid_mv(&set, dest).await?;
        return Ok(());
    }
    s.uid_copy(&set, dest).await?;
    remove_selected(s, &set, caps.has_str("UIDPLUS")).await
}

pub async fn delete_messages(s: &mut Session, folder: &str, uids: &[u32]) -> Result<()> {
    s.select(folder).await?;
    let caps = s.capabilities().await?;
    remove_selected(s, &uid_set(uids), caps.has_str("UIDPLUS")).await
}

/// Flags messages in the selected folder as deleted and expunges them.
async fn remove_selected(s: &mut Session, set: &str, uid_plus: bool) -> Result<()> {
    let _: Vec<_> = s
        .uid_store(set, "+FLAGS (\\Deleted)")
        .await?
        .try_collect()
        .await?;
    if uid_plus {
        let _: Vec<_> = s.uid_expunge(set).await?.try_collect().await?;
    } else {
        let _: Vec<_> = s.expunge().await?.try_collect().await?;
    }
    Ok(())
}

pub async fn set_flag(
    s: &mut Session,
    folder: &str,
    uids: &[u32],
    flag: MailFlag,
    on: bool,
) -> Result<()> {
    s.select(folder).await?;
    let name = match flag {
        MailFlag::Seen => "\\Seen",
        MailFlag::Flagged => "\\Flagged",
    };
    let sign = if on { '+' } else { '-' };
    let _: Vec<_> = s
        .uid_store(uid_set(uids), format!("{sign}FLAGS ({name})"))
        .await?
        .try_collect()
        .await?;
    Ok(())
}

/// Message counts without selecting the folder.
pub async fn poll(s: &mut Session, folder: &str) -> Result<(u32, u32, u32)> {
    let m = s.status(folder, "(MESSAGES UIDNEXT UNSEEN)").await?;
    Ok((m.exists, m.uid_next.unwrap_or(0), m.unseen.unwrap_or(0)))
}

/// Runs a search in `folder` and makes its results the folder index, so paging
/// works like in a normal folder. Returns the first page.
pub async fn search(
    s: &mut Session,
    index: &mut Option<FolderIndex>,
    folder: &str,
    query: &str,
) -> Result<HeaderPage> {
    let criteria = search_criteria(query);
    s.select(folder).await?;
    let found: Vec<u32> = s.uid_search(&criteria).await?.into_iter().collect();
    let mut entries: Vec<(i64, u32)> = Vec::new();
    if !found.is_empty() {
        let fetches: Vec<_> = s
            .uid_fetch(uid_set(&found), "(UID INTERNALDATE)")
            .await?
            .try_collect()
            .await?;
        entries = fetches
            .iter()
            .filter_map(|f| Some((f.internal_date().map_or(0, |d| d.timestamp()), f.uid?)))
            .collect();
        entries.sort_unstable_by_key(|&e| std::cmp::Reverse(e));
    }
    *index = Some(FolderIndex {
        folder: folder.to_owned(),
        uids: entries.into_iter().map(|(_, uid)| uid).collect(),
    });
    index_page(s, index.as_ref(), folder, 0).await
}

/// Splits on whitespace, keeping `"quoted phrases"` (and `key:"a phrase"`) together.
fn tokens(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut cur, mut quoted) = (String::new(), false);
    for c in query.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn quote(s: &str) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control()).collect();
    format!("\"{}\"", clean.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `2026-01-31` -> `31-Jan-2026`.
fn imap_date(s: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut p = s.split('-');
    let (y, m, d) = (p.next()?, p.next()?, p.next()?);
    let (y, m, d): (u32, usize, u32) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    (p.next().is_none() && (1..=12).contains(&m) && (1..=31).contains(&d) && y > 1900)
        .then(|| format!("{d}-{}-{y}", MONTHS[m - 1]))
}

/// Turns what the user typed into an IMAP SEARCH expression.
///
/// Plain words match From, To or Subject; `from:`, `to:`, `subject:` and `body:`
/// narrow that; `unread`, `starred`, `since:YYYY-MM-DD` and `before:YYYY-MM-DD`
/// are filters. All terms must match.
pub fn search_criteria(query: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for t in tokens(query) {
        let lower = t.to_lowercase();
        let term = match lower.as_str() {
            "unread" => "UNSEEN".to_owned(),
            "starred" | "flagged" => "FLAGGED".to_owned(),
            _ => match t.split_once(':') {
                Some((k, v)) if !v.is_empty() => match k.to_lowercase().as_str() {
                    "from" => format!("FROM {}", quote(v)),
                    "to" => format!("TO {}", quote(v)),
                    "subject" => format!("SUBJECT {}", quote(v)),
                    "body" => format!("BODY {}", quote(v)),
                    "since" => match imap_date(v) {
                        Some(d) => format!("SINCE {d}"),
                        None => any_header(&t),
                    },
                    "before" => match imap_date(v) {
                        Some(d) => format!("BEFORE {d}"),
                        None => any_header(&t),
                    },
                    _ => any_header(&t),
                },
                _ => any_header(&t),
            },
        };
        parts.push(term);
    }
    if parts.is_empty() {
        parts.push("ALL".into());
    }
    let joined = parts.join(" ");
    if joined.is_ascii() {
        joined
    } else {
        format!("CHARSET UTF-8 {joined}")
    }
}

fn any_header(word: &str) -> String {
    let q = quote(word);
    format!("OR OR FROM {q} TO {q} SUBJECT {q}")
}

pub async fn fetch_mail(s: &mut Session, folder: &str, uid: u32, mark_read: bool) -> Result<Mail> {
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
    if mark_read {
        let _: Vec<_> = s
            .uid_store(uid.to_string(), "+FLAGS (\\Seen)")
            .await?
            .try_collect()
            .await?;
    }
    Ok(mail)
}

#[cfg(test)]
mod tests {
    use super::search_criteria;

    #[test]
    fn plain_words_search_headers() {
        assert_eq!(
            search_criteria("invoice"),
            "OR OR FROM \"invoice\" TO \"invoice\" SUBJECT \"invoice\""
        );
    }

    #[test]
    fn prefixes_and_filters() {
        assert_eq!(
            search_criteria("from:ann unread since:2026-01-05 body:\"big cat\""),
            "FROM \"ann\" UNSEEN SINCE 5-Jan-2026 BODY \"big cat\""
        );
        assert_eq!(search_criteria("   "), "ALL");
    }

    #[test]
    fn quotes_are_escaped_and_controls_removed() {
        let c = search_criteria("subject:a\"b\r\nX LOGOUT");
        assert!(!c.contains('\r') && !c.contains('\n'));
        assert!(c.starts_with("SUBJECT \"abX"));
    }

    #[test]
    fn non_ascii_uses_utf8_charset() {
        assert!(search_criteria("zażółć").starts_with("CHARSET UTF-8 "));
    }

    #[test]
    fn bad_dates_fall_back_to_text() {
        assert!(search_criteria("since:soon").starts_with("OR OR"));
    }
}
