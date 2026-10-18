//! Fetching and parsing message headers and bodies.

use async_imap::types::Flag;
use futures::TryStreamExt;
use mail_parser::{Address, DateTime, MessageParser, MimeHeaders};

use crate::mail::client::Session;
use crate::mail::error::{MailError, Result};
use crate::mail::model::{Attachment, Header, HeaderPage, Mail};

/// Messages fetched per page.
const HEADER_PAGE: u32 = 50;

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

/// Display name (or bare address) of the first entry, for compact list rows.
fn first_name(a: Option<&Address>) -> String {
    a.and_then(|a| a.first())
        .and_then(|a| a.name().or_else(|| a.address()))
        .unwrap_or_default()
        .to_owned()
}

pub async fn fetch_headers(s: &mut Session, folder: &str, page: u32) -> Result<HeaderPage> {
    let mb = s.select(folder).await?;
    let skipped = page.saturating_mul(HEADER_PAGE);
    if skipped >= mb.exists {
        return Ok(HeaderPage {
            headers: vec![],
            has_more: false,
        });
    }
    let end = mb.exists - skipped;
    let start = end.saturating_sub(HEADER_PAGE - 1).max(1);
    let fetches: Vec<_> = s
        .fetch(format!("{start}:{end}"), "(UID FLAGS BODY.PEEK[HEADER])")
        .await?
        .try_collect()
        .await?;

    let parser = MessageParser::default();
    let mut out = Vec::new();
    for f in fetches.iter().rev() {
        let (Some(uid), Some(raw)) = (f.uid, f.header()) else {
            continue;
        };
        let Some(msg) = parser.parse(raw) else {
            continue;
        };
        out.push(Header {
            uid,
            seen: f.flags().any(|fl| matches!(fl, Flag::Seen)),
            from: first_name(msg.from()),
            to: first_name(msg.to()),
            subject: msg.subject().unwrap_or("(no subject)").to_owned(),
            date: fmt_date(msg.date()),
        });
    }
    Ok(HeaderPage {
        headers: out,
        has_more: start > 1,
    })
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
    };

    // Mark as read now that the user actually opened it.
    let _: Vec<_> = s
        .uid_store(uid.to_string(), "+FLAGS (\\Seen)")
        .await?
        .try_collect()
        .await?;
    Ok(mail)
}
