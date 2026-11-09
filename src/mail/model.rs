//! Plain data types shared between the IMAP worker and the UI.

use base64::Engine;

use crate::mail::error::MailError;

/// Requests sent from the UI to the IMAP worker.
#[derive(Clone)]
pub enum Command {
    ListFolders,
    /// `page` 0 is the newest batch; higher pages go further back.
    FetchHeaders {
        folder: String,
        page: u32,
    },
    FetchMail {
        folder: String,
        uid: u32,
        /// Set `\\Seen` on the server when the message is opened.
        mark_read: bool,
    },
    /// Messages matching `query` (see `messages::search_criteria`), shown like a folder.
    Search {
        folder: String,
        query: String,
    },
    /// Cheap check for new mail: message counts only.
    Poll {
        folder: String,
    },
    SetFlag {
        folder: String,
        uids: Vec<u32>,
        flag: MailFlag,
        on: bool,
    },
    Send(Outgoing),
    /// Moves a message to another folder.
    Move {
        folder: String,
        uids: Vec<u32>,
        dest: String,
    },
    /// Permanently deletes a message.
    Expunge {
        folder: String,
        uids: Vec<u32>,
    },
    /// Stores a copy of a message in a folder (used for the Sent folder).
    Append {
        folder: String,
        raw: Vec<u8>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailFlag {
    Seen,
    Flagged,
}

/// A finished message ready for submission.
#[derive(Clone)]
pub struct Outgoing {
    /// Envelope sender.
    pub from: String,
    /// Envelope recipients: To, Cc and Bcc.
    pub recipients: Vec<String>,
    pub raw: Vec<u8>,
    /// Folder to store a copy in after sending, if the server doesn't do it itself.
    pub save_to: Option<String>,
}

/// Results sent from the IMAP worker back to the UI.
pub enum Event {
    Folders(Vec<Folder>),
    Headers {
        folder: String,
        page: u32,
        headers: Vec<Header>,
        /// Whether older messages exist beyond this page.
        has_more: bool,
    },
    Mail(Box<Mail>),
    Error(MailError),
    /// The message was submitted; `warning` is set if filing the Sent copy failed.
    Sent {
        warning: Option<String>,
    },
    SendFailed(MailError),
    /// Message counts of a folder, from `Command::Poll`.
    Polled {
        folder: String,
        exists: u32,
        uid_next: u32,
        unseen: u32,
    },
    /// A command with nothing to report finished.
    Done,
    /// A move or delete did not go through; the list should be reloaded.
    ActionFailed(MailError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Inbox,
    Drafts,
    Sent,
    Archive,
    Junk,
    Trash,
    Other,
}

pub struct Folder {
    /// Raw IMAP name, used for SELECT.
    pub name: String,
    /// Human label (decoded, without the INBOX. prefix).
    pub label: String,
    pub role: Role,
    pub depth: usize,
    pub unseen: Option<u32>,
}

/// One batch of headers, newest first.
pub struct HeaderPage {
    pub headers: Vec<Header>,
    pub has_more: bool,
}

pub struct Header {
    pub uid: u32,
    pub seen: bool,
    pub flagged: bool,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub date: String,
    /// Seconds since the Unix epoch from the `Date` header; 0 when missing or unparsable.
    pub timestamp: i64,
}

#[derive(Clone, Debug)]
pub struct Attachment {
    pub name: String,
    pub mime: String,
    pub cid: Option<String>,
    pub data: Vec<u8>,
}

impl Attachment {
    pub fn is_image(&self) -> bool {
        self.mime.starts_with("image/")
    }
}

/// An email address with an optional display name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Addr {
    pub name: Option<String>,
    pub email: String,
}

impl Addr {
    /// `Name <addr>` (name quoted when needed) or the bare address.
    pub fn display(&self) -> String {
        match self.name.as_deref().filter(|name| !name.is_empty()) {
            Some(name) if name.chars().any(|ch| "()<>[]:;@\\,.\"".contains(ch)) => {
                format!(
                    "\"{}\" <{}>",
                    name.replace('\\', "\\\\").replace('"', "\\\""),
                    self.email
                )
            }
            Some(name) => format!("{name} <{}>", self.email),
            None => self.email.clone(),
        }
    }
}

/// Header data needed to reply to or forward a message.
#[derive(Clone, Default)]
pub struct ReplyInfo {
    /// Without angle brackets.
    pub message_id: Option<String>,
    pub references: Vec<String>,
    pub from: Vec<Addr>,
    pub reply_to: Vec<Addr>,
    pub to: Vec<Addr>,
    pub cc: Vec<Addr>,
}

#[derive(Clone)]
pub struct Mail {
    pub folder: String,
    pub uid: u32,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub date: String,
    pub html: Option<String>,
    pub text: Option<String>,
    pub attachments: Vec<Attachment>,
    pub reply: ReplyInfo,
}

impl Mail {
    /// Full HTML with `cid:` references swapped for `data:` URIs, for the browser.
    pub fn html_for_browser(&self) -> Option<String> {
        let mut html = self.html.clone()?;
        for attachment in self
            .attachments
            .iter()
            .filter(|attachment| attachment.is_image())
        {
            if let Some(cid) = &attachment.cid {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&attachment.data);
                html = html.replace(
                    &format!("cid:{cid}"),
                    &format!("data:{};base64,{}", attachment.mime, b64),
                );
            }
        }
        Some(html)
    }
}

#[cfg(test)]
mod tests {
    use crate::mail::model::{Attachment, Mail};

    #[test]
    fn inlines_cid_images() {
        let mail = Mail {
            folder: String::new(),
            uid: 1,
            from: String::new(),
            to: String::new(),
            subject: String::new(),
            date: String::new(),
            html: Some("<img src=\"cid:logo\">".into()),
            text: None,
            reply: Default::default(),
            attachments: vec![Attachment {
                name: "logo.png".into(),
                mime: "image/png".into(),
                cid: Some("logo".into()),
                data: vec![1, 2, 3],
            }],
        };
        assert_eq!(
            mail.html_for_browser().unwrap(),
            "<img src=\"data:image/png;base64,AQID\">"
        );
    }
}
