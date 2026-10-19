//! Connecting (implicit TLS or STARTTLS) and logging in.

use std::sync::{Arc, Mutex};

use async_imap::error::Error as ImapError;
use secrecy::{ExposeSecret, SecretString};
use tokio::net::TcpStream;
use tokio_rustls::{
    TlsConnector,
    client::TlsStream,
    rustls::{ClientConfig, pki_types::ServerName},
};

use crate::account::{self, Account, Security};
use crate::mail::error::{MailError, Result};
use crate::mail::tls::{self, Fingerprint, Trust};

pub type Session = async_imap::Session<TlsStream<TcpStream>>;

/// TLS settings for an account's servers: public roots, or its pinned certificate.
pub fn tls_config(account: &Account) -> Result<ClientConfig> {
    let trust = match &account.pinned_cert_sha256 {
        Some(hex) => Trust::Pinned(tls::parse_fingerprint(hex).ok_or(MailError::InvalidPin)?),
        None => Trust::PublicRoots,
    };
    Ok(tls::client_config(trust))
}

pub async fn connect(account: &Account, password: &SecretString) -> Result<Session> {
    let stream = open_tls(
        &account.host,
        account.port,
        account.security,
        tls_config(account)?,
    )
    .await?;
    async_imap::Client::new(stream)
        .login(&account.username, password.expose_secret())
        .await
        .map_err(|(e, _)| MailError::Login(e))
}

/// Connects only to learn the server's certificate fingerprint, so the user
/// can review and pin it. Nothing is sent after the TLS handshake.
pub async fn probe_fingerprint(host: &str, port: u16, security: Security) -> Result<Fingerprint> {
    let capture = Arc::new(Mutex::new(None));
    let config = tls::client_config(Trust::Capture(Arc::clone(&capture)));
    open_tls(host, port, security, config).await?;
    let seen = capture.lock().ok().and_then(|g| *g);
    seen.ok_or(MailError::InvalidPin)
}

async fn open_tls(
    host: &str,
    port: u16,
    security: Security,
    config: ClientConfig,
) -> Result<TlsStream<TcpStream>> {
    let tcp = connect_tcp(host, port).await?;
    let tcp = match security {
        Security::Tls => tcp,
        Security::Starttls => negotiate_starttls(tcp).await?,
    };
    wrap_tls(host, config, tcp).await
}

pub async fn connect_tcp(host: &str, port: u16) -> Result<TcpStream> {
    TcpStream::connect((host, port)).await.map_err(|e| {
        if e.kind() == std::io::ErrorKind::ConnectionRefused && account::is_loopback(host) {
            MailError::LocalServerDown {
                host: host.to_owned(),
                port,
            }
        } else {
            MailError::Connect(e)
        }
    })
}

pub async fn wrap_tls(
    host: &str,
    config: ClientConfig,
    tcp: TcpStream,
) -> Result<TlsStream<TcpStream>> {
    let name = ServerName::try_from(host)?.to_owned();
    TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .map_err(MailError::Connect)
}

/// Reads the greeting, issues STARTTLS and hands the raw socket back for the
/// TLS handshake. (After STARTTLS the server sends no new greeting.)
async fn negotiate_starttls(tcp: TcpStream) -> Result<TcpStream> {
    let mut client = async_imap::Client::new(tcp);
    match client.read_response().await {
        Some(Ok(_)) => {}
        Some(Err(e)) => return Err(MailError::Connect(e)),
        None => return Err(MailError::Imap(ImapError::ConnectionLost)),
    }
    client.run_command_and_check_ok("STARTTLS", None).await?;
    Ok(client.into_inner())
}
