//! Folder listing, name decoding and special-use detection.

use async_imap::types::NameAttribute;
use base64::Engine;
use futures::TryStreamExt;

use crate::mail::client::Session;
use crate::mail::error::Result;
use crate::mail::model::{Folder, Role};

pub async fn list_folders(s: &mut Session) -> Result<Vec<Folder>> {
    let names: Vec<_> = s.list(Some(""), Some("*")).await?.try_collect().await?;
    let mut folders = Vec::new();
    for n in &names {
        if n.attributes()
            .iter()
            .any(|a| matches!(a, NameAttribute::NoSelect))
        {
            continue;
        }
        let delim = n.delimiter().unwrap_or("/");
        let name = n.name().to_owned();
        let decoded = decode_utf7(&name);
        let mut parts: Vec<&str> = decoded.split(delim).collect();
        if parts.len() > 1 && parts[0].eq_ignore_ascii_case("INBOX") {
            parts.remove(0);
        }
        let leaf = parts.last().copied().unwrap_or("");
        // Server-declared special-use flags win; names are the fallback.
        let attr_role = n.attributes().iter().find_map(|a| match a {
            NameAttribute::Sent => Some(Role::Sent),
            NameAttribute::Drafts => Some(Role::Drafts),
            NameAttribute::Trash => Some(Role::Trash),
            NameAttribute::Junk => Some(Role::Junk),
            // Gmail's "All Mail": moving a message there is how Gmail archives it.
            NameAttribute::Archive | NameAttribute::All => Some(Role::Archive),
            _ => None,
        });
        let is_inbox = name.eq_ignore_ascii_case("INBOX");
        let role = if is_inbox {
            Role::Inbox
        } else {
            attr_role.unwrap_or_else(|| guess_role(leaf))
        };
        let label = if is_inbox {
            "Inbox".to_string()
        } else {
            parts.join("/")
        };
        folders.push(Folder {
            name,
            label,
            role,
            depth: parts.len().saturating_sub(1),
            unseen: None,
        });
    }
    folders.sort_by_cached_key(|f| (f.role, f.label.to_lowercase()));

    for f in &mut folders {
        f.unseen = s
            .status(&f.name, "(UNSEEN)")
            .await
            .ok()
            .and_then(|m| m.unseen);
    }
    Ok(folders)
}

/// IMAP folder names use "modified UTF-7" (e.g. "&AUI-" = "ł"). Decode for display.
fn decode_utf7(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let Some(end) = rest.find('-') else {
            out.push('&');
            out.push_str(rest);
            return out;
        };
        let chunk = &rest[..end];
        rest = &rest[end + 1..];
        if chunk.is_empty() {
            out.push('&');
            continue;
        }
        let b64 = chunk.replace(',', "/");
        match base64::engine::general_purpose::STANDARD_NO_PAD.decode(b64) {
            Ok(bytes) => {
                let units: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_be_bytes(*c))
                    .collect();
                out.push_str(&String::from_utf16_lossy(&units));
            }
            Err(_) => {
                out.push('&');
                out.push_str(chunk);
                out.push('-');
            }
        }
    }
    out.push_str(rest);
    out
}

fn guess_role(leaf: &str) -> Role {
    let l = leaf.to_lowercase();
    if l == "inbox" {
        Role::Inbox
    } else if l.contains("draft") || l.contains("robocz") {
        Role::Drafts
    } else if l.contains("sent") || l.contains("wysłan") || l.contains("wyslan") {
        Role::Sent
    } else if l.contains("trash") || l.contains("deleted") || l.contains("kosz") {
        Role::Trash
    } else if l.contains("junk") || l.contains("spam") {
        Role::Junk
    } else if l.contains("archiv") || l.contains("archiw") {
        Role::Archive
    } else {
        Role::Other
    }
}

#[cfg(test)]
mod tests {
    use crate::mail::folders::{decode_utf7, guess_role};
    use crate::mail::model::Role;

    #[test]
    fn decodes_modified_utf7() {
        assert_eq!(decode_utf7("INBOX.Wys&AUI-ane"), "INBOX.Wysłane");
        assert_eq!(decode_utf7("A&-B"), "A&B");
        assert_eq!(decode_utf7("Plain"), "Plain");
        assert_eq!(decode_utf7("Broken&AUI"), "Broken&AUI");
    }

    #[test]
    fn guesses_roles_from_names() {
        assert_eq!(guess_role("INBOX"), Role::Inbox);
        assert_eq!(guess_role("Wysłane"), Role::Sent);
        assert_eq!(guess_role("Drafts"), Role::Drafts);
        assert_eq!(guess_role("spam"), Role::Junk);
        assert_eq!(guess_role("Projects"), Role::Other);
    }
}
