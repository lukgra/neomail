//! Password storage in the operating system keychain.

use keyring::Entry;
use secrecy::{ExposeSecret, SecretString};

const SERVICE: &str = "neomail";

fn entry(account: &str) -> keyring::Result<Entry> {
    Entry::new(SERVICE, account)
}

pub fn set_password(account: &str, password: &SecretString) -> keyring::Result<()> {
    entry(account)?.set_password(password.expose_secret())
}

pub fn get_password(account: &str) -> keyring::Result<SecretString> {
    entry(account)?.get_password().map(SecretString::from)
}

/// Removes the stored password; a missing entry is not an error.
pub fn delete_password(account: &str) -> keyring::Result<()> {
    match entry(account)?.delete_credential() {
        Err(keyring::Error::NoEntry) => Ok(()),
        other => other,
    }
}
