//! The on-disk configuration file (accounts only; no secrets).

use std::path::PathBuf;

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::account::Account;
use crate::display::ViewOptions;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Config {
    /// Name of the account opened on start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// Default list sorting/filtering; can be changed while running.
    #[serde(default)]
    pub display: ViewOptions,
    #[serde(default, rename = "account")]
    pub accounts: Vec<Account>,
}

impl Config {
    pub fn find(&self, name: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.name == name)
    }

    /// Index of the account to open on start.
    pub fn default_index(&self) -> usize {
        self.default
            .as_deref()
            .and_then(|d| self.accounts.iter().position(|a| a.name == d))
            .unwrap_or(0)
    }

    pub fn add(&mut self, account: Account) -> Result<()> {
        anyhow::ensure!(
            self.find(&account.name).is_none(),
            "an account named '{}' already exists",
            account.name
        );
        if self.accounts.is_empty() {
            self.default = Some(account.name.clone());
        }
        self.accounts.push(account);
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<Account> {
        let idx = self
            .accounts
            .iter()
            .position(|a| a.name == name)
            .with_context(|| format!("no account named '{name}'"))?;
        let removed = self.accounts.remove(idx);
        if self.default.as_deref() == Some(name) {
            self.default = self.accounts.first().map(|a| a.name.clone());
        }
        Ok(removed)
    }
}

pub fn path() -> Result<PathBuf> {
    let dirs = ProjectDirs::from("", "", "neomail").context("cannot determine config directory")?;
    Ok(dirs.config_dir().join("config.toml"))
}

pub fn load() -> Result<Config> {
    let path = path()?;
    match std::fs::read_to_string(&path) {
        Ok(text) => toml::from_str(&text).with_context(|| format!("invalid {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

pub fn save(config: &Config) -> Result<()> {
    let path = path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Write to a temp file and rename so a crash can't leave a half-written config.
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, toml::to_string_pretty(config)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}
