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
    },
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
    pub from: String,
    pub to: String,
    pub subject: String,
    pub date: String,
    /// Seconds since the Unix epoch from the `Date` header; 0 when missing or unparsable.
    pub timestamp: i64,
}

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
}

impl Mail {
    /// Full HTML with `cid:` references swapped for `data:` URIs, for the browser.
    pub fn html_for_browser(&self) -> Option<String> {
        let mut html = self.html.clone()?;
        for a in self.attachments.iter().filter(|a| a.is_image()) {
            if let Some(cid) = &a.cid {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&a.data);
                html = html.replace(
                    &format!("cid:{cid}"),
                    &format!("data:{};base64,{}", a.mime, b64),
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
