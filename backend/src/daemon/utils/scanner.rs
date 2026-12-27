use crate::daemon::discovery::service::warnings::AttemptOutcome;
use crate::daemon::discovery::types::base::DiscoveryCriticalError;
use crate::daemon::discovery::types::warnings::DiscoveryWarning;
use crate::server::services::r#impl::base::Service;
use crate::server::services::r#impl::endpoints::{Endpoint, EndpointResponse};
use anyhow::anyhow;
use anyhow::{Error, Result};
use futures::stream::FuturesUnordered;
use futures::stream::StreamExt;
use snmp2::Oid;
use std::collections::HashMap;
#[cfg(any(unix, test))]
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::{net::TcpStream, time::timeout};
use tokio_util::sync::CancellationToken;

use crate::server::credentials::r#impl::mapping::{SnmpQueryCredential, SnmpVersion};
use crate::server::ports::r#impl::base::PortType;

pub const SCAN_TIMEOUT: Duration = Duration::from_millis(800);

/// Read response body until a deadline, returning whatever was downloaded.
/// Service identification only needs enough body to find identifying strings
/// (e.g., "portainer.io" in a 22KB page). Streaming with a deadline ensures
/// we get partial data instead of failing entirely when large responses
/// exceed the timeout.
pub async fn read_response_body_until_deadline(
    response: reqwest::Response,
    deadline: tokio::time::Instant,
) -> String {
    use futures::StreamExt;
    let mut body_bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Ok(Some(Ok(chunk))) = tokio::time::timeout_at(deadline, stream.next()).await {
        body_bytes.extend_from_slice(&chunk);
    }
    String::from_utf8_lossy(&body_bytes).to_string()
}

/// Minimum batch size floor to prevent degradation to unusably slow scanning
pub const PORT_SCAN_BATCH_MIN: usize = 16;

/// Most ports of one host scanned at once
pub const PORT_SCAN_BATCH_MAX: usize = 1000;

/// Number of consecutive successes required before attempting recovery
const RECOVERY_THRESHOLD: usize = 50;

/// Minimum time between degradation events (milliseconds) to prevent cascading
const DEGRADATION_COOLDOWN_MS: u64 = 500;

/// EMFILE error code on Unix systems (Too many open files)
#[cfg(unix)]
const EMFILE: i32 = 24;

/// Controller for dynamically adjusting scan concurrency when FD exhaustion occurs.
///
/// This provides graceful degradation: when "Too many open files" errors are detected,
/// the batch size is halved (down to a minimum floor). After sustained success,
/// batch size gradually recovers.
#[derive(Debug)]
pub struct ScanConcurrencyController {
    /// Current active batch size
    current_batch_size: AtomicUsize,
    /// Original target batch size (for recovery)
    target_batch_size: usize,
    /// Whether we're currently in degraded mode
    degraded: AtomicBool,
    /// Consecutive successful operations since last degradation
    success_streak: AtomicUsize,
    /// Timestamp of last degradation (ms since controller creation) for rate limiting
    last_degradation_ms: AtomicU64,
    /// Controller creation time for computing relative timestamps
    created_at: Instant,
    /// Times the batch size was cut after FD exhaustion, over the controller's whole life.
    reductions: AtomicUsize,
    /// The smallest batch size it was cut to. Recovery raises `current_batch_size` again and
    /// leaves this where it was.
    lowest_batch_size: AtomicUsize,
}

impl ScanConcurrencyController {
    /// Create a new controller with the given initial batch size
    pub fn new(initial_batch_size: usize) -> Arc<Self> {
        Arc::new(Self {
            current_batch_size: AtomicUsize::new(initial_batch_size),
            target_batch_size: initial_batch_size,
            degraded: AtomicBool::new(false),
            success_streak: AtomicUsize::new(0),
            last_degradation_ms: AtomicU64::new(0),
            created_at: Instant::now(),
            reductions: AtomicUsize::new(0),
            lowest_batch_size: AtomicUsize::new(initial_batch_size),
        })
    }

    /// The warning for a port scan that ran out of file descriptors at any point, or `None` for
    /// one that never did. A scan that recovered its batch size still lost the ports it was
    /// probing when it ran out.
    pub fn fd_exhaustion_warning(&self) -> Option<DiscoveryWarning> {
        let reductions = self.reductions.load(Ordering::Relaxed);
        (reductions > 0).then(|| DiscoveryWarning::PortScanDescriptorsExhausted {
            reductions: u32::try_from(reductions).unwrap_or(u32::MAX),
            lowest_batch_size: u32::try_from(self.lowest_batch_size.load(Ordering::Relaxed))
                .unwrap_or(u32::MAX),
        })
    }

    /// Get the current recommended batch size
    pub fn batch_size(&self) -> usize {
        self.current_batch_size.load(Ordering::Relaxed)
    }

    /// Check if currently operating in degraded mode
    pub fn is_degraded(&self) -> bool {
        self.degraded.load(Ordering::Relaxed)
    }

    /// Called when an FD exhaustion error (EMFILE) is detected.
    /// Halves the batch size (minimum PORT_SCAN_BATCH_MIN) and resets success streak.
    /// Uses compare-and-swap to ensure only one caller succeeds per degradation level.
    /// Rate-limited to prevent cascading degradation from concurrent errors.
    pub fn on_fd_exhaustion(&self) {
        let now_ms = self.created_at.elapsed().as_millis() as u64;
        let last_ms = self.last_degradation_ms.load(Ordering::Relaxed);

        // Rate limit: skip if we degraded very recently (concurrent errors from same spike)
        // Allow first degradation by checking if last_ms > 0 (meaning we've degraded before)
        if last_ms > 0 && now_ms.saturating_sub(last_ms) < DEGRADATION_COOLDOWN_MS {
            // Still mark as degraded and reset streak, but don't reduce further
            self.degraded.store(true, Ordering::Relaxed);
            self.success_streak.store(0, Ordering::Relaxed);
            tracing::debug!(
                "FD exhaustion skipped (rate limited), {} errors within cooldown period",
                DEGRADATION_COOLDOWN_MS
            );
            return;
        }

        // Use compare_exchange to atomically reduce - only the "winner" logs
        loop {
            let current = self.current_batch_size.load(Ordering::Relaxed);
            let new_size = (current / 2).max(PORT_SCAN_BATCH_MIN);

            // If already at floor, just ensure we're marked as degraded
            if current == new_size && current == PORT_SCAN_BATCH_MIN {
                self.degraded.store(true, Ordering::Relaxed);
                return;
            }

            // Try to be the one to reduce the batch size
            match self.current_batch_size.compare_exchange(
                current,
                new_size,
                Ordering::SeqCst,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    // We won the race - log and update state
                    self.degraded.store(true, Ordering::Relaxed);
                    self.success_streak.store(0, Ordering::Relaxed);
                    // Use max(1, now_ms) so we never store 0 (which means "never degraded")
                    self.last_degradation_ms
                        .store(now_ms.max(1), Ordering::Relaxed);
                    // Read back at the end of the run as `PortScanDescriptorsExhausted`.
                    self.reductions.fetch_add(1, Ordering::Relaxed);
                    self.lowest_batch_size
                        .fetch_min(new_size, Ordering::Relaxed);
                    return;
                }
                Err(_) => {
                    // Another thread already reduced it, retry with new value
                    continue;
                }
            }
        }
    }

    /// Called after a successful batch of operations.
    /// Tracks success streak and attempts gradual recovery after threshold.
    pub fn on_success(&self) {
        if !self.degraded.load(Ordering::Relaxed) {
            return;
        }

        let streak = self.success_streak.fetch_add(1, Ordering::Relaxed) + 1;

        if streak >= RECOVERY_THRESHOLD {
            let current = self.current_batch_size.load(Ordering::Relaxed);

            // Recover by 25%, but don't exceed target
            let new_size = ((current * 125) / 100).min(self.target_batch_size);

            if new_size > current {
                self.current_batch_size.store(new_size, Ordering::Relaxed);
                self.success_streak.store(0, Ordering::Relaxed);

                // Check if we've fully recovered
                if new_size >= self.target_batch_size {
                    self.degraded.store(false, Ordering::Relaxed);
                    tracing::info!(
                        previous_batch_size = current,
                        recovered_batch_size = new_size,
                        "Batch size fully recovered from FD exhaustion"
                    );
                } else {
                    tracing::info!(
                        previous_batch_size = current,
                        new_batch_size = new_size,
                        target = self.target_batch_size,
                        "Batch size partially recovering after sustained success"
                    );
                }
            }
        }
    }

    /// Check if an error indicates FD exhaustion and handle it.
    /// Returns true if this was an FD exhaustion error that was handled.
    #[cfg(unix)]
    pub fn check_and_handle_error(&self, error: &std::io::Error) -> bool {
        if error.raw_os_error() == Some(EMFILE) || error.kind() == ErrorKind::Other {
            // Also check error message for "Too many open files"
            let msg = error.to_string().to_lowercase();
            if error.raw_os_error() == Some(EMFILE) || msg.contains("too many open files") {
                self.on_fd_exhaustion();
                return true;
            }
        }
        false
    }

    #[cfg(not(unix))]
    pub fn check_and_handle_error(&self, error: &std::io::Error) -> bool {
        // On Windows, check for equivalent error
        let msg = error.to_string().to_lowercase();
        if msg.contains("too many open files") || msg.contains("no more file handles") {
            self.on_fd_exhaustion();
            return true;
        }
        false
    }
}

/// Run `scan_fn` over `items`, at most `batch_size()` at once and at most `scan_rate_pps` starts
/// per second.
///
/// Starts are spaced one by one, and what is already running makes progress in the gaps: a target
/// sees single probes at the set rate, never a whole batch in one burst. A probe that tries twice,
/// or over HTTP and HTTPS, opens a second connection of its own. Without a rate, the batch size is
/// the only limit.
///
/// # Arguments
/// * `items` - Items to scan
/// * `batch_size` - Number of concurrent operations, read again before every start so a cut after
///   FD exhaustion applies at once
/// * `scan_rate_pps` - Maximum starts per second (0 = unlimited)
/// * `cancel` - Cancellation token
/// * `scan_fn` - Async function that scans an item and returns Option<Result>
///
/// # Returns
/// Vector of successfully scanned results
pub(crate) async fn batch_scan<T, O, F, Fut>(
    items: Vec<T>,
    batch_size: impl Fn() -> usize,
    scan_rate_pps: u32,
    cancel: CancellationToken,
    scan_fn: F,
) -> Vec<O>
where
    T: Send + 'static,
    O: Send + 'static,
    F: Fn(T) -> Fut,
    Fut: std::future::Future<Output = Option<O>> + Send + 'static,
{
    let mut results = Vec::new();
    let mut items = items.into_iter().peekable();
    // No gap for a rate of 0, and none for one so high that it rounds to nothing.
    let mut pace = Duration::from_secs(1)
        .checked_div(scan_rate_pps)
        .filter(|gap| !gap.is_zero())
        .map(|gap| {
            let mut pace = tokio::time::interval(gap);
            // After a stall with every slot taken, the freed slots fill at the rate.
            pace.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            pace
        });
    let mut running: FuturesUnordered<Pin<Box<dyn Future<Output = Option<O>> + Send>>> =
        FuturesUnordered::new();

    while !cancel.is_cancelled() {
        let can_start = items.peek().is_some() && running.len() < batch_size().max(1);
        if !can_start && running.is_empty() {
            break;
        }

        tokio::select! {
            biased;
            Some(result) = running.next(), if !running.is_empty() => results.extend(result),
            _ = async {
                if let Some(pace) = pace.as_mut() {
                    pace.tick().await;
                }
            }, if can_start => {
                if let Some(item) = items.next() {
                    running.push(Box::pin(scan_fn(item)));
                }
            }
        }
    }

    results
}

/// Check if ARP scanning is available on this platform.
///
/// # Arguments
/// * `use_npcap` - (Windows only) Check for Npcap availability instead of SendARP
pub fn can_arp_scan(use_npcap: bool) -> bool {
    let available = crate::daemon::discovery::service::network::arp::is_available(use_npcap);

    // The unavailable case is reported on the run as `ArpSweepUnavailable`, which logs itself.
    if available {
        tracing::info!("ARP scanning capability confirmed. Fast host discovery enabled.");
    }

    available
}

/// What a TCP connect scan of one address learned.
pub struct TcpPortScan {
    /// Ports that accepted a connection, with whether each looked like TLS.
    pub open: Vec<(PortType, bool)>,
    /// Every port with a definite answer: open, refused, or silent after every retry. A port
    /// whose probe failed on this side (file descriptors exhausted, a critical socket error) or
    /// was never probed because the scan was cancelled is left out, since nothing was learned.
    pub covered: Vec<u16>,
}

/// One port's definite outcome.
enum TcpProbe {
    Open(PortType, bool),
    Closed(u16),
}

/// Scan TCP ports with graceful FD exhaustion handling.
///
/// When FD exhaustion is detected, the controller automatically reduces batch size
/// and logs a warning. The scan continues with reduced concurrency rather than failing.
// A connect scan of an address the daemon routes to, not an application probe.
#[allow(clippy::disallowed_methods)]
pub async fn scan_tcp_ports(
    ip: IpAddr,
    cancel: CancellationToken,
    batch_size: usize,
    scan_rate_pps: u32,
    tcp_ports_to_check: Vec<u16>,
    controller: Arc<ScanConcurrencyController>,
) -> Result<TcpPortScan, Error> {
    let ports: Vec<PortType> = tcp_ports_to_check
        .iter()
        .map(|p| PortType::new_tcp(*p))
        .collect();

    let controller_for_log = controller.clone();
    let controller_for_batch = controller.clone();

    let probes = batch_scan(
        ports.clone(),
        move || batch_size.min(controller_for_batch.batch_size()),
        scan_rate_pps,
        cancel,
        move |port| {
            let controller = controller.clone();
            async move {
                let socket = SocketAddr::new(ip, port.number());

                // Try connection with timeout, retry once on timeout for slow hosts
                let mut attempts = 0;
                let max_attempts = 2;

                loop {
                    attempts += 1;
                    let start = std::time::Instant::now();

                    match timeout(SCAN_TIMEOUT, TcpStream::connect(socket)).await {
                        Ok(Ok(stream)) => {
                            controller.on_success();

                            let connect_time = start.elapsed();

                            // Try to peek at the connection to detect immediate disconnects
                            let mut buf = [0u8; 1];
                            let peek_result =
                                timeout(Duration::from_millis(50), stream.peek(&mut buf)).await;

                            let use_https = match peek_result {
                                Ok(Ok(0)) => true,   // HTTPS (immediate close)
                                Ok(Ok(_)) => false,  // Got bytes
                                Ok(Err(_)) => false, // Peek error
                                Err(_) => false,     // No immediate response
                            };

                            tracing::debug!(
                                "Found open TCP port {}:{} (took {:?})",
                                ip,
                                port,
                                connect_time
                            );

                            drop(stream);
                            return Some(TcpProbe::Open(
                                PortType::new_tcp(port.number()),
                                use_https || port.is_https(),
                            ));
                        }
                        Ok(Err(e)) => {
                            // Check for FD exhaustion and handle gracefully
                            if controller.check_and_handle_error(&e) {
                                // FD exhaustion - continue scanning with reduced batch
                                // Return None for this port but don't fail the scan
                                return None;
                            }

                            if DiscoveryCriticalError::is_critical_error(e.to_string()) {
                                tracing::error!(
                                    "Critical error scanning {}:{}: {}",
                                    socket.ip(),
                                    port,
                                    e
                                );
                            }
                            // Refused is an answer: nothing listens there. Any other error says
                            // nothing about the port.
                            if e.kind() == std::io::ErrorKind::ConnectionRefused {
                                return Some(TcpProbe::Closed(port.number()));
                            }
                            return None;
                        }
                        Err(_) => {
                            let elapsed = start.elapsed();

                            if attempts < max_attempts {
                                tracing::trace!(
                                    "Port {}:{} timeout attempt {}/{} (took {:?}), retrying...",
                                    ip,
                                    port,
                                    attempts,
                                    max_attempts,
                                    elapsed
                                );
                                tokio::time::sleep(Duration::from_millis(100)).await;
                                continue;
                            } else {
                                tracing::trace!(
                                    "Port {}:{} timeout after {} attempts",
                                    ip,
                                    port,
                                    attempts
                                );
                                return Some(TcpProbe::Closed(port.number()));
                            }
                        }
                    }
                }
            }
        },
    )
    .await;

    let mut scan = TcpPortScan {
        open: Vec::new(),
        covered: Vec::with_capacity(probes.len()),
    };
    for probe in probes {
        match probe {
            TcpProbe::Open(port, https) => {
                scan.covered.push(port.number());
                scan.open.push((port, https));
            }
            TcpProbe::Closed(number) => scan.covered.push(number),
        }
    }

    tracing::trace!(
        ip = %ip,
        ports_scanned = %ports.len(),
        responses = %scan.open.len(),
        covered = %scan.covered.len(),
        batch_size = batch_size.min(controller_for_log.batch_size()),
        degraded = controller_for_log.is_degraded(),
        "TCP ports scanned"
    );

    Ok(scan)
}

/// Requests `endpoint` at each of `urls` in order and returns the first response.
///
/// A `400 Bad Request` is held back while another URL remains. TLS listeners (cockpit-tls,
/// nginx, Go's net/http) answer a plain-HTTP request with 400, and the TCP peek in
/// `scan_tcp_ports` does not reliably flag those ports as HTTPS, so the HTTP attempt can come
/// first and reach nothing of the application. The next URL's response wins whatever its
/// status; if it gets none, the 400 is returned.
pub(crate) async fn fetch_endpoint(
    client: &reqwest::Client,
    endpoint: Endpoint,
    urls: Vec<String>,
) -> Option<EndpointResponse> {
    let mut bad_request = None;
    let attempts = urls.len();
    for (attempt, url) in urls.into_iter().enumerate() {
        tracing::trace!("Trying endpoint: {}", url);

        // Timeout covers TCP connect + TLS handshake + response headers.
        // Body streaming has its own deadline via read_response_body_until_deadline.
        // Without this, non-HTTP services (e.g. Chromecast port 8009) that accept
        // TCP but never send HTTP headers would block .send() indefinitely.
        match timeout(SCAN_TIMEOUT, client.get(&url).send()).await {
            Ok(Ok(response)) => {
                let status = response.status().as_u16();

                let headers = response
                    .headers()
                    .iter()
                    .filter_map(|(name, value)| {
                        // Convert HeaderValue to string
                        value.to_str().ok().map(|v| {
                            (
                                name.as_str().to_lowercase(), // Normalize to lowercase
                                v.to_string(),
                            )
                        })
                    })
                    .collect();
                let set_cookies = response
                    .headers()
                    .get_all(reqwest::header::SET_COOKIE)
                    .iter()
                    .filter_map(|value| value.to_str().ok().map(str::to_string))
                    .collect();

                let deadline = tokio::time::Instant::now() + SCAN_TIMEOUT;
                let body = read_response_body_until_deadline(response, deadline).await;
                tracing::debug!(
                    "Endpoint {} returned {} (length: {})",
                    url,
                    status,
                    body.len()
                );
                let response = EndpointResponse {
                    endpoint: endpoint.clone(),
                    headers,
                    body,
                    status,
                    over_tls: url.starts_with("https://"),
                    set_cookies,
                };
                if status == reqwest::StatusCode::BAD_REQUEST.as_u16()
                    && bad_request.is_none()
                    && attempt + 1 < attempts
                {
                    bad_request = Some(response);
                    continue;
                }
                return Some(response);
            }
            Ok(Err(e)) => {
                tracing::trace!("Endpoint {} failed: {}", url, e);
                if DiscoveryCriticalError::is_critical_error(e.to_string()) {
                    tracing::error!("Critical error scanning endpoint {}: {}", url, e);
                }
                continue;
            }
            Err(_) => {
                tracing::trace!("Endpoint {} timed out waiting for response headers", url);
                continue;
            }
        }
    }

    bad_request
}

#[expect(
    clippy::too_many_arguments,
    reason = "each is a separate setting of one call, and its two callers take them from different places"
)]
pub async fn scan_endpoints(
    ip: IpAddr,
    cancel: CancellationToken,
    filter_ports: Option<Vec<PortType>>,
    use_https_ports: Option<HashMap<u16, bool>>,
    batch_size: usize,
    scan_rate_pps: u32,
    probe_raw_socket_ports: bool,
    accept_invalid_certs: bool,
) -> Result<Vec<EndpointResponse>, Error> {
    use std::collections::HashMap;

    let client = crate::server::shared::outbound::local_client()
        .connect_timeout(SCAN_TIMEOUT)
        .danger_accept_invalid_certs(accept_invalid_certs)
        .build()
        .map_err(|e| anyhow!("Could not build client {}", e))?;

    let all_endpoints: Vec<Endpoint> = Service::all_discovery_endpoints()
        .into_iter()
        .filter_map(|e| {
            if !probe_raw_socket_ports && e.port_type.is_raw_socket() {
                return None;
            }
            if let Some(filter_ports) = &filter_ports {
                if filter_ports.contains(&e.port_type) {
                    return Some(e);
                }
                None
            } else {
                Some(e)
            }
        })
        .collect();

    // Group endpoints by (port, path) to avoid duplicate requests
    let mut unique_endpoints: HashMap<(u16, String), Endpoint> = HashMap::new();
    for endpoint in all_endpoints {
        let key = (endpoint.port_type.number(), endpoint.path.clone());
        unique_endpoints.entry(key).or_insert(endpoint);
    }

    let endpoints: Vec<Endpoint> = unique_endpoints.into_values().collect();
    let total_endpoints = endpoints.len();

    let endpoint_batch_size = std::cmp::min(batch_size / 2, 50);

    let use_https_ports_is_none = use_https_ports.is_none();
    let https_ports = use_https_ports.unwrap_or_default();

    let responses = batch_scan(
        endpoints,
        || endpoint_batch_size,
        scan_rate_pps,
        cancel,
        move |endpoint| {
            let client = client.clone();
            let https_ports = https_ports.clone();
            async move {
                let endpoint_with_ip = endpoint.use_ip(ip);

                // Common HTTPS ports
                let use_https = https_ports
                    .get(&endpoint.port_type.number())
                    .unwrap_or(&false);
                let url = format!(
                    "{}:{}{}",
                    ip,
                    endpoint_with_ip.port_type.number(),
                    endpoint_with_ip.path
                );
                let http_url = format!("http://{}", url);
                let https_url = format!("https://{}", url);

                // Decide which of HTTP or HTTPS to try first
                let urls = if use_https_ports_is_none {
                    // No info = try both
                    vec![http_url, https_url]
                } else if *use_https {
                    vec![https_url, http_url]
                } else {
                    vec![http_url, https_url]
                };

                fetch_endpoint(&client, endpoint_with_ip, urls).await
            }
        },
    )
    .await;

    tracing::debug!(
        ip = %ip,
        endpoints_scanned = %total_endpoints,
        responses = %responses.len(),
        "Endpoint scan complete"
    );

    Ok(responses)
}

/// The largest favicon read. Real icons are a few KB; a port that streams more is not serving one.
const FAVICON_MAX_BYTES: usize = 256 * 1024;

/// The MD5 of `/favicon.ico` on each port an HTTP request already answered, in lowercase hex: the
/// key Recog's favicon fingerprints are written against. One GET per port, over the scheme that
/// port answered on, and only a `200` with a body counts: a login redirect or an error page hashes
/// to something no fingerprint names.
pub async fn fetch_favicon_hashes(
    ip: IpAddr,
    endpoint_responses: &[EndpointResponse],
    accept_invalid_certs: bool,
) -> Vec<(PortType, String)> {
    use md5::{Digest, Md5};

    let mut ports: Vec<(PortType, bool)> = endpoint_responses
        .iter()
        .map(|response| (response.endpoint.port_type, response.over_tls))
        .collect();
    ports.sort_by_key(|(port, _)| port.number());
    ports.dedup_by_key(|(port, _)| port.number());
    if ports.is_empty() {
        return Vec::new();
    }

    let Ok(client) = crate::server::shared::outbound::local_client()
        .connect_timeout(SCAN_TIMEOUT)
        .danger_accept_invalid_certs(accept_invalid_certs)
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return Vec::new();
    };

    let fetches = ports.into_iter().map(|(port, over_tls)| {
        let client = client.clone();
        async move {
            let scheme = if over_tls { "https" } else { "http" };
            let url = format!(
                "{scheme}://{}/favicon.ico",
                SocketAddr::new(ip, port.number())
            );
            let response = timeout(SCAN_TIMEOUT, client.get(&url).send())
                .await
                .ok()?
                .ok()?;
            if response.status() != reqwest::StatusCode::OK {
                return None;
            }
            let deadline = tokio::time::Instant::now() + SCAN_TIMEOUT;
            let mut body = Vec::new();
            let mut stream = response.bytes_stream();
            while let Ok(Some(Ok(chunk))) = tokio::time::timeout_at(deadline, stream.next()).await {
                body.extend_from_slice(&chunk);
                if body.len() > FAVICON_MAX_BYTES {
                    return None;
                }
            }
            if body.is_empty() {
                return None;
            }
            Some((port, hex::encode(Md5::digest(&body))))
        }
    });
    futures::future::join_all(fetches)
        .await
        .into_iter()
        .flatten()
        .collect()
}

/// What a failed SNMPv3 session says about the address: the library's own reading of its error
/// where the error is one, else a refusal.
fn v3_session_outcome(error: &anyhow::Error) -> AttemptOutcome {
    error
        .downcast_ref::<snmp2::Error>()
        .map(AttemptOutcome::from)
        .unwrap_or(AttemptOutcome::Rejected)
}

#[cfg(test)]
mod v3_session_outcome_tests {
    use super::*;

    /// The trial customer's PC had no agent: engine discovery got no answer and the scan said
    /// the credential was refused.
    #[test]
    fn nothing_answering_engine_discovery_is_not_a_refused_credential() {
        let wrapped = |e: snmp2::Error| anyhow::Error::new(e).context("engine discovery");
        assert_eq!(
            v3_session_outcome(&wrapped(snmp2::Error::Receive)),
            AttemptOutcome::Unreachable
        );
        assert_eq!(
            v3_session_outcome(&wrapped(snmp2::Error::AuthFailure(
                snmp2::v3::AuthErrorKind::DecryptionError
            ))),
            AttemptOutcome::Rejected
        );
        assert_eq!(
            v3_session_outcome(&anyhow!("no library error")),
            AttemptOutcome::Rejected
        );
    }
}

/// Try an SNMP GET on a specific port using a credential
/// What an SNMP liveness probe established, beyond "it did not work".
///
/// Every arm of this used to collapse into `Ok(None)`, and the caller reported "SNMP not
/// responding with any credential". For SNMPv3 that was actively wrong: `create_session`
/// performs engine discovery *and authentication*, so it had already produced "Failed SNMPv3
/// engine discovery / authentication" — and an operator with a mistyped password was sent to
/// check whether the device was online.
pub enum SnmpProbeOutcome {
    /// Answered sysDescr on this port, with the AES-256 key extension its session ended on
    /// (`SnmpSession::key_extension`).
    Answered(u16, Option<snmp2::v3::KeyExtension>),
    Failed(AttemptOutcome, String),
}

pub async fn try_snmp_with_credential_on_port(
    ip: IpAddr,
    credential: &SnmpQueryCredential,
    port: u16,
) -> SnmpProbeOutcome {
    let sys_descr_oid = match Oid::from(
        crate::daemon::discovery::integration::snmp::oids::oid_parts(
            crate::daemon::discovery::integration::snmp::oids::system::SYS_DESCR,
        )
        .as_slice(),
    ) {
        Ok(oid) => oid,
        Err(e) => {
            return SnmpProbeOutcome::Failed(
                AttemptOutcome::Malformed,
                format!("Invalid OID: {e:?}"),
            );
        }
    };

    // Liveness probe: the default context, because that is where sysDescr lives on every device.
    // A credential naming a bridge context must not be judged unreachable because that context
    // holds no system MIB.
    let mut session = match crate::daemon::discovery::integration::snmp::session::create_session(
        ip,
        credential,
        port,
        crate::daemon::discovery::integration::snmp::session::SnmpContext::Default,
        // The first session to this host: nothing has said yet how it extends an AES-256 key.
        None,
    )
    .await
    {
        Ok(session) => session,
        // v1/v2c carry no handshake, so a failure is the socket, not the community. v3
        // authenticates during engine discovery, so the library error says which it was: an
        // `AuthFailure` is the agent refusing the keys, a `Receive` is nothing answering (on
        // Windows, the port-unreachable reply from a host with no agent). Reading every v3
        // failure as a refusal told users with no agent at the address to check their password.
        // A v3 error the library did not raise is still read as a refusal.
        //
        // These readings assume the credential reached the wire. `for_credential_error` is what
        // says when it did not: a field we could not read fails before the socket is opened, and
        // carries no verdict on the device at all (GH #668).
        Err(e) => {
            let otherwise = if matches!(credential.version, SnmpVersion::V3) {
                v3_session_outcome(&e)
            } else {
                AttemptOutcome::Unreachable
            };
            return SnmpProbeOutcome::Failed(
                AttemptOutcome::for_credential_error(&e, otherwise),
                format!("{e:#}"),
            );
        }
    };

    let key_extension = session.key_extension();
    match timeout(Duration::from_millis(2000), session.get(&sys_descr_oid)).await {
        Ok(Ok(mut response)) => {
            if response.varbinds.next().is_some() {
                SnmpProbeOutcome::Answered(port, key_extension)
            } else {
                SnmpProbeOutcome::Failed(
                    AttemptOutcome::NotThisService,
                    "answered without any varbinds".to_string(),
                )
            }
        }
        Ok(Err(e)) => SnmpProbeOutcome::Failed(AttemptOutcome::from(&e), e.to_string()),
        // The overwhelmingly common case on a swept subnet: nothing there speaks SNMP. Reported
        // only for a credential the user pinned to this address.
        Err(_) => SnmpProbeOutcome::Failed(
            AttemptOutcome::TimedOut,
            "no answer to sysDescr".to_string(),
        ),
    }
}

/// A credential the daemon cannot read at all, and what it is reported as.
///
/// GH #668. The reporter's SNMP credential held `{"mode":"FilePath","path":"public"}` — a
/// community string typed into a file-path field — and every host in the scan reported
/// `outcome=Unreachable`, which is a verdict about the network. Nothing about the network was
/// wrong: `os error 2` is a missing file, the probe never opened a socket, and the fix is one edit
/// in Scanopy rather than anything on the switch.
///
/// No network is involved in either test: `create_session` resolves the credential's fields before
/// it binds anything, so an unresolvable one fails before the address is ever contacted. That is
/// also the reason this is worth classifying — the failure carries no information about the host.
#[cfg(test)]
mod unreadable_credential_tests {
    use super::*;
    use crate::server::credentials::r#impl::mapping::{ResolvableSecret, SnmpV3Params};
    use crate::server::credentials::r#impl::types::{
        SnmpV3AuthProtocol, SnmpV3PrivProtocol, SnmpV3Security,
    };

    fn missing_file() -> ResolvableSecret {
        ResolvableSecret::FilePath {
            path: "/nonexistent/scanopy-test/community".into(),
        }
    }

    fn ip() -> IpAddr {
        "192.0.2.1".parse().unwrap()
    }

    #[tokio::test]
    async fn a_community_that_cannot_be_read_is_a_configuration_fault_not_an_unreachable_device() {
        let credential = SnmpQueryCredential {
            version: SnmpVersion::V2c,
            community: missing_file(),
            v3: None,
        };

        let outcome = try_snmp_with_credential_on_port(ip(), &credential, 161).await;

        let SnmpProbeOutcome::Failed(outcome, _) = outcome else {
            panic!("a credential that cannot be read cannot have answered");
        };
        assert_eq!(
            outcome,
            AttemptOutcome::Malformed,
            "reporting this as Unreachable sends an operator to check that a device is online, \
             when what is wrong is the credential we never managed to read"
        );
    }

    /// The v3 path reaches the same verdict by a different route. A v3 credential *does*
    /// authenticate during engine discovery, so a `create_session` failure is normally the
    /// device's answer and is reported as `Rejected` — but not when the failure happened before
    /// the handshake, resolving a password file that is not there. "Check the username and
    /// password" is the wrong instruction for a password nobody could read.
    #[tokio::test]
    async fn a_v3_password_file_that_cannot_be_read_is_not_reported_as_a_refused_credential() {
        let credential = SnmpQueryCredential {
            version: SnmpVersion::V3,
            community: ResolvableSecret::Value {
                value: String::new(),
            },
            v3: Some(SnmpV3Params {
                security_name: "monitor".to_string(),
                security: SnmpV3Security::AuthPriv {
                    auth_protocol: SnmpV3AuthProtocol::Sha1,
                    auth_password: missing_file(),
                    priv_protocol: SnmpV3PrivProtocol::Aes128,
                    priv_password: missing_file(),
                },
                context_name: None,
            }),
        };

        let outcome = try_snmp_with_credential_on_port(ip(), &credential, 161).await;

        let SnmpProbeOutcome::Failed(outcome, _) = outcome else {
            panic!("a credential that cannot be read cannot have answered");
        };
        assert_eq!(outcome, AttemptOutcome::Malformed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `batch_scan` over `count` probes that each take `takes`, and returns when each
    /// probe first ran, counted from the start.
    async fn start_times(
        count: usize,
        batch_size: impl Fn() -> usize,
        rate: u32,
        takes: Duration,
    ) -> Vec<Duration> {
        let began = tokio::time::Instant::now();
        let mut starts = batch_scan(
            (0..count).collect(),
            batch_size,
            rate,
            CancellationToken::new(),
            move |_| async move {
                let started = began.elapsed();
                tokio::time::sleep(takes).await;
                Some(started)
            },
        )
        .await;
        starts.sort();
        starts
    }

    /// Connections reach a device one by one, also when the whole batch fits at once.
    #[tokio::test(start_paused = true)]
    async fn probes_start_spaced_by_the_rate_and_not_in_one_burst() {
        for takes in [Duration::from_millis(1), Duration::from_millis(1700)] {
            let starts = start_times(200, || 50, 100, takes).await;
            assert_eq!(starts.len(), 200);
            assert!(
                starts
                    .windows(2)
                    .all(|pair| pair[1] - pair[0] >= Duration::from_millis(10)),
                "two probes that take {takes:?} started closer than 10 ms: {starts:?}"
            );
        }
    }

    /// A rate of 0 is no limit, so only the batch size paces the starts.
    #[tokio::test(start_paused = true)]
    async fn a_scan_without_a_rate_does_not_wait_between_starts() {
        let starts = start_times(1000, || 50, 0, Duration::ZERO).await;
        let took = starts[starts.len() - 1];
        assert!(took <= Duration::from_millis(100), "took {took:?}");
    }

    /// Timers fire on whole milliseconds, so a gap of 2.5 ms or 0.25 ms never ends on time. The
    /// delay must not add up over a scan.
    #[tokio::test(start_paused = true)]
    async fn late_timers_do_not_slow_a_scan_below_its_rate() {
        for rate in [400, 4000] {
            let starts = start_times(4000, || 200, rate, Duration::from_millis(1)).await;
            let took = starts[starts.len() - 1];
            let planned = Duration::from_secs(4000) / rate;
            assert!(took <= planned.mul_f64(1.05), "took {took:?} at {rate}");
        }
    }

    /// Slots that free up together after a stall fill at the rate.
    #[tokio::test(start_paused = true)]
    async fn slots_freed_at_once_do_not_fill_in_a_burst() {
        let began = tokio::time::Instant::now();
        let starts = batch_scan(
            (0..100).collect(),
            || 50,
            100,
            CancellationToken::new(),
            move |_: usize| async move {
                let started = began.elapsed();
                // Every probe of the first batch ends at the same moment.
                tokio::time::sleep(Duration::from_secs(5).saturating_sub(started)).await;
                Some(started)
            },
        )
        .await;
        let refilled = starts
            .iter()
            .filter(|at| **at >= Duration::from_secs(5) && **at < Duration::from_millis(5100))
            .count();
        assert!(refilled <= 11, "{refilled} starts within 100 ms");
    }

    /// A batch size cut while a scan runs holds for the probes still to start.
    #[tokio::test(start_paused = true)]
    async fn a_batch_cut_during_a_scan_applies_to_the_next_start() {
        let began = tokio::time::Instant::now();
        let batch_size = move || {
            if began.elapsed() < Duration::from_secs(1) {
                100
            } else {
                10
            }
        };
        let starts = start_times(200, batch_size, 0, Duration::from_secs(1)).await;
        let after_the_cut = starts
            .iter()
            .filter(|at| **at >= Duration::from_secs(1) && **at < Duration::from_secs(2))
            .count();
        assert_eq!(after_the_cut, 10);
    }

    /// An open loopback port is found, a refused one is not, and both count as covered.
    #[tokio::test]
    async fn a_connect_scan_finds_the_open_port_and_covers_the_refused_one() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap().port();
        let refused = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let scan = scan_tcp_ports(
            "127.0.0.1".parse().unwrap(),
            CancellationToken::new(),
            10,
            0,
            vec![open, refused],
            ScanConcurrencyController::new(10),
        )
        .await
        .unwrap();
        let numbers: Vec<u16> = scan.open.iter().map(|(p, _)| p.number()).collect();
        assert_eq!(numbers, vec![open]);
        let mut covered = scan.covered;
        covered.sort_unstable();
        let mut expected = vec![open, refused];
        expected.sort_unstable();
        assert_eq!(covered, expected);
    }

    /// A cancelled scan probes nothing and so covers nothing.
    #[tokio::test]
    async fn a_cancelled_scan_covers_nothing() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let scan = scan_tcp_ports(
            "127.0.0.1".parse().unwrap(),
            cancel,
            10,
            0,
            vec![1, 2, 3],
            ScanConcurrencyController::new(10),
        )
        .await
        .unwrap();
        assert!(scan.open.is_empty());
        assert!(scan.covered.is_empty());
    }

    #[test]
    fn test_scan_controller_initial_state() {
        let controller = ScanConcurrencyController::new(200);
        assert_eq!(controller.batch_size(), 200);
        assert!(!controller.is_degraded());
    }

    /// The warning outlives recovery: the ports probed while descriptors were exhausted got no
    /// result whether or not the batch size later climbed back.
    #[test]
    fn a_port_scan_that_ran_out_of_descriptors_reports_it_after_recovering() {
        let controller = ScanConcurrencyController::new(200);
        controller.on_fd_exhaustion();
        for _ in 0..(RECOVERY_THRESHOLD * 8) {
            controller.on_success();
        }
        assert!(!controller.is_degraded());

        assert_eq!(
            controller.fd_exhaustion_warning(),
            Some(DiscoveryWarning::PortScanDescriptorsExhausted {
                reductions: 1,
                lowest_batch_size: 100,
            })
        );
    }

    #[test]
    fn a_port_scan_that_never_ran_out_of_descriptors_reports_nothing() {
        let controller = ScanConcurrencyController::new(200);
        for _ in 0..10 {
            controller.on_success();
        }
        assert_eq!(controller.fd_exhaustion_warning(), None);
    }

    #[test]
    fn test_scan_controller_degradation_halves_batch_size() {
        let controller = ScanConcurrencyController::new(200);

        controller.on_fd_exhaustion();
        assert_eq!(controller.batch_size(), 100);
        assert!(controller.is_degraded());

        // Wait for cooldown before next degradation (rate limiting prevents cascading)
        std::thread::sleep(std::time::Duration::from_millis(
            DEGRADATION_COOLDOWN_MS + 10,
        ));

        controller.on_fd_exhaustion();
        assert_eq!(controller.batch_size(), 50);

        std::thread::sleep(std::time::Duration::from_millis(
            DEGRADATION_COOLDOWN_MS + 10,
        ));

        controller.on_fd_exhaustion();
        assert_eq!(controller.batch_size(), 25);

        std::thread::sleep(std::time::Duration::from_millis(
            DEGRADATION_COOLDOWN_MS + 10,
        ));

        controller.on_fd_exhaustion();
        assert_eq!(controller.batch_size(), 16); // Minimum floor
    }

    #[test]
    fn test_scan_controller_min_floor_enforced() {
        let controller = ScanConcurrencyController::new(32);

        controller.on_fd_exhaustion();
        assert_eq!(controller.batch_size(), 16); // 32/2 = 16, at floor

        std::thread::sleep(std::time::Duration::from_millis(
            DEGRADATION_COOLDOWN_MS + 10,
        ));

        controller.on_fd_exhaustion();
        assert_eq!(controller.batch_size(), 16); // Should stay at floor
    }

    #[test]
    fn test_scan_controller_recovery_after_threshold() {
        let controller = ScanConcurrencyController::new(200);

        // Degrade to 100
        controller.on_fd_exhaustion();
        assert_eq!(controller.batch_size(), 100);
        assert!(controller.is_degraded());

        // 49 successes - not enough
        for _ in 0..49 {
            controller.on_success();
        }
        assert_eq!(controller.batch_size(), 100); // No change yet

        // 50th success triggers recovery (25% increase: 100 -> 125)
        controller.on_success();
        assert_eq!(controller.batch_size(), 125);
        assert!(controller.is_degraded()); // Still degraded, not at target

        // More successes to continue recovery
        for _ in 0..50 {
            controller.on_success();
        }
        assert_eq!(controller.batch_size(), 156); // 125 * 1.25 = 156

        // Keep going until full recovery
        for _ in 0..50 {
            controller.on_success();
        }
        assert_eq!(controller.batch_size(), 195); // 156 * 1.25 = 195

        for _ in 0..50 {
            controller.on_success();
        }
        assert_eq!(controller.batch_size(), 200); // Capped at target
        assert!(!controller.is_degraded()); // Fully recovered
    }

    #[test]
    fn test_scan_controller_success_resets_streak_on_degradation() {
        let controller = ScanConcurrencyController::new(200);

        // Degrade
        controller.on_fd_exhaustion();
        assert_eq!(controller.batch_size(), 100);

        // Build up a streak
        for _ in 0..40 {
            controller.on_success();
        }

        // Wait for cooldown before another degradation
        std::thread::sleep(std::time::Duration::from_millis(
            DEGRADATION_COOLDOWN_MS + 10,
        ));

        // Another FD exhaustion resets everything
        controller.on_fd_exhaustion();
        assert_eq!(controller.batch_size(), 50);

        // Need full 50 successes again
        for _ in 0..49 {
            controller.on_success();
        }
        assert_eq!(controller.batch_size(), 50); // Not recovered yet

        controller.on_success();
        assert_eq!(controller.batch_size(), 62); // 50 * 1.25 = 62
    }

    #[test]
    fn test_scan_controller_success_ignored_when_not_degraded() {
        let controller = ScanConcurrencyController::new(200);
        assert!(!controller.is_degraded());

        // Success calls should be no-ops when not degraded
        for _ in 0..100 {
            controller.on_success();
        }

        assert_eq!(controller.batch_size(), 200);
        assert!(!controller.is_degraded());
    }

    #[cfg(unix)]
    #[test]
    fn test_scan_controller_emfile_detection() {
        let controller = ScanConcurrencyController::new(200);

        // Create an EMFILE error (error code 24)
        let emfile_error = std::io::Error::from_raw_os_error(24);

        assert!(controller.check_and_handle_error(&emfile_error));
        assert_eq!(controller.batch_size(), 100);
        assert!(controller.is_degraded());
    }

    #[test]
    fn test_scan_controller_non_emfile_error_ignored() {
        let controller = ScanConcurrencyController::new(200);

        // Connection refused error - should not trigger degradation
        let conn_refused = std::io::Error::new(ErrorKind::ConnectionRefused, "connection refused");

        assert!(!controller.check_and_handle_error(&conn_refused));
        assert_eq!(controller.batch_size(), 200);
        assert!(!controller.is_degraded());
    }

    mod fetch_endpoint {
        use super::*;
        use rustls::pki_types::pem::PemObject;
        use rustls::pki_types::{CertificateDer, PrivateKeyDer};
        use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
        use tokio::net::TcpListener;

        // Throwaway self-signed P-256 cert for 127.0.0.1 listeners; the client skips verification.
        const CERT_PEM: &str = "-----BEGIN CERTIFICATE-----
MIIBfzCCASWgAwIBAgIUK9JlYRip00xB8Gndjgk3zb5Wqg4wCgYIKoZIzj0EAwIw
FDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MDkyOTAxNDc0M1oYDzIxMjYwOTA1
MDE0NzQzWjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO
PQMBBwNCAASWhzFdL+lxOqhRlT5B8+kiBS86zxvIpav+CuhxIhqTNk7mB309FRVS
0CYSlEft7THfykUb67efpyxaxpI6rJhMo1MwUTAdBgNVHQ4EFgQULwbUF5TojfIH
kvkwF3qiqwZnUhUwHwYDVR0jBBgwFoAULwbUF5TojfIHkvkwF3qiqwZnUhUwDwYD
VR0TAQH/BAUwAwEB/zAKBggqhkjOPQQDAgNIADBFAiEA3kWdhykfMKVIDt9A0G4k
KPcx8C7FMfezckPzvmzq8JMCIFsjUXIAVie/pimi/PGXS1Xey/VfACNxcIS+sIkp
5g2P
-----END CERTIFICATE-----";
        const KEY_PEM: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQglR2BoNuUDBSzNHFA
uuMtBnV5LaUBKtyWZYXPE4wRHyqhRANCAASWhzFdL+lxOqhRlT5B8+kiBS86zxvI
pav+CuhxIhqTNk7mB309FRVS0CYSlEft7THfykUb67efpyxaxpI6rJhM
-----END PRIVATE KEY-----";

        const TLS_HANDSHAKE_RECORD: u8 = 0x16;

        fn tls_acceptor() -> tokio_rustls::TlsAcceptor {
            let config = rustls::ServerConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from_pem_slice(CERT_PEM.as_bytes()).unwrap()],
                PrivateKeyDer::from_pem_slice(KEY_PEM.as_bytes()).unwrap(),
            )
            .unwrap();
            tokio_rustls::TlsAcceptor::from(Arc::new(config))
        }

        async fn respond<S: AsyncRead + AsyncWrite + Unpin>(mut stream: S, status_line: &str) {
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf).await {
                    Ok(0) | Err(_) => return,
                    Ok(n) => request.extend_from_slice(&buf[..n]),
                }
            }
            let response =
                format!("HTTP/1.1 {status_line}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
        }

        /// Serves 127.0.0.1 on an ephemeral port. A connection opening with a TLS handshake gets
        /// `tls_status`; a plain-HTTP one gets `400 Bad Request`, as a TLS listener answers it.
        async fn serve(tls_status: Option<&'static str>) -> u16 {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let acceptor = tls_acceptor();
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    let acceptor = acceptor.clone();
                    tokio::spawn(async move {
                        let mut first = [0u8; 1];
                        let is_tls = matches!(stream.peek(&mut first).await, Ok(1))
                            && first[0] == TLS_HANDSHAKE_RECORD;
                        match (is_tls, tls_status) {
                            (true, Some(status)) => {
                                if let Ok(tls) = acceptor.accept(stream).await {
                                    respond(tls, status).await;
                                }
                            }
                            (true, None) => {}
                            (false, _) => respond(stream, "400 Bad Request").await,
                        }
                    });
                }
            });
            port
        }

        async fn fetch_http_first(port: u16) -> Option<EndpointResponse> {
            let client = crate::server::shared::outbound::local_client()
                .danger_accept_invalid_certs(true)
                .build()
                .unwrap();
            let endpoint = Endpoint::for_pattern(PortType::new_tcp(port), "/");
            let urls = vec![
                format!("http://127.0.0.1:{port}/"),
                format!("https://127.0.0.1:{port}/"),
            ];
            fetch_endpoint(&client, endpoint, urls).await
        }

        #[tokio::test]
        async fn a_400_is_kept_when_the_other_scheme_gets_no_response() {
            let port = serve(None).await;

            let response = fetch_http_first(port).await.expect("the 400 is a response");

            assert_eq!(response.status, 400);
        }

        /// A TLS port the TCP peek did not flag as HTTPS is tried over plain HTTP first, and the
        /// TLS listener refuses that with 400. The HTTPS attempt is what reaches the application.
        #[tokio::test]
        async fn a_400_over_http_falls_through_to_https() {
            let port = serve(Some("200 OK")).await;

            let response = fetch_http_first(port).await.expect("HTTPS answered");

            assert_eq!(response.status, 200);
        }
    }
}
