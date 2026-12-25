//! Testing whether the server reaches a ServerPoll daemon's address, and naming what is wrong.

use std::sync::Arc;

use axum::extract::State;
use axum::response::{IntoResponse, Json};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::server::auth::middleware::permissions::{Authorized, Can, Write};
use crate::server::config::AppState;
use crate::server::daemons::r#impl::api::{
    DaemonReachProblem, ReachabilityTarget, TestReachabilityRequest, TestReachabilityResponse,
};
use crate::server::daemons::r#impl::base::{Daemon, HttpsPeer};
use crate::server::daemons::ssrf::{DaemonUrlPolicy, may_connect, resolve_daemon_url};
use crate::server::openapi::tags as api_tags;
use crate::server::shared::handlers::traits::load_accessible;
use crate::server::shared::outbound;
use crate::server::shared::storage::traits::Entity;
use crate::server::shared::trusted_ca::TrustedCaBundle;
use crate::server::shared::types::api::{
    ApiError, ApiErrorResponse, ApiJson, ApiResponse, ApiResult,
};
use crate::server::shared::types::metadata::TypeMetadataProvider;

pub fn create_router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new().routes(routes!(test_reachability))
}

/// Test reachability of a daemon URL
///
/// Performs a TCP connection test and optionally an HTTP health check
/// to verify that a daemon URL is reachable from the server. With `daemon_id` it tests that daemon's
/// stored address, and checks its certificate the way the server's polls do.
#[utoipa::path(
    post,
    path = "/test-reachability",
    tags = [Daemon::ENTITY_NAME_PLURAL, api_tags::INTERNAL],
    operation_id = "test_daemon_reachability",
    summary = "Test reachability of a daemon URL",
    request_body = TestReachabilityRequest,
    responses(
        (status = 200, description = "Reachability test result", body = ApiResponse<TestReachabilityResponse>),
        (status = 400, description = "Invalid URL", body = ApiErrorResponse),
    ),
    security(("user_api_key" = []), ("session" = []))
)]
async fn test_reachability(
    State(state): State<Arc<AppState>>,
    auth: Authorized<Can<Daemon, Write>>,
    ApiJson(request): ApiJson<TestReachabilityRequest>,
) -> axum::response::Response {
    // Resolving, connecting to and health-checking a user-chosen address takes up to its
    // timeouts by design, so it stays out of the server's latency histogram.
    let mut response = check_reachability(&state, &auth, request)
        .await
        .into_response();
    response
        .extensions_mut()
        .insert(crate::server::shared::types::api::LatencyExempt);
    response
}

async fn check_reachability(
    state: &AppState,
    auth: &Authorized<Can<Daemon, Write>>,
    request: TestReachabilityRequest,
) -> ApiResult<Json<ApiResponse<TestReachabilityResponse>>> {
    let service = &state.services.daemon_service;
    let should_check_health = request.check_health;
    let target = request.target().ok_or_else(|| {
        ApiError::bad_request("Send either daemon_id, or url with an optional behind_proxy")
    })?;
    let (daemon, url, peer) = match target {
        ReachabilityTarget::Stored(id) => {
            let daemon = load_accessible::<Daemon>(state, auth, &id).await?;
            let (url, peer) = (daemon.base.url.clone(), daemon.https_peer());
            (Some(daemon), url, peer)
        }
        ReachabilityTarget::Address { url, behind_proxy } => {
            (None, url, behind_proxy.then_some(HttpsPeer::Proxy))
        }
    };

    // Parse the URL
    let parsed = url::Url::parse(&url).map_err(|_| ApiError::bad_request("Invalid URL format"))?;

    let host = parsed
        .host_str()
        .ok_or_else(|| ApiError::bad_request("URL must contain a host"))?;

    // A name that doesn't resolve is a reachability answer, not a bad request: it's what the
    // wizard shows.
    let addrs = resolve_daemon_url(&parsed).await?;
    if addrs.is_empty() {
        return Ok(Json(ApiResponse::success(unreachable(
            DaemonReachProblem::Dns,
            format!("Could not resolve host: {host}"),
        ))));
    }

    // SSRF protection: reject private IPs in cloud mode only.
    // Self-hosted deployments (Commercial/Community) need to reach LAN daemons.
    if !may_connect(&addrs, DaemonUrlPolicy::from_config(&state.config)) {
        return Err(ApiError::bad_request(
            "Cannot test reachability to private/loopback addresses",
        ));
    }

    let port = addrs[0].port();
    if let Err((problem, message)) =
        dial(&addrs, host, port, std::time::Duration::from_secs(5)).await
    {
        return Ok(Json(ApiResponse::success(unreachable(problem, message))));
    }

    // Optional health check. A proxy answers over HTTPS before the daemon behind it runs, so that much
    // is always checked.
    let health = if should_check_health || peer == Some(HttpsPeer::Proxy) {
        let health_url = format!("{}/api/health", url.trim_end_matches('/'));
        let pinned = match &daemon {
            Some(daemon) => service.pinned_tls(daemon, None).await?,
            None => None,
        };
        let tls = pinned.unwrap_or_else(|| {
            TrustedCaBundle::daemon_client_config(state.services.trusted_ca.as_deref())
        });
        // Pin the request to the already-validated resolved address so reqwest
        // does not independently re-resolve the hostname — this closes the
        // DNS-rebinding TOCTOU where a name resolves to a public IP during the
        // SSRF check above and to an internal IP for this request.
        let client = outbound::local_client()
            .timeout(std::time::Duration::from_secs(5))
            // Covers the TLS handshake, so a proxy that never finishes one is told apart from a
            // daemon behind it that doesn't answer.
            .connect_timeout(std::time::Duration::from_secs(4))
            .redirect(reqwest::redirect::Policy::none())
            .resolve(host, addrs[0])
            .use_preconfigured_tls(tls)
            .build()
            .map_err(|e| ApiError::internal_error(&e.to_string()))?;

        match check_health(&client, &health_url, port, peer).await {
            Ok(healthy) => should_check_health.then_some(healthy),
            Err(HealthError { is_connected, .. }) if is_connected && !should_check_health => None,
            Err(HealthError {
                problem, message, ..
            }) => {
                return Ok(Json(ApiResponse::success(unreachable(problem, message))));
            }
        }
    } else {
        None
    };

    Ok(Json(ApiResponse::success(TestReachabilityResponse {
        reachable: true,
        error: None,
        health,
        problem: (health == Some(false)).then_some(DaemonReachProblem::NotScanopy),
    })))
}

fn unreachable(problem: DaemonReachProblem, message: String) -> TestReachabilityResponse {
    TestReachabilityResponse {
        reachable: false,
        error: Some(message),
        health: None,
        problem: Some(problem),
    }
}

/// Why the health check got no answer.
#[derive(Debug)]
struct HealthError {
    problem: DaemonReachProblem,
    message: String,
    /// Whether the connection was up, with any certificate checked, before it failed.
    is_connected: bool,
}

/// Asks the daemon's health endpoint whether a Scanopy daemon answers. A connection that opens and
/// then gets no answer is a port forward or proxy in front of a host that drops the traffic (Docker's
/// published ports accept every connection), so it counts as no answer, not as another service.
/// `peer` is who answers at an `https://` address, which gives a failed handshake a name of its own.
async fn check_health(
    client: &reqwest::Client,
    url: &str,
    port: u16,
    peer: Option<HttpsPeer>,
) -> Result<bool, HealthError> {
    let error = match client.get(url).send().await {
        Ok(response) => return Ok(response.status().is_success()),
        Err(error) => error,
    };
    let is_connected = !error.is_connect();
    let named = match peer.and_then(|peer| peer.problem(&error)) {
        // The port was open a moment ago, so what failed is the proxy's HTTPS.
        None if !is_connected && peer == Some(HttpsPeer::Proxy) => {
            Some(DaemonReachProblem::ProxyHandshakeFailed)
        }
        named => named,
    };
    let (problem, message) = if let Some(problem) = named {
        (problem, problem.name().to_string())
    } else if error.is_timeout() {
        (
            DaemonReachProblem::TimedOut,
            format!(
                "The connection to port {port} opened, but nothing answered. A firewall behind a port forward or proxy drops the traffic."
            ),
        )
    } else if !is_connected {
        // A failed handshake (TLS against a plain HTTP port, say) is something else answering.
        return Ok(false);
    } else {
        // The connection opened and closed with no reply: a port forward or proxy accepted it,
        // and nothing listens behind it (Docker Desktop's published ports do this).
        (
            DaemonReachProblem::Refused,
            format!(
                "The connection to port {port} opened, then closed with no answer. A port forward or proxy accepts the connection, and nothing listens behind it."
            ),
        )
    };
    Err(HealthError {
        problem,
        message,
        is_connected,
    })
}

/// Opens a TCP connection to the daemon's address, the way the server's poll does, and names why
/// it failed.
async fn dial(
    addrs: &[std::net::SocketAddr],
    host: &str,
    port: u16,
    timeout: std::time::Duration,
) -> Result<(), (DaemonReachProblem, String)> {
    // The server testing a daemon URL, not a probe.
    #[allow(clippy::disallowed_methods)]
    let result = tokio::time::timeout(timeout, tokio::net::TcpStream::connect(addrs)).await;
    let error = match result {
        Ok(Ok(_stream)) => return Ok(()),
        Ok(Err(e)) => e,
        Err(_) => {
            return Err((
                DaemonReachProblem::TimedOut,
                format!(
                    "Connection timed out after {} seconds — could not reach {host}:{port}",
                    timeout.as_secs()
                ),
            ));
        }
    };
    Err(match error.kind() {
        std::io::ErrorKind::ConnectionRefused => (
            DaemonReachProblem::Refused,
            format!("Connection refused — no service is listening on port {port} at {host}"),
        ),
        std::io::ErrorKind::TimedOut => (
            DaemonReachProblem::TimedOut,
            format!(
                "Connection timed out — {host}:{port} may be unreachable or a firewall is blocking the port"
            ),
        ),
        std::io::ErrorKind::AddrNotAvailable
        | std::io::ErrorKind::HostUnreachable
        | std::io::ErrorKind::NetworkUnreachable => (
            DaemonReachProblem::AddressUnavailable,
            format!("Address not available — {host}"),
        ),
        _ => (
            DaemonReachProblem::Other,
            format!("Connection failed: {error}"),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that answers with nothing on the port is refused, not timed out: the fix is to wait
    /// for the install, not to open a firewall.
    #[tokio::test]
    async fn a_closed_port_is_refused() {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = closed.local_addr().unwrap();
        drop(closed);
        let refused = dial(
            &[addr],
            "127.0.0.1",
            addr.port(),
            std::time::Duration::from_secs(2),
        )
        .await;
        assert_eq!(refused.unwrap_err().0, DaemonReachProblem::Refused);
    }

    /// A port forward in front of a host that drops the traffic accepts the connection and never
    /// answers. That is no answer, not another service on the port.
    #[tokio::test]
    async fn a_connection_that_never_answers_is_timed_out_not_another_service() {
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = silent.local_addr().unwrap().port();
        let _held = tokio::spawn(async move {
            let mut open = Vec::new();
            while let Ok((stream, _)) = silent.accept().await {
                open.push(stream);
            }
        });
        let client = crate::server::shared::outbound::local_client()
            .timeout(std::time::Duration::from_millis(500))
            .build()
            .unwrap();
        let url = format!("http://127.0.0.1:{port}/api/health");
        let answer = check_health(&client, &url, port, None).await;
        assert_eq!(answer.unwrap_err().problem, DaemonReachProblem::TimedOut);
    }

    /// A port forward with nothing behind it accepts the connection and closes it unanswered:
    /// nothing listens, so it isn't another service.
    #[tokio::test]
    async fn a_connection_closed_with_no_answer_is_nothing_listening() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                drop(stream);
            }
        });
        let client = crate::server::shared::outbound::local_client()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap();
        let url = format!("http://127.0.0.1:{port}/api/health");
        let answer = check_health(&client, &url, port, None).await;
        assert_eq!(answer.unwrap_err().problem, DaemonReachProblem::Refused);
    }

    /// A service that answers with something other than a daemon's health check is another
    /// service on the port.
    #[tokio::test]
    async fn an_answer_that_is_not_a_daemon_is_another_service() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0u8; 1024];
                let _ = stream.read(&mut request).await;
                let _ = stream
                    .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n")
                    .await;
            }
        });
        let client = crate::server::shared::outbound::local_client()
            .timeout(std::time::Duration::from_secs(2))
            .build()
            .unwrap();
        let url = format!("http://127.0.0.1:{port}/api/health");
        assert!(!check_health(&client, &url, port, None).await.unwrap());
    }

    /// The certificate is for `localhost`, signed by CA A.
    #[tokio::test]
    async fn a_proxys_certificate_problem_is_named() {
        use crate::server::shared::trusted_ca::test_support::{CA_A, serve_test_tls};
        use std::time::Duration;

        #[derive(Debug)]
        struct FarFuture;
        impl rustls::time_provider::TimeProvider for FarFuture {
            fn current_time(&self) -> Option<rustls::pki_types::UnixTime> {
                Some(rustls::pki_types::UnixTime::since_unix_epoch(
                    Duration::from_secs(400 * 366 * 24 * 60 * 60),
                ))
            }
        }

        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), CA_A).unwrap();
        let ca = TrustedCaBundle::load(file.path()).unwrap();
        let trusting = TrustedCaBundle::daemon_client_config(Some(&ca));
        let mut later = trusting.clone();
        later.time_provider = std::sync::Arc::new(FarFuture);
        let port = serve_test_tls().await;

        for (host, tls, expected) in [
            ("localhost", trusting.clone(), Ok(true)),
            (
                "localhost",
                TrustedCaBundle::daemon_client_config(None),
                Err(DaemonReachProblem::ProxyCertificateUntrusted),
            ),
            (
                "daemon.example.com",
                trusting,
                Err(DaemonReachProblem::ProxyCertificateOtherName),
            ),
            (
                "localhost",
                later,
                Err(DaemonReachProblem::ProxyCertificateNotCurrent),
            ),
        ] {
            let client = crate::server::shared::outbound::local_client()
                .resolve(host, std::net::SocketAddr::from(([127, 0, 0, 1], port)))
                .use_preconfigured_tls(tls)
                .build()
                .unwrap();
            let url = format!("https://{host}:{port}/api/health");
            let answer = check_health(&client, &url, port, Some(HttpsPeer::Proxy)).await;
            assert_eq!(answer.map_err(|error| error.problem), expected, "{host}");
        }
    }

    /// Every way a proxy's HTTPS can fail before its certificate is checked has a name, so none
    /// passes as reachable.
    #[tokio::test]
    async fn a_proxy_whose_https_fails_is_named() {
        use tokio::io::AsyncWriteExt;
        // What the port sends back, or None to keep the connection open and send nothing.
        let handshake_failure: &[u8] = &[21, 3, 3, 0, 2, 2, 40];
        for (sent, expected) in [
            (
                Some(&b"HTTP/1.1 400 Bad Request\r\n\r\n"[..]),
                DaemonReachProblem::ProxyNoHttps,
            ),
            (
                Some(handshake_failure),
                DaemonReachProblem::ProxyHandshakeFailed,
            ),
            (Some(&[][..]), DaemonReachProblem::ProxyHandshakeFailed),
            (None, DaemonReachProblem::ProxyHandshakeFailed),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                match sent {
                    Some(bytes) => stream.write_all(bytes).await.unwrap(),
                    None => std::future::pending().await,
                }
            });
            let client = crate::server::shared::outbound::local_client()
                .use_preconfigured_tls(TrustedCaBundle::daemon_client_config(None))
                .connect_timeout(std::time::Duration::from_millis(500))
                .build()
                .unwrap();
            let url = format!("https://127.0.0.1:{port}/api/health");
            let answer = check_health(&client, &url, port, Some(HttpsPeer::Proxy)).await;
            let error = answer.unwrap_err();
            assert_eq!(error.problem, expected, "{sent:?}");
            assert!(!error.is_connected, "{sent:?}");
        }
    }
}
