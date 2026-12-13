//! Why a request to another host got no usable answer, as a bounded value.
//!
//! One classifier for every connection an install or a running server depends on: the daemon
//! reaching its server, the installer reaching Scanopy Cloud, and a self-hosted server's license
//! check-in. A failure carries the same name in all three, and the value holds no address, URL or
//! raw error text, so it can be shown on an unauthenticated page and reported.

use std::error::Error as StdError;

use reqwest::StatusCode;
use rustls::CertificateError;
use serde::{Deserialize, Serialize};

use crate::server::shared::trusted_ca::certificate_error;
use crate::server::shared::types::{
    Color, Icon,
    metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
};

#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    utoipa::ToSchema,
    strum::EnumIter,
    strum::IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum NetworkProblem {
    /// The remote's hostname did not resolve.
    Dns,
    /// The connection failed: a firewall, a route, or a refused port.
    Connect,
    /// The request got no answer in time.
    Timeout,
    /// The TLS certificate presented is not trusted, usually TLS interception.
    UntrustedCertificate,
    /// The TLS certificate is outside its validity dates, usually a wrong clock.
    CertificateDates,
    /// A proxy or firewall answered instead of the remote.
    Proxy,
    /// The remote answered with an error of its own.
    ServerError,
    /// The remote asked this host to slow down.
    RateLimited,
}

impl NetworkProblem {
    /// Cause and next step for a log line or a terminal. `remote` names what was being reached
    /// ("the license server"), and `host` names the machine making the request ("this server").
    pub fn cause(self, remote: &str, host: &str) -> String {
        match self {
            Self::Dns => format!("{remote}'s hostname did not resolve. Check {host}'s DNS settings"),
            Self::Connect => format!(
                "could not connect to {remote}. Allow outbound HTTPS to it, or set HTTPS_PROXY if this network requires a proxy"
            ),
            Self::Timeout => format!(
                "{remote} did not answer in time. Allow outbound HTTPS to it, or set HTTPS_PROXY if this network requires a proxy"
            ),
            Self::UntrustedCertificate => "the certificate presented is not trusted. If this network intercepts TLS, set SCANOPY_TRUSTED_CA_BUNDLE to your CA bundle".to_string(),
            Self::CertificateDates => format!(
                "the certificate presented is outside its validity dates. Check {host}'s clock"
            ),
            Self::Proxy => format!(
                "a proxy or firewall answered instead of {remote}. Allow {host} through to {remote}"
            ),
            Self::ServerError => format!("{remote} returned an error. {} keeps retrying", capitalize(host)),
            Self::RateLimited => {
                format!("{remote} is rate limiting this address. {} keeps retrying", capitalize(host))
            }
        }
    }

    /// Classify a request that got no HTTP response.
    pub fn from_transport(err: &reqwest::Error) -> Self {
        match certificate_error(err) {
            Some(
                CertificateError::Expired
                | CertificateError::ExpiredContext { .. }
                | CertificateError::NotValidYet
                | CertificateError::NotValidYetContext { .. },
            ) => return Self::CertificateDates,
            Some(_) => return Self::UntrustedCertificate,
            None => {}
        }
        if err.is_timeout() {
            return Self::Timeout;
        }
        // hyper reports these as plain messages with no typed error to match.
        let chain = error_chain(err);
        if chain.contains("tunnel") || chain.contains("proxy") {
            Self::Proxy
        } else if chain.contains("dns error") {
            Self::Dns
        } else {
            Self::Connect
        }
    }

    /// Classify a response that is neither a success nor an answer the caller understands.
    pub fn from_status(status: StatusCode) -> Self {
        match status {
            StatusCode::TOO_MANY_REQUESTS => Self::RateLimited,
            StatusCode::UNAUTHORIZED | StatusCode::PROXY_AUTHENTICATION_REQUIRED => Self::Proxy,
            _ => Self::ServerError,
        }
    }
}

impl HasId for NetworkProblem {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for NetworkProblem {
    fn color(&self) -> Color {
        Color::Red
    }

    fn icon(&self) -> Icon {
        Icon::WifiOff
    }
}

/// The fix an install view shows under a failure that carries this problem. The host is the
/// machine the install runs on, and the remote is what it was reaching.
impl TypeMetadataProvider for NetworkProblem {
    fn name(&self) -> &'static str {
        match self {
            Self::Dns => "Hostname didn't resolve",
            Self::Connect => "Connection refused or blocked",
            Self::Timeout => "No answer in time",
            Self::UntrustedCertificate => "Certificate not trusted",
            Self::CertificateDates => "Certificate outside its dates",
            Self::Proxy => "Something else answered",
            Self::ServerError => "The remote returned an error",
            Self::RateLimited => "Rate limited",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::Dns => "Check the hostname in the URL, and the host's DNS settings.",
            Self::Connect => {
                "Check the remote is running on that address and port, and that the host's firewall allows the connection."
            }
            Self::Timeout => {
                "A firewall between the host and the remote drops the traffic. Allow the host through to the remote's port, or set HTTPS_PROXY if this network requires a proxy."
            }
            Self::UntrustedCertificate => {
                "The certificate is self-signed, or this network intercepts TLS. Set SCANOPY_TRUSTED_CA_BUNDLE to your CA's PEM file."
            }
            Self::CertificateDates => "Check the host's clock.",
            Self::Proxy => {
                "A proxy, firewall or other service answered in place of Scanopy. Check the URL, and allow the host through to it."
            }
            Self::ServerError => "The remote failed handling the request. Try again shortly.",
            Self::RateLimited => "Wait a few minutes, then try again.",
        }
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `err` and its sources as one string. reqwest's own `Display` stops at
/// "error sending request", which hides what actually failed.
pub fn error_chain(err: &(dyn StdError + 'static)) -> String {
    let mut parts = vec![err.to_string()];
    let mut current = err.source();
    while let Some(e) = current {
        parts.push(e.to_string());
        current = e.source();
    }
    parts.join(": ")
}
