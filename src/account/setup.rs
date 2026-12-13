//! Turning user input into an `Account` and verifying it before it is saved.
//! Used by the account form, whatever screen it is shown on.

use anyhow::{Context, Result};
use secrecy::SecretString;

use crate::account::{Account, Preset, Security, Smtp};
use crate::mail::imap::client;
use crate::mail::{smtp, tls};

/// The raw contents of the account form.
#[derive(Clone, Debug)]
pub struct AccountInput {
    pub name: String,
    pub username: String,
    pub host: String,
    pub port: String,
    pub security: Security,
    pub display_name: String,
    pub email: String,
    pub smtp_host: String,
    pub smtp_port: String,
    pub smtp_security: Security,
    pub save_to_sent: bool,
}

impl Security {
    pub fn toggled(self) -> Self {
        match self {
            Self::Tls => Self::Starttls,
            Self::Starttls => Self::Tls,
        }
    }

    pub fn default_imap_port(self) -> u16 {
        match self {
            Self::Tls => 993,
            Self::Starttls => 143,
        }
    }

    pub fn default_smtp_port(self) -> u16 {
        match self {
            Self::Tls => 465,
            Self::Starttls => 587,
        }
    }
}

/// Google shows app passwords in groups separated by spaces.
pub fn clean_password(preset: Preset, raw: &str) -> SecretString {
    let mut password = raw.to_owned();
    if preset == Preset::Gmail {
        password.retain(|character| !character.is_whitespace());
    }
    SecretString::from(password)
}

/// Validates the form. `taken` lists the names of the other accounts; `existing`
/// is the account being edited, whose certificate pin and SMTP login are kept.
pub fn build(
    input: &AccountInput,
    existing: Option<&Account>,
    taken: &[String],
) -> Result<Account> {
    let name = input.name.trim().to_owned();
    anyhow::ensure!(!name.is_empty(), "account name cannot be empty");
    anyhow::ensure!(
        existing.is_some_and(|existing_account| existing_account.name == name)
            || !taken.contains(&name),
        "an account named '{name}' already exists"
    );
    let username = input.username.trim().to_owned();
    anyhow::ensure!(!username.is_empty(), "username cannot be empty");
    let host = input.host.trim().to_owned();
    anyhow::ensure!(!host.is_empty(), "IMAP host cannot be empty");
    let port = parse_port(&input.port, "IMAP")?;

    let email = input.email.trim();
    if username.contains('@') {
        anyhow::ensure!(
            email.is_empty() || email.contains('@'),
            "that is not an email address"
        );
    } else {
        anyhow::ensure!(
            email.contains('@'),
            "enter your email address; the login name is not one"
        );
    }

    let smtp_host = input.smtp_host.trim().to_owned();
    anyhow::ensure!(!smtp_host.is_empty(), "SMTP host cannot be empty");
    let smtp = Smtp {
        host: smtp_host,
        port: parse_port(&input.smtp_port, "SMTP")?,
        security: input.smtp_security,
        username: existing
            .and_then(|existing_account| existing_account.smtp.as_ref())
            .and_then(|smtp| smtp.username.clone()),
        save_to_sent: input.save_to_sent,
    };

    let pinned = existing
        .filter(|existing_account| existing_account.host == host && existing_account.port == port)
        .and_then(|existing_account| existing_account.pinned_cert_sha256.clone());
    let display_name = input.display_name.trim();
    Ok(Account {
        name,
        host,
        port,
        security: input.security,
        username,
        pinned_cert_sha256: pinned,
        display_name: (!display_name.is_empty()).then(|| display_name.to_owned()),
        email: (!email.is_empty()).then(|| email.to_owned()),
        smtp: Some(smtp),
    })
}

/// Fetches the server's certificate fingerprint (hex) so the user can approve it.
pub async fn probe_certificate(account: &Account) -> Result<String> {
    let fingerprint =
        client::probe_fingerprint(&account.host, account.port, account.security).await?;
    Ok(tls::format_fingerprint(&fingerprint))
}

pub async fn check_imap(account: &Account, password: &SecretString) -> Result<()> {
    let mut session = client::connect(account, password)
        .await
        .context("IMAP login failed")?;
    let _ = session.logout().await;
    Ok(())
}

pub async fn check_smtp(account: &Account, password: &SecretString) -> Result<()> {
    smtp::check(account, password)
        .await
        .context("SMTP login failed")
}

fn parse_port(text: &str, what: &str) -> Result<u16> {
    match text.trim().parse::<u16>() {
        Ok(port) if port > 0 => Ok(port),
        _ => anyhow::bail!("{what} port must be a number from 1 to 65535"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use secrecy::ExposeSecret;

    fn input() -> AccountInput {
        AccountInput {
            name: "work".into(),
            username: "me@example.org".into(),
            host: "imap.example.org".into(),
            port: "993".into(),
            security: Security::Tls,
            display_name: String::new(),
            email: String::new(),
            smtp_host: "smtp.example.org".into(),
            smtp_port: "465".into(),
            smtp_security: Security::Tls,
            save_to_sent: true,
        }
    }

    #[test]
    fn builds_a_valid_account() {
        let account = build(&input(), None, &[]).unwrap();
        assert_eq!(
            (account.host.as_str(), account.port),
            ("imap.example.org", 993)
        );
        assert_eq!(account.smtp.unwrap().port, 465);
        assert!(account.display_name.is_none() && account.email.is_none());
    }

    #[test]
    fn rejects_bad_input() {
        let mut form = input();
        form.name = "  ".into();
        assert!(build(&form, None, &[]).is_err());

        let mut form = input();
        form.port = "0".into();
        assert!(build(&form, None, &[]).is_err());
        form.port = "abc".into();
        assert!(build(&form, None, &[]).is_err());

        let mut form = input();
        form.smtp_host.clear();
        assert!(build(&form, None, &[]).is_err());
    }

    #[test]
    fn names_must_be_unique_except_when_editing() {
        let taken = vec!["work".to_owned()];
        assert!(build(&input(), None, &taken).is_err());
        let existing = build(&input(), None, &[]).unwrap();
        assert!(build(&input(), Some(&existing), &taken).is_ok());
    }

    #[test]
    fn login_without_at_needs_an_email() {
        let mut form = input();
        form.username = "me".into();
        assert!(build(&form, None, &[]).is_err());
        form.email = "me@example.org".into();
        assert_eq!(
            build(&form, None, &[]).unwrap().email.as_deref(),
            Some("me@example.org")
        );
    }

    #[test]
    fn editing_keeps_the_pin_only_for_the_same_server() {
        let mut existing = build(&input(), None, &[]).unwrap();
        existing.pinned_cert_sha256 = Some("abc".into());
        let same = build(&input(), Some(&existing), &[]).unwrap();
        assert_eq!(same.pinned_cert_sha256.as_deref(), Some("abc"));
        let mut moved = input();
        moved.host = "other.example.org".into();
        assert!(
            build(&moved, Some(&existing), &[])
                .unwrap()
                .pinned_cert_sha256
                .is_none()
        );
    }

    #[test]
    fn gmail_app_passwords_lose_their_spaces() {
        let password = clean_password(Preset::Gmail, "abcd efgh ijkl mnop");
        assert_eq!(password.expose_secret(), "abcdefghijklmnop");
        let password = clean_password(Preset::Generic, "a b");
        assert_eq!(password.expose_secret(), "a b");
    }
}
