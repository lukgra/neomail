//! Fetching and parsing one full message.

use futures::TryStreamExt;
use mail_parser::{MessageParser, MimeHeaders};

use super::format::{addr_list, fmt_addrs, fmt_date};
use crate::mail::error::{MailError, Result};
use crate::mail::imap::client::Session;
use crate::mail::model::{Attachment, Mail, ReplyInfo};

pub async fn fetch_mail(
    session: &mut Session,
    folder: &str,
    uid: u32,
    mark_read: bool,
) -> Result<Mail> {
    session.select(folder).await?;
    // PEEK: don't set \Seen implicitly; we do it explicitly below.
    let fetches: Vec<_> = session
        .uid_fetch(uid.to_string(), "BODY.PEEK[]")
        .await?
        .try_collect()
        .await?;
    let raw = fetches
        .first()
        .and_then(|fetch| fetch.body())
        .ok_or(MailError::EmptyResponse)?;
    let msg = MessageParser::default()
        .parse(raw)
        .ok_or(MailError::Parse)?;

    // Only use a real HTML part; otherwise fall back to plain text.
    let html = (msg.html_body_count() > 0
        && msg.html_part(0).is_some_and(|part| part.is_text_html()))
    .then(|| msg.body_html(0).map(|html| html.into_owned()))
    .flatten();
    let text = (msg.text_body_count() > 0)
        .then(|| msg.body_text(0).map(|text| text.into_owned()))
        .flatten();

    let attachments = msg
        .attachments()
        .enumerate()
        .map(|(index, part)| {
            let mime = part
                .content_type()
                .map(|ct| match ct.subtype() {
                    Some(sub) => format!("{}/{}", ct.ctype(), sub),
                    None => ct.ctype().to_string(),
                })
                .unwrap_or_else(|| "application/octet-stream".into());
            Attachment {
                name: part
                    .attachment_name()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("attachment-{}", index + 1)),
                mime,
                cid: part
                    .content_id()
                    .map(|content_id| content_id.trim_matches(['<', '>']).to_owned()),
                data: part.contents().to_vec(),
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
                .map(|list| list.into_iter().map(str::to_owned).collect())
                .unwrap_or_default(),
            from: addr_list(msg.from()),
            reply_to: addr_list(msg.reply_to()),
            to: addr_list(msg.to()),
            cc: addr_list(msg.cc()),
        },
    };

    // Mark as read now that the user actually opened it.
    if mark_read {
        let _: Vec<_> = session
            .uid_store(uid.to_string(), "+FLAGS (\\Seen)")
            .await?
            .try_collect()
            .await?;
    }
    Ok(mail)
}
