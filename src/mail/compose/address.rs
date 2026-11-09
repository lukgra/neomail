//! Parsing and validating address lists typed into the editor.

use super::Draft;
use crate::mail::Addr;

/// Splits `Name <a@b>, c@d` style input into addresses.
pub fn parse_addresses(input: &str) -> Result<Vec<Addr>, String> {
    let mut parts = Vec::new();
    let (mut cur, mut quoted, mut angle, mut escaped) = (String::new(), false, false, false);
    for ch in input.chars() {
        match ch {
            _ if escaped => {
                escaped = false;
                cur.push(ch);
            }
            '\\' if quoted => {
                escaped = true;
                cur.push(ch);
            }
            '"' => {
                quoted = !quoted;
                cur.push(ch);
            }
            '<' if !quoted => {
                angle = true;
                cur.push(ch);
            }
            '>' if !quoted => {
                angle = false;
                cur.push(ch);
            }
            ',' | ';' if !quoted && !angle => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    parts.push(cur);

    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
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

/// Removes duplicate addresses (case-insensitive), keeping the first of each.
pub(super) fn dedupe(list: Vec<Addr>) -> Vec<Addr> {
    let mut seen: Vec<String> = Vec::new();
    list.into_iter()
        .filter(|address| {
            let key = address.email.to_lowercase();
            let fresh = !seen.contains(&key);
            seen.push(key);
            fresh
        })
        .collect()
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
            .any(|ch| ch.is_control() || ch.is_whitespace() || "<>,;\"()\\".contains(ch))
        && email.matches('@').count() == 1
        && email.split('@').all(|piece| !piece.is_empty())
        && email
            .rsplit('@')
            .next()
            .is_some_and(|domain| domain.contains('.') || domain == "localhost");
    if !valid {
        return Err(bad());
    }
    Ok(Addr {
        name,
        email: email.to_owned(),
    })
}

fn unquote(text: &str) -> Option<String> {
    let text = text.trim();
    let inner = text
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .map_or_else(
            || text.to_owned(),
            |rest| rest.replace("\\\"", "\"").replace("\\\\", "\\"),
        );
    let inner: String = inner.chars().filter(|ch| !ch.is_control()).collect();
    (!inner.is_empty()).then_some(inner)
}
