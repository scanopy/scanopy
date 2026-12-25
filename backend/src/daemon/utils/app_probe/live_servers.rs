//! Every probe against a real server, rather than against bytes we wrote ourselves.
//!
//! The parser tests in each probe module assert what a response *should* mean. They cannot catch a
//! request we constructed wrongly: a malformed packet gets no reply, the parser is handed nothing,
//! and `NoAnswer` looks exactly like "there is no server there". Only a real implementation on the
//! other end closes that gap.
//!
//! `#[ignore]` because it needs servers running, which `cargo test --lib` has no way to arrange.
//! Bring them up with `scratchpad/probe_live.sh` (or by hand) and run:
//!
//! ```text
//! cargo test --lib -- --ignored live_servers
//! ```
//!
//! Ports with nothing listening are reported rather than skipped in silence, so a run that
//! exercised three probes cannot be mistaken for one that exercised all of them.
//!
//! UDP has no connect, so nothing can tell "no server there" from "the probe is wrong". Its probes
//! are therefore only asserted when `SCANOPY_LIVE_UDP_PORTS` names the ports a server is known to
//! be on — `SCANOPY_LIVE_UDP_PORTS=500,1194 cargo test --lib -- --ignored live_servers`.
//! `SCANOPY_LIVE_TARGET` and `SCANOPY_LIVE_SUBNET` point the probes at a server off loopback, which
//! DHCP needs: run the test from a container on the same Docker network as the servers.

use std::net::SocketAddr;

use cidr::{IpCidr, Ipv4Cidr};
use tokio_util::sync::CancellationToken;

use crate::daemon::utils::app_probe::{AppProbeOutcome, ProbeContext, probe_runs};
use crate::daemon::utils::scanner::ScanConcurrencyController;

const LOOPBACK: std::net::Ipv4Addr = std::net::Ipv4Addr::new(127, 0, 0, 1);

/// Loopback unless `SCANOPY_LIVE_TARGET` and `SCANOPY_LIVE_SUBNET` name a server on a real segment.
/// The DHCP probe broadcasts on the subnet, so it can only be exercised that way, from a host on
/// the same segment as the server.
#[allow(
    clippy::disallowed_methods,
    reason = "Names the server for these tests"
)]
fn context() -> ProbeContext {
    let target = std::env::var("SCANOPY_LIVE_TARGET").ok();
    let subnet = std::env::var("SCANOPY_LIVE_SUBNET").ok();
    ProbeContext {
        ip: target.map_or(std::net::IpAddr::V4(LOOPBACK), |t| {
            t.parse().expect("SCANOPY_LIVE_TARGET")
        }),
        subnet_cidr: subnet.map_or(
            IpCidr::V4(Ipv4Cidr::new(std::net::Ipv4Addr::new(127, 0, 0, 0), 8).unwrap()),
            |s| s.parse().expect("SCANOPY_LIVE_SUBNET"),
        ),
        is_gateway: false,
        cancel: CancellationToken::new(),
        scan_controller: ScanConcurrencyController::new(16),
        probe_raw_socket_ports: true,
        port_map: Default::default(),
        tunnel: None,
    }
}

/// Whether anything is accepting connections on this port.
// Checks a reference server is up before probing it; not itself a probe.
#[allow(clippy::disallowed_methods)]
async fn is_listening(port: u16) -> bool {
    let addr = SocketAddr::from((LOOPBACK, port));
    tokio::time::timeout(
        std::time::Duration::from_millis(500),
        tokio::net::TcpStream::connect(addr),
    )
    .await
    .is_ok_and(|r| r.is_ok())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs reference servers running on loopback; see the module docs"]
async fn every_tcp_probe_recognises_its_own_reference_server() {
    let ctx = context();
    let mut recognised = Vec::new();
    let mut missed = Vec::new();
    let mut absent = Vec::new();

    for (probe, port_type) in probe_runs().into_iter().filter(|(_, port)| port.is_tcp()) {
        let port = port_type.number();
        if !is_listening(port).await {
            absent.push(port);
            continue;
        }
        match probe.run(&ctx, port_type).await {
            Ok(AppProbeOutcome::Answered { .. }) => recognised.push(port),
            Ok(AppProbeOutcome::NoAnswer) => missed.push(port),
            Err(e) => missed.push_and_note(port, e),
        }
    }

    eprintln!("recognised: {recognised:?}");
    eprintln!("no server listening, so unexercised: {absent:?}");

    assert!(
        missed.is_empty(),
        "a real server was listening on these ports and the probe did not recognise it, which \
         means the request we send is wrong rather than the parser: {missed:?}"
    );
    assert!(
        !recognised.is_empty(),
        "no reference server was reachable, so this run proved nothing"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs UDP reference servers; name their ports in SCANOPY_LIVE_UDP_PORTS"]
async fn named_udp_probes_recognise_their_own_reference_server() {
    #[allow(clippy::disallowed_methods, reason = "Names the servers for this test")]
    let Ok(named) = std::env::var("SCANOPY_LIVE_UDP_PORTS") else {
        panic!(
            "set SCANOPY_LIVE_UDP_PORTS to the ports a UDP reference server is listening on, \
             e.g. SCANOPY_LIVE_UDP_PORTS=500,1194. Without it this test cannot tell a broken probe \
             from an absent server, so it refuses to report either."
        );
    };
    let expected: Vec<u16> = named
        .split(',')
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    assert!(
        !expected.is_empty(),
        "SCANOPY_LIVE_UDP_PORTS named no ports"
    );

    let ctx = context();
    let mut missed = Vec::new();
    let mut recognised = Vec::new();

    for (probe, port_type) in probe_runs()
        .into_iter()
        .filter(|(_, port)| port.is_udp() && expected.contains(&port.number()))
    {
        let port = port_type.number();
        match probe.run(&ctx, port_type).await {
            Ok(AppProbeOutcome::Answered { .. }) => recognised.push(port),
            _ => missed.push(port),
        }
    }

    eprintln!("recognised: {recognised:?}");
    assert!(
        missed.is_empty(),
        "a UDP reference server was said to be listening on these ports and the probe did not \
         recognise it: {missed:?}"
    );
}

/// Small helper so an `Err` from a probe reads the same as a miss in the failure output.
trait PushAndNote {
    fn push_and_note(&mut self, port: u16, error: anyhow::Error);
}

impl PushAndNote for Vec<u16> {
    fn push_and_note(&mut self, port: u16, error: anyhow::Error) {
        eprintln!("probe on {port} errored: {error}");
        self.push(port);
    }
}
