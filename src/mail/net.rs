//! Transport shared by IMAP and SMTP: TCP connect and TLS setup.

use std::sync::Arc;

use tokio::net::TcpStream;
use tokio_rustls::{
    TlsConnector,
    client::TlsStream,
    rustls::{ClientConfig, pki_types::ServerName},
};

use crate::account::{self, Account};
use crate::mail::error::{MailError, Result};
use crate::mail::tls::{self, Trust};

/// TLS settings for an account's servers: public roots, or its pinned certificate.
pub fn tls_config(account: &Account) -> Result<ClientConfig> {
    let trust = match &account.pinned_cert_sha256 {
        Some(hex) => Trust::Pinned(tls::parse_fingerprint(hex).ok_or(MailError::InvalidPin)?),
        None => Trust::PublicRoots,
    };
    Ok(tls::client_config(trust))
}

pub async fn connect_tcp(host: &str, port: u16) -> Result<TcpStream> {
    TcpStream::connect((host, port)).await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::ConnectionRefused && account::is_loopback(host) {
            MailError::LocalServerDown {
                host: host.to_owned(),
                port,
            }
        } else {
            MailError::Connect(error)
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
