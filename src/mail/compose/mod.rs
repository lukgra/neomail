//! Outgoing mail: reply/forward drafts, address parsing, attachments and message assembly.

mod address;
mod attach;
mod build;

use address::dedupe;

use crate::mail::{Addr, Attachment, Mail};

pub use address::{parse_addresses, recipients};
pub use attach::{complete_path, human_size, load_attachments, split_last_path};
pub use build::build;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    New,
    Reply,
    ReplyAll,
    Forward,
}

#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    /// Comma-separated file paths typed in the Attach field.
    pub attach: String,
    /// Attachments of a forwarded message.
    pub carried: Vec<Attachment>,
    /// Message-ID being replied to, without angle brackets.
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
}

pub struct Sender {
    pub name: Option<String>,
    pub email: String,
}

/// The initial draft for composing `kind` of `mail`. `me` lists the user's own addresses.
pub fn draft_for(kind: Kind, mail: &Mail, me: &[&str]) -> Draft {
    let info = &mail.reply;
    match kind {
        Kind::New => Draft::default(),
        Kind::Reply | Kind::ReplyAll => {
            let from_me = info.from.iter().any(|address| is_me(address, me));
            let targets = if from_me && !info.to.is_empty() {
                info.to.clone()
            } else if !info.reply_to.is_empty() {
                info.reply_to.clone()
            } else {
                info.from.clone()
            };
            let mut to = dedupe(targets);
            let others: Vec<Addr> = to
                .iter()
                .filter(|address| !is_me(address, me))
                .cloned()
                .collect();
            if !others.is_empty() {
                to = others;
            }
            let mut cc = Vec::new();
            if kind == Kind::ReplyAll {
                cc = dedupe(info.to.iter().chain(&info.cc).cloned().collect());
                cc.retain(|address| {
                    !is_me(address, me)
                        && !to
                            .iter()
                            .any(|target| target.email.eq_ignore_ascii_case(&address.email))
                });
            }
            let who = info
                .from
                .first()
                .map_or_else(|| mail.from.clone(), Addr::display);
            let body = format!(
                "On {}, {who} wrote:\n{}\n\n",
                mail.date,
                quote(&plain_text(mail))
            );
            let mut references = info.references.clone();
            if let Some(id) = &info.message_id
                && !references.contains(id)
            {
                references.push(id.clone());
            }
            Draft {
                to: join(&to),
                cc: join(&cc),
                bcc: String::new(),
                subject: with_prefix(&mail.subject, "Re:"),
                body,
                in_reply_to: info.message_id.clone(),
                references,
                ..Draft::default()
            }
        }
        Kind::Forward => Draft {
            subject: with_prefix(&mail.subject, "Fwd:"),
            body: format!(
                "\n\n---------- Forwarded message ----------\nFrom: {}\nDate: {}\nSubject: {}\nTo: {}\n\n{}\n",
                mail.from,
                mail.date,
                mail.subject,
                mail.to,
                plain_text(mail).trim_end()
            ),
            carried: mail.attachments.clone(),
            ..Draft::default()
        },
    }
}

fn is_me(address: &Addr, me: &[&str]) -> bool {
    me.iter()
        .any(|own| own.eq_ignore_ascii_case(&address.email))
}

fn join(list: &[Addr]) -> String {
    list.iter()
        .map(Addr::display)
        .collect::<Vec<_>>()
        .join(", ")
}

/// `Re: x` / `Fwd: x`, without stacking prefixes that are already there.
fn with_prefix(subject: &str, prefix: &str) -> String {
    let trimmed = subject.trim();
    let lower = trimmed.to_lowercase();
    let has = match prefix {
        "Re:" => lower.starts_with("re:"),
        _ => lower.starts_with("fwd:") || lower.starts_with("fw:"),
    };
    if has {
        trimmed.to_owned()
    } else {
        format!("{prefix} {trimmed}")
    }
}

fn plain_text(mail: &Mail) -> String {
    match (&mail.text, &mail.html) {
        (Some(text), _) if !text.trim().is_empty() => text.replace('\r', ""),
        (_, Some(html)) => html2text::from_read(html.as_bytes(), 78).unwrap_or_default(),
        _ => String::new(),
    }
}

fn quote(text: &str) -> String {
    text.trim_end()
        .lines()
        .map(|line| {
            if line.trim().is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::attach::parse_paths;
    use super::build::{WRAP_WIDTH, wrap_for_send};
    use super::*;
    use crate::mail::ReplyInfo;

    fn addr(name: &str, email: &str) -> Addr {
        Addr {
            name: (!name.is_empty()).then(|| name.to_owned()),
            email: email.to_owned(),
        }
    }

    fn mail() -> Mail {
        Mail {
            folder: "INBOX".into(),
            uid: 1,
            from: "Ann <ann@x.org>".into(),
            to: "me@me.org, Bob <bob@x.org>".into(),
            subject: "Lunch?".into(),
            date: "2026-01-02 10:00".into(),
            html: None,
            text: Some("hello\n\nworld".into()),
            attachments: vec![],
            reply: ReplyInfo {
                message_id: Some("m2@x.org".into()),
                references: vec!["m1@x.org".into()],
                from: vec![addr("Ann", "ann@x.org")],
                reply_to: vec![],
                to: vec![addr("", "me@me.org"), addr("Bob", "bob@x.org")],
                cc: vec![addr("", "ANN@x.org"), addr("Cy", "cy@x.org")],
            },
        }
    }

    #[test]
    fn reply_threads_and_quotes() {
        let draft = draft_for(Kind::Reply, &mail(), &["me@me.org"]);
        assert_eq!(draft.to, "Ann <ann@x.org>");
        assert_eq!(draft.cc, "");
        assert_eq!(draft.subject, "Re: Lunch?");
        assert_eq!(draft.in_reply_to.as_deref(), Some("m2@x.org"));
        assert_eq!(draft.references, vec!["m1@x.org", "m2@x.org"]);
        assert!(
            draft
                .body
                .starts_with("On 2026-01-02 10:00, Ann <ann@x.org> wrote:\n> hello\n>\n> world")
        );
    }

    #[test]
    fn reply_all_drops_me_and_duplicates() {
        let draft = draft_for(Kind::ReplyAll, &mail(), &["me@me.org"]);
        assert_eq!(draft.to, "Ann <ann@x.org>");
        assert_eq!(draft.cc, "Bob <bob@x.org>, Cy <cy@x.org>");
    }

    #[test]
    fn replying_to_own_mail_targets_recipients() {
        let mut message = mail();
        message.reply.from = vec![addr("Me", "me@me.org")];
        let draft = draft_for(Kind::Reply, &message, &["me@me.org"]);
        assert_eq!(draft.to, "Bob <bob@x.org>");
    }

    #[test]
    fn prefixes_are_not_stacked() {
        assert_eq!(with_prefix("RE: hi", "Re:"), "RE: hi");
        assert_eq!(with_prefix("hi", "Fwd:"), "Fwd: hi");
        assert_eq!(with_prefix("Fw: hi", "Fwd:"), "Fw: hi");
    }

    #[test]
    fn parses_addresses() {
        let list = parse_addresses("a@b.com, \"Doe, John\" <j@d.org>; Eve <e@f.io>").unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[1].name.as_deref(), Some("Doe, John"));
        assert_eq!(list[1].email, "j@d.org");
        assert!(parse_addresses("nope").is_err());
        assert!(parse_addresses("a@b").is_err());
        assert!(parse_addresses("a b@c.com").is_err());
        assert!(parse_addresses("").unwrap().is_empty());
    }

    #[test]
    fn display_round_trips() {
        let address = addr("Doe, John", "j@d.org");
        assert_eq!(parse_addresses(&address.display()).unwrap(), vec![address]);
    }

    #[test]
    fn wraps_long_lines_and_keeps_quotes() {
        let long = "word ".repeat(30);
        let out = wrap_for_send(&format!("> {long}"));
        assert!(
            out.lines()
                .all(|line| line.chars().count() <= WRAP_WIDTH && line.starts_with("> "))
        );
        assert_eq!(wrap_for_send("short"), "short");
        let url = format!("see {}", "x".repeat(100));
        assert_eq!(wrap_for_send(&url).lines().count(), 2);
    }

    #[test]
    fn parses_attach_paths() {
        let paths = parse_paths("/tmp/a.txt, \"/tmp/b, c.txt\" ,, ~/d.pdf");
        assert_eq!(paths[0], PathBuf::from("/tmp/a.txt"));
        assert_eq!(paths[1], PathBuf::from("/tmp/b, c.txt"));
        assert_eq!(paths.len(), 3);
        assert!(paths[2].is_absolute() || paths[2].starts_with("~"));
        assert_eq!(split_last_path("/a, /b/c"), ("/a, ", "/b/c"));
        assert_eq!(split_last_path("only"), ("", "only"));
        assert_eq!(split_last_path("\"x, y\", z"), ("\"x, y\", ", "z"));
    }

    #[test]
    fn loads_and_completes_files() {
        let dir = std::env::temp_dir().join(format!("neomail-attach-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::write(dir.join("report-1.pdf"), b"%PDF").unwrap();
        std::fs::write(dir.join("report-2.pdf"), b"%PDF").unwrap();
        let dir_text = dir.display();

        let files = load_attachments(&format!("{dir_text}/report-1.pdf")).unwrap();
        assert_eq!(files[0].name, "report-1.pdf");
        assert_eq!(files[0].mime, "application/pdf");
        assert!(load_attachments(&format!("{dir_text}/missing.txt")).is_err());
        assert!(
            load_attachments(&format!("{dir_text}/docs"))
                .unwrap_err()
                .contains("not a file")
        );

        let (done, all) = complete_path(&format!("{dir_text}/rep"));
        assert_eq!(done, format!("{dir_text}/report-"));
        assert_eq!(all.len(), 2);
        let (done, _) = complete_path(&format!("{dir_text}/do"));
        assert_eq!(done, format!("{dir_text}/docs/"));
        let (same, none) = complete_path(&format!("{dir_text}/zzz"));
        assert_eq!(same, format!("{dir_text}/zzz"));
        assert!(none.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn attachments_end_up_in_the_message() {
        let sender = Sender {
            name: None,
            email: "me@me.org".into(),
        };
        let draft = Draft {
            to: "a@b.com".into(),
            body: "see attached".into(),
            ..Draft::default()
        };
        let file = Attachment {
            name: "notes.txt".into(),
            mime: "text/plain".into(),
            cid: None,
            data: b"hello".to_vec(),
        };
        let raw =
            String::from_utf8_lossy(&build(&draft, &sender, &[file]).unwrap().raw).to_string();
        assert!(raw.contains("multipart/mixed"));
        assert!(raw.contains("notes.txt"));
    }

    #[test]
    fn builds_message_without_bcc_header() {
        let draft = Draft {
            to: "a@b.com".into(),
            bcc: "secret@b.com".into(),
            subject: "Héllo".into(),
            body: "hi".into(),
            in_reply_to: Some("m2@x.org".into()),
            references: vec!["m1@x.org".into(), "m2@x.org".into()],
            ..Draft::default()
        };
        let sender = Sender {
            name: Some("Me".into()),
            email: "me@me.org".into(),
        };
        let out = build(&draft, &sender, &[]).unwrap();
        let text = String::from_utf8_lossy(&out.raw).to_string();
        assert_eq!(out.recipients, vec!["a@b.com", "secret@b.com"]);
        assert!(!text.to_lowercase().contains("bcc"));
        assert!(!text.contains("secret@b.com"));
        assert!(text.contains("In-Reply-To: <m2@x.org>"));
        assert!(text.contains("References: <m1@x.org> <m2@x.org>"));
        assert!(text.contains("@me.org>"));
        assert!(build(&Draft::default(), &sender, &[]).is_err());
    }
}
