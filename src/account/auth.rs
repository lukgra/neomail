//! Password storage in the operating system keychain.

use keyring::Entry;
use secrecy::{ExposeSecret, SecretString};

const SERVICE: &str = "neomail";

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

/// A user-facing explanation of a keychain failure, with a hint where one helps.
pub fn explain(err: &keyring::Error) -> String {
    use keyring::Error::{NoEntry, NoStorageAccess, PlatformFailure};
    match err {
        NoEntry => "no password is stored for this account; edit it (`A`, then `e`) and enter the password again".into(),
        NoStorageAccess(_) | PlatformFailure(_) if cfg!(target_os = "linux") => format!(
            "the system keyring is not available ({err}). neomail needs a Secret Service \
             provider such as GNOME Keyring or KeePassXC to be running and unlocked"
        ),
        _ => format!("the system keychain refused access ({err})"),
    }
}

fn entry(account: &str) -> keyring::Result<Entry> {
    Entry::new(SERVICE, account)
}
