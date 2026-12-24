//! Trust in one server, by the certificate or the key it was accepted with, whatever this computer
//! thinks of its certificate.

use std::sync::{Arc, Mutex};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{
    CryptoProvider, ring::default_provider, verify_tls12_signature, verify_tls13_signature,
};
use rustls::pki_types::{CertificateDer, ServerName, SubjectPublicKeyInfoDer, UnixTime};
use rustls::server::ParsedCertificate;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, Error, SignatureScheme,
    SupportedProtocolVersion,
};
use sha2::{Digest, Sha256};

use crate::server::shared::outbound::local_client;
use crate::server::shared::tls_provider::{preferring_hybrid, requiring_hybrid};

/// What a server's certificate has to match.
#[derive(Debug)]
enum Accepted {
    /// The certificate with this SHA-256 fingerprint.
    Certificate(String),
    /// Any certificate for this public key.
    PublicKey(SubjectPublicKeyInfoDer<'static>),
    /// Any certificate at all, readable or not.
    Anything,
}

impl Accepted {
    fn matches(&self, certificate: &CertificateDer<'_>) -> Result<bool, Error> {
        Ok(match self {
            Self::Certificate(accepted) => *accepted == fingerprint(certificate),
            Self::PublicKey(accepted) => {
                *accepted == ParsedCertificate::try_from(certificate)?.subject_public_key_info()
            }
            Self::Anything => true,
        })
    }
}

/// Accepts a server that matches and refuses any other.
#[derive(Debug)]
struct OnlyAccepted {
    /// None refuses every certificate, to read the one a server shows.
    accepted: Option<Accepted>,
    shown: Arc<Mutex<Option<String>>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for OnlyAccepted {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if let Ok(mut shown) = self.shown.lock() {
            *shown = Some(fingerprint(certificate));
        }
        match &self.accepted {
            Some(accepted) if accepted.matches(certificate)? => Ok(ServerCertVerified::assertion()),
            _ => Err(CertificateError::ApplicationVerificationFailure.into()),
        }
    }

    // A certificate is public, so the server also has to prove that it holds the certificate's key.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        if matches!(self.accepted, Some(Accepted::Anything)) {
            return Ok(HandshakeSignatureValid::assertion());
        }
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls12_signature(message, certificate, signature, algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        if matches!(self.accepted, Some(Accepted::Anything)) {
            return Ok(HandshakeSignatureValid::assertion());
        }
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, certificate, signature, algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        let mut schemes = self
            .provider
            .signature_verification_algorithms
            .supported_schemes();
        // A server whose key `ring` can't verify is still any server. Without its scheme on offer
        // it would end the connection itself.
        if matches!(self.accepted, Some(Accepted::Anything)) {
            schemes.extend([
                SignatureScheme::ECDSA_NISTP521_SHA512,
                SignatureScheme::ED448,
                SignatureScheme::ECDSA_SHA1_Legacy,
                SignatureScheme::RSA_PKCS1_SHA1,
            ]);
        }
        schemes
    }
}

/// The SHA-256 fingerprint, written as browsers and openssl write it.
fn fingerprint(certificate: &CertificateDer<'_>) -> String {
    let bytes = Sha256::digest(certificate);
    let pairs: Vec<String> = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    pairs.join(":")
}

fn config(
    accepted: Option<Accepted>,
    shown: Arc<Mutex<Option<String>>>,
    provider: Arc<CryptoProvider>,
    versions: &[&'static SupportedProtocolVersion],
) -> Result<ClientConfig, Error> {
    Ok(ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(versions)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(OnlyAccepted {
            accepted,
            shown,
            provider,
        }))
        .with_no_client_auth())
}

/// Connects only to a server that shows the certificate with this fingerprint.
pub fn accepting_only(fingerprint: &str) -> Result<ClientConfig, Error> {
    config(
        Some(Accepted::Certificate(fingerprint.to_string())),
        Arc::default(),
        Arc::new(default_provider()),
        rustls::DEFAULT_VERSIONS,
    )
}

/// Connects only to a server that holds the private half of `public_key`, and only with the hybrid
/// key exchange, which TLS 1.2 doesn't have.
pub fn accepting_key(public_key: SubjectPublicKeyInfoDer<'static>) -> Result<ClientConfig, Error> {
    config(
        Some(Accepted::PublicKey(public_key)),
        Arc::default(),
        requiring_hybrid(),
        &[&rustls::version::TLS13],
    )
}

/// Connects to any server, for a daemon whose user turned certificate checks off
/// (`allow_self_signed_certs`). Uses the hybrid key exchange when the server has it.
pub fn accepting_anything() -> Result<ClientConfig, Error> {
    config(
        Some(Accepted::Anything),
        Arc::default(),
        preferring_hybrid(),
        rustls::DEFAULT_VERSIONS,
    )
}

/// The fingerprint of the certificate `url` shows. The connection ends there, before a request is
/// sent.
pub async fn shown_by(url: &str) -> anyhow::Result<Option<String>> {
    let shown = Arc::default();
    let tls = config(
        None,
        Arc::clone(&shown),
        Arc::new(default_provider()),
        rustls::DEFAULT_VERSIONS,
    )?;
    let client = local_client().use_preconfigured_tls(tls).build()?;
    let _ = client.get(url).send().await;
    Ok(shown.lock().ok().and_then(|shown| shown.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::shared::trusted_ca::certificate_error;
    use crate::server::shared::trusted_ca::test_support::{
        LEAF_CERT, LEAF_KEY, SELF_SIGNED_CERT, SELF_SIGNED_KEY, serve_tls,
    };
    use rustls::pki_types::pem::PemObject;

    async fn open(port: u16, fingerprint: &str) -> reqwest::Result<reqwest::Response> {
        let tls = accepting_only(fingerprint).unwrap();
        let client = local_client().use_preconfigured_tls(tls).build().unwrap();
        client
            .get(format!("https://localhost:{port}/"))
            .send()
            .await
    }

    #[tokio::test]
    async fn only_the_accepted_certificate_opens_the_server() {
        let accepted = serve_tls(SELF_SIGNED_CERT, SELF_SIGNED_KEY).await;
        let url = format!("https://localhost:{accepted}/");
        let untrusted = local_client().build().unwrap().get(&url).send().await;
        assert!(certificate_error(&untrusted.unwrap_err()).is_some());
        let fingerprint = shown_by(&url).await.unwrap().unwrap();
        assert!(
            open(accepted, &fingerprint)
                .await
                .unwrap()
                .status()
                .is_success()
        );

        let changed = serve_tls(LEAF_CERT, LEAF_KEY).await;
        assert_eq!(
            certificate_error(&open(changed, &fingerprint).await.unwrap_err()),
            Some(&CertificateError::ApplicationVerificationFailure)
        );
    }

    /// The two ways to accept a server don't stand in for each other: the installer's takes only the
    /// certificate the user confirmed, and a daemon's only the daemon's key.
    #[tokio::test]
    async fn a_fingerprint_and_a_public_key_are_not_interchangeable() {
        let certificate = CertificateDer::from_pem_slice(SELF_SIGNED_CERT.as_bytes()).unwrap();
        let public_key = ParsedCertificate::try_from(&certificate)
            .unwrap()
            .subject_public_key_info()
            .into_owned();
        let port = serve_tls(SELF_SIGNED_CERT, SELF_SIGNED_KEY).await;
        let get = |tls: ClientConfig| {
            let client = local_client().use_preconfigured_tls(tls).build().unwrap();
            client.get(format!("https://localhost:{port}/")).send()
        };

        let key_as_certificate = CertificateDer::from(public_key.to_vec());
        let by_key_hash = accepting_only(&fingerprint(&key_as_certificate)).unwrap();
        assert!(get(by_key_hash).await.is_err());
        let by_certificate = SubjectPublicKeyInfoDer::from(certificate.to_vec());
        assert!(get(accepting_key(by_certificate).unwrap()).await.is_err());

        assert!(
            get(accepting_only(&fingerprint(&certificate)).unwrap())
                .await
                .is_ok()
        );
        assert!(get(accepting_key(public_key).unwrap()).await.is_ok());
    }

    /// A certificate is public: another server can show it, and can't sign with its key.
    #[tokio::test]
    async fn the_accepted_certificate_with_another_key_is_refused() {
        let accepted = serve_tls(SELF_SIGNED_CERT, SELF_SIGNED_KEY).await;
        let url = format!("https://localhost:{accepted}/");
        let fingerprint = shown_by(&url).await.unwrap().unwrap();
        let copied = serve_tls(SELF_SIGNED_CERT, LEAF_KEY).await;
        assert_eq!(
            certificate_error(&open(copied, &fingerprint).await.unwrap_err()),
            Some(&CertificateError::BadSignature)
        );
    }
}
