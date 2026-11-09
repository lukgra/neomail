//! Building outgoing mail: reply/forward drafts, address parsing and message assembly.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use mail_builder::MessageBuilder;
use mail_builder::headers::address::{Address, EmailAddress};
use sha2::{Digest, Sha256};

use crate::mail::{Addr, Attachment, Mail, Outgoing};

/// Column at which outgoing plain text is wrapped.
const WRAP_WIDTH: usize = 72;

/// Largest single file we are willing to load into memory.
const MAX_FILE: u64 = 100 * 1024 * 1024;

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
            let from_me = info.from.iter().any(|a| is_me(a, me));
            let targets = if from_me && !info.to.is_empty() {
                info.to.clone()
            } else if !info.reply_to.is_empty() {
                info.reply_to.clone()
            } else {
                info.from.clone()
            };
            let mut to = dedupe(targets);
            let others: Vec<Addr> = to.iter().filter(|a| !is_me(a, me)).cloned().collect();
            if !others.is_empty() {
                to = others;
            }
            let mut cc = Vec::new();
            if kind == Kind::ReplyAll {
                cc = dedupe(info.to.iter().chain(&info.cc).cloned().collect());
                cc.retain(|a| {
                    !is_me(a, me) && !to.iter().any(|t| t.email.eq_ignore_ascii_case(&a.email))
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

/// Splits `Name <a@b>, c@d` style input into addresses.
pub fn parse_addresses(input: &str) -> Result<Vec<Addr>, String> {
    let mut parts = Vec::new();
    let (mut cur, mut quoted, mut angle, mut escaped) = (String::new(), false, false, false);
    for c in input.chars() {
        match c {
            _ if escaped => {
                escaped = false;
                cur.push(c);
            }
            '\\' if quoted => {
                escaped = true;
                cur.push(c);
            }
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            '<' if !quoted => {
                angle = true;
                cur.push(c);
            }
            '>' if !quoted => {
                angle = false;
                cur.push(c);
            }
            ',' | ';' if !quoted && !angle => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    parts.push(cur);

    parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .map(parse_one)
        .collect()
}

/// All envelope recipients of a draft (To, Cc, Bcc), validated and deduplicated.
pub fn recipients(draft: &Draft) -> Result<Vec<Addr>, String> {
    let mut all = parse_addresses(&draft.to)?;
    all.extend(parse_addresses(&draft.cc)?);
    all.extend(parse_addresses(&draft.bcc)?);
    if all.is_empty() {
        return Err("add at least one recipient".into());
    }
    Ok(dedupe(all))
}

/// Wraps long lines at `WRAP_WIDTH`, keeping quote markers and indentation.
pub fn wrap_for_send(text: &str) -> String {
    text.replace('\r', "")
        .split('\n')
        .map(wrap_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Splits the Attach field into paths: comma separated, `"quoted"` paths may contain commas.
pub fn parse_paths(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let (mut cur, mut quoted) = (String::new(), false);
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    out.push(cur);
    out.iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .map(expand_home)
        .collect()
}

/// Reads every file named in the Attach field.
pub fn load_attachments(text: &str) -> Result<Vec<Attachment>, String> {
    parse_paths(text)
        .iter()
        .map(|path| {
            let shown = path.display();
            let meta = std::fs::metadata(path).map_err(|e| format!("{shown}: {e}"))?;
            if !meta.is_file() {
                return Err(format!("{shown} is not a file"));
            }
            if meta.len() > MAX_FILE {
                return Err(format!("{shown} is too large to attach"));
            }
            let data = std::fs::read(path).map_err(|e| format!("{shown}: {e}"))?;
            let name = path
                .file_name()
                .map_or_else(|| "attachment".into(), |n| n.to_string_lossy().into_owned());
            Ok(Attachment {
                name,
                mime: mime_guess::from_path(path)
                    .first_or_octet_stream()
                    .essence_str()
                    .to_owned(),
                cid: None,
                data,
            })
        })
        .collect()
}

/// "1.2 MB" style size.
pub fn human_size(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{:.1} MB", b / (KB * KB))
    }
}

/// Splits the Attach text into what precedes the last path and that last path.
pub fn split_last_path(text: &str) -> (&str, &str) {
    let mut quoted = false;
    let mut cut = 0;
    for (i, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => cut = i + 1,
            _ => {}
        }
    }
    let (head, tail) = text.split_at(cut);
    let trimmed = tail.trim_start();
    (&text[..head.len() + (tail.len() - trimmed.len())], trimmed)
}

/// Completes a partly typed path. Returns the new text for it and all candidates.
pub fn complete_path(token: &str) -> (String, Vec<String>) {
    let (quote, raw) = match token.strip_prefix('"') {
        Some(rest) => ("\"", rest),
        None => ("", token),
    };
    let (dir_part, prefix) = match raw.rfind('/') {
        Some(i) => raw.split_at(i + 1),
        None => ("", raw),
    };
    let dir = if dir_part.is_empty() {
        PathBuf::from(".")
    } else {
        expand_home(dir_part)
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return (token.to_owned(), Vec::new());
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with(prefix) || (name.starts_with('.') && !prefix.starts_with('.')) {
                return None;
            }
            let dir = e.file_type().is_ok_and(|t| t.is_dir());
            Some(if dir { format!("{name}/") } else { name })
        })
        .collect();
    names.sort();
    let Some(first) = names.first() else {
        return (token.to_owned(), names);
    };
    let common = names.iter().skip(1).fold(first.clone(), |acc, n| {
        acc.chars()
            .zip(n.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a)
            .collect()
    });
    (format!("{quote}{dir_part}{common}"), names)
}

/// Assembles the final RFC 5322 message and its envelope.
pub fn build(
    draft: &Draft,
    sender: &Sender,
    attachments: &[Attachment],
) -> Result<Outgoing, String> {
    let all = recipients(draft)?;
    let to = parse_addresses(&draft.to)?;
    let cc = parse_addresses(&draft.cc)?;
    let subject: String = draft.subject.chars().filter(|c| !c.is_control()).collect();
    let subject = subject.trim().to_owned();

    let from = Addr {
        name: sender.name.clone(),
        email: sender.email.clone(),
    };
    let mut b = MessageBuilder::new()
        .from(address(&from))
        .subject(subject.clone())
        .message_id(message_id(&sender.email, &subject))
        .text_body(wrap_for_send(&draft.body));
    if !to.is_empty() {
        b = b.to(address_list(to));
    }
    if !cc.is_empty() {
        b = b.cc(address_list(cc));
    }
    if let Some(id) = &draft.in_reply_to {
        b = b.in_reply_to(id.clone());
    }
    if !draft.references.is_empty() {
        b = b.references(draft.references.clone());
    }
    for a in attachments {
        let name: String = a.name.chars().filter(|c| !c.is_control()).collect();
        b = b.attachment(a.mime.clone(), name, a.data.clone());
    }
    let raw = b.write_to_vec().map_err(|e| e.to_string())?;
    Ok(Outgoing {
        from: sender.email.clone(),
        recipients: all.into_iter().map(|a| a.email).collect(),
        raw,
        save_to: None,
    })
}

fn is_me(a: &Addr, me: &[&str]) -> bool {
    me.iter().any(|m| m.eq_ignore_ascii_case(&a.email))
}

/// Removes duplicate addresses (case-insensitive), keeping the first of each.
fn dedupe(list: Vec<Addr>) -> Vec<Addr> {
    let mut seen: Vec<String> = Vec::new();
    list.into_iter()
        .filter(|a| {
            let key = a.email.to_lowercase();
            let fresh = !seen.contains(&key);
            seen.push(key);
            fresh
        })
        .collect()
}

fn join(list: &[Addr]) -> String {
    list.iter()
        .map(Addr::display)
        .collect::<Vec<_>>()
        .join(", ")
}

/// `Re: x` / `Fwd: x`, without stacking prefixes that are already there.
fn with_prefix(subject: &str, prefix: &str) -> String {
    let s = subject.trim();
    let lower = s.to_lowercase();
    let has = match prefix {
        "Re:" => lower.starts_with("re:"),
        _ => lower.starts_with("fwd:") || lower.starts_with("fw:"),
    };
    if has {
        s.to_owned()
    } else {
        format!("{prefix} {s}")
    }
}

fn plain_text(mail: &Mail) -> String {
    match (&mail.text, &mail.html) {
        (Some(t), _) if !t.trim().is_empty() => t.replace('\r', ""),
        (_, Some(h)) => html2text::from_read(h.as_bytes(), 78).unwrap_or_default(),
        _ => String::new(),
    }
}

fn quote(text: &str) -> String {
    text.trim_end()
        .lines()
        .map(|l| {
            if l.trim().is_empty() {
                ">".to_owned()
            } else {
                format!("> {l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_one(part: &str) -> Result<Addr, String> {
    let bad = || format!("'{part}' is not a valid address");
    let (name, email) = match (part.rfind('<'), part.ends_with('>')) {
        (Some(open), true) => {
            let name = unquote(part[..open].trim());
            (name, part[open + 1..part.len() - 1].trim())
        }
        (None, false) => (None, part),
        _ => return Err(bad()),
    };
    let valid = email.is_ascii()
        && !email
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "<>,;\"()\\".contains(c))
        && email.matches('@').count() == 1
        && email.split('@').all(|p| !p.is_empty())
        && email
            .rsplit('@')
            .next()
            .is_some_and(|d| d.contains('.') || d == "localhost");
    if !valid {
        return Err(bad());
    }
    Ok(Addr {
        name,
        email: email.to_owned(),
    })
}

fn unquote(s: &str) -> Option<String> {
    let s = s.trim();
    let inner = s
        .strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .map_or_else(
            || s.to_owned(),
            |r| r.replace("\\\"", "\"").replace("\\\\", "\\"),
        );
    let inner: String = inner.chars().filter(|c| !c.is_control()).collect();
    (!inner.is_empty()).then_some(inner)
}

fn address(a: &Addr) -> Address<'static> {
    Address::Address(EmailAddress {
        name: a.name.clone().map(Cow::Owned),
        email: Cow::Owned(a.email.clone()),
    })
}

fn address_list(list: Vec<Addr>) -> Address<'static> {
    Address::List(list.iter().map(address).collect())
}

fn message_id(sender: &str, subject: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut h = Sha256::new();
    h.update(nanos.to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    h.update(COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    h.update(subject.as_bytes());
    let token: String = h
        .finalize()
        .iter()
        .take(12)
        .map(|b| format!("{b:02x}"))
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
        .find(|&(_, c)| c != ' ' && c != '>' && c != '\t')
        .map_or(line.len(), |(i, _)| i);
    let (prefix, content) = line.split_at(content_start);
    if !prefix.contains('>') && (prefix.starts_with("    ") || prefix.starts_with('\t')) {
        return line.to_owned(); // preformatted
    }
    let mut out = String::new();
    let mut cur = prefix.to_owned();
    let mut cur_has_word = false;
    for word in content.split(' ').filter(|w| !w.is_empty()) {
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

fn expand_home(p: &str) -> PathBuf {
    let home = || directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf());
    let is_sep = |c: char| c == '/' || (cfg!(windows) && c == '\\');
    match p.strip_prefix('~') {
        Some("") => home().unwrap_or_else(|| PathBuf::from(p)),
        Some(rest) if rest.starts_with(is_sep) => home()
            .map(|h| h.join(rest.trim_start_matches(is_sep)))
            .unwrap_or_else(|| PathBuf::from(p)),
        _ => PathBuf::from(p),
    }
}

#[cfg(test)]
mod tests {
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
        let d = draft_for(Kind::Reply, &mail(), &["me@me.org"]);
        assert_eq!(d.to, "Ann <ann@x.org>");
        assert_eq!(d.cc, "");
        assert_eq!(d.subject, "Re: Lunch?");
        assert_eq!(d.in_reply_to.as_deref(), Some("m2@x.org"));
        assert_eq!(d.references, vec!["m1@x.org", "m2@x.org"]);
        assert!(
            d.body
                .starts_with("On 2026-01-02 10:00, Ann <ann@x.org> wrote:\n> hello\n>\n> world")
        );
    }

    #[test]
    fn reply_all_drops_me_and_duplicates() {
        let d = draft_for(Kind::ReplyAll, &mail(), &["me@me.org"]);
        assert_eq!(d.to, "Ann <ann@x.org>");
        assert_eq!(d.cc, "Bob <bob@x.org>, Cy <cy@x.org>");
    }

    #[test]
    fn replying_to_own_mail_targets_recipients() {
        let mut m = mail();
        m.reply.from = vec![addr("Me", "me@me.org")];
        let d = draft_for(Kind::Reply, &m, &["me@me.org"]);
        assert_eq!(d.to, "Bob <bob@x.org>");
    }

    #[test]
    fn prefixes_are_not_stacked() {
        assert_eq!(with_prefix("RE: hi", "Re:"), "RE: hi");
        assert_eq!(with_prefix("hi", "Fwd:"), "Fwd: hi");
        assert_eq!(with_prefix("Fw: hi", "Fwd:"), "Fw: hi");
    }

    #[test]
    fn parses_addresses() {
        let l = parse_addresses("a@b.com, \"Doe, John\" <j@d.org>; Eve <e@f.io>").unwrap();
        assert_eq!(l.len(), 3);
        assert_eq!(l[1].name.as_deref(), Some("Doe, John"));
        assert_eq!(l[1].email, "j@d.org");
        assert!(parse_addresses("nope").is_err());
        assert!(parse_addresses("a@b").is_err());
        assert!(parse_addresses("a b@c.com").is_err());
        assert!(parse_addresses("").unwrap().is_empty());
    }

    #[test]
    fn display_round_trips() {
        let a = addr("Doe, John", "j@d.org");
        assert_eq!(parse_addresses(&a.display()).unwrap(), vec![a]);
    }

    #[test]
    fn wraps_long_lines_and_keeps_quotes() {
        let long = "word ".repeat(30);
        let out = wrap_for_send(&format!("> {long}"));
        assert!(
            out.lines()
                .all(|l| l.chars().count() <= WRAP_WIDTH && l.starts_with("> "))
        );
        assert_eq!(wrap_for_send("short"), "short");
        let url = format!("see {}", "x".repeat(100));
        assert_eq!(wrap_for_send(&url).lines().count(), 2);
    }

    #[test]
    fn parses_attach_paths() {
        let p = parse_paths("/tmp/a.txt, \"/tmp/b, c.txt\" ,, ~/d.pdf");
        assert_eq!(p[0], PathBuf::from("/tmp/a.txt"));
        assert_eq!(p[1], PathBuf::from("/tmp/b, c.txt"));
        assert_eq!(p.len(), 3);
        assert!(p[2].is_absolute() || p[2].starts_with("~"));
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
        let d = dir.display();

        let files = load_attachments(&format!("{d}/report-1.pdf")).unwrap();
        assert_eq!(files[0].name, "report-1.pdf");
        assert_eq!(files[0].mime, "application/pdf");
        assert!(load_attachments(&format!("{d}/missing.txt")).is_err());
        assert!(
            load_attachments(&format!("{d}/docs"))
                .unwrap_err()
                .contains("not a file")
        );

        let (done, all) = complete_path(&format!("{d}/rep"));
        assert_eq!(done, format!("{d}/report-"));
        assert_eq!(all.len(), 2);
        let (done, _) = complete_path(&format!("{d}/do"));
        assert_eq!(done, format!("{d}/docs/"));
        let (same, none) = complete_path(&format!("{d}/zzz"));
        assert_eq!(same, format!("{d}/zzz"));
        assert!(none.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn attachments_end_up_in_the_message() {
        let s = Sender {
            name: None,
            email: "me@me.org".into(),
        };
        let d = Draft {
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
        let raw = String::from_utf8_lossy(&build(&d, &s, &[file]).unwrap().raw).to_string();
        assert!(raw.contains("multipart/mixed"));
        assert!(raw.contains("notes.txt"));
    }

    #[test]
    fn builds_message_without_bcc_header() {
        let d = Draft {
            to: "a@b.com".into(),
            bcc: "secret@b.com".into(),
            subject: "Héllo".into(),
            body: "hi".into(),
            in_reply_to: Some("m2@x.org".into()),
            references: vec!["m1@x.org".into(), "m2@x.org".into()],
            ..Draft::default()
        };
        let s = Sender {
            name: Some("Me".into()),
            email: "me@me.org".into(),
        };
        let out = build(&d, &s, &[]).unwrap();
        let text = String::from_utf8_lossy(&out.raw).to_string();
        assert_eq!(out.recipients, vec!["a@b.com", "secret@b.com"]);
        assert!(!text.to_lowercase().contains("bcc"));
        assert!(!text.contains("secret@b.com"));
        assert!(text.contains("In-Reply-To: <m2@x.org>"));
        assert!(text.contains("References: <m1@x.org> <m2@x.org>"));
        assert!(text.contains("@me.org>"));
        assert!(build(&Draft::default(), &s, &[]).is_err());
    }
}
