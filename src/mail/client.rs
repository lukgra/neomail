//! TLS connection and login.

use std::sync::Arc;

use tokio::net::TcpStream;
use tokio_rustls::{TlsConnector, client::TlsStream, rustls};

use crate::config::Config;
use crate::mail::error::{MailError, Result};

pub type Session = async_imap::Session<TlsStream<TcpStream>>;

pub async fn connect(cfg: &Config) -> Result<Session> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls_config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(tls_config));

    let tcp = TcpStream::connect((cfg.host.as_str(), cfg.port))
        .await
        .map_err(MailError::Connect)?;
    let name = rustls::pki_types::ServerName::try_from(cfg.host.as_str())?.to_owned();
    let tls = connector
        .connect(name, tcp)
        .await
        .map_err(MailError::Connect)?;

    let client = async_imap::Client::new(tls);
    client
        .login(&cfg.user, &cfg.pass)
        .await
        .map_err(|(e, _)| MailError::Login(e))
}
