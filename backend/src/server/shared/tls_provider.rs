//! The TLS crypto for connections between server and daemon: rustls' `ring` provider with the
//! X25519MLKEM768 key exchange added.
//!
//! The exchange mixes an X25519 secret with an ML-KEM-768 one, so a recorded connection stays
//! private as long as either holds. rustls ships it only with `aws-lc-rs`, which is banned here
//! (see `tests/dependencies.rs`).
//!
//! Set it per connection and never as the process default: scans use the default, and its larger
//! first message can upset an old device.
//!
//! [X25519MLKEM768]: https://datatracker.ietf.org/doc/draft-ietf-tls-ecdhe-mlkem/

use std::sync::Arc;

use ml_kem::ml_kem_768::{DecapsulationKey, EncapsulationKey};
use ml_kem::{Decapsulate, Encapsulate, KeyExport, Seed, TryKeyInit};
use rustls::crypto::ring::{default_provider, kx_group::X25519};
use rustls::crypto::{
    ActiveKeyExchange, CompletedKeyExchange, CryptoProvider, SharedSecret, SupportedKxGroup,
};
use rustls::ffdhe_groups::FfdheGroup;
use rustls::{Error, NamedGroup, PeerMisbehaved, ProtocolVersion};

const INVALID_KEY_SHARE: Error = Error::PeerMisbehaved(PeerMisbehaved::InvalidKeyShare);

/// Length of the ML-KEM part of the client's share. X25519's part follows it.
const ENCAPSULATION_KEY_LEN: usize = 1184;
/// Length of the ML-KEM part of the server's share. X25519's part follows it.
const CIPHERTEXT_LEN: usize = 1088;

/// Offers the hybrid exchange first, and the classical ones to a peer without it.
pub fn preferring_hybrid() -> Arc<CryptoProvider> {
    let mut provider = default_provider();
    provider.kx_groups.insert(0, &X25519MlKem768);
    Arc::new(provider)
}

/// Offers the hybrid exchange only. A peer without it is refused.
pub fn requiring_hybrid() -> Arc<CryptoProvider> {
    Arc::new(CryptoProvider {
        kx_groups: vec![&X25519MlKem768],
        ..default_provider()
    })
}

#[derive(Debug)]
struct X25519MlKem768;

impl SupportedKxGroup for X25519MlKem768 {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let mut seed = Seed::default();
        default_provider().secure_random.fill(&mut seed)?;
        let decapsulation_key = DecapsulationKey::from_seed(seed);
        let classical = X25519.start()?;
        let share = [
            decapsulation_key.encapsulation_key().to_bytes().as_slice(),
            classical.pub_key(),
        ]
        .concat();
        Ok(Box::new(Started {
            decapsulation_key,
            classical,
            share,
        }))
    }

    fn start_and_complete(&self, client_share: &[u8]) -> Result<CompletedKeyExchange, Error> {
        let (encapsulation_key, classical_share) = client_share
            .split_at_checked(ENCAPSULATION_KEY_LEN)
            .ok_or(INVALID_KEY_SHARE)?;
        let encapsulation_key =
            EncapsulationKey::new_from_slice(encapsulation_key).map_err(|_| INVALID_KEY_SHARE)?;
        let classical = X25519.start_and_complete(classical_share)?;
        let (ciphertext, secret) = encapsulation_key.encapsulate();
        Ok(CompletedKeyExchange {
            group: self.name(),
            pub_key: [ciphertext.as_slice(), &classical.pub_key].concat(),
            secret: combined(&secret, &classical.secret),
        })
    }

    fn ffdhe_group(&self) -> Option<FfdheGroup<'static>> {
        None
    }

    fn name(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }

    fn usable_for_version(&self, version: ProtocolVersion) -> bool {
        version == ProtocolVersion::TLSv1_3
    }
}

/// The client's half of an exchange, waiting for the server's share.
struct Started {
    decapsulation_key: DecapsulationKey,
    classical: Box<dyn ActiveKeyExchange>,
    share: Vec<u8>,
}

impl ActiveKeyExchange for Started {
    fn complete(self: Box<Self>, server_share: &[u8]) -> Result<SharedSecret, Error> {
        let (ciphertext, classical_share) = server_share
            .split_at_checked(CIPHERTEXT_LEN)
            .ok_or(INVALID_KEY_SHARE)?;
        let secret = self
            .decapsulation_key
            .decapsulate_slice(ciphertext)
            .map_err(|_| INVALID_KEY_SHARE)?;
        let classical = self.classical.complete(classical_share)?;
        Ok(combined(&secret, &classical))
    }

    // Lets rustls send the X25519 share on its own as well, which saves a round trip with a peer
    // that has only that.
    fn hybrid_component(&self) -> Option<(NamedGroup, &[u8])> {
        Some((self.classical.group(), self.classical.pub_key()))
    }

    fn complete_hybrid_component(
        self: Box<Self>,
        server_share: &[u8],
    ) -> Result<SharedSecret, Error> {
        self.classical.complete(server_share)
    }

    fn pub_key(&self) -> &[u8] {
        &self.share
    }

    fn ffdhe_group(&self) -> Option<FfdheGroup<'static>> {
        None
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }
}

/// The ML-KEM secret first, as the draft orders it.
fn combined(post_quantum: &[u8], classical: &SharedSecret) -> SharedSecret {
    SharedSecret::from([post_quantum, classical.secret_bytes()].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_reach_the_same_secret() {
        let client = X25519MlKem768.start().unwrap();
        let server = X25519MlKem768.start_and_complete(client.pub_key()).unwrap();
        let secret = client.complete(&server.pub_key).unwrap();
        assert_eq!(secret.secret_bytes(), server.secret.secret_bytes());
        assert_eq!(secret.secret_bytes().len(), 64);
    }

    /// Each half against the crates themselves, laid out as the draft says: ML-KEM first, then
    /// X25519, in both shares and in the secret.
    #[test]
    fn shares_and_secret_follow_the_drafts_layout() {
        // As the server, to a client built here.
        let post_quantum = DecapsulationKey::from_seed([7u8; 64].into());
        let classical = X25519.start().unwrap();
        let encapsulation_key = post_quantum.encapsulation_key().to_bytes();
        let client_share = [encapsulation_key.as_slice(), classical.pub_key()].concat();
        assert_eq!(client_share.len(), 1184 + 32);
        let server = X25519MlKem768.start_and_complete(&client_share).unwrap();
        assert_eq!(server.pub_key.len(), 1088 + 32);
        let (ciphertext, server_classical) = server.pub_key.split_at(1088);
        let secret = post_quantum.decapsulate_slice(ciphertext).unwrap();
        let classical_secret = classical.complete(server_classical).unwrap();
        let expected = [secret.as_slice(), classical_secret.secret_bytes()].concat();
        assert_eq!(server.secret.secret_bytes(), expected);

        // As the client, to a server built here.
        let client = X25519MlKem768.start().unwrap();
        let (encapsulation_key, client_classical) = client.pub_key().split_at(1184);
        let encapsulation_key = EncapsulationKey::new_from_slice(encapsulation_key).unwrap();
        let (ciphertext, secret) = encapsulation_key.encapsulate();
        let classical = X25519.start_and_complete(client_classical).unwrap();
        let server_share = [ciphertext.as_slice(), &classical.pub_key].concat();
        let expected = [secret.as_slice(), classical.secret.secret_bytes()].concat();
        assert_eq!(
            client.complete(&server_share).unwrap().secret_bytes(),
            expected
        );
    }

    #[test]
    fn a_share_of_the_wrong_length_is_refused() {
        let share = X25519MlKem768.start().unwrap().pub_key().to_vec();
        for wrong in [
            &[][..],
            &share[..share.len() - 1],
            &share[1..],
            &share[..32],
        ] {
            assert!(X25519MlKem768.start_and_complete(wrong).is_err());
            assert!(X25519MlKem768.start().unwrap().complete(wrong).is_err());
        }
    }

    /// FIPS 203 has the server refuse a key whose coefficients aren't reduced.
    #[test]
    fn a_malformed_encapsulation_key_is_refused() {
        let mut share = X25519MlKem768.start().unwrap().pub_key().to_vec();
        share[..3].fill(0xff);
        assert!(X25519MlKem768.start_and_complete(&share).is_err());
    }
}
