use async_imap::error::Error as ImapError;
use thiserror::Error;
use tokio_rustls::rustls::pki_types::InvalidDnsNameError;

#[derive(Debug, Error)]
pub enum MailError {
    #[error("invalid server name: {0}")]
    InvalidHost(#[from] InvalidDnsNameError),
    #[error("connection failed: {0}")]
    Connect(#[source] std::io::Error),
    #[error(
        "nothing is listening on {host}:{port}; is the local mail bridge (e.g. Proton Mail Bridge) running?"
    )]
    LocalServerDown { host: String, port: u16 },
    #[error("invalid certificate fingerprint in account config")]
    InvalidPin,
    #[error("credentials: {0}")]
    Credentials(String),
    #[error("login failed: {0}")]
    Login(#[source] ImapError),
    #[error("imap: {0}")]
    Imap(#[from] ImapError),
    #[error("smtp: {0}")]
    Smtp(String),
    #[error("empty response from server")]
    EmptyResponse,
    #[error("could not parse message")]
    Parse,
}

impl MailError {
    /// Errors that mean the account could not be reached or authenticated at all.
    pub fn is_fatal(&self) -> bool {
        matches!(
            self,
            Self::InvalidHost(_)
                | Self::Connect(_)
                | Self::LocalServerDown { .. }
                | Self::InvalidPin
                | Self::Credentials(_)
                | Self::Login(_)
        )
    }

    /// The session died (idle timeout, network change); a fresh login may fix it.
    pub fn is_connection_lost(&self) -> bool {
        matches!(
            self,
            Self::Imap(ImapError::Io(_) | ImapError::ConnectionLost)
        )
    }
}

pub type Result<T> = std::result::Result<T, MailError>;
