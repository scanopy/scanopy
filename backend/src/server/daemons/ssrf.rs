//! SSRF protection for server-originated requests to daemon URLs.
//!
//! In cloud deployments the server must never be tricked into issuing requests
//! to internal/metadata addresses via an attacker-influenced daemon URL. In
//! self-hosted deployments the server legitimately reaches LAN daemons, so the
//! guard is a no-op there.
use std::net::{IpAddr, SocketAddr};

use crate::server::config::DeploymentType;
use crate::server::shared::outbound::is_loopback;

/// Check if an address is private/loopback/internal (SSRF protection).
///
/// Canonicalizes IPv4-mapped IPv6 (`::ffff:a.b.c.d`) to V4 first so a mapped
/// literal can't slip past the V4 rules, and rejects the ranges an attacker
/// would use to reach internal services: RFC1918 private, loopback, link-local
/// (incl. the `169.254.169.254` cloud-metadata endpoint), unspecified,
/// broadcast, documentation, CGNAT/shared (`100.64.0.0/10`), plus IPv6 ULA
/// (`fc00::/7`) and link-local (`fe80::/10`).
pub(crate) fn is_private_ip(addr: &IpAddr) -> bool {
    match addr.to_canonical() {
        IpAddr::V4(ip) => {
            let o = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_documentation()
                // CGNAT / shared address space: 100.64.0.0/10
                || (o[0] == 100 && (o[1] & 0xC0) == 0x40)
                // Cloud metadata endpoints outside the link-local range: Azure's wire server
                // (168.63.129.16) and Oracle Cloud's legacy metadata address (192.0.0.192)
                || o == [168, 63, 129, 16]
                || o == [192, 0, 0, 192]
        }
        IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            ip.is_loopback()
                || ip.is_unspecified()
                // Unique local addresses: fc00::/7
                || (first & 0xfe00) == 0xfc00
                // Link-local unicast: fe80::/10
                || (first & 0xffc0) == 0xfe80
                // Local-use NAT64 (RFC 8215): 64:ff9b:1::/48 translates to any address the
                // operator's NAT64 chooses, so none of it is public.
                || ip.segments()[..3] == [0x64, 0xff9b, 1]
                || embedded_ipv4(&ip).is_some_and(|v4| is_private_ip(&IpAddr::V4(v4)))
        }
    }
}

/// The IPv4 address an IPv6 transition address carries, which a gateway on the path may connect
/// to in its place: IPv4-compatible (`::a.b.c.d`), IPv4-translated (`::ffff:0:a.b.c.d`), NAT64
/// (`64:ff9b::/96`), 6to4 (`2002::/16`) and Teredo (`2001::/32`, client address inverted).
/// IPv4-mapped addresses are unwrapped by `to_canonical` before this runs.
fn embedded_ipv4(ip: &std::net::Ipv6Addr) -> Option<std::net::Ipv4Addr> {
    let s = ip.segments();
    let v4 = |hi: u16, lo: u16| {
        std::net::Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8)
    };
    match s {
        // IPv4-compatible, deprecated by RFC 4291 but still routed by some stacks. `::` and `::1`
        // are handled as unspecified and loopback.
        [0, 0, 0, 0, 0, 0, hi, lo] if (hi, lo) > (0, 1) => Some(v4(hi, lo)),
        [0, 0, 0, 0, 0xffff, 0, hi, lo] => Some(v4(hi, lo)),
        [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] => Some(v4(hi, lo)),
        [0x2002, hi, lo, ..] => Some(v4(hi, lo)),
        [0x2001, 0, _, _, _, _, hi, lo] => Some(v4(!hi, !lo)),
        _ => None,
    }
}

/// Which daemon addresses this server may call: any on a self-hosted server, public ones only on
/// Scanopy Cloud, unless a test setup allows private ones.
#[derive(Debug, Clone, Copy)]
pub struct DaemonUrlPolicy {
    pub deployment_type: DeploymentType,
    /// See `ServerConfig::allow_private_daemon_urls_for_testing`.
    pub allow_private_for_testing: bool,
}

impl DaemonUrlPolicy {
    pub fn from_config(config: &crate::server::config::ServerConfig) -> Self {
        Self {
            deployment_type: crate::server::config::get_deployment_type(config),
            allow_private_for_testing: config.allow_private_daemon_urls_for_testing,
        }
    }

    /// Whether a daemon URL must resolve to public addresses only.
    pub fn requires_public(self) -> bool {
        self.deployment_type == DeploymentType::Cloud && !self.allow_private_for_testing
    }

    /// Whether a new daemon address must be `https://`: the server and the daemon talk over the
    /// internet. An address stored before this rule keeps working.
    pub fn requires_https(self) -> bool {
        self.requires_public()
    }

    /// Whether a daemon may be stored at `url`, where `stored` is its address so far. The same
    /// address is always accepted, also when it's written another way (`http://host:80`).
    pub fn accepts_address(self, url: &str, stored: Option<&str>) -> bool {
        let parsed = url::Url::parse(url).ok();
        let is_same = stored.is_some_and(|stored| {
            url == stored || (parsed.is_some() && parsed == url::Url::parse(stored).ok())
        });
        is_same
            || !self.requires_https()
            || parsed
                .as_ref()
                .is_some_and(|parsed| parsed.scheme() == "https")
    }

    /// Whether a request to `url` leaves this machine unencrypted. Not for an address
    /// [`guard_daemon_url`] refuses, since nothing is sent there.
    pub(crate) async fn sends_unencrypted(self, url: &str) -> bool {
        let Ok(parsed) = url::Url::parse(url) else {
            return false;
        };
        let stays_here = parsed.host_str().is_none_or(is_loopback);
        parsed.scheme() != "https" && !stays_here && guard_daemon_url(url, self).await.is_ok()
    }
}

/// The addresses a daemon URL leads to. An IP address in the URL is its own answer; only a name is
/// looked up. Empty when the name doesn't resolve.
pub(crate) async fn resolve_daemon_url(url: &url::Url) -> anyhow::Result<Vec<SocketAddr>> {
    let host = url
        .host()
        .ok_or_else(|| anyhow::anyhow!("Daemon URL has no host"))?;
    let port = url.port_or_known_default().unwrap_or(80);

    Ok(match host {
        url::Host::Ipv4(ip) => vec![SocketAddr::new(ip.into(), port)],
        url::Host::Ipv6(ip) => vec![SocketAddr::new(ip.into(), port)],
        url::Host::Domain(name) => tokio::net::lookup_host((name, port))
            .await
            .map(Iterator::collect)
            .unwrap_or_default(),
    })
}

/// Whether `policy` lets the server connect to every one of `addrs`.
pub(crate) fn may_connect(addrs: &[SocketAddr], policy: DaemonUrlPolicy) -> bool {
    !policy.requires_public() || !addrs.iter().any(|addr| is_private_ip(&addr.ip()))
}

/// When `policy` requires public addresses, reject a daemon URL whose host resolves to any
/// internal address. Call before issuing a server-originated request to a daemon-controlled URL.
pub(crate) async fn guard_daemon_url(url: &str, policy: DaemonUrlPolicy) -> anyhow::Result<()> {
    if !policy.requires_public() {
        return Ok(());
    }

    let parsed = url::Url::parse(url).map_err(|_| anyhow::anyhow!("Invalid daemon URL"))?;
    let addrs = resolve_daemon_url(&parsed).await?;
    if addrs.is_empty() {
        anyhow::bail!("Could not resolve daemon host");
    }
    if !may_connect(&addrs, policy) {
        anyhow::bail!("Daemon URL resolves to a private/internal address (blocked in cloud mode)");
    }
    Ok(())
}

/// Resolves daemon hostnames for the server's daemon client and refuses a name with any private
/// address. The client connects only to addresses this returns, so a name that resolves to a
/// public address for [`guard_daemon_url`] and to an internal one a moment later (DNS rebinding)
/// is refused at connect time.
pub(crate) struct PublicOnlyResolver;

impl reqwest::dns::Resolve for PublicOnlyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if addrs.iter().any(|addr| is_private_ip(&addr.ip())) {
                return Err(
                    "Daemon host resolves to a private/internal address (blocked in cloud mode)"
                        .into(),
                );
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// The server's client for daemon requests under `policy`. When the policy requires public
/// addresses, the client resolves names through [`PublicOnlyResolver`], refuses a redirect to a
/// private IP literal (a redirect to a name goes through the resolver), and uses no proxy, which
/// would resolve the name itself. So neither a later DNS answer nor a redirect reaches an
/// internal address.
pub(crate) fn daemon_client_builder(
    builder: reqwest::ClientBuilder,
    policy: DaemonUrlPolicy,
) -> reqwest::ClientBuilder {
    if !policy.requires_public() {
        return builder;
    }
    let redirects = reqwest::redirect::Policy::custom(|attempt| {
        let private_literal = match attempt.url().host() {
            Some(url::Host::Ipv4(ip)) => is_private_ip(&IpAddr::V4(ip)),
            Some(url::Host::Ipv6(ip)) => is_private_ip(&IpAddr::V6(ip)),
            _ => false,
        };
        if private_literal {
            attempt.error("Daemon redirected to a private/internal address (blocked in cloud mode)")
        } else if attempt.previous().len() >= 10 {
            attempt.error("too many redirects")
        } else {
            attempt.follow()
        }
    });
    builder
        .dns_resolver(std::sync::Arc::new(PublicOnlyResolver))
        .redirect(redirects)
        .no_proxy()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn policy(deployment_type: DeploymentType, allow_private_for_testing: bool) -> DaemonUrlPolicy {
        DaemonUrlPolicy {
            deployment_type,
            allow_private_for_testing,
        }
    }

    #[test]
    fn blocks_internal_ranges() {
        // Each of these is a range an SSRF attacker would use to reach an
        // internal service; the classifier must treat them all as private.
        let blocked = [
            "127.0.0.1",                            // loopback
            "10.1.2.3",                             // RFC1918 /8
            "172.16.5.9",                           // RFC1918 /12
            "192.168.1.1",                          // RFC1918 /16
            "169.254.169.254",                      // link-local / cloud metadata endpoint
            "0.0.0.0",                              // unspecified
            "255.255.255.255",                      // broadcast
            "100.64.0.1",                           // CGNAT / shared 100.64.0.0/10
            "100.127.255.254",                      // CGNAT upper edge
            "168.63.129.16",                        // Azure wire server / metadata
            "192.0.0.192",                          // Oracle Cloud legacy metadata
            "::1",                                  // IPv6 loopback
            "::",                                   // IPv6 unspecified
            "fc00::1",                              // IPv6 ULA fc00::/7
            "fd12:3456::1",                         // IPv6 ULA (fd prefix)
            "fe80::1",                              // IPv6 link-local fe80::/10
            "::ffff:10.0.0.1",                      // IPv4-mapped IPv6 of an RFC1918 addr
            "::ffff:169.254.169.254",               // IPv4-mapped metadata endpoint
            "::7f00:1",                             // IPv4-compatible loopback
            "::ffff:0:a00:1",                       // IPv4-translated RFC1918
            "64:ff9b::a9fe:a9fe",                   // NAT64 of the metadata endpoint
            "64:ff9b:1::a9fe:a9fe",                 // local-use NAT64
            "2002:a9fe:a9fe::1",                    // 6to4 of the metadata endpoint
            "2002:7f00:1::1",                       // 6to4 of loopback
            "2001:0:4136:e378:8000:63bf:5601:5601", // Teredo, client 169.254.169.254 inverted
        ];
        for s in blocked {
            assert!(is_private_ip(&ip(s)), "{s} should be classified private");
        }
    }

    #[test]
    fn allows_public_addresses() {
        // Public addresses must pass so cloud can reach legitimate daemons.
        let allowed = [
            "8.8.8.8",                              // public
            "1.1.1.1",                              // public
            "93.184.216.34",                        // public (example.com range)
            "100.63.255.255",                       // just below CGNAT
            "100.128.0.0",                          // just above CGNAT
            "2606:4700:4700::1111",                 // public IPv6 (Cloudflare)
            "64:ff9b::808:808",                     // NAT64 of 8.8.8.8
            "2002:808:808::1",                      // 6to4 of 8.8.8.8
            "2001:0:4136:e378:8000:63bf:f7f7:f7f7", // Teredo, client 8.8.8.8 inverted
        ];
        for s in allowed {
            assert!(!is_private_ip(&ip(s)), "{s} should be classified public");
        }
    }

    #[tokio::test]
    async fn guard_is_noop_for_self_hosted() {
        // Self-hosted deployments legitimately reach LAN daemons — the guard
        // must never block them, even for a private URL.
        for dt in [DeploymentType::Commercial, DeploymentType::Community] {
            assert!(
                guard_daemon_url("http://192.168.1.50:8080", policy(dt, false))
                    .await
                    .is_ok(),
                "guard must be a no-op for {dt:?}"
            );
        }
    }

    #[tokio::test]
    async fn guard_blocks_private_literal_in_cloud() {
        // A private IP literal resolves to itself, so cloud mode must reject it.
        assert!(
            guard_daemon_url(
                "http://127.0.0.1:8080",
                policy(DeploymentType::Cloud, false)
            )
            .await
            .is_err()
        );
        assert!(
            guard_daemon_url(
                "http://169.254.169.254/latest/meta-data",
                policy(DeploymentType::Cloud, false)
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn guard_allows_public_literal_in_cloud() {
        assert!(
            guard_daemon_url("http://8.8.8.8:443", policy(DeploymentType::Cloud, false))
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn a_cloud_test_setup_allowing_private_urls_reaches_a_lan_daemon() {
        let url = "http://127.0.0.1:60083";
        assert!(
            guard_daemon_url(url, policy(DeploymentType::Cloud, true))
                .await
                .is_ok()
        );
        assert!(
            guard_daemon_url(url, policy(DeploymentType::Cloud, false))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn guard_blocks_a_nat64_address_in_cloud() {
        assert!(
            guard_daemon_url(
                "http://[64:ff9b::a9fe:a9fe]/",
                policy(DeploymentType::Cloud, false)
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn an_ip_address_in_a_daemon_url_is_checked_as_it_is() {
        for (host, is_public) in [
            ("[2606:4700:4700::1111]", true),
            ("[fd12:3456::1]", false),
            ("[::1]", false),
            ("1.1.1.1", true),
            ("10.1.2.3", false),
        ] {
            let url = url::Url::parse(&format!("https://{host}:60073")).unwrap();
            let addrs = resolve_daemon_url(&url).await.unwrap();
            let expected: SocketAddr = format!("{host}:60073").parse().unwrap();
            assert_eq!(addrs, [expected]);
            let cloud = policy(DeploymentType::Cloud, false);
            assert_eq!(may_connect(&addrs, cloud), is_public, "{host}");
            assert_eq!(
                guard_daemon_url(url.as_str(), cloud).await.is_ok(),
                is_public
            );
        }
    }

    #[tokio::test]
    async fn a_request_the_server_will_not_send_is_not_unencrypted() {
        for (url, on_cloud, self_hosted) in [
            ("http://1.1.1.1:60073", true, true),
            ("http://10.1.2.3:60073", false, true),
            ("https://1.1.1.1:60073", false, false),
            ("http://127.0.0.1:60073", false, false),
            ("http://[::1]:60073", false, false),
        ] {
            let cloud = policy(DeploymentType::Cloud, false);
            let community = policy(DeploymentType::Community, false);
            assert_eq!(cloud.sends_unencrypted(url).await, on_cloud, "{url}");
            assert_eq!(community.sends_unencrypted(url).await, self_hosted, "{url}");
        }
    }

    #[test]
    fn cloud_takes_new_https_addresses_and_keeps_stored_ones() {
        let cloud = policy(DeploymentType::Cloud, false);
        for (url, stored, is_accepted) in [
            ("https://daemon.example.com:60073", None, true),
            ("http://daemon.example.com:60073", None, false),
            ("daemon.example.com", None, false),
            // The edit form writes the default port out.
            (
                "http://daemon.example.com:80",
                Some("http://daemon.example.com"),
                true,
            ),
            (
                "http://daemon.example.com:81",
                Some("http://daemon.example.com"),
                false,
            ),
            ("", Some(""), true),
        ] {
            assert_eq!(cloud.accepts_address(url, stored), is_accepted, "{url}");
            let community = policy(DeploymentType::Community, false);
            assert!(community.accepts_address(url, stored), "{url}");
        }
    }

    #[tokio::test]
    async fn the_cloud_resolver_refuses_a_name_with_a_private_address() {
        use reqwest::dns::Resolve;
        let name: reqwest::dns::Name = "localhost".parse().unwrap();
        let Err(error) = PublicOnlyResolver.resolve(name).await else {
            panic!("localhost resolved through the cloud resolver");
        };
        assert!(error.to_string().contains("private/internal"), "{error}");
    }

    #[tokio::test]
    async fn the_cloud_daemon_client_refuses_a_redirect_to_a_private_address() {
        use axum::{Router, http::StatusCode, response::Redirect, routing::get};
        use std::sync::atomic::{AtomicUsize, Ordering};

        let hits = std::sync::Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        let target = Router::new().route(
            "/",
            get(move || async move {
                counter.fetch_add(1, Ordering::SeqCst);
                StatusCode::OK
            }),
        );
        let target_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target_url = format!("http://{}/", target_listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(target_listener, target).await.unwrap() });

        let daemon = Router::new().route(
            "/api/health",
            get(move || async move { Redirect::temporary(&target_url) }),
        );
        let daemon_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let daemon_addr = daemon_listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(daemon_listener, daemon).await.unwrap() });

        let client = daemon_client_builder(
            crate::server::shared::outbound::local_client(),
            policy(DeploymentType::Cloud, false),
        )
        .build()
        .unwrap();
        let result = client
            .get(format!("http://{daemon_addr}/api/health"))
            .send()
            .await;

        assert!(result.is_err(), "the redirect was followed");
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }
}
