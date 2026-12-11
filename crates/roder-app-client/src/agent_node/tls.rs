//! TLS identity and trust primitives for agent-node mode (roadmap
//! phase 67, Stage 1).
//!
//! Canonical Roder-to-Roder security is `wss://` with mTLS: the server
//! certificate identifies the node and the client certificate identifies
//! the controller. Trust is fingerprint-pinned in both directions — the
//! node pins enrolled controller certificate fingerprints, and controllers
//! pin the node's certificate fingerprint from pairing output. Private
//! keys never leave the machine that generated them.

use std::sync::Arc;

use anyhow::Context;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};

/// A generated TLS identity (certificate + private key, PEM-encoded).
#[derive(Clone)]
pub struct TlsIdentity {
    pub cert_pem: String,
    pub key_pem: String,
    /// Lowercase hex SHA-256 of the DER certificate.
    pub fingerprint: String,
}

impl std::fmt::Debug for TlsIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TlsIdentity")
            .field("fingerprint", &self.fingerprint)
            .field("key_pem", &"<redacted>")
            .finish()
    }
}

/// Lowercase hex SHA-256 fingerprint of the first certificate in `pem`.
pub fn fingerprint_from_pem(pem: &str) -> anyhow::Result<String> {
    let der = first_cert_der(pem)?;
    Ok(fingerprint_der(&der))
}

pub fn fingerprint_der(der: &CertificateDer<'_>) -> String {
    let digest = Sha256::digest(der.as_ref());
    digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
}

fn first_cert_der(pem: &str) -> anyhow::Result<CertificateDer<'static>> {
    let mut reader = std::io::BufReader::new(pem.as_bytes());
    rustls_pemfile::certs(&mut reader)
        .next()
        .context("PEM contains no certificate")?
        .context("invalid certificate PEM")
}

impl TlsIdentity {
    pub fn credentials(
        &self,
    ) -> anyhow::Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
        let cert = first_cert_der(&self.cert_pem)?;
        let mut reader = std::io::BufReader::new(self.key_pem.as_bytes());
        let key =
            rustls_pemfile::private_key(&mut reader)?.context("PEM contains no private key")?;
        Ok((vec![cert], key))
    }
}

/// Installs the ring crypto provider exactly once. Other dependencies can
/// enable additional rustls backends, which makes the automatic provider
/// selection ambiguous; agent-node TLS pins ring explicitly.
pub fn ensure_crypto_provider() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Client-side TLS config pinning the node's certificate fingerprint and
/// optionally presenting a controller identity for mTLS.
pub fn client_tls_config(
    server_fingerprint: &str,
    controller_identity: Option<&TlsIdentity>,
) -> anyhow::Result<rustls::ClientConfig> {
    ensure_crypto_provider();
    let builder = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedServerCert {
            fingerprint: server_fingerprint.to_ascii_lowercase(),
        }));
    let config = match controller_identity {
        Some(identity) => {
            let (certs, key) = identity.credentials()?;
            builder.with_client_auth_cert(certs, key)?
        }
        None => builder.with_no_client_auth(),
    };
    Ok(config)
}

/// Server-certificate verifier that pins one SHA-256 fingerprint.
#[derive(Debug)]
struct PinnedServerCert {
    fingerprint: String,
}

impl ServerCertVerifier for PinnedServerCert {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if fingerprint_der(end_entity) == self.fingerprint {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(
                "server certificate fingerprint does not match the pinned node identity"
                    .to_string(),
            ))
        }
    }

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
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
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
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}
