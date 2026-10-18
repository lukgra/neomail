//! Account definitions and provider presets. Secrets are never stored here.

use std::net::IpAddr;

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    /// TLS from the first byte (port 993).
    Tls,
    /// Plain connection upgraded with the STARTTLS command (port 143).
    Starttls,
}

impl Security {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tls => "tls",
            Self::Starttls => "starttls",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    /// Unique short name, also the keychain entry name.
    pub name: String,
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub username: String,
    /// Hex SHA-256 of the server certificate, for servers with self-signed
    /// certificates (Proton Bridge). When set, public roots are not used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_cert_sha256: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Preset {
    Gmail,
    ProtonBridge,
    Generic,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Gmail, Preset::ProtonBridge, Preset::Generic];

    pub fn label(self) -> &'static str {
        match self {
            Self::Gmail => "Gmail",
            Self::ProtonBridge => "Proton (via Proton Mail Bridge)",
            Self::Generic => "Other IMAP server",
        }
    }

    pub fn default_name(self) -> &'static str {
        match self {
            Self::Gmail => "gmail",
            Self::ProtonBridge => "proton",
            Self::Generic => "mail",
        }
    }

    /// (host, port, security) when the preset fixes them.
    pub fn server(self) -> Option<(&'static str, u16, Security)> {
        match self {
            Self::Gmail => Some(("imap.gmail.com", 993, Security::Tls)),
            Self::ProtonBridge => Some(("127.0.0.1", 1143, Security::Starttls)),
            Self::Generic => None,
        }
    }
}

pub fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}
