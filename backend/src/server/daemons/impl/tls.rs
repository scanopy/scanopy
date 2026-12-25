//! The certificate a ServerPoll daemon serves HTTPS with, derived from its API key.
//!
//! Server and daemon both hold the key, so each derives the same key pair and the server knows
//! which certificate to accept before it connects. Nothing is stored or exchanged for it, and a
//! new API key means a new certificate. The derivation is one-way: the public certificate doesn't
//! reveal the API key.

use std::str::FromStr;

use anyhow::{Result, anyhow};
use ed25519_dalek::SigningKey;
use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};
use hmac::{Hmac, Mac};
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, SubjectPublicKeyInfoDer,
};
use rustls::{ClientConfig, ServerConfig};
use sha2::Sha256;
use x509_cert::TbsCertificate;
use x509_cert::builder::profile::BuilderProfile;
use x509_cert::builder::{Builder, CertificateBuilder};
use x509_cert::der::{Encode, asn1::Ia5String};
use x509_cert::ext::Extension;
use x509_cert::ext::pkix::{SubjectAltName, name::GeneralName};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::{SubjectPublicKeyInfoOwned, SubjectPublicKeyInfoRef};
use x509_cert::time::Validity;

use crate::server::shared::pinned_certificate::accepting_key;
use crate::server::shared::tls_provider::preferring_hybrid;

/// Names the use and the key type. A server and a daemon with different labels don't connect, so a
/// new label needs a server that also accepts this one.
const DERIVATION_LABEL: &[u8] = b"scanopy daemon tls ed25519 v1";

/// The name in the certificate. Nothing checks it: the server accepts the key, whatever address it
/// reaches the daemon at.
const CERTIFICATE_NAME: &str = "scanopy-daemon";

/// The key pair behind a daemon's HTTPS, derived from its API key.
pub struct DaemonTlsKey(SigningKey);

impl DaemonTlsKey {
    pub fn from_api_key(api_key: &str) -> Self {
        let mut mac = Hmac::<Sha256>::new_from_slice(api_key.as_bytes())
            .expect("HMAC takes a key of any length");
        mac.update(DERIVATION_LABEL);
        Self(SigningKey::from_bytes(&mac.finalize().into_bytes().into()))
    }

    /// What the daemon serves HTTPS with. It takes any key exchange, because a reverse proxy may
    /// connect here too. The server's side insists on the hybrid one.
    pub fn server_config(&self) -> Result<ServerConfig> {
        let key = PrivatePkcs8KeyDer::from(self.0.to_pkcs8_der()?.as_bytes().to_vec());
        Ok(ServerConfig::builder_with_provider(preferring_hybrid())
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(vec![self.certificate()?], PrivateKeyDer::from(key))?)
    }

    /// What the server connects to this daemon with. Any other certificate ends the connection
    /// before a request is sent.
    pub fn client_config(&self) -> Result<ClientConfig> {
        let public_key = self.0.verifying_key().to_public_key_der()?;
        Ok(accepting_key(SubjectPublicKeyInfoDer::from(
            public_key.into_vec(),
        ))?)
    }

    fn certificate(&self) -> Result<CertificateDer<'static>> {
        let public_key = self.0.verifying_key();
        let certificate = CertificateBuilder::new(
            SelfSigned(Name::from_str(&format!("CN={CERTIFICATE_NAME}"))?),
            SerialNumber::new(&public_key.as_bytes()[..16])?,
            // The certificate is replaced with the API key, not by date, and a daemon's clock can
            // be wrong. RFC 5280 gives this end date for a certificate without one.
            Validity::new(
                x509_cert::der::DateTime::new(2026, 1, 1, 0, 0, 0)?.into(),
                x509_cert::time::Time::INFINITY,
            ),
            SubjectPublicKeyInfoOwned::from_key(&public_key)?,
        )
        .and_then(|builder| builder.build::<_, ed25519_dalek::Signature>(&self.0))
        .map_err(|e| anyhow!("Couldn't build the daemon's certificate: {e}"))?;
        Ok(CertificateDer::from(certificate.to_der()?))
    }
}

/// A certificate that names itself as its issuer.
struct SelfSigned(Name);

impl BuilderProfile for SelfSigned {
    fn get_issuer(&self, subject: &Name) -> Name {
        subject.clone()
    }

    fn get_subject(&self) -> Name {
        self.0.clone()
    }

    fn build_extensions(
        &self,
        _: SubjectPublicKeyInfoRef<'_>,
        _: SubjectPublicKeyInfoRef<'_>,
        tbs: &TbsCertificate,
    ) -> x509_cert::builder::Result<Vec<Extension>> {
        use x509_cert::ext::ToExtension;
        let name = GeneralName::DnsName(Ia5String::new(CERTIFICATE_NAME)?);
        Ok(vec![
            SubjectAltName(vec![name]).to_extension(tbs.subject(), &[])?,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::shared::outbound::local_client;
    use crate::server::shared::trusted_ca::certificate_error;
    use crate::server::shared::trusted_ca::test_support::serve_tls;

    fn pem(label: &str, der: &[u8]) -> String {
        pem::encode(&pem::Pem::new(label, der))
    }

    /// A certificate is public: another server can show it, and can't sign with its key.
    #[tokio::test]
    async fn the_daemons_certificate_with_another_key_is_refused() {
        let daemon = DaemonTlsKey::from_api_key("key");
        let other = DaemonTlsKey::from_api_key("another key");
        let certificate = pem("CERTIFICATE", &daemon.certificate().unwrap());
        for (key, is_accepted) in [(&daemon, true), (&other, false)] {
            let key = pem("PRIVATE KEY", key.0.to_pkcs8_der().unwrap().as_bytes());
            let port = serve_tls(&certificate, &key).await;
            let answer = local_client()
                .use_preconfigured_tls(daemon.client_config().unwrap())
                .build()
                .unwrap()
                .get(format!("https://127.0.0.1:{port}/"))
                .send()
                .await;
            assert_eq!(answer.is_ok(), is_accepted);
            if let Err(refused) = answer {
                assert_eq!(
                    certificate_error(&refused),
                    Some(&rustls::CertificateError::BadSignature)
                );
            }
        }
    }
}
