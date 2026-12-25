//! Every connection Scanopy makes to a host outside the operator's own network: from the server,
//! from the daemon, and from the browser while it shows the app. Each one is an
//! [`OutboundConnection`], and the list is the website's outbound connections reference
//! (`outbound-connections.json`, written by `generate-fixtures`).
//!
//! Three checks keep the list complete:
//!
//! - `backend/clippy.toml` bans every other way to build an HTTP, SMTP, Stripe or PostHog
//!   client, so a new connection starts here, with its docs row.
//! - A [`Client`] checks every URL it is asked for against the hosts its connection declares.
//!   An undeclared host panics in a debug build, and in a release build logs a warning and
//!   counts `scanopy_outbound_undeclared_host_total{connection}`.
//! - The browser's connections are the app's Content-Security-Policy ([`csp_sources`]), so the
//!   browser refuses a host that has no row.
//!
//! Hosts on the operator's own network (daemons, scanned devices, integration controllers, the
//! daemon's server) go through [`local_client`] and are not listed.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Method, RequestBuilder, Url};
use serde::Serialize;
use strum::IntoEnumIterator;

use crate::server::metrics::dependency::Dependency;
use crate::server::shared::trusted_ca::TrustedCaBundle;

/// One connection to a host outside the operator's network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::EnumIter, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum OutboundConnection {
    UpdateCheck,
    WindowsInstallerDownload,
    WindowsInstallerDownloadCount,
    LicenseCheckIn,
    Smtp,
    Oidc,
    ServerAnalytics,
    Stripe,
    EmailValidation,
    EmailFeedback,
    InstantOn,
    DnsProbe,
    InstallerDownload,
    InstallerSettings,
    // Install reports to Scanopy Cloud are paused until the Terms of Service update that allows
    // install reports. Uncomment this and its spec below when `run_install` in `installer/server`
    // passes its reporter again.
    // InstallReport,
    BrowserAnalytics,
    BrowserStripe,
    DemoTopology,
    OidcLogo,
    ReleaseNoteImages,
}

/// What makes the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Server,
    Daemon,
    /// The `scanopy` installer CLI.
    Installer,
    Browser,
}

/// What turns the connection on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Control {
    /// On by default. Setting this server option turns it off.
    DisabledBy { setting: &'static str },
    /// Off until this server option is set.
    EnabledBy { setting: &'static str },
    /// Runs only for a credential of this integration (its `integrations.json` id).
    Credential { integration: &'static str },
    /// Runs only when someone asks for it in the app.
    OnRequest,
    /// No setting controls it.
    None,
}

/// The hosts a connection may reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hosts {
    /// These hosts. An entry with a leading dot matches any subdomain of it.
    Listed(&'static [&'static str]),
    /// The host the operator configured, passed to [`ClientBuilder::allow_host`].
    Configured,
    /// Hosts the service itself names at run time: an OIDC discovery document, the Instant On
    /// portal's settings. Not checked.
    Discovered,
}

/// A Content-Security-Policy directive a browser connection needs a source in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CspDirective {
    Script,
    Connect,
    Img,
    Frame,
}

/// Everything known about one connection.
pub struct Spec {
    pub origin: Origin,
    /// Where it goes, as the docs show it.
    pub destination: &'static str,
    /// What it is for and when it runs, as the docs show it.
    pub purpose: &'static str,
    /// Made only by Scanopy Cloud, never by a self-hosted server or its browsers.
    pub cloud_only: bool,
    pub control: Control,
    /// The `scanopy_dependency_requests_total` label its calls are counted under.
    pub dependency: Option<Dependency>,
    pub hosts: Hosts,
    /// For a browser connection, the CSP sources it needs. A configured source (the OIDC
    /// logos) is added by the caller of [`csp_sources`].
    pub csp: &'static [(CspDirective, &'static str)],
}

impl OutboundConnection {
    pub fn spec(self) -> Spec {
        use CspDirective::*;
        use OutboundConnection::*;
        match self {
            UpdateCheck => Spec {
                origin: Origin::Server,
                destination: "api.github.com",
                purpose: "Checks for a new Scanopy release, so admins see a banner when an \
                          upgrade is out. Runs at startup and about every 12 hours, on \
                          self-hosted servers only.",
                cloud_only: false,
                control: Control::DisabledBy {
                    setting: "disable_update_check",
                },
                dependency: Some(Dependency::Github),
                hosts: Hosts::Listed(&["api.github.com"]),
                csp: &[],
            },
            WindowsInstallerDownload => Spec {
                origin: Origin::Server,
                destination: "github.com and *.githubusercontent.com",
                purpose: "Downloads the Windows daemon installer when someone downloads it from \
                          the app. The server keeps the file for an hour.",
                cloud_only: false,
                control: Control::OnRequest,
                dependency: Some(Dependency::Github),
                hosts: Hosts::Listed(&["github.com", ".githubusercontent.com"]),
                csp: &[],
            },
            WindowsInstallerDownloadCount => Spec {
                origin: Origin::Server,
                destination: "get.scanopy.net",
                purpose: "Counts each Windows daemon installer download from the app, with the \
                          browser's public IP address. Community Edition servers skip it.",
                cloud_only: false,
                control: Control::DisabledBy {
                    setting: "disable_download_gateway",
                },
                dependency: Some(Dependency::Scarf),
                hosts: Hosts::Listed(&["get.scanopy.net"]),
                csp: &[],
            },
            LicenseCheckIn => Spec {
                origin: Origin::Server,
                destination: "app.scanopy.net",
                purpose: "Checks in an online license key at startup and every 6 hours, sending \
                          the server's instance ID. Offline license keys never check in.",
                cloud_only: false,
                control: Control::EnabledBy {
                    setting: "license_key",
                },
                dependency: Some(Dependency::LicenseServer),
                hosts: Hosts::Listed(&["app.scanopy.net"]),
                csp: &[],
            },
            Smtp => Spec {
                origin: Origin::Server,
                destination: "Your SMTP relay",
                purpose: "Sends the server's email.",
                cloud_only: false,
                control: Control::EnabledBy {
                    setting: "smtp_relay",
                },
                dependency: Some(Dependency::Smtp),
                hosts: Hosts::Configured,
                csp: &[],
            },
            Oidc => Spec {
                origin: Origin::Server,
                destination: "Each OIDC provider's issuer, and the endpoints its discovery \
                              document names",
                purpose: "Signs users in through single sign-on. Reads the provider's discovery \
                          document and keys, and exchanges a token at each login.",
                cloud_only: false,
                control: Control::EnabledBy {
                    setting: "oidc_providers",
                },
                dependency: Some(Dependency::Oidc),
                hosts: Hosts::Discovered,
                csp: &[],
            },
            ServerAnalytics => Spec {
                origin: Origin::Server,
                destination: "ph.scanopy.net",
                purpose: "Sends product analytics events to PostHog.",
                cloud_only: true,
                control: Control::EnabledBy {
                    setting: "posthog_key",
                },
                dependency: Some(Dependency::Posthog),
                hosts: Hosts::Listed(&["ph.scanopy.net"]),
                csp: &[],
            },
            Stripe => Spec {
                origin: Origin::Server,
                destination: "*.stripe.com",
                purpose: "Manages billing: subscriptions, invoices and quotes.",
                cloud_only: true,
                control: Control::EnabledBy {
                    setting: "stripe_secret",
                },
                dependency: Some(Dependency::Stripe),
                hosts: Hosts::Listed(&[".stripe.com"]),
                csp: &[],
            },
            EmailValidation => Spec {
                origin: Origin::Server,
                destination: "Amazon SES (email.<region>.amazonaws.com)",
                purpose: "Checks that an email address can receive mail when someone signs up.",
                cloud_only: true,
                control: Control::EnabledBy {
                    setting: "email_validation_aws_access_key_id",
                },
                dependency: Some(Dependency::Ses),
                hosts: Hosts::Listed(&[".amazonaws.com"]),
                csp: &[],
            },
            EmailFeedback => Spec {
                origin: Origin::Server,
                destination: "Amazon SNS (sns.<region>.amazonaws.com)",
                purpose: "Fetches SNS signing certificates and confirms the subscription, so the \
                          server can act on SES bounce and complaint notifications.",
                cloud_only: false,
                control: Control::EnabledBy {
                    setting: "email_feedback_sns_topic_arn",
                },
                dependency: Some(Dependency::Sns),
                hosts: Hosts::Listed(&[".amazonaws.com"]),
                csp: &[],
            },
            InstantOn => Spec {
                origin: Origin::Daemon,
                destination: "portal.instant-on.hpe.com, and the sign-in and API hosts it names",
                purpose: "Discovers devices from the HPE Instant On cloud portal.",
                cloud_only: false,
                control: Control::Credential {
                    integration: "Instant On",
                },
                dependency: None,
                hosts: Hosts::Discovered,
                csp: &[],
            },
            DnsProbe => Spec {
                origin: Origin::Daemon,
                destination: "google.com, through a DNS server on your network",
                purpose: "Tests whether a host with port 53 open answers DNS by asking it to \
                          resolve google.com. A recursive resolver forwards the lookup to the \
                          internet.",
                cloud_only: false,
                control: Control::None,
                dependency: None,
                hosts: Hosts::Listed(&["google.com"]),
                csp: &[],
            },
            InstallerDownload => Spec {
                origin: Origin::Installer,
                destination: "registry.npmjs.org, then get.scanopy.net, github.com and \
                              *.githubusercontent.com",
                purpose: "Downloads the daemon or server release and its checksums when you run \
                          the installer. A command that starts with npx gets the installer from \
                          registry.npmjs.org, and the others from the same place as the release. get.scanopy.net counts the download. Commands from a server with \
                          the download gateway off download from GitHub only.",
                cloud_only: false,
                control: Control::None,
                dependency: Some(Dependency::Github),
                hosts: Hosts::Listed(&["get.scanopy.net", "github.com", ".githubusercontent.com"]),
                csp: &[],
            },
            InstallerSettings => Spec {
                origin: Origin::Installer,
                destination: "app.scanopy.net",
                purpose: "Fetches the settings saved in the Scanopy Cloud setup form when you run \
                          `scanopy server install` with an online license key, sending the key. \
                          The settings carry no passwords. An air-gapped install reads them from \
                          its bundle.",
                cloud_only: false,
                control: Control::OnRequest,
                dependency: Some(Dependency::LicenseServer),
                hosts: Hosts::Listed(&["app.scanopy.net"]),
                csp: &[],
            },
            // InstallReport => Spec {
            //     origin: Origin::Installer,
            //     destination: "app.scanopy.net",
            //     purpose: "Reports how far `scanopy server install` with an online license key got, \
            //               and the coded cause when a step fails, so the setup page in Scanopy \
            //               Cloud shows it. Sends the license key, the step and the cause, never \
            //               error text or hostnames. Air-gapped installs never report.",
            //     cloud_only: false,
            //     control: Control::DisabledBy {
            //         setting: "disable_install_reports",
            //     },
            //     dependency: Some(Dependency::LicenseServer),
            //     hosts: Hosts::Listed(&["app.scanopy.net"]),
            //     csp: &[],
            // },
            BrowserAnalytics => Spec {
                origin: Origin::Browser,
                destination: "ph.scanopy.net",
                purpose: "Sends product analytics to PostHog. Users can decline analytics \
                          cookies.",
                cloud_only: true,
                control: Control::EnabledBy {
                    setting: "posthog_key",
                },
                dependency: None,
                hosts: Hosts::Listed(&["ph.scanopy.net"]),
                csp: &[
                    (Script, "https://ph.scanopy.net"),
                    (Connect, "https://ph.scanopy.net"),
                ],
            },
            BrowserStripe => Spec {
                origin: Origin::Browser,
                destination: "js.stripe.com, api.stripe.com and hooks.stripe.com",
                purpose: "Shows Stripe's card form for billing.",
                cloud_only: true,
                control: Control::EnabledBy {
                    setting: "stripe_key",
                },
                dependency: None,
                hosts: Hosts::Listed(&["js.stripe.com", "api.stripe.com", "hooks.stripe.com"]),
                csp: &[
                    (Script, "https://js.stripe.com"),
                    (Connect, "https://api.stripe.com"),
                    (Frame, "https://js.stripe.com"),
                    (Frame, "https://hooks.stripe.com"),
                ],
            },
            DemoTopology => Spec {
                origin: Origin::Browser,
                destination: "demo.scanopy.net",
                purpose: "Shows a demo topology on the Home tab until the first scan finishes.",
                cloud_only: true,
                control: Control::None,
                dependency: None,
                hosts: Hosts::Listed(&["demo.scanopy.net"]),
                csp: &[(Frame, "https://demo.scanopy.net")],
            },
            OidcLogo => Spec {
                origin: Origin::Browser,
                destination: "The logo URL set for an OIDC provider",
                purpose: "Shows the provider's logo on its login button, when the logo is an \
                          external URL.",
                cloud_only: false,
                control: Control::EnabledBy {
                    setting: "oidc_providers",
                },
                dependency: None,
                hosts: Hosts::Configured,
                csp: &[],
            },
            ReleaseNoteImages => Spec {
                origin: Origin::Browser,
                destination: "scanopy.net",
                purpose: "Loads the images in the release notes the app shows after an upgrade.",
                cloud_only: false,
                control: Control::None,
                dependency: None,
                hosts: Hosts::Listed(&["scanopy.net"]),
                csp: &[(Img, "https://scanopy.net")],
            },
        }
    }

    fn name(self) -> &'static str {
        self.into()
    }
}

/// One row of `outbound-connections.json`.
#[derive(Debug, Clone, Serialize)]
pub struct OutboundConnectionRow {
    pub id: &'static str,
    pub from: Origin,
    pub destination: &'static str,
    pub purpose: &'static str,
    pub cloud_only: bool,
    pub control: Control,
}

/// Every connection, in declaration order, for the fixture.
pub fn docs_rows() -> Vec<OutboundConnectionRow> {
    OutboundConnection::iter()
        .map(|connection| {
            let spec = connection.spec();
            OutboundConnectionRow {
                id: connection.name(),
                from: spec.origin,
                destination: spec.destination,
                purpose: spec.purpose,
                cloud_only: spec.cloud_only,
                control: spec.control,
            }
        })
        .collect()
}

/// The CSP sources the browser's connections need under `directive`, space-separated.
pub fn csp_sources(directive: CspDirective) -> String {
    let mut sources: Vec<&str> = OutboundConnection::iter()
        .flat_map(|connection| connection.spec().csp)
        .filter(|(d, _)| *d == directive)
        .map(|(_, source)| *source)
        .collect();
    let mut unique: Vec<&str> = Vec::new();
    for source in sources.drain(..) {
        if !unique.contains(&source) {
            unique.push(source);
        }
    }
    unique.join(" ")
}

/// How many redirects a [`Client`] follows. Each followed redirect is checked like a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Redirects {
    None,
    Limited(usize),
}

/// Builds the client for one [`OutboundConnection`].
#[allow(clippy::disallowed_methods)]
pub fn client(connection: OutboundConnection) -> ClientBuilder {
    ClientBuilder {
        connection,
        inner: reqwest::Client::builder(),
        redirects: Redirects::Limited(10),
        extra_hosts: Vec::new(),
    }
}

pub struct ClientBuilder {
    connection: OutboundConnection,
    inner: reqwest::ClientBuilder,
    redirects: Redirects,
    extra_hosts: Vec<String>,
}

impl ClientBuilder {
    /// Set reqwest options such as timeouts. Set redirects with [`Self::redirects`] instead,
    /// so redirect targets are checked too.
    pub fn with(
        mut self,
        f: impl FnOnce(reqwest::ClientBuilder) -> reqwest::ClientBuilder,
    ) -> Self {
        self.inner = f(self.inner);
        self
    }

    pub fn redirects(mut self, redirects: Redirects) -> Self {
        self.redirects = redirects;
        self
    }

    /// Trust the operator's CA bundle as well as the bundled roots.
    pub fn trusted_ca(mut self, bundle: Option<&TrustedCaBundle>) -> Self {
        self.inner = TrustedCaBundle::apply(bundle, self.inner);
        self
    }

    /// Allow a host the operator configured, such as a license server override.
    pub fn allow_host(mut self, host: impl Into<String>) -> Self {
        self.extra_hosts.push(host.into());
        self
    }

    pub fn build(self) -> reqwest::Result<Client> {
        let allowed = Arc::new(Allowed {
            connection: self.connection,
            extra_hosts: self.extra_hosts,
        });
        let policy = match self.redirects {
            Redirects::None => reqwest::redirect::Policy::none(),
            Redirects::Limited(max) => {
                let allowed = allowed.clone();
                reqwest::redirect::Policy::custom(move |attempt| {
                    if attempt.previous().len() >= max {
                        return attempt.error("too many redirects");
                    }
                    allowed.check(attempt.url());
                    attempt.follow()
                })
            }
        };
        Ok(Client {
            inner: self.inner.redirect(policy).build()?,
            allowed,
        })
    }
}

struct Allowed {
    connection: OutboundConnection,
    extra_hosts: Vec<String>,
}

impl Allowed {
    fn permits(&self, host: &str) -> bool {
        if is_loopback(host)
            || self
                .extra_hosts
                .iter()
                .any(|h| h.eq_ignore_ascii_case(host))
        {
            return true;
        }
        match self.connection.spec().hosts {
            Hosts::Listed(hosts) => hosts.iter().any(|entry| host_matches(entry, host)),
            Hosts::Configured => false,
            Hosts::Discovered => true,
        }
    }

    fn check(&self, url: &Url) {
        let Some(host) = url.host_str() else { return };
        if !self.permits(host) {
            undeclared_host(self.connection, host);
        }
    }
}

/// `entry` is a host, or with a leading dot, any subdomain of one.
fn host_matches(entry: &str, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    match entry.strip_prefix('.') {
        Some(domain) => host.ends_with(entry) && host.len() > domain.len(),
        None => host == entry,
    }
}

/// A loopback host never leaves the machine. Tests point clients at local stand-ins.
pub(crate) fn is_loopback(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

#[cfg(debug_assertions)]
fn undeclared_host(connection: OutboundConnection, host: &str) {
    panic!(
        "The {} outbound connection requested {host}, which it does not declare. Add the host \
         to its Spec in server/shared/outbound.rs, or add a new OutboundConnection with its docs \
         row.",
        connection.name()
    );
}

#[cfg(not(debug_assertions))]
fn undeclared_host(connection: OutboundConnection, host: &str) {
    let name = connection.name();
    tracing::warn!(
        connection = name,
        host,
        "Outbound request to an undeclared host"
    );
    crate::server::metrics::counter(
        "scanopy_outbound_undeclared_host_total",
        &[("connection", &name)],
    )
    .increment(1);
}

/// A reqwest client for one [`OutboundConnection`]. Every request URL is checked against the
/// hosts the connection declares.
#[derive(Clone)]
pub struct Client {
    inner: reqwest::Client,
    allowed: Arc<Allowed>,
}

impl Client {
    pub fn get(&self, url: impl AsRef<str>) -> RequestBuilder {
        self.request(Method::GET, url)
    }

    pub fn post(&self, url: impl AsRef<str>) -> RequestBuilder {
        self.request(Method::POST, url)
    }

    pub fn request(&self, method: Method, url: impl AsRef<str>) -> RequestBuilder {
        let url = url.as_ref();
        if let Ok(parsed) = Url::parse(url) {
            self.allowed.check(&parsed);
        }
        self.inner.request(method, url)
    }

    /// The reqwest client, for a library that takes one (openidconnect). Only for a connection
    /// whose hosts are [`Hosts::Discovered`], since the library's requests are not checked.
    pub fn into_inner(self) -> reqwest::Client {
        debug_assert_eq!(
            self.allowed.connection.spec().hosts,
            Hosts::Discovered,
            "into_inner skips the host check"
        );
        self.inner
    }
}

/// A reqwest client for hosts on the operator's own network: daemons, scanned devices,
/// integration controllers, and the daemon's server.
#[allow(clippy::disallowed_methods)]
pub fn local_client() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
}

/// A blocking client for fixture generation, which downloads logos at build time. Never part
/// of a running server or daemon.
#[allow(clippy::disallowed_methods)]
pub fn build_time_blocking_client() -> reqwest::blocking::ClientBuilder {
    reqwest::blocking::Client::builder()
}

/// A client for downloads tests make, such as test data. Never part of a running server or
/// daemon.
#[cfg(test)]
#[allow(clippy::disallowed_methods)]
pub fn test_download_client() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
}

/// The SMTP transport for [`OutboundConnection::Smtp`]. Port 465 or unset uses implicit TLS
/// (SMTPS); any other port uses STARTTLS.
#[allow(clippy::disallowed_methods)]
pub fn smtp_relay(
    relay: &str,
    port: Option<u16>,
) -> Result<lettre::transport::smtp::AsyncSmtpTransportBuilder, lettre::transport::smtp::Error> {
    use lettre::{AsyncSmtpTransport, Tokio1Executor};
    match port {
        None | Some(465) => AsyncSmtpTransport::<Tokio1Executor>::relay(relay),
        Some(port) => {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(relay).map(|b| b.port(port))
        }
    }
}

/// How long one Stripe request may take. The client has no limit of its own, and webhooks make
/// their requests while holding the organization's lock.
const STRIPE_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The Stripe client builder for [`OutboundConnection::Stripe`].
#[allow(clippy::disallowed_methods)]
pub fn stripe_client(secret: &str) -> stripe::ClientBuilder {
    stripe::ClientBuilder::new(secret).timeout(STRIPE_REQUEST_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::config::ServerCli;
    use clap::CommandFactory;
    use std::collections::HashSet;

    #[test]
    fn every_dependency_has_a_connection() {
        let covered: HashSet<&'static str> = OutboundConnection::iter()
            .filter_map(|c| c.spec().dependency)
            .map(<&'static str>::from)
            .collect();
        for dependency in Dependency::iter() {
            let name: &'static str = dependency.into();
            assert!(
                covered.contains(name),
                "Dependency::{dependency:?} has no OutboundConnection in server/shared/outbound.rs"
            );
        }
    }

    #[test]
    fn every_setting_is_a_server_flag_and_hidden_only_when_cloud_only() {
        let command = ServerCli::command();
        for connection in OutboundConnection::iter() {
            let spec = connection.spec();
            let setting = match spec.control {
                Control::DisabledBy { setting } | Control::EnabledBy { setting } => setting,
                _ => continue,
            };
            let arg = command
                .get_arguments()
                .find(|a| a.get_id() == setting)
                .unwrap_or_else(|| panic!("{connection:?} names {setting}, not a server flag"));
            assert!(
                !arg.is_hide_set() || spec.cloud_only,
                "{connection:?} names {setting}, a hidden flag the docs don't list, but is not \
                 cloud_only"
            );
        }
    }

    #[test]
    fn every_integration_exists() {
        let ids: Vec<String> = crate::server::credentials::r#impl::integrations::all_integrations()
            .into_iter()
            .map(|i| i.id)
            .collect();
        for connection in OutboundConnection::iter() {
            if let Control::Credential { integration } = connection.spec().control {
                assert!(
                    ids.iter().any(|id| id == integration),
                    "{connection:?} names integration {integration}, which does not exist"
                );
            }
        }
    }

    #[test]
    fn browser_connections_and_only_they_carry_csp_sources() {
        for connection in OutboundConnection::iter() {
            let spec = connection.spec();
            match (spec.origin, spec.hosts) {
                (Origin::Browser, Hosts::Listed(_)) => assert!(
                    !spec.csp.is_empty(),
                    "{connection:?} lists hosts the CSP doesn't allow, so the browser refuses them"
                ),
                (Origin::Browser, _) => {}
                _ => assert!(
                    spec.csp.is_empty(),
                    "{connection:?} is not a browser connection"
                ),
            }
        }
    }

    #[test]
    fn hosts_match_exactly_or_by_subdomain() {
        assert!(host_matches("api.github.com", "api.github.com"));
        assert!(!host_matches("api.github.com", "evil.api.github.com"));
        assert!(host_matches(".stripe.com", "files.stripe.com"));
        assert!(host_matches(".stripe.com", "FILES.Stripe.com"));
        assert!(!host_matches(".stripe.com", "stripe.com"));
        assert!(!host_matches(".stripe.com", "notstripe.com"));
    }

    #[test]
    fn loopback_and_configured_hosts_pass() {
        let client = client(OutboundConnection::LicenseCheckIn)
            .allow_host("license.example")
            .build()
            .unwrap();
        let _ = client.get("http://127.0.0.1:1/");
        let _ = client.get("http://[::1]:1/");
        let _ = client.get("http://localhost:1/");
        let _ = client.get("https://license.example/api");
        let _ = client.get("https://app.scanopy.net/api/v1/licenses/entitlement");
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "update_check outbound connection requested example.com")]
    fn an_undeclared_host_panics_in_a_debug_build() {
        let client = client(OutboundConnection::UpdateCheck).build().unwrap();
        let _ = client.get("https://example.com/");
    }
}
