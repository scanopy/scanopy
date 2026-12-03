//! The Server Issues' conditions: settings the install guide recommends that a self-hosted server
//! runs without. Read from [`ServerConfig`] and the facts the server records about itself on its
//! `server_instance` row, so a request and the hourly sweep read the same Issues.

use chrono::{DateTime, Duration, Utc};

use super::IssueContext;
use crate::server::{
    config::ServerConfig, issues::types::Issue, license::instances::ServerInstanceFacts,
};

/// How long a recorded request fact counts. An origin or a forwarding header not seen for this
/// long no longer raises its Issue.
const REQUEST_FACT_MAX_AGE: Duration = Duration::days(30);

/// What the Server Issues read about the running server. Present only on a self-hosted server.
#[derive(Debug, Clone, Default)]
pub struct ServerFacts {
    /// `SCANOPY_SMTP_RELAY` is set, so the server tries to send email.
    pub smtp_configured: bool,
    /// `SCANOPY_SMTP_PASSWORD` is still the setup wizard's placeholder.
    pub smtp_placeholder_password: bool,
    /// The error the most recent send failed with, until a send succeeds.
    pub last_send_error: Option<String>,
    /// The address links point at.
    pub public_url: String,
    /// [`ServerConfig::public_url_mismatched`] for the origin a browser last reached the server
    /// at, within the last 30 days.
    pub public_url_mismatched: bool,
    /// An email transport was built, so links in email use `public_url`.
    pub email_on: bool,
    /// An OIDC provider is configured, so its callback uses `public_url`.
    pub oidc_on: bool,
    pub default_database_password: bool,
    pub insecure_session_cookies: bool,
    /// A request carried `X-Forwarded-For` or `Forwarded` within the last 30 days while
    /// `SCANOPY_CLIENT_IP_SOURCE` was unset.
    pub forwarded_without_ip_source: bool,
}

/// What the server's settings and records say, read once per list.
pub struct ServerState<'a> {
    pub config: &'a ServerConfig,
    /// What the server recorded about itself.
    pub recorded: &'a ServerInstanceFacts,
    pub email_on: bool,
    pub oidc_on: bool,
    pub now: DateTime<Utc>,
}

impl ServerFacts {
    pub fn read(state: ServerState<'_>) -> Self {
        let config = state.config;
        let recent = |at: DateTime<Utc>| state.now - at < REQUEST_FACT_MAX_AGE;
        let request_origin = state
            .recorded
            .last_request_origin
            .as_ref()
            .filter(|(_, at)| recent(*at))
            .map(|(origin, _)| origin.as_str());
        Self {
            smtp_configured: config.smtp_relay.as_deref().is_some_and(|r| !r.is_empty()),
            smtp_placeholder_password: config.smtp_password_is_placeholder(),
            last_send_error: state.recorded.email_last_error.clone(),
            public_url: config.public_url.clone(),
            public_url_mismatched: config.public_url_mismatched(request_origin),
            email_on: state.email_on,
            oidc_on: state.oidc_on,
            default_database_password: config.uses_default_database_password(),
            insecure_session_cookies: config.session_cookies_insecure(),
            forwarded_without_ip_source: state
                .recorded
                .forwarded_header_seen_at
                .is_some_and(recent)
                && config.client_ip_source.is_none(),
        }
    }
}

/// One Issue when `holds`.
fn one(holds: bool, issue: impl FnOnce() -> Issue) -> Vec<Issue> {
    if holds { vec![issue()] } else { Vec::new() }
}

/// Email set up with the wizard's placeholder password, or whose last send failed.
pub(super) fn email_items(ctx: &IssueContext) -> Vec<Issue> {
    let Some(server) = &ctx.server else {
        return Vec::new();
    };
    one(
        server.smtp_configured
            && (server.smtp_placeholder_password || server.last_send_error.is_some()),
        || Issue::EmailDeliveryFailing {
            placeholder_password: server.smtp_placeholder_password,
            error: server.last_send_error.clone(),
        },
    )
}

pub(super) fn public_url_items(ctx: &IssueContext) -> Vec<Issue> {
    let Some(server) = &ctx.server else {
        return Vec::new();
    };
    one(server.public_url_mismatched, || Issue::PublicUrlNotSet {
        public_url: server.public_url.clone(),
        email: server.email_on,
        oidc: server.oidc_on,
    })
}

pub(super) fn database_password_items(ctx: &IssueContext) -> Vec<Issue> {
    let Some(server) = &ctx.server else {
        return Vec::new();
    };
    one(server.default_database_password, || {
        Issue::DefaultDatabasePassword {}
    })
}

pub(super) fn session_cookie_items(ctx: &IssueContext) -> Vec<Issue> {
    let Some(server) = &ctx.server else {
        return Vec::new();
    };
    one(server.insecure_session_cookies, || {
        Issue::InsecureSessionCookies {}
    })
}

pub(super) fn client_ip_items(ctx: &IssueContext) -> Vec<Issue> {
    let Some(server) = &ctx.server else {
        return Vec::new();
    };
    one(server.forwarded_without_ip_source, || {
        Issue::ClientIpSourceNotSet {}
    })
}
