//! Daemon HTTP client (GET/POST with retry) and the request wrappers built on it.
use super::*;
use crate::server::daemons::r#impl::api::DaemonReachProblem;
use crate::server::daemons::r#impl::base::HttpsPeer;
use crate::server::daemons::r#impl::tls::DaemonTlsKey;
use crate::server::daemons::ssrf::guard_daemon_url;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// How long the check that an `http://` daemon serves HTTPS may take.
const HTTPS_CHECK_TIMEOUT: Duration = Duration::from_secs(5);

/// A non-2xx HTTP response from a daemon. Carries the status code so the retry policy can
/// tell a definitive client error (4xx — e.g. a 401 key mismatch that won't succeed on
/// retry) apart from a transient transport/server error.
#[derive(Debug)]
pub(crate) struct DaemonHttpError {
    /// e.g. "GET /api/status" — for the message/log.
    pub op: String,
    pub status: reqwest::StatusCode,
}

impl std::fmt::Display for DaemonHttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} failed: HTTP {}", self.op, self.status)
    }
}

impl std::error::Error for DaemonHttpError {}

/// What answered at a daemon's `https://` address isn't that daemon or its proxy, or doesn't serve
/// HTTPS. The connection ended before the request, so the daemon's key wasn't sent.
#[derive(Debug)]
pub(crate) struct DaemonTlsError {
    pub problem: DaemonReachProblem,
    peer: HttpsPeer,
    source: reqwest::Error,
}

impl std::fmt::Display for DaemonTlsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.problem.name())
    }
}

impl std::error::Error for DaemonTlsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Retry decision for daemon HTTP calls: retry transport errors and 5xx (transient), but
/// NOT a definitive 4xx (e.g. 401 key mismatch) — retrying it just spams the log with
/// escalating-backoff warnings before the poll loop marks the daemon unreachable anyway. The same
/// goes for a certificate that isn't the daemon's. A proxy's certificate can be renewed meanwhile, and
/// polling doesn't resume by itself behind one, so that is retried.
pub(crate) fn should_retry_daemon_http_error(e: &anyhow::Error) -> bool {
    e.downcast_ref::<DaemonTlsError>()
        .is_none_or(|tls| tls.peer == HttpsPeer::Proxy)
        && e.downcast_ref::<DaemonHttpError>()
            .is_none_or(|h| !h.status.is_client_error())
}

/// How long a daemon request keeps retrying before it gives up.
#[derive(Debug, Clone, Copy)]
pub(crate) enum RetryPolicy {
    /// Five retries backing off from 5s to 30s, about two and a half minutes in all: long enough
    /// to ride out a daemon restart. For a polled daemon, giving up is also what marks it
    /// unreachable, so this ladder sets that threshold.
    Standard,
    /// One retry after 2s, each attempt limited to 5s: about 12s in all. For requests someone is
    /// waiting on, where the standard ladder would hold their request open for minutes.
    Brief,
}

impl RetryPolicy {
    fn backoff(self) -> ExponentialBuilder {
        match self {
            RetryPolicy::Standard => ExponentialBuilder::default()
                .with_min_delay(Duration::from_secs(5))
                .with_max_delay(Duration::from_secs(30))
                .with_max_times(UNREACHABLE_THRESHOLD),
            RetryPolicy::Brief => ExponentialBuilder::default()
                .with_min_delay(Duration::from_secs(2))
                .with_max_delay(Duration::from_secs(2))
                .with_max_times(1),
        }
    }

    /// A per-attempt limit tighter than the client's own, if this policy needs one.
    fn attempt_timeout(self) -> Option<Duration> {
        match self {
            RetryPolicy::Standard => None,
            RetryPolicy::Brief => Some(Duration::from_secs(5)),
        }
    }
}

/// A daemon's response envelope, read with
/// [`rewrite_from_network_wire`](crate::server::shared::legacy::rewrite_from_network_wire): a
/// daemon that predates the site rename reports `network_id`.
async fn read_daemon_response<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
) -> Result<ApiResponse<T>> {
    let mut json: serde_json::Value = response.json().await?;
    crate::server::shared::legacy::rewrite_from_network_wire(&mut json);
    Ok(serde_json::from_value(json)?)
}

impl Daemon {
    /// Names a failed request to this daemon when its HTTPS is what failed.
    fn request_error(&self, source: reqwest::Error) -> anyhow::Error {
        let named = self
            .https_peer()
            .and_then(|peer| Some((peer, peer.problem(&source)?)));
        match named {
            Some((peer, problem)) => DaemonTlsError {
                problem,
                peer,
                source,
            }
            .into(),
            None => source.into(),
        }
    }
}

impl DaemonService {
    /// What a connection to `daemon` has to verify when the daemon serves its own HTTPS: that the
    /// other end holds its API key. `None` when a public certificate answers, or none. Reads the
    /// stored key when `api_key` isn't given.
    pub(crate) async fn pinned_tls(
        &self,
        daemon: &Daemon,
        api_key: Option<&str>,
    ) -> Result<Option<rustls::ClientConfig>> {
        if !daemon.serves_own_https() {
            return Ok(None);
        }
        let key = match api_key {
            Some(key) => DaemonTlsKey::from_api_key(key),
            None => DaemonTlsKey::from_api_key(&self.get_daemon_api_key(daemon).await?),
        };
        key.client_config().map(Some)
    }

    /// The client for requests to `daemon`. One that connects to a daemon's own HTTPS follows no
    /// redirect.
    async fn client_for(&self, daemon: &Daemon, api_key: Option<&str>) -> Result<reqwest::Client> {
        let Some(tls) = self.pinned_tls(daemon, api_key).await? else {
            return Ok(self.client.clone());
        };
        let builder = crate::server::shared::outbound::local_client().timeout(DAEMON_TIMEOUT);
        Ok(
            crate::server::daemons::ssrf::daemon_client_builder(builder, self.daemon_urls)
                .use_preconfigured_tls(tls)
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        )
    }

    /// The daemon to poll: `daemon`, moved from `http://` to `https://` on the same port once it
    /// serves HTTPS there. The check sends no key. An `https://` address never moves back.
    pub(crate) async fn move_to_https(&self, daemon: &Daemon, api_key: &str) -> Daemon {
        let unchanged = || daemon.clone();
        let Some(url) = daemon.own_https_url() else {
            return unchanged();
        };
        let mut candidate = daemon.clone();
        candidate.base.url = url;
        if let Err(e) = self.check_answers_as_itself(&candidate, api_key).await {
            tracing::debug!(daemon_id = %daemon.id, error = format!("{e:#}"), "The daemon's address stays on HTTP");
            return unchanged();
        }
        // The record may have changed since this poll read it.
        match self.get_by_id(&daemon.id).await {
            Ok(Some(mut stored))
                if stored.base.url == daemon.base.url && stored.base.listen_port.is_none() =>
            {
                stored.base.url = candidate.base.url;
                match self
                    .update(
                        &mut stored,
                        AuthenticatedEntity::System,
                        UpdateReason::DaemonMovedToHttps,
                    )
                    .await
                {
                    Ok(_) => stored,
                    Err(e) => {
                        tracing::warn!(daemon_id = %daemon.id, error = %e, "Couldn't move the daemon's address to HTTPS");
                        unchanged()
                    }
                }
            }
            Ok(_) => unchanged(),
            Err(e) => {
                tracing::warn!(daemon_id = %daemon.id, error = %e, "Couldn't read the daemon to move its address to HTTPS");
                unchanged()
            }
        }
    }

    /// Fails unless the holder of `api_key` answers at the daemon's `https://` address.
    async fn check_answers_as_itself(&self, daemon: &Daemon, api_key: &str) -> Result<()> {
        guard_daemon_url(&daemon.base.url, self.daemon_urls).await?;
        self.client_for(daemon, Some(api_key))
            .await?
            .get(format!("{}/api/health", daemon.base.url))
            .timeout(HTTPS_CHECK_TIMEOUT)
            .send()
            .await
            .map_err(|e| daemon.request_error(e))?;
        Ok(())
    }

    // ========================================================================
    // Daemon HTTP helpers with built-in retry
    // ========================================================================

    /// Send GET request to daemon with auth, retrying per [`RetryPolicy::Standard`].
    async fn get_from_daemon<T: serde::de::DeserializeOwned>(
        &self,
        daemon: &Daemon,
        api_key: &str,
        path: &str,
    ) -> Result<T> {
        (|| self.get_from_daemon_once(daemon, api_key, path))
            .retry(RetryPolicy::Standard.backoff())
            .when(should_retry_daemon_http_error)
            .await
    }

    /// Send one GET request to daemon with auth, with no retry.
    pub(crate) async fn get_from_daemon_once<T: serde::de::DeserializeOwned>(
        &self,
        daemon: &Daemon,
        api_key: &str,
        path: &str,
    ) -> Result<T> {
        let url = format!("{}{}", daemon.base.url, path);

        // SSRF guard: in cloud mode, refuse to call a daemon URL that resolves
        // to an internal address (no-op for self-hosted LAN deployments).
        guard_daemon_url(&daemon.base.url, self.daemon_urls).await?;

        let response = self
            .client_for(daemon, Some(api_key))
            .await?
            .get(&url)
            .header("Authorization", format!("Bearer {}", api_key))
            .send()
            .await
            .map_err(|e| daemon.request_error(e))?;

        if !response.status().is_success() {
            return Err(DaemonHttpError {
                op: format!("GET {}", path),
                status: response.status(),
            }
            .into());
        }

        let api_response: ApiResponse<T> = read_daemon_response(response).await?;

        if !api_response.is_success() {
            anyhow::bail!(
                "GET {} failed: {}",
                path,
                api_response.error().unwrap_or("Unknown error")
            );
        }

        api_response
            .into_data()
            .ok_or_else(|| anyhow::anyhow!("GET {} response missing data", path))
    }

    /// Send POST request to daemon with optional auth, retrying per `policy`.
    /// Returns `Option<T>` - `Some(data)` if response contains data, `None` otherwise.
    /// For endpoints that don't return data, use `::<serde_json::Value>` and ignore result.
    ///
    /// If `api_key` is `None`, the request is sent without an Authorization header.
    /// This is used for legacy daemons (< v0.14.0) that don't require authentication.
    async fn post_to_daemon<T: serde::de::DeserializeOwned>(
        &self,
        daemon: &Daemon,
        api_key: Option<&str>,
        path: &str,
        body: &impl serde::Serialize,
        policy: RetryPolicy,
    ) -> Result<Option<T>> {
        let url = format!("{}{}", daemon.base.url, path);
        let mut body_json = serde_json::to_value(body)?;
        let version = daemon.base.version.as_ref().map(|v| v.to_string());
        if crate::server::daemons::r#impl::version::speaks_network_wire(version.as_deref()) {
            crate::server::shared::legacy::rewrite_for_network_wire(&mut body_json);
        }
        if crate::server::daemons::r#impl::version::reads_single_target_rescan(version.as_deref()) {
            crate::server::shared::legacy::rewrite_for_single_target_rescan(&mut body_json);
        }
        let api_key_owned = api_key.map(|s| s.to_owned());

        // SSRF guard: in cloud mode, refuse to POST (including credential-bearing
        // discovery payloads) to a daemon URL that resolves to an internal
        // address (no-op for self-hosted LAN deployments).
        guard_daemon_url(&daemon.base.url, self.daemon_urls).await?;

        let client = self.client_for(daemon, api_key).await?;

        (|| async {
            let mut request = client.post(&url).json(&body_json);

            // Only add auth header if API key provided (v0.14.0+ daemons)
            if let Some(ref key) = api_key_owned {
                request = request.header("Authorization", format!("Bearer {}", key));
            }
            if let Some(timeout) = policy.attempt_timeout() {
                request = request.timeout(timeout);
            }

            let response = request.send().await.map_err(|e| daemon.request_error(e))?;

            if !response.status().is_success() {
                return Err(DaemonHttpError {
                    op: format!("POST {}", path),
                    status: response.status(),
                }
                .into());
            }

            let api_response: ApiResponse<T> = read_daemon_response(response).await?;

            if !api_response.is_success() {
                anyhow::bail!(
                    "POST {} failed: {}",
                    path,
                    api_response.error().unwrap_or("Unknown error")
                );
            }

            Ok(api_response.into_data())
        })
        .retry(policy.backoff())
        .when(should_retry_daemon_http_error)
        .await
    }

    // ========================================================================
    // Daemon HTTP methods (using helpers)
    // ========================================================================

    /// Poll daemon status via GET /api/status
    pub(crate) async fn poll_status(&self, daemon: &Daemon, api_key: &str) -> Result<DaemonStatus> {
        self.get_from_daemon(daemon, api_key, "/api/status").await
    }

    /// Poll daemon discovery via GET /api/poll
    pub(crate) async fn poll_discovery(
        &self,
        daemon: &Daemon,
        api_key: &str,
    ) -> Result<DiscoveryPollResponse> {
        self.get_from_daemon(daemon, api_key, "/api/poll").await
    }

    /// Send created entities back to daemon via POST /api/discovery/entities-created
    pub(crate) async fn send_created_entities(
        &self,
        daemon: &Daemon,
        api_key: &str,
        created_entities: CreatedEntitiesPayload,
    ) -> Result<()> {
        // Skip if there's nothing to send
        if created_entities.hosts.is_empty()
            && created_entities.subnets.is_empty()
            && created_entities.vlans.is_empty()
        {
            return Ok(());
        }

        // Legacy cleanup: remove once the enforced ceiling passes `last_without_ip_address_bindings()`
        // Pre-0.16.0 daemons expect old entity/field names in responses
        let version_str = daemon.base.version.as_ref().map(|v| v.to_string());
        if pre_interface_to_ip_address_rename(version_str.as_deref()) {
            let mut json = serde_json::to_value(&created_entities)?;
            rewrite_response_for_legacy_daemon(&mut json);
            let _: Option<serde_json::Value> = self
                .post_to_daemon(
                    daemon,
                    Some(api_key),
                    "/api/discovery/entities-created",
                    &json,
                    RetryPolicy::Standard,
                )
                .await?;
        } else {
            let _: Option<serde_json::Value> = self
                .post_to_daemon(
                    daemon,
                    Some(api_key),
                    "/api/discovery/entities-created",
                    &created_entities,
                    RetryPolicy::Standard,
                )
                .await?;
        }

        Ok(())
    }

    /// Send discovery request to daemon (HTTP only, no event publishing).
    ///
    /// If `api_key` is `None`, the request is sent without authentication.
    /// This is used for legacy daemons (< v0.14.0) that don't require auth.
    pub async fn send_discovery_request_to_daemon(
        &self,
        daemon: &Daemon,
        api_key: Option<&str>,
        request: DaemonDiscoveryRequest,
    ) -> Result<(), Error> {
        self.warn_if_insecure_daemon_url(daemon).await;

        // Unified: serialize with credential_mappings via with_exposed_credentials().
        // Legacy: serialize with SNMP inline via with_exposed_snmp().
        let payload = if request.discovery_type.carries_credential_mappings() {
            request.with_exposed_credentials()
        } else {
            request.with_exposed_snmp()
        };
        let _: Option<serde_json::Value> = self
            .post_to_daemon(
                daemon,
                api_key,
                "/api/discovery/initiate",
                &payload,
                RetryPolicy::Standard,
            )
            .await?;

        tracing::info!(
            daemon_id = %daemon.id,
            session_id = %request.session_id,
            "Discovery request sent successfully"
        );

        Ok(())
    }

    /// Send discovery cancellation to daemon (HTTP only, no event publishing).
    ///
    /// Retries briefly: a user's cancel request waits on this, as does the stall sweep once per
    /// stalled session, and neither should sit through the standard ladder.
    ///
    /// If `api_key` is `None`, the request is sent without authentication.
    /// This is used for legacy daemons (< v0.14.0) that don't require auth.
    pub async fn send_discovery_cancellation_to_daemon(
        &self,
        daemon: &Daemon,
        api_key: Option<&str>,
        session_id: Uuid,
    ) -> Result<(), Error> {
        let _: Option<serde_json::Value> = self
            .post_to_daemon(
                daemon,
                api_key,
                "/api/discovery/cancel",
                &session_id,
                RetryPolicy::Brief,
            )
            .await?;

        Ok(())
    }

    /// Send first contact request to ServerPoll daemon.
    /// This assigns the daemon its server-side ID and returns the daemon's status.
    pub(crate) async fn send_first_contact(
        &self,
        daemon: &Daemon,
        api_key: &str,
    ) -> Result<DaemonStatus> {
        let policy = DaemonVersionPolicy::default();
        // Populate deprecation/sunset warnings for this daemon's version instead
        // of sending an empty list — ServerPoll daemons previously never received
        // any sunset warning on first contact.
        let deprecation_warnings = policy.evaluate(daemon.base.version.as_ref()).warnings;
        let server_capabilities = ServerCapabilities::from_policy(&policy, deprecation_warnings);

        let request = FirstContactRequest {
            daemon_id: daemon.id,
            site_id: Some(daemon.base.site_id),
            name: Some(daemon.base.name.clone()),
            server_capabilities,
        };

        self.post_to_daemon(
            daemon,
            Some(api_key),
            "/api/first-contact",
            &request,
            RetryPolicy::Standard,
        )
        .await?
        .ok_or_else(|| anyhow::anyhow!("First contact response missing daemon status"))
    }

    /// Initialize a local daemon (for integrated daemon setup).
    ///
    /// The daemon's version is unknown until it registers, so the body always takes the
    /// network-era names: an older daemon requires `network_id`, and a newer one accepts it as an
    /// alias of `site_id`.
    pub async fn initialize_local_daemon(
        &self,
        daemon_url: String,
        site_id: Uuid,
        api_key: String,
    ) -> Result<(), Error> {
        let mut body = serde_json::to_value(InitializeDaemonRequest { site_id, api_key })?;
        crate::server::shared::legacy::rewrite_for_network_wire(&mut body);
        match self
            .client
            .post(format!("{}/api/initialize", daemon_url))
            .json(&body)
            .send()
            .await
        {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    tracing::info!("Successfully initialized daemon");
                } else {
                    let body = resp
                        .text()
                        .await
                        .unwrap_or_else(|_| "Could not read body".to_string());
                    tracing::warn!(status = %status, body = %body, "Daemon returned error");
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "Failed to reach daemon");
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http_err(status: reqwest::StatusCode) -> anyhow::Error {
        DaemonHttpError {
            op: "GET /api/status".to_string(),
            status,
        }
        .into()
    }

    #[test]
    fn does_not_retry_4xx_daemon_responses() {
        // A 401 (key mismatch) or any 4xx is definitive — retrying can't fix it.
        assert!(!should_retry_daemon_http_error(&http_err(
            reqwest::StatusCode::UNAUTHORIZED
        )));
        assert!(!should_retry_daemon_http_error(&http_err(
            reqwest::StatusCode::FORBIDDEN
        )));
        assert!(!should_retry_daemon_http_error(&http_err(
            reqwest::StatusCode::NOT_FOUND
        )));
    }

    #[test]
    fn retries_transport_and_5xx_errors() {
        // Transport errors carry no DaemonHttpError → retry.
        assert!(should_retry_daemon_http_error(&anyhow::anyhow!(
            "connection refused"
        )));
        // 5xx is transient (server briefly down) → retry.
        assert!(should_retry_daemon_http_error(&http_err(
            reqwest::StatusCode::BAD_GATEWAY
        )));
    }
}
