//! Runtime configuration, read from the environment.

use std::fmt;

use anyhow::{Context, Result};

const DEFAULT_IMAP_PORT: u16 = 993;

#[derive(Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub pass: String,
}

impl Config {
    /// Reads `IMAP_HOST`, `IMAP_USER`, `IMAP_PASS` and optionally `IMAP_PORT` (default 993).
    pub fn from_env() -> Result<Self> {
        let port = match std::env::var("IMAP_PORT") {
            Ok(p) if !p.is_empty() => p.parse().context("IMAP_PORT is not a valid port")?,
            _ => DEFAULT_IMAP_PORT,
        };
        Ok(Self {
            host: required("IMAP_HOST")?,
            port,
            user: required("IMAP_USER")?,
            pass: required("IMAP_PASS")?,
        })
    }
}

fn required(name: &str) -> Result<String> {
    match std::env::var(name) {
        Ok(v) if !v.is_empty() => Ok(v),
        _ => anyhow::bail!("environment variable {name} is not set"),
    }
}

// Hand-written so the password can never end up in logs or panic messages.
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("pass", &"<redacted>")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use crate::config::Config;

    #[test]
    fn debug_output_hides_password() {
        let cfg = Config {
            host: "imap.example.com".into(),
            port: 993,
            user: "me".into(),
            pass: "hunter2".into(),
        };
        let shown = format!("{cfg:?}");
        assert!(!shown.contains("hunter2"));
        assert!(shown.contains("redacted"));
    }
}
