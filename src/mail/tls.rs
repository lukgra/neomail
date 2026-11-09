//! Certificate trust: public roots, or a pinned SHA-256 fingerprint for
//! servers with self-signed certificates such as Proton Mail Bridge.

use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};
use tokio_rustls::rustls::{
    self, ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, ring},
    pki_types::{CertificateDer, ServerName, UnixTime},
};

pub type Fingerprint = [u8; 32];

/// Where a fingerprint observed during a handshake is recorded.
pub type Capture = Arc<Mutex<Option<Fingerprint>>>;

pub enum Trust {
    /// Normal validation against the bundled public roots.
    PublicRoots,
    /// Accept exactly the certificate with this fingerprint.
    Pinned(Fingerprint),
    /// Accept anything and record its fingerprint. Only for showing the
    /// fingerprint to the user so they can decide whether to pin it.
    Capture(Capture),
}

pub fn parse_fingerprint(hex: &str) -> Option<Fingerprint> {
    let hex: String = hex
        .chars()
        .filter(|ch| *ch != ':' && !ch.is_whitespace())
        .collect();
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub fn format_fingerprint(fingerprint: &Fingerprint) -> String {
    fingerprint
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn client_config(trust: Trust) -> ClientConfig {
    match trust {
        Trust::PublicRoots => {
            let mut roots = RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth()
        }
        Trust::Pinned(fingerprint) => with_verifier(Some(fingerprint), None),
        Trust::Capture(capture) => with_verifier(None, Some(capture)),
    }
}

fn with_verifier(expected: Option<Fingerprint>, capture: Option<Capture>) -> ClientConfig {
    let verifier = PinVerifier {
        expected,
        capture,
        provider: Arc::new(ring::default_provider()),
    };
    ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth()
}

#[derive(Debug)]
struct PinVerifier {
    expected: Option<Fingerprint>,
    capture: Option<Capture>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let fingerprint: Fingerprint = Sha256::digest(end_entity.as_ref()).into();
        if let Some(capture) = &self.capture
            && let Ok(mut slot) = capture.lock()
        {
            *slot = Some(fingerprint);
        }
        match self.expected {
            Some(expected) if expected != fingerprint => Err(rustls::Error::General(
                "server certificate does not match the pinned fingerprint".into(),
            )),
            _ => Ok(ServerCertVerified::assertion()),
        }
    }

    // The handshake signatures are still verified, so the peer must hold the
    // private key for the certificate whose fingerprint we accepted.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}
