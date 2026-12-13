//! Search queries: translating the user's text into IMAP SEARCH criteria.

use futures::TryStreamExt;

use super::actions::uid_set;
use super::headers::{FolderIndex, index_page};
use crate::mail::error::Result;
use crate::mail::imap::client::Session;
use crate::mail::model::HeaderPage;

/// Runs a search in `folder` and makes its results the folder index, so paging
/// works like in a normal folder. Returns the first page.
pub async fn search(
    session: &mut Session,
    index: &mut Option<FolderIndex>,
    folder: &str,
    query: &str,
) -> Result<HeaderPage> {
    let criteria = search_criteria(query);
    session.select(folder).await?;
    let found: Vec<u32> = session.uid_search(&criteria).await?.into_iter().collect();
    let mut entries: Vec<(i64, u32)> = Vec::new();
    if !found.is_empty() {
        let fetches: Vec<_> = session
            .uid_fetch(uid_set(&found), "(UID INTERNALDATE)")
            .await?
            .try_collect()
            .await?;
        entries = fetches
            .iter()
            .filter_map(|fetch| {
                Some((
                    fetch.internal_date().map_or(0, |date| date.timestamp()),
                    fetch.uid?,
                ))
            })
            .collect();
        entries.sort_unstable_by_key(|&entry| std::cmp::Reverse(entry));
    }
    *index = Some(FolderIndex {
        folder: folder.to_owned(),
        uids: entries.into_iter().map(|(_, uid)| uid).collect(),
    });
    index_page(session, index.as_ref(), folder, 0).await
}

/// Turns what the user typed into an IMAP SEARCH expression.
///
/// Plain words match From, To or Subject; `from:`, `to:`, `subject:` and `body:`
/// narrow that; `unread`, `starred`, `since:YYYY-MM-DD` and `before:YYYY-MM-DD`
/// are filters. All terms must match.
pub fn search_criteria(query: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for token in tokens(query) {
        let lower = token.to_lowercase();
        let term = match lower.as_str() {
            "unread" => "UNSEEN".to_owned(),
            "starred" | "flagged" => "FLAGGED".to_owned(),
            _ => match token.split_once(':') {
                Some((key, value)) if !value.is_empty() => match key.to_lowercase().as_str() {
                    "from" => format!("FROM {}", quote(value)),
                    "to" => format!("TO {}", quote(value)),
                    "subject" => format!("SUBJECT {}", quote(value)),
                    "body" => format!("BODY {}", quote(value)),
                    "since" => match imap_date(value) {
                        Some(date) => format!("SINCE {date}"),
                        None => any_header(&token),
                    },
                    "before" => match imap_date(value) {
                        Some(date) => format!("BEFORE {date}"),
                        None => any_header(&token),
                    },
                    _ => any_header(&token),
                },
                _ => any_header(&token),
            },
        };
        parts.push(term);
    }
    if parts.is_empty() {
        parts.push("ALL".into());
    }
    let joined = parts.join(" ");
    if joined.is_ascii() {
        joined
    } else {
        format!("CHARSET UTF-8 {joined}")
    }
}

/// Splits on whitespace, keeping `"quoted phrases"` (and `key:"a phrase"`) together.
fn tokens(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut current, mut quoted) = (String::new(), false);
    for character in query.chars() {
        match character {
            '"' => quoted = !quoted,
            character if character.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            character => current.push(character),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn quote(text: &str) -> String {
    let clean: String = text
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    format!("\"{}\"", clean.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `2026-01-31` -> `31-Jan-2026`.
fn imap_date(text: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut pieces = text.split('-');
    let (year, month, day) = (pieces.next()?, pieces.next()?, pieces.next()?);
    let (year, month, day): (u32, usize, u32) =
        (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    (pieces.next().is_none() && (1..=12).contains(&month) && (1..=31).contains(&day) && year > 1900)
        .then(|| format!("{day}-{}-{year}", MONTHS[month - 1]))
}

fn any_header(word: &str) -> String {
    let quoted = quote(word);
    format!("OR OR FROM {quoted} TO {quoted} SUBJECT {quoted}")
}

#[cfg(test)]
mod tests {
    use super::search_criteria;

    #[test]
    fn plain_words_search_headers() {
        assert_eq!(
            search_criteria("invoice"),
            "OR OR FROM \"invoice\" TO \"invoice\" SUBJECT \"invoice\""
        );
    }

    #[test]
    fn prefixes_and_filters() {
        assert_eq!(
            search_criteria("from:ann unread since:2026-01-05 body:\"big cat\""),
            "FROM \"ann\" UNSEEN SINCE 5-Jan-2026 BODY \"big cat\""
        );
        assert_eq!(search_criteria("   "), "ALL");
    }

    #[test]
    fn quotes_are_escaped_and_controls_removed() {
        let criteria = search_criteria("subject:a\"b\r\nX LOGOUT");
        assert!(!criteria.contains('\r') && !criteria.contains('\n'));
        assert!(criteria.starts_with("SUBJECT \"abX"));
    }

    #[test]
    fn non_ascii_uses_utf8_charset() {
        assert!(search_criteria("zażółć").starts_with("CHARSET UTF-8 "));
    }

    #[test]
    fn bad_dates_fall_back_to_text() {
        assert!(search_criteria("since:soon").starts_with("OR OR"));
    }
}
