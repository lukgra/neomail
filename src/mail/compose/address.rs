//! Parsing and validating address lists typed into the editor.

use super::Draft;
use crate::mail::Addr;

/// Splits `Name <a@b>, c@d` style input into addresses.
pub fn parse_addresses(input: &str) -> Result<Vec<Addr>, String> {
    let mut parts = Vec::new();
    let (mut current, mut quoted, mut angle, mut escaped) = (String::new(), false, false, false);
    for character in input.chars() {
        match character {
            _ if escaped => {
                escaped = false;
                current.push(character);
            }
            '\\' if quoted => {
                escaped = true;
                current.push(character);
            }
            '"' => {
                quoted = !quoted;
                current.push(character);
            }
            '<' if !quoted => {
                angle = true;
                current.push(character);
            }
            '>' if !quoted => {
                angle = false;
                current.push(character);
            }
            ',' | ';' if !quoted && !angle => parts.push(std::mem::take(&mut current)),
            _ => current.push(character),
        }
    }
    parts.push(current);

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
        && !email.chars().any(|character| {
            character.is_control() || character.is_whitespace() || "<>,;\"()\\".contains(character)
        })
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
    let inner: String = inner
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    (!inner.is_empty()).then_some(inner)
}
