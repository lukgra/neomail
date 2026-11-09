//! Assembling the outgoing MIME message.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use mail_builder::MessageBuilder;
use mail_builder::headers::address::{Address, EmailAddress};
use sha2::{Digest, Sha256};

use super::{Draft, Sender, parse_addresses, recipients};
use crate::mail::{Addr, Attachment, Outgoing};

/// Column at which outgoing plain text is wrapped.
pub(super) const WRAP_WIDTH: usize = 72;

/// Assembles the final RFC 5322 message and its envelope.
pub fn build(
    draft: &Draft,
    sender: &Sender,
    attachments: &[Attachment],
) -> Result<Outgoing, String> {
    let all = recipients(draft)?;
    let to = parse_addresses(&draft.to)?;
    let cc = parse_addresses(&draft.cc)?;
    let subject: String = draft
        .subject
        .chars()
        .filter(|ch| !ch.is_control())
        .collect();
    let subject = subject.trim().to_owned();

    let from = Addr {
        name: sender.name.clone(),
        email: sender.email.clone(),
    };
    let mut builder = MessageBuilder::new()
        .from(address(&from))
        .subject(subject.clone())
        .message_id(message_id(&sender.email, &subject))
        .text_body(wrap_for_send(&draft.body));
    if !to.is_empty() {
        builder = builder.to(address_list(to));
    }
    if !cc.is_empty() {
        builder = builder.cc(address_list(cc));
    }
    if let Some(id) = &draft.in_reply_to {
        builder = builder.in_reply_to(id.clone());
    }
    if !draft.references.is_empty() {
        builder = builder.references(draft.references.clone());
    }
    for attachment in attachments {
        let name: String = attachment
            .name
            .chars()
            .filter(|ch| !ch.is_control())
            .collect();
        builder = builder.attachment(attachment.mime.clone(), name, attachment.data.clone());
    }
    let raw = builder.write_to_vec().map_err(|error| error.to_string())?;
    Ok(Outgoing {
        from: sender.email.clone(),
        recipients: all.into_iter().map(|address| address.email).collect(),
        raw,
        save_to: None,
    })
}

/// Wraps long lines at `WRAP_WIDTH`, keeping quote markers and indentation.
pub(super) fn wrap_for_send(text: &str) -> String {
    text.replace('\r', "")
        .split('\n')
        .map(wrap_line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn address(addr: &Addr) -> Address<'static> {
    Address::Address(EmailAddress {
        name: addr.name.clone().map(Cow::Owned),
        email: Cow::Owned(addr.email.clone()),
    })
}

fn address_list(list: Vec<Addr>) -> Address<'static> {
    Address::List(list.iter().map(address).collect())
}

fn message_id(sender: &str, subject: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let mut hasher = Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    hasher.update(COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    hasher.update(subject.as_bytes());
    let token: String = hasher
        .finalize()
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let domain = sender.rsplit('@').next().unwrap_or("localhost");
    format!("{token}@{domain}")
}

fn wrap_line(line: &str) -> String {
    if line.chars().count() <= WRAP_WIDTH {
        return line.to_owned();
    }
    let content_start = line
        .char_indices()
        .find(|&(_, ch)| ch != ' ' && ch != '>' && ch != '\t')
        .map_or(line.len(), |(index, _)| index);
    let (prefix, content) = line.split_at(content_start);
    if !prefix.contains('>') && (prefix.starts_with("    ") || prefix.starts_with('\t')) {
        return line.to_owned(); // preformatted
    }
    let mut out = String::new();
    let mut cur = prefix.to_owned();
    let mut cur_has_word = false;
    for word in content.split(' ').filter(|piece| !piece.is_empty()) {
        let extra = usize::from(cur_has_word) + word.chars().count();
        if cur_has_word && cur.chars().count() + extra > WRAP_WIDTH {
            out.push_str(cur.trim_end());
            out.push('\n');
            cur = prefix.to_owned();
            cur_has_word = false;
        }
        if cur_has_word {
            cur.push(' ');
        }
        cur.push_str(word);
        cur_has_word = true;
    }
    out.push_str(&cur);
    out
}
