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
    let message = MessageParser::default()
        .parse(raw)
        .ok_or(MailError::Parse)?;

    let html = (message.html_body_count() > 0
        && message
            .html_part(0)
            .is_some_and(mail_parser::MessagePart::is_text_html))
    .then(|| message.body_html(0).map(std::borrow::Cow::into_owned))
    .flatten();
    let text = (message.text_body_count() > 0)
        .then(|| message.body_text(0).map(std::borrow::Cow::into_owned))
        .flatten();

    let attachments = message
        .attachments()
        .enumerate()
        .map(|(index, part)| {
            let mime = part.content_type().map_or_else(
                || "application/octet-stream".into(),
                |content_type| match content_type.subtype() {
                    Some(sub) => format!("{}/{}", content_type.ctype(), sub),
                    None => content_type.ctype().to_string(),
                },
            );
            Attachment {
                name: part
                    .attachment_name()
                    .map_or_else(|| format!("attachment-{}", index + 1), str::to_owned),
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
        from: fmt_addrs(message.from()),
        to: fmt_addrs(message.to()),
        subject: message.subject().unwrap_or("(no subject)").to_owned(),
        date: fmt_date(message.date()),
        html,
        text,
        attachments,
        reply: ReplyInfo {
            message_id: message.message_id().map(str::to_owned),
            references: message
                .references()
                .as_text_list()
                .map(|list| list.into_iter().map(str::to_owned).collect())
                .unwrap_or_default(),
            from: addr_list(message.from()),
            reply_to: addr_list(message.reply_to()),
            to: addr_list(message.to()),
            cc: addr_list(message.cc()),
        },
    };

    if mark_read {
        let _: Vec<_> = session
            .uid_store(uid.to_string(), "+FLAGS (\\Seen)")
            .await?
            .try_collect()
            .await?;
    }
    Ok(mail)
}
