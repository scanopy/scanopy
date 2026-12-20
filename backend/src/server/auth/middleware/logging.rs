use axum::{
    extract::{FromRequestParts, MatchedPath, Request, State},
    http::Method,
    middleware::Next,
    response::Response,
};
use axum_client_ip::ClientIp;
use reqwest::header;
use std::{borrow::Cow, sync::Arc, time::Instant};

use crate::server::{
    auth::middleware::{
        auth::AuthenticatedEntity,
        permissions::{ExternalServiceType, Grafana, Prometheus},
    },
    config::AppState,
    metrics::{DaemonVersionLabel, MetricLabel},
    shared::types::api::LatencyExempt,
};

/// The caller label for HTTP metrics. An external service names itself in the
/// `X-Service-Name` header, so only the services the server knows keep their
/// name; anything else is `external_service:other`.
fn metric_entity_type(entity: Option<&AuthenticatedEntity>) -> &'static str {
    match entity {
        None | Some(AuthenticatedEntity::Anonymous) => "anonymous",
        Some(AuthenticatedEntity::ExternalService { name }) => {
            if Prometheus::required_name() == Some(name.as_str()) {
                "external_service:prometheus"
            } else if Grafana::required_name() == Some(name.as_str()) {
                "external_service:grafana"
            } else {
                "external_service:other"
            }
        }
        Some(AuthenticatedEntity::User { .. }) => "user",
        Some(AuthenticatedEntity::Daemon { .. }) => "daemon",
        Some(AuthenticatedEntity::ApiKey { .. }) => "api_key",
        Some(AuthenticatedEntity::System) => "system",
    }
}

/// The method label: the standard methods by name, anything else `other`, so a client cannot
/// mint values.
fn metric_method(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::HEAD => "HEAD",
        Method::OPTIONS => "OPTIONS",
        _ => "other",
    }
}

/// The route label: the matched route template, never the request path, which carries ids and
/// query values. Built only in this module, from axum's `MatchedPath`.
struct RouteTemplate(String);

impl MetricLabel for RouteTemplate {
    fn label_value(&self) -> Cow<'static, str> {
        Cow::Owned(self.0.clone())
    }
}

/// The daemon version label: the client-supplied `X-Daemon-Version` reduced to
/// `major.minor`, so it takes one value per release line. A missing or
/// unparseable header is `none`; a version newer than this server is `unknown`,
/// which stops a spoofed header from minting new values.
fn daemon_version_label(raw: Option<&str>) -> DaemonVersionLabel {
    let version = raw.and_then(|v| semver::Version::parse(v).ok());
    DaemonVersionLabel::release_line(version.as_ref())
}

/// Holds one `http_requests_in_flight` increment and gives it back on drop, so a
/// request whose future is dropped (client disconnect) or panics still
/// decrements the gauge.
struct InFlightGuard {
    entity_type: &'static str,
    method: &'static str,
}

impl InFlightGuard {
    fn new(entity_type: &'static str, method: &'static str) -> Self {
        let guard = Self {
            entity_type,
            method,
        };
        guard.gauge().increment(1.0);
        guard
    }

    fn gauge(&self) -> metrics::Gauge {
        crate::server::metrics::gauge(
            "http_requests_in_flight",
            &[("entity_type", &self.entity_type), ("method", &self.method)],
        )
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.gauge().decrement(1.0);
    }
}

/// Whether a response's time goes into `http_request_duration_seconds`. An SSE stream's
/// handler returns once the stream opens, so its time is the handshake, not a wait anyone sees;
/// a [`LatencyExempt`] route waits on purpose.
fn records_latency(response: &Response) -> bool {
    let is_event_stream = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"));
    !is_event_stream && response.extensions().get::<LatencyExempt>().is_none()
}

/// Normalizes a path for metrics labels to prevent high cardinality.
fn normalize_path_for_metrics(path: &str) -> String {
    // SvelteKit immutable assets (cache-busted hashes)
    if path.starts_with("/_app/immutable/") {
        return "static_immutable".to_string();
    }

    // Use mime_guess to detect static files by extension
    // This covers ~800 file extensions without manual maintenance
    if mime_guess::from_path(path).first().is_some() {
        return "static_file".to_string();
    }

    path.to_string()
}

pub async fn request_logging_middleware(
    State(state): State<Arc<AppState>>,
    ClientIp(ip): ClientIp,
    request: Request,
    next: Next,
) -> Response {
    let start = Instant::now();

    // Extract info before consuming request
    let method = request.method().clone();
    let uri = request.uri().clone();
    let path = request
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str().to_owned())
        .unwrap_or_else(|| uri.path().to_owned());
    let normalized_path = request
        .extensions()
        .get::<MatchedPath>()
        .map(|p| RouteTemplate(normalize_path_for_metrics(p.as_str())))
        .unwrap_or_else(|| RouteTemplate("unmatched".to_string()));

    // Extract auth info
    let (mut parts, body) = request.into_parts();
    let entity = AuthenticatedEntity::from_request_parts(&mut parts, &state)
        .await
        .ok();

    let entity_type_str = metric_entity_type(entity.as_ref());
    let (entity_type, entity_id, daemon_version_raw) = entity
        .map(|e| {
            (
                e.entity_name(),
                e.entity_id(),
                e.daemon_version().map(|v| v.to_string()),
            )
        })
        .unwrap_or(("anonymous".to_string(), None, None));

    // Lets us see the installed base's version distribution from live traffic,
    // not just the DB.
    let daemon_version_label = daemon_version_label(daemon_version_raw.as_deref());

    // Capture request size (approximate from Content-Length header)
    let request_size = parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);

    let request = Request::from_parts(parts, body);

    // Process request
    let in_flight = InFlightGuard::new(entity_type_str, metric_method(&method));
    let (response, db_totals) = crate::server::metrics::db::measure(next.run(request)).await;
    drop(in_flight);

    // Capture response info
    let duration = start.elapsed();
    let status_code = response.status();
    let status = status_code.as_u16();

    // Application error code, if the response came from a coded `ApiError`.
    // Bounded snake_case value (or "none"); see `MetricErrorCode`.
    let error_code = response
        .extensions()
        .get::<crate::server::shared::types::api::MetricErrorCode>()
        .map(|c| c.0)
        .unwrap_or("none");

    // Capture response size (approximate from Content-Length header)
    let response_size = response
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);

    // Log the request
    tracing::debug!(
        target: "request_log",
        method = %method,
        path = %path,
        status = status,
        duration_ms = duration.as_millis() as u64,
        ip = %ip,
        entity_type = &entity_type,
        entity_id = entity_id.unwrap_or_default().to_string(),
        request_size = request_size,
        response_size = response_size,
        "request completed"
    );

    // Shared label values
    let method_str = metric_method(&method);
    let status_class = match status / 100 {
        2 => "2xx",
        3 => "3xx",
        4 => "4xx",
        5 => "5xx",
        _ => "other",
    };

    // Record metrics.
    // `status` keeps the coarse class (dashboards/alerts filter on it); `status_code`
    // (exact) and `error_code` (coded `ApiError` reason, "none" otherwise) are additive
    // for diagnosing which specific 4xx/5xx is occurring. Both are bounded.
    crate::server::metrics::counter(
        "http_requests_total",
        &[
            ("method", &method_str),
            ("path", &normalized_path),
            ("status", &status_class),
            ("status_code", &status_code),
            ("error_code", &error_code),
            ("entity_type", &entity_type_str),
            ("daemon_version", &daemon_version_label),
        ],
    )
    .increment(1);

    if records_latency(&response) {
        // No `entity_type`: it multiplies the series, and `http_requests_total` carries it.
        crate::server::metrics::histogram(
            "http_request_duration_seconds",
            &[("method", &method_str), ("path", &normalized_path)],
        )
        .record(duration.as_secs_f64());
        crate::server::metrics::db::record_request(&normalized_path, duration, db_totals);
    }

    // Track request/response sizes
    if request_size > 0 {
        crate::server::metrics::histogram(
            "http_request_size_bytes",
            &[("entity_type", &entity_type_str), ("method", &method_str)],
        )
        .record(request_size as f64);
    }

    if response_size > 0 {
        crate::server::metrics::histogram(
            "http_response_size_bytes",
            &[("entity_type", &entity_type_str), ("status", &status_class)],
        )
        .record(response_size as f64);
    }

    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_service_label_is_bounded_to_known_services() {
        let service = |name: &str| AuthenticatedEntity::ExternalService {
            name: name.to_string(),
        };
        assert_eq!(
            metric_entity_type(Some(&service("prometheus"))),
            "external_service:prometheus"
        );
        assert_eq!(
            metric_entity_type(Some(&service("anything-a-caller-sends"))),
            "external_service:other"
        );
    }

    #[test]
    fn daemon_version_label_rejects_versions_newer_than_the_server() {
        let server = semver::Version::parse(crate::server::openapi::SERVER_VERSION).unwrap();
        let current = format!("{}.{}.0", server.major, server.minor);
        assert_eq!(
            daemon_version_label(Some(&current)).label_value(),
            format!("{}.{}", server.major, server.minor)
        );
        assert_eq!(
            daemon_version_label(Some(&format!("{}.{}.0", server.major, server.minor + 1)))
                .label_value(),
            "unknown"
        );
        assert_eq!(
            daemon_version_label(Some("999.0.0")).label_value(),
            "unknown"
        );
        assert_eq!(
            daemon_version_label(Some("not-a-version")).label_value(),
            "none"
        );
    }

    /// A request future dropped mid-flight (client disconnect) must not leave the gauge raised.
    #[test]
    fn in_flight_gauge_returns_to_zero_when_the_request_is_dropped() {
        let recorder = crate::server::metrics::prometheus_builder().build_recorder();
        let handle = recorder.handle();
        metrics::with_local_recorder(&recorder, || {
            let future = async {
                let _guard = InFlightGuard::new("user", "GET");
                std::future::pending::<()>().await;
            };
            let mut future = Box::pin(future);
            let waker = std::task::Waker::noop();
            let _ = future
                .as_mut()
                .poll(&mut std::task::Context::from_waker(waker));
            drop(future);
        });
        assert!(
            handle
                .render()
                .contains(r#"http_requests_in_flight{entity_type="user",method="GET"} 0"#),
            "{}",
            handle.render()
        );
    }

    #[test]
    fn streams_and_deliberate_waits_stay_out_of_request_latency() {
        use axum::response::{
            IntoResponse,
            sse::{Event, Sse},
        };
        let stream = Sse::new(futures::stream::empty::<
            Result<Event, std::convert::Infallible>,
        >())
        .into_response();
        assert!(!records_latency(&stream));

        let mut probe = axum::Json("reachable").into_response();
        probe.extensions_mut().insert(LatencyExempt);
        assert!(!records_latency(&probe));

        assert!(records_latency(&axum::Json("hosts").into_response()));
    }

    #[test]
    fn test_normalize_path_sveltekit_immutable() {
        // SvelteKit immutable assets with cache-busted hashes
        assert_eq!(
            normalize_path_for_metrics("/_app/immutable/chunks/Bl4lrTMV.js"),
            "static_immutable"
        );
        assert_eq!(
            normalize_path_for_metrics("/_app/immutable/nodes/0.Dv1n4FpZ.js"),
            "static_immutable"
        );
        assert_eq!(
            normalize_path_for_metrics("/_app/immutable/assets/app.Cx2a3bYz.css"),
            "static_immutable"
        );
    }

    #[test]
    fn test_normalize_path_static_files() {
        // Common static file extensions
        assert_eq!(normalize_path_for_metrics("/favicon.ico"), "static_file");
        assert_eq!(normalize_path_for_metrics("/logo.png"), "static_file");
        assert_eq!(normalize_path_for_metrics("/styles.css"), "static_file");
        assert_eq!(normalize_path_for_metrics("/bundle.js"), "static_file");
        assert_eq!(normalize_path_for_metrics("/font.woff2"), "static_file");
        assert_eq!(normalize_path_for_metrics("/data.json"), "static_file");
    }

    #[test]
    fn test_normalize_path_api_routes_unchanged() {
        // API routes should pass through unchanged
        assert_eq!(normalize_path_for_metrics("/api/hosts"), "/api/hosts");
        assert_eq!(
            normalize_path_for_metrics("/api/hosts/:id"),
            "/api/hosts/:id"
        );
        assert_eq!(
            normalize_path_for_metrics("/api/sites/:site_id/hosts"),
            "/api/sites/:site_id/hosts"
        );
        assert_eq!(normalize_path_for_metrics("/api/metrics"), "/api/metrics");
    }

    #[test]
    fn test_normalize_path_html_routes_unchanged() {
        // HTML page routes (no extension) should pass through unchanged
        assert_eq!(normalize_path_for_metrics("/"), "/");
        assert_eq!(normalize_path_for_metrics("/login"), "/login");
        assert_eq!(normalize_path_for_metrics("/dashboard"), "/dashboard");
        assert_eq!(
            normalize_path_for_metrics("/sites/:id/hosts"),
            "/sites/:id/hosts"
        );
    }
}
