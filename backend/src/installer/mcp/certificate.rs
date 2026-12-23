//! Trust in one certificate: the one the user accepted, whatever this computer thinks of it.

use std::sync::{Arc, Mutex};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{
    CryptoProvider, ring::default_provider, verify_tls12_signature, verify_tls13_signature,
};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, Error, SignatureScheme};
use sha2::{Digest, Sha256};

use crate::server::shared::outbound::local_client;

/// Accepts the certificate with this SHA-256 fingerprint and refuses any other.
#[derive(Debug)]
struct OnlyCertificate {
    /// None refuses every certificate, to read the one a server shows.
    accepted: Option<String>,
    shown: Arc<Mutex<Option<String>>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for OnlyCertificate {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let fingerprint = fingerprint(certificate);
        let is_accepted = self.accepted.as_ref() == Some(&fingerprint);
        if let Ok(mut shown) = self.shown.lock() {
            *shown = Some(fingerprint);
        }
        if is_accepted {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(CertificateError::ApplicationVerificationFailure.into())
        }
    }

    // A certificate is public, so the server also has to prove that it holds the certificate's key.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls12_signature(message, certificate, signature, algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, certificate, signature, algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// The SHA-256 fingerprint, written as browsers and openssl write it.
fn fingerprint(certificate: &CertificateDer<'_>) -> String {
    let bytes = Sha256::digest(certificate);
    let pairs: Vec<String> = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    pairs.join(":")
}

fn config(
    accepted: Option<String>,
    shown: Arc<Mutex<Option<String>>>,
) -> Result<ClientConfig, Error> {
    let provider = Arc::new(default_provider());
    Ok(ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(OnlyCertificate {
            accepted,
            shown,
            provider,
        }))
        .with_no_client_auth())
}

/// Connects only to a server that shows the certificate with this fingerprint.
pub fn accepting_only(fingerprint: &str) -> Result<ClientConfig, Error> {
    config(Some(fingerprint.to_string()), Arc::default())
}

/// The fingerprint of the certificate `url` shows. The connection ends there, before a request is
/// sent.
pub async fn shown_by(url: &str) -> anyhow::Result<Option<String>> {
    let shown = Arc::default();
    let client = local_client()
        .use_preconfigured_tls(config(None, Arc::clone(&shown))?)
        .build()?;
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
