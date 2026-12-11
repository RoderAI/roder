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

use roder_app_client::agent_node::tls::ensure_crypto_provider;
pub use roder_app_client::agent_node::tls::{
    TlsIdentity, client_tls_config, fingerprint_der, fingerprint_from_pem,
};
use rustls::client::danger::HandshakeSignatureValid;
use rustls::pki_types::{CertificateDer, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme};

/// Generates a self-signed identity for a node or controller. Node
/// identities carry loopback + hostname SANs so local controllers can
/// connect by IP or name.
pub fn generate_identity(common_name: &str) -> anyhow::Result<TlsIdentity> {
    let mut params = rcgen::CertificateParams::new(vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        common_name.to_string(),
    ])?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, common_name);
    let key_pair = rcgen::KeyPair::generate()?;
    let certificate = params.self_signed(&key_pair)?;
    let cert_pem = certificate.pem();
    let key_pem = key_pair.serialize_pem();
    let fingerprint = fingerprint_from_pem(&cert_pem)?;
    Ok(TlsIdentity {
        cert_pem,
        key_pem,
        fingerprint,
    })
}

/// Server-side TLS config: presents the node identity and *requests* a
/// client certificate. Client certificates are accepted at the TLS layer
/// and authorized (fingerprint pinning) after the handshake so that
/// unenrolled controllers can still reach the token-gated enrollment
/// path over an encrypted channel.
pub fn server_tls_config(identity: &TlsIdentity) -> anyhow::Result<rustls::ServerConfig> {
    ensure_crypto_provider();
    let (certs, key) = identity.credentials()?;
    let config = rustls::ServerConfig::builder()
        .with_client_cert_verifier(Arc::new(CaptureClientCerts))
        .with_single_cert(certs, key)?;
    Ok(config)
}

/// TLS-layer client-cert handler: accepts any presented certificate (and
/// connections without one) so authorization can happen by fingerprint
/// after the handshake. Control-plane requests are rejected before
/// dispatch unless the connection's certificate is enrolled.
#[derive(Debug)]
struct CaptureClientCerts;

impl ClientCertVerifier for CaptureClientCerts {
    fn offer_client_auth(&self) -> bool {
        true
    }

    fn client_auth_mandatory(&self) -> bool {
        false
    }

    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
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
