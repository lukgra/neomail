//! Account definitions and provider presets. Secrets are never stored here.

pub mod auth;
pub mod setup;
pub mod store;
use std::net::IpAddr;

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
    /// Name shown in the From header of sent mail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Sender address when the login name is not an email address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// Outgoing mail server; without it the account is read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smtp: Option<Smtp>,
}

impl Account {
    /// The outgoing server: the configured one, else a guess from the IMAP settings.
    pub fn outgoing(&self) -> Smtp {
        self.smtp.clone().unwrap_or_else(|| Smtp::guess(self))
    }

    /// Address used in From and as the SMTP envelope sender.
    pub fn sender_email(&self) -> &str {
        self.email.as_deref().unwrap_or(&self.username)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Smtp {
    pub host: String,
    pub port: u16,
    pub security: Security,
    /// Login name when it differs from the IMAP one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// Append a copy to the Sent folder after sending. Gmail and Proton file sent
    /// mail themselves; for other servers this is needed to keep a copy.
    #[serde(default)]
    pub save_to_sent: bool,
}

impl Smtp {
    /// Best guess at the submission server for an existing IMAP account.
    pub fn guess(account: &Account) -> Smtp {
        if account.host.eq_ignore_ascii_case("imap.gmail.com") {
            return Preset::Gmail.smtp().expect("gmail has fixed servers");
        }
        if is_loopback(&account.host) && account.port == 1143 {
            return Preset::ProtonBridge
                .smtp()
                .expect("bridge has fixed servers");
        }
        let host = match account.host.strip_prefix("imap.") {
            Some(rest) => format!("smtp.{rest}"),
            None => account.host.clone(),
        };
        let (port, security) = match account.security {
            Security::Tls => (465, Security::Tls),
            Security::Starttls => (587, Security::Starttls),
        };
        Smtp {
            host,
            port,
            security,
            username: None,
            save_to_sent: true,
        }
    }

    pub fn login<'a>(&'a self, account: &'a Account) -> &'a str {
        self.username.as_deref().unwrap_or(&account.username)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// Outgoing server when the preset fixes it.
    pub fn smtp(self) -> Option<Smtp> {
        let (host, port, security) = match self {
            Self::Gmail => ("smtp.gmail.com", 465, Security::Tls),
            Self::ProtonBridge => ("127.0.0.1", 1025, Security::Starttls),
            Self::Generic => return None,
        };
        Some(Smtp {
            host: host.into(),
            port,
            security,
            username: None,
            save_to_sent: false,
        })
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    fn account(host: &str, port: u16, security: Security) -> Account {
        Account {
            name: "a".into(),
            host: host.into(),
            port,
            security,
            username: "me@example.com".into(),
            pinned_cert_sha256: None,
            display_name: None,
            email: None,
            smtp: None,
        }
    }

    #[test]
    fn config_round_trips_with_smtp() {
        let mut original = account("imap.example.org", 993, Security::Tls);
        original.smtp = Some(Smtp::guess(&original));
        original.display_name = Some("Me".into());
        let text = toml::to_string_pretty(&store::Accounts {
            accounts: vec![original.clone()],
            ..Default::default()
        })
        .unwrap();
        let back: store::Accounts = toml::from_str(&text).unwrap();
        assert_eq!(back.accounts[0].smtp, original.smtp);
        assert_eq!(back.accounts[0].display_name.as_deref(), Some("Me"));
    }

    #[test]
    fn guesses_smtp_servers() {
        let guessed = Smtp::guess(&account("imap.gmail.com", 993, Security::Tls));
        assert_eq!(
            (guessed.host.as_str(), guessed.port),
            ("smtp.gmail.com", 465)
        );
        let guessed = Smtp::guess(&account("127.0.0.1", 1143, Security::Starttls));
        assert_eq!((guessed.host.as_str(), guessed.port), ("127.0.0.1", 1025));
        let guessed = Smtp::guess(&account("imap.example.org", 993, Security::Tls));
        assert_eq!(guessed.host, "smtp.example.org");
        assert!(guessed.save_to_sent);
    }
}
