//! The Attach field: path parsing, loading files and path completion.

use std::path::PathBuf;

use crate::mail::Attachment;

/// Largest single file we are willing to load into memory.
const MAX_FILE: u64 = 100 * 1024 * 1024;

/// Splits the Attach field into paths: comma separated, `"quoted"` paths may contain commas.
pub(super) fn parse_paths(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let (mut current, mut quoted) = (String::new(), false);
    for character in text.chars() {
        match character {
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut current)),
            character => current.push(character),
        }
    }
    out.push(current);
    out.iter()
        .map(|path| path.trim())
        .filter(|path| !path.is_empty())
        .map(expand_home)
        .collect()
}

/// Reads every file named in the Attach field.
pub fn load_attachments(text: &str) -> Result<Vec<Attachment>, String> {
    parse_paths(text)
        .iter()
        .map(|path| {
            let shown = path.display();
            let meta = std::fs::metadata(path).map_err(|error| format!("{shown}: {error}"))?;
            if !meta.is_file() {
                return Err(format!("{shown} is not a file"));
            }
            if meta.len() > MAX_FILE {
                return Err(format!("{shown} is too large to attach"));
            }
            let data = std::fs::read(path).map_err(|error| format!("{shown}: {error}"))?;
            let name = path.file_name().map_or_else(
                || "attachment".into(),
                |file_name| file_name.to_string_lossy().into_owned(),
            );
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
    let size = bytes as f64;
    if size < KB {
        format!("{bytes} B")
    } else if size < KB * KB {
        format!("{:.0} KB", size / KB)
    } else {
        format!("{:.1} MB", size / (KB * KB))
    }
}

/// Splits the Attach text into what precedes the last path and that last path.
pub fn split_last_path(text: &str) -> (&str, &str) {
    let mut quoted = false;
    let mut cut = 0;
    for (index, character) in text.char_indices() {
        match character {
            '"' => quoted = !quoted,
            ',' if !quoted => cut = index + 1,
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
        Some(slash) => raw.split_at(slash + 1),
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
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with(prefix) || (name.starts_with('.') && !prefix.starts_with('.')) {
                return None;
            }
            let dir = entry.file_type().is_ok_and(|file_type| file_type.is_dir());
            Some(if dir { format!("{name}/") } else { name })
        })
        .collect();
    names.sort();
    let Some(first) = names.first() else {
        return (token.to_owned(), names);
    };
    let common = names.iter().skip(1).fold(first.clone(), |acc, name| {
        acc.chars()
            .zip(name.chars())
            .take_while(|(left, right)| left == right)
            .map(|(left, _)| left)
            .collect()
    });
    (format!("{quote}{dir_part}{common}"), names)
}

fn expand_home(path: &str) -> PathBuf {
    let home = || directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_path_buf());
    let is_sep = |character: char| character == '/' || (cfg!(windows) && character == '\\');
    match path.strip_prefix('~') {
        Some("") => home().unwrap_or_else(|| PathBuf::from(path)),
        Some(rest) if rest.starts_with(is_sep) => home().map_or_else(
            || PathBuf::from(path),
            |home_dir| home_dir.join(rest.trim_start_matches(is_sep)),
        ),
        _ => PathBuf::from(path),
    }
}
