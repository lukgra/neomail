//! The list of accounts (`accounts.toml`). Unlike `config.toml` this file is
//! written by the app, so it is kept separate from the hand-edited settings.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::account::Account;
use crate::config;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Accounts {
    /// Name of the account opened on start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(default, rename = "account")]
    pub accounts: Vec<Account>,
}

impl Accounts {
    pub fn find(&self, name: &str) -> Option<&Account> {
        self.accounts.iter().find(|account| account.name == name)
    }

    /// Index of the account to open on start.
    pub fn default_index(&self) -> usize {
        self.default
            .as_deref()
            .and_then(|default| {
                self.accounts
                    .iter()
                    .position(|account| account.name == default)
            })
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
            .position(|account| account.name == name)
            .with_context(|| format!("no account named '{name}'"))?;
        let removed = self.accounts.remove(idx);
        if self.default.as_deref() == Some(name) {
            self.default = self.accounts.first().map(|account| account.name.clone());
        }
        Ok(removed)
    }

    pub fn load() -> Result<Self> {
        let path = path()?;
        migrate_from_config(&path)?;
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                toml::from_str(&text).with_context(|| format!("invalid {}", path.display()))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = path()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Write to a temp file and rename so a crash can't leave a half-written file.
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, toml::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}

/// `accounts.toml` next to `config.toml`.
pub fn path() -> Result<PathBuf> {
    Ok(config::path()?.with_file_name("accounts.toml"))
}

/// Older versions kept accounts in `config.toml`. Copies them to `path` once;
/// `config.toml` is left untouched.
fn migrate_from_config(path: &Path) -> Result<()> {
    if path.exists() {
        return Ok(());
    }
    let config_path = config::path()?;
    config::migrate_legacy(&config_path);
    let Ok(text) = std::fs::read_to_string(&config_path) else {
        return Ok(());
    };
    let Ok(old) = toml::from_str::<Accounts>(&text) else {
        return Ok(());
    };
    if old.accounts.is_empty() {
        return Ok(());
    }
    old.save()?;
    eprintln!(
        "neomail: moved accounts from {} to {}",
        config_path.display(),
        path.display()
    );
    Ok(())
}
