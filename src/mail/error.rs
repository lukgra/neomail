use thiserror::Error;
use tokio_rustls::rustls::pki_types::InvalidDnsNameError;

#[derive(Debug, Error)]
pub enum MailError {
    #[error("invalid server name: {0}")]
    InvalidHost(#[from] InvalidDnsNameError),
    #[error("connection failed: {0}")]
    Connect(#[source] std::io::Error),
    #[error("login failed: {0}")]
    Login(#[source] async_imap::error::Error),
    #[error("imap: {0}")]
    Imap(#[from] async_imap::error::Error),
    #[error("empty response from server")]
    EmptyResponse,
    #[error("could not parse message")]
    Parse,
}

impl MailError {
    /// Errors after which the session cannot be used at all.
    pub fn is_fatal(&self) -> bool {
        matches!(
            self,
            Self::InvalidHost(_) | Self::Connect(_) | Self::Login(_)
        )
    }
}

pub type Result<T> = std::result::Result<T, MailError>;
