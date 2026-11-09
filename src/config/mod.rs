//! The hand-edited settings file (`config.toml`): display, theme and keys.
//! Accounts live in `accounts.toml`; see `account::store`.

pub mod behavior;
pub mod display;
pub mod keys;
pub mod theme;

use std::path::PathBuf;

use anyhow::{Context, Result};
use directories::{BaseDirs, ProjectDirs};
use serde::Deserialize;

use crate::config::behavior::Behavior;
use crate::config::display::ViewOptions;
use crate::config::keys::{Keymap, KeysConfig};
use crate::config::theme::{Theme, ThemeConfig};

/// The validated settings the app runs with.
pub struct Settings {
    pub view: ViewOptions,
    pub behavior: Behavior,
    pub theme: Theme,
    pub keymap: Keymap,
}

impl Default for Settings {
    fn default() -> Self {
        Config::default()
            .resolve()
            .expect("default settings are valid")
    }
}

/// `$NEOMAIL_CONFIG`, else `$XDG_CONFIG_HOME/neomail/config.toml`, else
/// `~/.config/neomail/config.toml`. On Windows the platform's own config
/// directory (`%APPDATA%\neomail\config`) is used instead.
pub fn path() -> Result<PathBuf> {
    if let Some(override_path) =
        std::env::var_os("NEOMAIL_CONFIG").filter(|value| !value.is_empty())
    {
        return Ok(PathBuf::from(override_path));
    }
    if cfg!(windows) {
        return Ok(ProjectDirs::from("", "", "neomail")
            .context("cannot determine the config directory")?
            .config_dir()
            .join("config.toml"));
    }
    let base = match std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => BaseDirs::new()
            .context("cannot determine home directory")?
            .home_dir()
            .join(".config"),
    };
    Ok(base.join("neomail").join("config.toml"))
}

/// Copies a config from the old platform-specific location to `path` if `path` doesn't exist yet.
pub(crate) fn migrate_legacy(path: &std::path::Path) {
    if path.exists() {
        return;
    }
    let Some(old) = legacy_path().filter(|old| old != path && old.exists()) else {
        return;
    };
    let copied = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::copy(&old, path).map(|_| ()));
    match copied {
        Ok(()) => eprintln!(
            "neomail: copied config from {} to {}",
            old.display(),
            path.display()
        ),
        Err(error) => eprintln!(
            "neomail: could not copy config from {}: {error}",
            old.display()
        ),
    }
}

/// Reads `config.toml` (defaults when it doesn't exist) and validates it.
pub fn load() -> Result<Settings> {
    let path = path()?;
    migrate_legacy(&path);
    let config: Config = match std::fs::read_to_string(&path) {
        Ok(text) => toml::from_str(&text).with_context(|| format!("invalid {}", path.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Config::default(),
        Err(error) => return Err(error).with_context(|| format!("cannot read {}", path.display())),
    };
    config
        .resolve()
        .with_context(|| format!("invalid {}", path.display()))
}

/// The file as written. Unknown keys are errors so typos don't go unnoticed.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    display: ViewOptions,
    behavior: Behavior,
    theme: ThemeConfig,
    keys: KeysConfig,
    // Accounts used to live in this file; they are moved to `accounts.toml`
    // (see `account::store`), so just accept and ignore them.
    #[serde(rename = "account")]
    _accounts: Option<toml::Value>,
    #[serde(rename = "default")]
    _default: Option<toml::Value>,
}

impl Config {
    fn resolve(self) -> Result<Settings> {
        Ok(Settings {
            view: self.display,
            behavior: self.behavior,
            theme: Theme::from_config(&self.theme).context("[theme]")?,
            keymap: Keymap::from_config(&self.keys).context("[keys]")?,
        })
    }
}

/// Where earlier versions kept the config (e.g. ~/Library/Application Support on macOS).
fn legacy_path() -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    let dirs = ProjectDirs::from("", "", "neomail")?;
    Some(dirs.config_dir().join("config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Settings> {
        toml::from_str::<Config>(text)?.resolve()
    }

    #[test]
    fn empty_file_gives_defaults() {
        let settings = parse("").unwrap();
        assert_eq!(settings.view, ViewOptions::default());
        assert_eq!(settings.behavior, Behavior::default());
    }

    #[test]
    fn typos_are_rejected() {
        assert!(parse("[displey]\n").is_err());
        assert!(parse("[display]\nsortt = \"date\"\n").is_err());
        assert!(parse("[behavior]\nbel = true\n").is_err());
    }

    #[test]
    fn old_account_entries_are_ignored() {
        let text = "default = \"a\"\n[[account]]\nname = \"a\"\n";
        assert!(parse(text).is_ok());
    }

    #[test]
    fn bad_values_name_the_section() {
        let err = parse("[theme]\naccent = \"nope\"\n").err().unwrap();
        assert!(format!("{err:#}").contains("[theme]"));
    }
}
