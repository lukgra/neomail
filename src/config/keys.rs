//! Key bindings: a leader key opens a which-key style menu of (multi-key) sequences.
//!
//! Only the leader sequences are configurable; navigation keys inside screens are fixed.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde::Deserialize;

const ACTIONS: &[(&str, Action, &str)] = &[
    ("compose", Action::Compose, "compose"),
    ("reply", Action::Reply, "reply"),
    ("reply_all", Action::ReplyAll, "reply all"),
    ("forward", Action::Forward, "forward"),
    ("refresh", Action::Refresh, "refresh"),
    ("accounts", Action::Accounts, "accounts"),
    ("quit", Action::Quit, "quit"),
    ("sort", Action::Sort, "cycle sort"),
    ("reverse", Action::Reverse, "reverse order"),
    ("unread", Action::Unread, "unread only"),
    ("delete", Action::Delete, "delete"),
    ("force_delete", Action::ForceDelete, "delete for good"),
    ("archive", Action::Archive, "archive"),
    ("spam", Action::Spam, "spam / not spam"),
    ("toggle_read", Action::ToggleRead, "read / unread"),
    ("toggle_star", Action::ToggleStar, "star"),
    ("starred", Action::Starred, "starred only"),
    ("search", Action::Search, "search"),
];

const DEFAULTS: &[(&str, &str)] = &[
    ("c", "compose"),
    ("r", "reply"),
    ("a", "reply_all"),
    ("f", "forward"),
    ("d", "delete"),
    ("D", "force_delete"),
    ("e", "archive"),
    ("!", "spam"),
    ("m", "toggle_read"),
    ("*", "toggle_star"),
    ("/", "search"),
    ("v f", "starred"),
    ("g", "refresh"),
    ("A", "accounts"),
    ("q", "quit"),
    ("v s", "sort"),
    ("v o", "reverse"),
    ("v u", "unread"),
];

/// Names shown for prefixes that lead to a sub-menu.
const GROUPS: &[(&str, &str)] = &[("v", "view")];

/// The `[keys]` table in `config.toml`.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeysConfig {
    /// Key that opens the menu. Defaults to `space`.
    #[serde(default)]
    pub leader: Option<String>,
    /// Key sequence (keys separated by spaces) -> action name, or `none` to unbind a default.
    #[serde(default)]
    pub bindings: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub code: KeyCode,
    pub ctrl: bool,
    pub alt: bool,
}

impl From<KeyEvent> for Key {
    fn from(event: KeyEvent) -> Self {
        Key {
            code: event.code,
            ctrl: event.modifiers.contains(KeyModifiers::CONTROL),
            alt: event.modifiers.contains(KeyModifiers::ALT),
        }
    }
}

impl Key {
    pub fn parse(text: &str) -> Result<Key> {
        let mut rest = text.trim();
        let (mut ctrl, mut alt) = (false, false);
        loop {
            let lower = rest.to_lowercase();
            if lower.starts_with("ctrl-") && rest.len() > 5 {
                ctrl = true;
                rest = &rest[5..];
            } else if lower.starts_with("alt-") && rest.len() > 4 {
                alt = true;
                rest = &rest[4..];
            } else {
                break;
            }
        }
        let code = match rest.to_lowercase().as_str() {
            "space" => KeyCode::Char(' '),
            "enter" | "return" => KeyCode::Enter,
            "esc" | "escape" => KeyCode::Esc,
            "tab" => KeyCode::Tab,
            "backspace" => KeyCode::Backspace,
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            function
                if function.starts_with('f')
                    && function.len() > 1
                    && function[1..].chars().all(|digit| digit.is_ascii_digit()) =>
            {
                KeyCode::F(function[1..].parse().context("bad function key")?)
            }
            _ => {
                let mut chars = rest.chars();
                match (chars.next(), chars.next()) {
                    (Some(character), None) => KeyCode::Char(character),
                    _ => bail!("unknown key '{text}'"),
                }
            }
        };
        Ok(Key { code, ctrl, alt })
    }

    pub fn display(&self) -> String {
        let name = match self.code {
            KeyCode::Char(' ') => "space".to_owned(),
            KeyCode::Char(character) => character.to_string(),
            KeyCode::Enter => "enter".into(),
            KeyCode::Esc => "esc".into(),
            KeyCode::Tab => "tab".into(),
            KeyCode::Backspace => "backspace".into(),
            KeyCode::Up => "up".into(),
            KeyCode::Down => "down".into(),
            KeyCode::Left => "left".into(),
            KeyCode::Right => "right".into(),
            KeyCode::F(number) => format!("f{number}"),
            other => format!("{other:?}").to_lowercase(),
        };
        format!(
            "{}{}{name}",
            if self.ctrl { "ctrl-" } else { "" },
            if self.alt { "alt-" } else { "" }
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Compose,
    Reply,
    ReplyAll,
    Forward,
    Refresh,
    Accounts,
    Quit,
    Sort,
    Reverse,
    Unread,
    Delete,
    ForceDelete,
    Archive,
    Spam,
    ToggleRead,
    ToggleStar,
    Starred,
    Search,
}

impl Action {
    fn from_name(name: &str) -> Option<Action> {
        let name = name.trim().to_lowercase().replace('-', "_");
        ACTIONS
            .iter()
            .find(|entry| entry.0 == name)
            .map(|entry| entry.1)
    }

    fn label(self) -> &'static str {
        ACTIONS
            .iter()
            .find(|entry| entry.1 == self)
            .map_or("", |entry| entry.2)
    }
}

pub enum Step {
    Run(Action),
    /// A valid prefix; wait for more keys.
    Pending,
    Unbound,
}

pub struct Keymap {
    pub leader: Key,
    bindings: Vec<(Vec<Key>, Action)>,
}

impl Keymap {
    pub fn from_config(cfg: &KeysConfig) -> Result<Self> {
        let leader = Key::parse(cfg.leader.as_deref().unwrap_or("space"))
            .context("invalid [keys] leader")?;
        let mut bindings: Vec<(Vec<Key>, Action)> = Vec::new();
        let mut set = |seq: Vec<Key>, action: Option<Action>| {
            bindings.retain(|(existing, _)| *existing != seq);
            if let Some(action) = action {
                bindings.push((seq, action));
            }
        };
        for (seq, name) in DEFAULTS {
            set(parse_sequence(seq)?, Action::from_name(name));
        }
        for (seq, name) in &cfg.bindings {
            let keys = parse_sequence(seq)
                .with_context(|| format!("invalid [keys.bindings] \"{seq}\""))?;
            let action = if name.trim().eq_ignore_ascii_case("none") {
                None
            } else {
                Some(Action::from_name(name).with_context(|| {
                    let all: Vec<_> = ACTIONS.iter().map(|entry| entry.0).collect();
                    format!(
                        "[keys.bindings] \"{seq}\": unknown action '{name}'; available: {}, none",
                        all.join(", ")
                    )
                })?)
            };
            set(keys, action);
        }
        for (shorter, _) in &bindings {
            if let Some((longer, _)) = bindings
                .iter()
                .find(|(longer, _)| longer.len() > shorter.len() && longer.starts_with(shorter))
            {
                let show =
                    |keys: &[Key]| keys.iter().map(Key::display).collect::<Vec<_>>().join(" ");
                bail!(
                    "[keys.bindings]: \"{}\" is bound, so \"{}\" can never be reached",
                    show(shorter),
                    show(longer)
                );
            }
        }
        Ok(Keymap { leader, bindings })
    }

    /// Looks up the sequence typed so far (after the leader).
    pub fn step(&self, seq: &[Key]) -> Step {
        if let Some((_, action)) = self.bindings.iter().find(|(bound, _)| bound == seq) {
            Step::Run(*action)
        } else if self
            .bindings
            .iter()
            .any(|(bound, _)| bound.starts_with(seq))
        {
            Step::Pending
        } else {
            Step::Unbound
        }
    }

    /// What can be pressed next after `prefix`, as (key, description) pairs.
    pub fn options(&self, prefix: &[Key]) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for (seq, action) in &self.bindings {
            if seq.len() <= prefix.len() || !seq.starts_with(prefix) {
                continue;
            }
            let next = seq[prefix.len()].display();
            if out.iter().any(|(key, _)| *key == next) {
                continue;
            }
            let label = if seq.len() == prefix.len() + 1 {
                action.label().to_owned()
            } else {
                let path = seq[..=prefix.len()]
                    .iter()
                    .map(Key::display)
                    .collect::<Vec<_>>()
                    .join(" ");
                let name = GROUPS
                    .iter()
                    .find(|group| group.0 == path)
                    .map_or("more", |group| group.1);
                format!("+{name}")
            };
            out.push((next, label));
        }
        out.sort();
        out
    }
}

fn parse_sequence(text: &str) -> Result<Vec<Key>> {
    let keys = text
        .split_whitespace()
        .map(Key::parse)
        .collect::<Result<Vec<_>>>()?;
    anyhow::ensure!(!keys.is_empty(), "empty key sequence");
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(text: &str) -> Vec<Key> {
        parse_sequence(text).unwrap()
    }

    #[test]
    fn parses_keys() {
        assert_eq!(Key::parse("space").unwrap().code, KeyCode::Char(' '));
        assert_eq!(Key::parse("R").unwrap().code, KeyCode::Char('R'));
        let key = Key::parse("Ctrl-x").unwrap();
        assert!(key.ctrl && key.code == KeyCode::Char('x'));
        assert_eq!(Key::parse("-").unwrap().code, KeyCode::Char('-'));
        assert_eq!(Key::parse("f5").unwrap().code, KeyCode::F(5));
        assert!(Key::parse("nonsense").is_err());
    }

    #[test]
    fn default_menu_and_sequences() {
        let keymap = Keymap::from_config(&KeysConfig::default()).unwrap();
        assert!(matches!(
            keymap.step(&keys("c")),
            Step::Run(Action::Compose)
        ));
        assert!(matches!(keymap.step(&keys("v")), Step::Pending));
        assert!(matches!(keymap.step(&keys("v s")), Step::Run(Action::Sort)));
        assert!(matches!(keymap.step(&keys("z")), Step::Unbound));
        let top = keymap.options(&[]);
        assert!(top.contains(&("v".into(), "+view".into())));
        assert!(top.contains(&("c".into(), "compose".into())));
        assert_eq!(keymap.options(&keys("v")).len(), 4);
    }

    #[test]
    fn overrides_unbind_and_conflicts() {
        let mut cfg = KeysConfig::default();
        cfg.bindings.insert("n c".into(), "compose".into());
        cfg.bindings.insert("c".into(), "none".into());
        let keymap = Keymap::from_config(&cfg).unwrap();
        assert!(matches!(
            keymap.step(&keys("n c")),
            Step::Run(Action::Compose)
        ));
        assert!(matches!(keymap.step(&keys("c")), Step::Unbound));

        let mut bad = KeysConfig::default();
        bad.bindings.insert("v".into(), "quit".into());
        assert!(Keymap::from_config(&bad).is_err());
        let mut bad = KeysConfig::default();
        bad.bindings.insert("x".into(), "explode".into());
        assert!(Keymap::from_config(&bad).is_err());
    }
}
