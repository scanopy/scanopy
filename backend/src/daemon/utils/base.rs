use crate::daemon::discovery::integration::container::ContainerRuntime;
use crate::daemon::discovery::integration::container::interfaces::RuntimeNetworks;
use crate::server::interfaces::r#impl::base::{
    IfAdminStatus, IfOperStatus, Interface, InterfaceBase, if_type,
};
use crate::server::ip_addresses::r#impl::base::{
    IPAddress, IPAddressBase, MacEvidence, MacEvidenceValue, is_unset_mac, mac_of,
};
use crate::server::shared::attribution::AttributeSource;
use crate::server::subnets::r#impl::base::{Subnet, SubnetTypeAttributed};
use anyhow::Error;
use anyhow::anyhow;
use async_trait::async_trait;
use bollard::query_parameters::ListNetworksOptions;
use bollard::{API_DEFAULT_VERSION, Docker};
use cidr::IpCidr;
use local_ip_address::local_ip;
use mac_address::MacAddress;
// net-route has no BSD support; FreeBSD/OpenBSD use netdev instead (see
// `get_own_routing_table_gateway_ips`). Keep the import off BSD so net-route is never compiled there.
#[cfg(not(any(target_os = "freebsd", target_os = "openbsd")))]
use net_route::Handle;
use pnet::ipnetwork::IpNetwork;
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;

use crate::server::services::r#impl::patterns::is_router_gateway;
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

/// Negotiate the container daemon's API version after a successful ping.
///
/// bollard pins `API_DEFAULT_VERSION` and never negotiates, so it talks to a daemon's
/// Docker-compatible API using its newest response models. Podman's compat layer advertises
/// an older Docker API level, so those newer models can fail to deserialize — surfacing as
/// "no containers found." Negotiating downgrades the client to the daemon's advertised
/// version. `Docker` is cheaply cloneable (Arc internally), so we clone before negotiating
/// and fall back to the original default-version client if the `/version` call fails.
///
/// Best-effort and capped by a short timeout: the client is fully usable on the default
/// version, so a slow/unresponsive `/version` (e.g. a sluggish `podman machine` VM) must not
/// stall discovery. Without this cap the call inherits bollard's connect timeout (up to 120s),
/// which blocks every scan for two minutes before falling back.
const NEGOTIATE_VERSION_TIMEOUT: Duration = Duration::from_secs(5);

async fn negotiate_container_api_version(client: Docker) -> Docker {
    match tokio::time::timeout(
        NEGOTIATE_VERSION_TIMEOUT,
        client.clone().negotiate_version(),
    )
    .await
    {
        Ok(Ok(negotiated)) => negotiated,
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "Container API version negotiation failed; using default version");
            client
        }
        Err(_) => {
            tracing::warn!(
                timeout_secs = NEGOTIATE_VERSION_TIMEOUT.as_secs(),
                "Container API version negotiation timed out; using default version"
            );
            client
        }
    }
}

pub const SCAN_TIMEOUT: Duration = Duration::from_millis(800);

/// The daemon host's own NICs, after the `--interfaces` filter.
///
/// Container bridges stay in: which of them a runtime owns is read from the runtime's API by the
/// session (`session_subnets`), never guessed from an interface name.
///
/// Shared by `get_own_interfaces` (which keeps the addresses), `own_nics_as_interfaces` (which
/// keeps the ports), and the DCP sweep (`network::dcp`, which needs raw `NetworkInterface`s rather
/// than either derived shape) — `pub(crate)` so all three can never disagree about which NICs
/// belong to this host.
pub(crate) fn filtered_own_nics(
    interface_filter: &[String],
) -> Vec<pnet::datalink::NetworkInterface> {
    let nics = pnet::datalink::interfaces();
    if interface_filter.is_empty() {
        return nics;
    }
    select_own_nics(
        nics,
        &PlatformDaemonUtils::interface_aliases(),
        interface_filter,
    )
}

/// The names of the host's NICs, each of which selects its NIC in `interface_filter`.
pub(crate) fn own_nic_names() -> Vec<String> {
    let aliases = PlatformDaemonUtils::interface_aliases();
    pnet::datalink::interfaces()
        .iter()
        .map(|nic| nic_name(nic, &aliases).clone())
        .collect()
}

/// A NIC's alias, or its own name when it has no alias.
fn nic_name<'a>(
    nic: &'a pnet::datalink::NetworkInterface,
    aliases: &'a HashMap<String, String>,
) -> &'a String {
    aliases.get(&nic.name).unwrap_or(&nic.name)
}

/// The warning for an `--interfaces` filter that left the daemon with no interface, or `None`
/// when no filter is set or it matched. `present` names the interfaces the host has, and is only
/// read when the warning is raised.
pub(crate) fn interface_filter_warning(
    interface_filter: &[String],
    matched: &[pnet::datalink::NetworkInterface],
    present: impl FnOnce() -> Vec<String>,
) -> Option<crate::daemon::discovery::types::warnings::DiscoveryWarning> {
    (!interface_filter.is_empty() && matched.is_empty()).then(|| {
        crate::daemon::discovery::types::warnings::DiscoveryWarning::InterfaceFilterMatchedNothing {
            filters: interface_filter.to_vec(),
            interfaces: present(),
        }
    })
}

/// The NICs that `interface_filter` names, by name or by alias. Windows ignores case in adapter
/// names, so an alias matches in any case. Spaces around a value in `config.json` are ignored for an
/// alias too. Every other name has to match exactly.
fn select_own_nics(
    all_interfaces: Vec<pnet::datalink::NetworkInterface>,
    aliases: &HashMap<String, String>,
    interface_filter: &[String],
) -> Vec<pnet::datalink::NetworkInterface> {
    let filtered: Vec<_> = all_interfaces
        .into_iter()
        .filter(|nic| {
            let alias = aliases.get(&nic.name).map(|alias| alias.to_lowercase());
            interface_filter.iter().any(|value| {
                value == &nic.name || alias.as_ref() == Some(&value.trim().to_lowercase())
            })
        })
        .collect();

    // A filter that matches nothing is reported on the run by `interface_filter_warning`.
    tracing::debug!(
        filter = ?interface_filter,
        matched = filtered.len(),
        "Filtered interfaces by the --interfaces setting"
    );

    filtered
}

/// A digest of the IPv4 networks on `nics`, by interface name, in an order that does not depend
/// on how the OS lists them. Each status report carries it, and the server classifies the
/// daemon's interfaced subnets again when it changes. IPv6 is left out because no subnet is made
/// from it, and a veth's link-local address would otherwise change it on every container restart.
pub(crate) fn interfaces_fingerprint(nics: &[pnet::datalink::NetworkInterface]) -> String {
    use sha2::{Digest, Sha256};

    let mut pairs: Vec<String> = nics
        .iter()
        .flat_map(|nic| {
            nic.ips.iter().filter_map(move |ip| match ip {
                IpNetwork::V4(v4) => Some(format!("{} {}/{}", nic.name, v4.network(), v4.prefix())),
                IpNetwork::V6(_) => None,
            })
        })
        .collect();
    pairs.sort();
    pairs.dedup();
    let digest = Sha256::digest(pairs.join("\n").as_bytes());
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// The addresses on `nics`, the subnets they sit in, and each subnet's MAC. A NIC with an alias
/// gives it to its addresses as their name, and to its subnet to guess a type from.
pub(crate) fn own_addresses_from_nics(
    nics: Vec<pnet::datalink::NetworkInterface>,
    aliases: &HashMap<String, String>,
    site_id: Uuid,
) -> (
    Vec<IPAddress>,
    Vec<Subnet>,
    HashMap<IpCidr, Option<MacAddress>>,
) {
    tracing::debug!(
        interface_count = nics.len(),
        "Enumerating network ip_addresses"
    );

    for nic in &nics {
        tracing::debug!(
            name = %nic.name,
            index = nic.index,
            is_up = nic.is_up(),
            is_loopback = nic.is_loopback(),
            mac = ?nic.mac,
            ips = ?nic.ips,
            flags = nic.flags,
            "Found ip_address"
        );
    }

    // First pass: collect all interface data and potential subnets
    let mut potential_subnets: Vec<(String, IpNetwork)> = Vec::new();
    let mut interface_data: Vec<(String, IpAddr, Option<MacEvidence>)> = Vec::new();

    for nic in nics.into_iter() {
        let name = nic_name(&nic, aliases).clone();
        // The daemon reading its own NIC.
        let mac_address = nic_mac(&nic)
            .map(|m| MacEvidence::new(MacEvidenceValue(m), AttributeSource::DaemonSelfReport));

        for ip in nic.ips.iter() {
            // APIPA (169.254.x.x) is defined as exactly /16 by RFC 3927.
            // Windows can report bogus prefixes (e.g. /0) via pnet — correct them.
            let ip = match ip {
                IpNetwork::V4(v4)
                    if v4.ip().octets()[0] == 169
                        && v4.ip().octets()[1] == 254
                        && v4.prefix() != 16 =>
                {
                    tracing::warn!(
                        ip = %v4.ip(),
                        reported_prefix = v4.prefix(),
                        "Correcting APIPA ip_address prefix to /16"
                    );
                    IpNetwork::V4(pnet::ipnetwork::Ipv4Network::new(v4.ip(), 16).unwrap_or(*v4))
                }
                other => *other,
            };
            if is_unusable_own_address(&ip) {
                tracing::warn!(
                    interface = %name,
                    ip = %ip,
                    "Ignoring an interface address that is unspecified or a broadcast address"
                );
                continue;
            }
            interface_data.push((name.clone(), ip.ip(), mac_address.clone()));
            potential_subnets.push((name.clone(), ip));
        }
    }

    // Second pass: create unique subnets from valid networks
    let mut subnet_map: HashMap<IpCidr, Subnet> = HashMap::new();

    for (interface_name, ip_network) in potential_subnets {
        if let Some(subnet) = Subnet::from_discovery(
            interface_name,
            &ip_network,
            site_id,
            AttributeSource::DaemonSelfReport,
        ) {
            subnet_map.entry(*subnet.base.cidr).or_insert(subnet);
        }
    }

    // Third pass: assign all ip_addresses to appropriate subnets
    let mut ip_addresses = Vec::new();
    let mut cidr_to_mac = HashMap::new();

    for (interface_name, ip_addr, mac_address) in interface_data {
        // Find which subnet this IP belongs to
        if let Some(subnet) = subnet_map
            .values()
            .filter(|s| s.base.cidr.contains(&ip_addr))
            .max_by_key(|s| s.base.cidr.network_length())
        {
            // A broadcast address reported with a prefix that hides it (`.255/0`, `.255/32`)
            // passes the first pass and is caught against the subnet it would be filed under.
            if is_broadcast_of(&subnet.base.cidr, ip_addr) {
                tracing::warn!(
                    interface = %interface_name,
                    ip = %ip_addr,
                    cidr = %subnet.base.cidr,
                    "Ignoring an interface address that is its subnet's broadcast address"
                );
                continue;
            }
            cidr_to_mac
                .entry(*subnet.base.cidr)
                .and_modify(|existing: &mut Option<MacAddress>| {
                    // Prefer a valid MAC over None
                    if existing.is_none() && mac_address.is_some() {
                        *existing = mac_of(&mac_address);
                    }
                })
                .or_insert(mac_of(&mac_address));

            ip_addresses.push(IPAddress::new(IPAddressBase {
                site_id: subnet.base.site_id,
                host_id: Uuid::nil(), // Placeholder - server will set correct host_id
                name: Some(interface_name),
                subnet_id: subnet.id,
                ip_address: ip_addr,
                mac_address,
                position: ip_addresses.len() as i32,
                ip_address_source: AttributeSource::DaemonSelfReport,
            }));
        }
    }

    let subnets: Vec<Subnet> = subnet_map.into_values().collect();

    (ip_addresses, subnets, cidr_to_mac)
}

/// Whether an address a NIC reports is not one the host can be reached at: `0.0.0.0`,
/// `255.255.255.255`, or the broadcast address of its own network. Windows has reported each
/// of these on a live adapter, and stored as the daemon host's own they became a subnet to sweep
/// and an address its credentials were tried at.
fn is_unusable_own_address(network: &IpNetwork) -> bool {
    match network {
        IpNetwork::V4(v4) => {
            v4.ip().is_unspecified()
                || v4.ip().is_broadcast()
                || (v4.prefix() <= 30 && v4.ip() == v4.broadcast())
        }
        IpNetwork::V6(v6) => v6.ip().is_unspecified(),
    }
}

/// Whether `ip` is the broadcast address of `cidr`. A /31 or /32 has none: RFC 3021 uses both
/// addresses of a /31 as hosts.
fn is_broadcast_of(cidr: &IpCidr, ip: IpAddr) -> bool {
    match (cidr, ip) {
        (IpCidr::V4(v4), IpAddr::V4(addr)) => {
            v4.network_length() <= 30 && v4.last_address() == addr
        }
        _ => false,
    }
}

/// One of this host's NICs, as an `Interface` row.
///
/// **Nothing here is typed as a physical port, deliberately.** `pnet` reports flags, not an
/// IANAifType, and the flags do not separate a real NIC from a virtual one: on a Mac, `en0` and
/// each of `en1`-`en6`, `bridge0`, `awdl0`, `llw0`, `ap1` and `anpi0/1/3` all report `8863`
/// (`UP,BROADCAST,SMART,RUNNING,SIMPLEX,MULTICAST`) — identical. Typing them `ethernetCsmaCd` put
/// fifteen ports on the daemon host in the L2 view, of which one was real. Linux is milder but the
/// same shape (`veth` pairs, bond members, VLAN sub-interfaces).
///
/// So loopback and point-to-point are recorded honestly from the flags, and everything else is
/// `propVirtual` — an admission that we do not know. It costs nothing the rows exist for:
/// `find_host_by_mac`'s interface tier applies no `if_type` filter, so a chassis MAC still resolves
/// to this host. It only stops them being drawn, and `l2_builder` draws any interface that has a
/// resolved neighbour regardless of type — so a NIC lights up exactly when something authoritative
/// says it is cabled.
fn nic_to_interface(
    nic: &pnet::datalink::NetworkInterface,
    alias: Option<&String>,
    site_id: Uuid,
    host_id: Uuid,
) -> Interface {
    let if_type = if nic.is_loopback() {
        if_type::SOFTWARE_LOOPBACK
    } else if nic.is_point_to_point() {
        if_type::TUNNEL
    } else {
        if_type::PROP_VIRTUAL
    };

    Interface::new(InterfaceBase {
        host_id,
        site_id,
        if_index: Some(nic.index as i32),
        if_descr: Some(nic.name.clone()),
        // The server matches stored rows on this, so it keeps the name earlier daemons sent.
        if_name: Some(nic.name.clone()),
        if_alias: alias.cloned(),
        if_type: Some(if_type),
        speed_bps: None,
        admin_status: Some(IfAdminStatus::Up),
        oper_status: Some(if nic.is_up() {
            IfOperStatus::Up
        } else {
            IfOperStatus::Down
        }),
        // The daemon reading its own NIC — the host it runs on, not one it asked about.
        mac_address: nic_mac(nic)
            .map(|m| MacEvidence::new(MacEvidenceValue(m), AttributeSource::DaemonSelfReport)),
        // Never set from here, exactly as the SNMP path doesn't (`snmp/mod.rs`). The ids the
        // daemon mints for its own `IPAddress` rows do not survive submission — the server matches
        // incoming addresses to the rows it already holds and keeps *their* ids. It builds an
        // `ip_address_id_remap` for precisely this (`hosts/service/create.rs`), but applies it to
        // credential assignments and bindings only, never to interfaces. Pointing at a minted id
        // therefore violates `interfaces_ip_address_id_fkey` and fails the whole submission, which
        // took self-report down with it: the phase never returned `Ok`, so `has_self_reported` was
        // never set, so every later scan retried self-report and the daemon-host interface phase
        // was never reached at all.
        ip_address_id: None,
        // Not an SNMP walk — no ipAddrTable to read, so this signal is unavailable here.
        ip_configured: false,
        neighbor_candidates: Vec::new(),
        fdb_macs: None,
        native_vlan_id: None,
        vlan_ids: None,
        vlan_membership_source: AttributeSource::Unspecified,
        interface_source: AttributeSource::DaemonSelfReport,
    })
}

/// A NIC's MAC, or `None` for the all-zero placeholder several platforms report.
fn nic_mac(iface: &pnet::datalink::NetworkInterface) -> Option<MacAddress> {
    iface
        .mac
        .map(|mac| MacAddress::new(mac.octets()))
        .filter(|mac| !is_unset_mac(mac))
}

/// Cross-platform system utilities trait
#[async_trait]
pub trait DaemonUtils {
    fn new() -> Self;

    /// The name the user sees for each interface, keyed by `NetworkInterface::name`. Empty on a
    /// platform where the two are the same.
    fn interface_aliases() -> HashMap<String, String> {
        HashMap::new()
    }

    fn get_own_ip_address(&self) -> Result<IpAddr, Error> {
        match local_ip() {
            Ok(ip) => {
                tracing::debug!(ip = %ip, "Detected local IP address");
                Ok(ip)
            }
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    "Failed to detect local IP address. This may occur in MACVLAN containers \
                     or environments without a default route."
                );
                Err(anyhow!("Failed to get local IP address: {}", e))
            }
        }
    }

    fn get_own_mac_address(&self) -> Result<Option<MacAddress>, Error> {
        mac_address::get_mac_address().map_err(|e| anyhow!("Failed to get own MAC address: {}", e))
    }

    fn get_own_hostname(&self) -> Option<String> {
        hostname::get()
            .ok()
            .map(|os_str| os_str.to_string_lossy().into_owned())
    }

    async fn get_own_interfaces(
        &self,
        site_id: Uuid,
        interface_filter: &[String],
    ) -> Result<
        (
            Vec<IPAddress>,
            Vec<Subnet>,
            HashMap<IpCidr, Option<MacAddress>>,
        ),
        Error,
    > {
        Ok(own_addresses_from_nics(
            filtered_own_nics(interface_filter),
            &Self::interface_aliases(),
            site_id,
        ))
    }

    /// The daemon host's own NICs as `Interface` rows, linked to the addresses they carry.
    ///
    /// The daemon host had none until now. Nothing else creates them: only the SNMP, UniFi and
    /// Instant On integrations build `InterfaceBase`, and none of those looks at the machine the
    /// daemon runs on. That absence is what breaks L2 resolution for the daemon host — a switch's
    /// `lldpRemChassisId` for a Linux server is lldpd's *primary* MAC, which need not belong to
    /// any NIC that carries an address Scanopy recorded, so `find_host_by_mac` falls through the
    /// `ip_addresses` tier and finds nothing on the `interfaces` tier to fall through *to*. That
    /// tier matches on MAC alone, with no `if_type` filter and collapsing to distinct hosts, so
    /// one row per NIC is enough for whichever MAC lldpd picked to name this host.
    ///
    /// See `nic_to_interface` for how a NIC is typed.
    fn own_nics_as_interfaces(
        &self,
        site_id: Uuid,
        host_id: Uuid,
        interface_filter: &[String],
    ) -> Vec<Interface> {
        let aliases = Self::interface_aliases();
        filtered_own_nics(interface_filter)
            .into_iter()
            .map(|nic| nic_to_interface(&nic, aliases.get(&nic.name), site_id, host_id))
            .collect()
    }

    async fn new_docker_client(
        &self,
        docker_proxy: Result<Option<String>, Error>,
        docker_proxy_ssl_info: Result<Option<(String, String, String)>, Error>,
    ) -> Result<Docker, Error> {
        use tokio::time::timeout;

        const DOCKER_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

        tracing::debug!("Creating Docker client connection");
        let start = std::time::Instant::now();

        let client = if let Ok(Some(docker_proxy)) = docker_proxy {
            tracing::debug!(proxy = %docker_proxy, "Using Docker proxy");
            if docker_proxy.contains("https://")
                && let Ok(Some((cert, key, chain))) = docker_proxy_ssl_info
            {
                let cert_path = PathBuf::from(cert);
                let key_path = PathBuf::from(key);
                let chain_path = PathBuf::from(chain);

                Docker::connect_with_ssl(
                    &docker_proxy,
                    &key_path,
                    &cert_path,
                    &chain_path,
                    15,
                    API_DEFAULT_VERSION,
                )
                .map_err(|e| anyhow::Error::new(e).context("Failed to connect to Docker"))?
            } else {
                Docker::connect_with_http(&docker_proxy, 4, API_DEFAULT_VERSION)
                    .map_err(|e| anyhow::Error::new(e).context("Failed to connect to Docker"))?
            }
        } else {
            tracing::debug!("Using Docker local defaults");
            Docker::connect_with_local_defaults()
                .map_err(|e| anyhow::Error::new(e).context("Failed to connect to Docker"))?
        };

        // Ping Docker with retry and exponential backoff
        const MAX_PING_ATTEMPTS: u32 = 3;
        let mut last_error = None;
        for attempt in 1..=MAX_PING_ATTEMPTS {
            match timeout(DOCKER_CONNECT_TIMEOUT, client.ping()).await {
                Ok(Ok(_)) => {
                    tracing::debug!(
                        elapsed_ms = start.elapsed().as_millis(),
                        attempt,
                        "Docker client connected successfully"
                    );
                    return Ok(negotiate_container_api_version(client).await);
                }
                Ok(Err(e)) => {
                    let rendered = e.to_string();
                    // Keep the bollard error itself, not its text. `AttemptOutcome`'s
                    // classification downcasts to it to tell a refused credential from an
                    // unreachable socket, and a formatted string discards that.
                    last_error = Some(anyhow::Error::new(e).context("Docker ping failed"));
                    let e = rendered;
                    if attempt < MAX_PING_ATTEMPTS {
                        let backoff = Duration::from_millis(500 * 2u64.pow(attempt - 1));
                        tracing::warn!(
                            attempt,
                            backoff_ms = backoff.as_millis(),
                            error = %e,
                            "Docker ping failed, retrying"
                        );
                        tokio::time::sleep(backoff).await;
                    }
                }
                Err(_) => {
                    last_error = Some(anyhow::anyhow!(
                        "Docker connection timed out after {DOCKER_CONNECT_TIMEOUT:?}"
                    ));
                    if attempt < MAX_PING_ATTEMPTS {
                        let backoff = Duration::from_millis(500 * 2u64.pow(attempt - 1));
                        tracing::warn!(
                            attempt,
                            backoff_ms = backoff.as_millis(),
                            "Docker ping timed out, retrying"
                        );
                        tokio::time::sleep(backoff).await;
                    }
                }
            }
        }
        tracing::warn!(
            elapsed_ms = start.elapsed().as_millis(),
            "Docker ping failed after {} attempts",
            MAX_PING_ATTEMPTS
        );
        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("Docker connection failed")))
    }

    /// Connect to a container runtime's local Unix socket via bollard's
    /// Docker-compatible client. `Some(path)` connects to an explicit socket.
    /// `None` falls back to bollard's Docker defaults (`DOCKER_HOST` /
    /// `/var/run/docker.sock`) — valid ONLY for `ContainerRuntime::Docker`. For
    /// `Podman`, a `None` path is an error: Podman must never silently connect to
    /// the Docker socket (which would discover Docker containers as Podman). Pings
    /// to verify before returning.
    async fn new_container_socket_client(
        &self,
        runtime: ContainerRuntime,
        socket_path: Option<String>,
    ) -> Result<Docker, Error> {
        use tokio::time::timeout;

        const DOCKER_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
        const MAX_PING_ATTEMPTS: u32 = 3;

        let start = std::time::Instant::now();
        let client = match (&socket_path, runtime) {
            (Some(path), _) => {
                tracing::debug!(socket = %path, runtime = runtime.label(), "Connecting to container socket");
                Docker::connect_with_socket(path, 120, API_DEFAULT_VERSION).map_err(|e| {
                    anyhow::anyhow!("Failed to connect to container socket {}: {}", path, e)
                })?
            }
            // No explicit path: only Docker may use bollard's local defaults.
            (None, ContainerRuntime::Docker) => {
                tracing::debug!("Using Docker local defaults");
                Docker::connect_with_local_defaults()
                    .map_err(|e| anyhow::Error::new(e).context("Failed to connect to Docker"))?
            }
            // Podman with no resolved socket: fail cleanly rather than fall back to
            // the Docker default socket.
            (None, ContainerRuntime::Podman) => {
                let checked = if cfg!(windows) {
                    r"CONTAINER_HOST and \\.\pipe\podman-machine-default"
                } else {
                    "CONTAINER_HOST, /run/podman/podman.sock and $XDG_RUNTIME_DIR/podman/podman.sock"
                };
                return Err(anyhow::anyhow!(
                    "No Podman socket found — checked {checked}. Set the credential's socket path \
                     or CONTAINER_HOST to the Podman socket."
                ));
            }
        };

        let mut last_error = None;
        for attempt in 1..=MAX_PING_ATTEMPTS {
            match timeout(DOCKER_CONNECT_TIMEOUT, client.ping()).await {
                Ok(Ok(_)) => return Ok(negotiate_container_api_version(client).await),
                Ok(Err(e)) => {
                    last_error = Some(format!("Container socket ping failed: {}", e));
                }
                Err(_) => {
                    last_error = Some(format!(
                        "Container socket connection timed out after {:?}",
                        DOCKER_CONNECT_TIMEOUT
                    ));
                }
            }
            if attempt < MAX_PING_ATTEMPTS {
                let backoff = Duration::from_millis(500 * 2u64.pow(attempt - 1));
                tokio::time::sleep(backoff).await;
            }
        }
        tracing::debug!(
            elapsed_ms = start.elapsed().as_millis(),
            "Container socket ping failed after {} attempts",
            MAX_PING_ATTEMPTS
        );
        Err(anyhow::anyhow!(last_error.unwrap_or_else(|| {
            "Container socket connection failed".to_string()
        })))
    }

    /// The runtime's networks as subnets, with the listing's network IDs, which bind container
    /// endpoints to them.
    async fn get_subnets_from_docker_networks(
        &self,
        site_id: Uuid,
        client: &Docker,
        runtime: ContainerRuntime,
        runtime_service_id: Uuid,
    ) -> Result<(Vec<Subnet>, RuntimeNetworks), Error> {
        let listing = client.list_networks(None::<ListNetworksOptions>).await?;
        Ok(runtime.subnets_from_networks(site_id, listing, runtime_service_id))
    }

    /// Collect all gateway IPs from the host routing table.
    ///
    /// Uses `net-route` on linux/macos/windows and `netdev` on FreeBSD/OpenBSD (net-route has no
    /// BSD cfg arm). Both arms return the same shape — every distinct routing-table gateway — so
    /// callers are platform-agnostic.
    #[cfg(not(any(target_os = "freebsd", target_os = "openbsd")))]
    async fn get_own_routing_table_gateway_ips(&self) -> Result<Vec<IpAddr>, Error> {
        let routing_handle = Handle::new()?;
        let routes = routing_handle.list().await?;

        Ok(routes
            .into_iter()
            .filter_map(|r| match r.gateway {
                Some(gateway) if gateway != r.destination => Some(gateway),
                _ => None,
            })
            .filter(is_router_gateway)
            .collect())
    }

    /// BSD variant: net-route lacks BSD cfg arms, so use netdev, which does BSD gateway discovery
    /// via `libc`/sysctl in-code. Each interface exposes its gateway's v4/v6 addresses; the union
    /// reproduces the "all routing-table gateways" set the net-route arm returns.
    ///
    /// Hardware-validation note: confirm on a multi-homed FreeBSD host that this matches the full
    /// gateway set; if netdev under-reports, fall back to a `sysctl(NET_RT_DUMP)` route reader
    /// isolated to this cfg arm.
    #[cfg(any(target_os = "freebsd", target_os = "openbsd"))]
    async fn get_own_routing_table_gateway_ips(&self) -> Result<Vec<IpAddr>, Error> {
        let gateways = netdev::get_interfaces()
            .into_iter()
            .filter_map(|iface| iface.gateway)
            .flat_map(|gw| {
                gw.ipv4
                    .into_iter()
                    .map(IpAddr::V4)
                    .chain(gw.ipv6.into_iter().map(IpAddr::V6))
                    .collect::<Vec<_>>()
            })
            .filter(is_router_gateway)
            .collect();

        Ok(gateways)
    }

    /// Hosts this platform deep-scans at once under `fd_limit`. See [`deep_scan_concurrency`].
    fn deep_scan_concurrency_at(
        &self,
        fd_limit: usize,
        port_batch_size: usize,
        arp_subnet_count: usize,
    ) -> usize;

    /// Bytes of memory the daemon can still take, or `None` where this platform doesn't say.
    fn available_memory(&self) -> Option<u64> {
        None
    }
}

/// The file-descriptor limit the daemon raises its own soft limit to at startup, when the hard
/// limit allows it.
pub const TARGET_FD_LIMIT: usize = 10_240;

/// How many file descriptors this process may have open: its soft limit. No limit reads as
/// `usize::MAX`.
#[cfg(unix)]
pub fn fd_limit() -> usize {
    rustix::process::getrlimit(rustix::process::Resource::Nofile)
        .current
        .map_or(usize::MAX, |limit| {
            usize::try_from(limit).unwrap_or(usize::MAX)
        })
}

/// Windows has no per-process descriptor limit to read or raise, so this is the limit a Unix daemon
/// raises itself to, and the deep scan runs at the same concurrency on both.
///
/// A socket is a kernel handle, and a process may hold 2^24 of them (Russinovich, "Pushing the
/// Limits of Windows: Handles"). The bound that applies first is the dynamic TCP port range,
/// 49152-65535 since Vista (16,384 ports, Microsoft KB 929851). At this limit the deep scan holds
/// about 38 hosts x 260 sockets = 9,880 at once, inside that range. A probe to a closed port ends in
/// a reset and leaves no TIME_WAIT behind to hold its port.
#[cfg(windows)]
pub fn fd_limit() -> usize {
    TARGET_FD_LIMIT
}

/// Hosts a daemon deep-scans at once under `fd_limit`.
///
/// `base_reserved` is what the platform sets aside before any host is scanned: the standard
/// streams, HTTP client connections for endpoints (50), the container socket and other daemon
/// operations (50), async channels (50) and a safety buffer (50). Each ARP subnet holds two more
/// (tx and rx). Each deep-scanned host then takes `port_batch_size` TCP connections, up to 50
/// endpoint requests, and about 10 UDP probes (SNMP, DNS, NTP, DHCP, BACnet).
///
/// `cap_low_limits` holds a limit under 512 to two hosts at once, for platforms whose default
/// soft limit is 256.
pub fn deep_scan_concurrency(
    fd_limit: usize,
    port_batch_size: usize,
    arp_subnet_count: usize,
    base_reserved: usize,
    cap_low_limits: bool,
) -> usize {
    let available = fd_limit.saturating_sub(base_reserved + arp_subnet_count * 2);
    let endpoint_batch = (port_batch_size / 2).min(50);
    let fds_per_deep_host = port_batch_size + endpoint_batch + 10;
    let concurrency = std::cmp::max(1, available / fds_per_deep_host.max(1));
    if cap_low_limits && fd_limit < 512 {
        concurrency.min(2)
    } else {
        concurrency
    }
}

/// Kernel and process memory one open probe connection takes. Measured at 38 to 1,000 hosts at once,
/// on addresses that don't answer, so TLS and response buffers aren't in it.
const MEMORY_PER_CONNECTION: u64 = 9 << 10;

/// Memory a host being deep-scanned takes besides its connections, measured the same way.
const MEMORY_PER_HOST: u64 = 250 << 10;

/// Hosts a daemon can deep-scan at once in half of `available` bytes of memory. The other half is
/// for what runs beside the probes, on the daemon and on its machine.
///
/// A host counts with its port batch alone, where [`deep_scan_concurrency`] adds the endpoint
/// requests and UDP probes: those run after the port scan, when its connections are closed.
pub fn deep_scan_concurrency_in_memory(available: u64, port_batch_size: usize) -> usize {
    let per_host = MEMORY_PER_HOST + port_batch_size as u64 * MEMORY_PER_CONNECTION;
    usize::try_from(available / 2 / per_host)
        .unwrap_or(usize::MAX)
        .max(1)
}

/// Hosts to deep-scan at once, and the warning for a file-descriptor limit that holds them back.
///
/// Takes the hosts that fit under `fd_limit`, under [`TARGET_FD_LIMIT`], and in memory. Where the
/// memory isn't known, a limit above the target gains nothing: it says how many files the daemon
/// may open, not whether there is memory for them. Both numbers in the warning fit in memory, so
/// it never advises a limit that wouldn't help.
pub fn deep_scan_limits(
    fd_limit: usize,
    by_fd_limit: usize,
    by_target_fd_limit: usize,
    by_memory: Option<usize>,
) -> (
    usize,
    Option<crate::daemon::discovery::types::warnings::DiscoveryWarning>,
) {
    let most = by_memory.unwrap_or(by_target_fd_limit);
    let concurrency = by_fd_limit.min(most);
    let expected = by_target_fd_limit.min(most);
    (
        concurrency,
        deep_scan_concurrency_warning(fd_limit, concurrency, expected),
    )
}

/// The warning for a file-descriptor limit that holds deep-scan concurrency below what the daemon
/// reaches at [`TARGET_FD_LIMIT`], or `None` when the limit is not what constrains it.
fn deep_scan_concurrency_warning(
    fd_limit: usize,
    concurrency: usize,
    expected_concurrency: usize,
) -> Option<crate::daemon::discovery::types::warnings::DiscoveryWarning> {
    (fd_limit < TARGET_FD_LIMIT && concurrency < expected_concurrency).then(|| {
        crate::daemon::discovery::types::warnings::DiscoveryWarning::DeepScanConcurrencyReduced {
            fd_limit: fd_limit as u64,
            concurrency: u32::try_from(concurrency).unwrap_or(u32::MAX),
            expected_concurrency: u32::try_from(expected_concurrency).unwrap_or(u32::MAX),
        }
    })
}

#[cfg(test)]
mod scan_warning_tests {
    use super::*;
    use crate::daemon::discovery::types::warnings::DiscoveryWarning;

    /// The default port batch size, and no ARP subnets open.
    fn concurrency_at(fd_limit: usize) -> usize {
        deep_scan_concurrency(fd_limit, 200, 0, 203, false)
    }

    /// A container's common default of 1,024 leaves room for three hosts at once where the
    /// daemon's own target allows 38.
    #[test]
    fn a_low_fd_limit_cuts_deep_scan_concurrency_and_says_by_how_much() {
        let (concurrency, expected) = (concurrency_at(1024), concurrency_at(TARGET_FD_LIMIT));
        assert!(concurrency < expected);

        assert_eq!(
            deep_scan_concurrency_warning(1024, concurrency, expected),
            Some(DiscoveryWarning::DeepScanConcurrencyReduced {
                fd_limit: 1024,
                concurrency: concurrency as u32,
                expected_concurrency: expected as u32,
            })
        );
    }

    #[test]
    fn a_limit_at_or_above_the_daemons_target_raises_nothing() {
        for fd_limit in [TARGET_FD_LIMIT, 65_535, 1_048_576] {
            let expected = concurrency_at(TARGET_FD_LIMIT);
            assert_eq!(
                deep_scan_concurrency_warning(fd_limit, concurrency_at(fd_limit), expected),
                None
            );
        }
    }

    #[test]
    fn less_memory_means_fewer_hosts_and_never_none() {
        let hosts = |megabytes: u64| deep_scan_concurrency_in_memory(megabytes << 20, 200);
        assert_eq!(hosts(0), 1);
        assert!(hosts(1) >= 1);
        assert!(hosts(200) < hosts(450));
        // What the hosts take stays inside the half they are given.
        assert!(hosts(450) as u64 * (MEMORY_PER_HOST + 200 * MEMORY_PER_CONNECTION) <= 225 << 20);
        // A smaller port batch opens fewer connections per host, so more hosts fit.
        assert!(deep_scan_concurrency_in_memory(450 << 20, 50) > hosts(450));
    }

    /// The limits for a daemon with `fd_limit`, and room in memory for `by_memory` hosts.
    fn limits(fd_limit: usize, by_memory: Option<usize>) -> (usize, Option<DiscoveryWarning>) {
        let by_target = concurrency_at(TARGET_FD_LIMIT);
        deep_scan_limits(fd_limit, concurrency_at(fd_limit), by_target, by_memory)
    }

    #[test]
    fn memory_holds_a_scan_back_without_blaming_the_file_limit() {
        assert_eq!(limits(1 << 20, Some(110)), (110, None));
        // 1,024 files are room for three hosts, but there is memory for only two.
        assert_eq!(limits(1024, Some(2)), (2, None));
    }

    #[test]
    fn a_low_file_limit_warns_with_the_number_that_memory_allows() {
        assert_eq!(
            limits(1024, Some(20)),
            (
                concurrency_at(1024),
                Some(DiscoveryWarning::DeepScanConcurrencyReduced {
                    fd_limit: 1024,
                    concurrency: concurrency_at(1024) as u32,
                    expected_concurrency: 20,
                })
            )
        );
    }

    #[test]
    fn unknown_memory_holds_a_high_file_limit_to_the_target() {
        let target = concurrency_at(TARGET_FD_LIMIT);
        assert_eq!(limits(1 << 20, None), (target, None));
        assert_eq!(limits(TARGET_FD_LIMIT, None), (target, None));
        assert!(limits(1024, None).1.is_some());
    }

    /// Under 512 a platform with a low default soft limit holds to two hosts however small the
    /// batch is.
    #[test]
    fn a_limit_under_512_is_held_to_two_hosts_where_the_platform_asks_for_it() {
        assert_eq!(deep_scan_concurrency(500, 16, 0, 203, true), 2);
        assert!(deep_scan_concurrency(500, 16, 0, 203, false) > 2);
    }

    #[test]
    fn an_interface_filter_that_matches_nothing_names_what_the_host_has() {
        let filter = vec!["eth9".to_string()];
        let present = || vec!["lo".to_string(), "eth0".to_string()];

        assert_eq!(
            interface_filter_warning(&filter, &[], present),
            Some(DiscoveryWarning::InterfaceFilterMatchedNothing {
                filters: vec!["eth9".to_string()],
                interfaces: vec!["lo".to_string(), "eth0".to_string()],
            })
        );
    }

    /// No filter means every interface, so an empty match there is a host with no interfaces,
    /// which the filter did not cause.
    #[test]
    fn no_interface_filter_raises_nothing() {
        assert_eq!(interface_filter_warning(&[], &[], Vec::new), None);
    }
}

/// Merge host (physical) and Docker subnets, giving host subnets precedence.
/// - Host subnets are always kept
/// - Docker subnets with CIDRs matching host subnets are dropped (host wins),
///   but if the dropped one was a container *bridge*, the host record adopts its
///   `subnet_type` and `virtualization`
///
/// The host record wins on identity (its CIDR and interface-derived name are
/// what the rest of discovery keys off), but its type is only a guess from an
/// interface name, whereas the Docker record's came from the runtime API. For a
/// bridge — a distinct L3 network the runtime owns — that authoritative
/// classification carries over, or the bridge would keep the guess and lose the
/// `virtualization` that scopes it to its owning runtime service.
///
/// MacVLAN/IpVLAN are deliberately excluded: they are not separate networks but
/// overlays on the physical LAN the host is already on, so the host's own
/// classification is the correct one and adopting theirs would relabel a real
/// LAN as a container network.
///
/// Callers that don't want DockerBridge subnets (e.g., self-report) should
/// filter them separately after calling this function.
pub fn merge_host_and_docker_subnets(
    host_subnets: Vec<Subnet>,
    docker_subnets: Vec<Subnet>,
) -> Vec<Subnet> {
    let host_cidrs: HashSet<IpCidr> = host_subnets.iter().map(|s| *s.base.cidr).collect();

    let mut authoritative: HashMap<IpCidr, (SubnetTypeAttributed, Option<Uuid>)> = HashMap::new();

    let filtered_docker: Vec<Subnet> = docker_subnets
        .into_iter()
        .filter(|s| {
            let dominated_by_host = host_cidrs.contains(&s.base.cidr);
            if dominated_by_host {
                tracing::debug!(
                    cidr = %s.base.cidr,
                    subnet_type = ?s.base.subnet_type,
                    "Filtering out Docker subnet (host takes precedence)"
                );
                if s.base.subnet_type().is_container_bridge() {
                    authoritative.insert(
                        *s.base.cidr,
                        (s.base.subnet_type.clone(), s.base.virtualization_service_id),
                    );
                }
            }
            !dominated_by_host
        })
        .collect();

    let host_subnets: Vec<Subnet> = host_subnets
        .into_iter()
        .map(|mut s| {
            if let Some((subnet_type, virtualization_service_id)) =
                authoritative.remove(&s.base.cidr)
            {
                // The runtime's type, with the runtime as its source.
                s.base.subnet_type = subnet_type;
                s.base.virtualization_service_id = virtualization_service_id;
            }
            s
        })
        .collect();

    [host_subnets, filtered_docker].concat()
}

/// The subnets a session creates and scans: this host's interface subnets merged with the
/// networks its container runtimes report, less the runtimes' own bridges, one per CIDR.
///
/// The runtime API is the only thing that types a bridge (`ContainerRuntime::subnet_from_network`).
/// With no runtime reachable, `runtime_subnets` is empty and every interface subnet is scanned as
/// an ordinary one.
pub fn session_subnets(host_subnets: Vec<Subnet>, runtime_subnets: Vec<Subnet>) -> Vec<Subnet> {
    let mut seen = HashSet::new();
    merge_host_and_docker_subnets(host_subnets, runtime_subnets)
        .into_iter()
        .filter(|s| !s.is_container_bridge_subnet())
        .filter(|s| seen.insert(*s.base.cidr))
        .collect()
}

#[cfg(target_os = "linux")]
use crate::daemon::utils::linux::LinuxDaemonUtils;
#[cfg(target_os = "linux")]
pub type PlatformDaemonUtils = LinuxDaemonUtils;

#[cfg(target_os = "macos")]
use crate::daemon::utils::macos::MacOsDaemonUtils;
#[cfg(target_os = "macos")]
pub type PlatformDaemonUtils = MacOsDaemonUtils;

#[cfg(target_family = "windows")]
use crate::daemon::utils::windows::WindowsDaemonUtils;
#[cfg(target_family = "windows")]
pub type PlatformDaemonUtils = WindowsDaemonUtils;

#[cfg(target_os = "freebsd")]
use crate::daemon::utils::bsd::BsdDaemonUtils;
#[cfg(target_os = "freebsd")]
pub type PlatformDaemonUtils = BsdDaemonUtils;

pub fn create_system_utils() -> PlatformDaemonUtils {
    PlatformDaemonUtils::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::shared::attribution::AttributeSource;
    use crate::server::shared::storage::traits::Storable;
    use crate::server::shared::types::entities::EntitySource;
    use crate::server::subnets::r#impl::base::SubnetBase;
    use crate::server::subnets::r#impl::base::{SubnetCidr, SubnetCidrValue};
    use crate::server::subnets::r#impl::base::{SubnetName, SubnetTypeAttributed};
    use crate::server::subnets::r#impl::types::SubnetType;
    use pnet::datalink::NetworkInterface;
    use std::str::FromStr;

    fn make_subnet(cidr: &str, subnet_type: SubnetType) -> Subnet {
        Subnet::new(SubnetBase {
            vlan_ids: Vec::new(),
            cidr: SubnetCidr::new(
                SubnetCidrValue(IpCidr::from_str(cidr).unwrap()),
                AttributeSource::DaemonSelfReport,
            ),
            site_id: Uuid::nil(),
            name: SubnetName::unattributed(String::new()),
            description: None,
            subnet_type: SubnetTypeAttributed::unattributed(subnet_type),
            virtualization_service_id: None,
            source: EntitySource::Manual,
            tags: Vec::new(),
        })
    }

    #[test]
    fn macvlan_overlap_keeps_physical_only() {
        let host = vec![make_subnet("192.168.1.0/24", SubnetType::Lan)];
        let docker = vec![make_subnet("192.168.1.0/24", SubnetType::MacVlan)];

        let result = merge_host_and_docker_subnets(host, docker);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].base.subnet_type(), SubnetType::Lan);
    }

    #[test]
    fn docker_bridge_kept_when_no_overlap() {
        let host = vec![];
        let docker = vec![make_subnet("172.17.0.0/16", SubnetType::DockerBridge)];

        let result = merge_host_and_docker_subnets(host, docker);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].base.subnet_type(), SubnetType::DockerBridge);
    }

    /// A bridge the host is attached to appears twice: once from the host's own
    /// interface (typed by name, no virtualization) and once from the runtime
    /// API. The host row wins on identity, but must not keep the name guess —
    /// losing the API's type and virtualization would leave the bridge
    /// unrecognised and unscoped to its owning runtime service.
    #[test]
    fn bridge_overlap_adopts_authoritative_classification() {
        let service_id = Uuid::new_v4();
        let host = vec![make_subnet("172.17.0.0/16", SubnetType::Lan)];
        let mut bridge = make_subnet("172.17.0.0/16", SubnetType::DockerBridge);
        bridge.base.virtualization_service_id = Some(service_id);

        let result = merge_host_and_docker_subnets(host, vec![bridge]);

        assert_eq!(result.len(), 1);
        assert_eq!(result[0].base.subnet_type(), SubnetType::DockerBridge);
        assert_eq!(result[0].base.virtualization_service_id, Some(service_id));
    }

    // The classic `IFF_*` bits, which is what pnet puts in `NetworkInterface::flags` on every
    // platform it supports. Spelled out rather than taken from `libc`, which does not define them
    // on Windows — where this file still has to compile.
    const IFF_UP: u32 = 0x1;
    const IFF_LOOPBACK: u32 = 0x8;
    const IFF_POINTOPOINT: u32 = 0x10;

    fn make_nic(name: &str, index: u32, mac: Option<[u8; 6]>, flags: u32) -> NetworkInterface {
        NetworkInterface {
            name: name.to_string(),
            description: String::new(),
            index,
            mac: mac.map(|o| pnet::util::MacAddr::new(o[0], o[1], o[2], o[3], o[4], o[5])),
            ips: Vec::new(),
            flags,
        }
    }

    fn nic_with_ip(name: &str, ip: &str) -> NetworkInterface {
        let mut nic = make_nic(name, 0, None, IFF_UP);
        nic.ips = vec![ip.parse().unwrap()];
        nic
    }

    fn cidrs(subnets: &[Subnet]) -> Vec<String> {
        let mut cidrs: Vec<String> = subnets.iter().map(|s| s.base.cidr.to_string()).collect();
        cidrs.sort();
        cidrs
    }

    fn own_ips(nics: Vec<NetworkInterface>) -> (Vec<String>, Vec<String>) {
        let (addresses, subnets, _) = own_addresses_from_nics(nics, &HashMap::new(), Uuid::nil());
        let mut ips: Vec<String> = addresses
            .iter()
            .map(|a| a.base.ip_address.to_string())
            .collect();
        ips.sort();
        (ips, cidrs(&subnets))
    }

    /// A Windows adapter reported `0.0.0.0` beside its real address. It became a subnet every
    /// scan swept and an address of the daemon's host.
    #[test]
    fn an_unspecified_interface_address_is_neither_a_subnet_nor_an_address() {
        let mut nic = nic_with_ip("Ethernet", "192.168.1.10/24");
        nic.ips.push("0.0.0.0/8".parse().unwrap());
        assert_eq!(
            own_ips(vec![nic]),
            (vec!["192.168.1.10".into()], vec!["192.168.1.0/24".into()])
        );
    }

    /// The broadcast address with its own prefix, and with a prefix that hides it.
    #[test]
    fn a_broadcast_interface_address_is_not_stored_as_the_hosts_own() {
        for broadcast in ["192.168.1.255/24", "192.168.1.255/0", "192.168.1.255/32"] {
            let mut nic = nic_with_ip("Ethernet", "192.168.1.10/24");
            nic.ips.push(broadcast.parse().unwrap());
            assert_eq!(
                own_ips(vec![nic]),
                (vec!["192.168.1.10".into()], vec!["192.168.1.0/24".into()]),
                "{broadcast}"
            );
        }
        // Alone on its NIC it creates no subnet either.
        assert_eq!(
            own_ips(vec![nic_with_ip("Ethernet", "10.0.0.255/24")]),
            (vec![], vec![])
        );
    }

    /// A real address reported with a `/0` prefix creates no subnet, so no `0.0.0.0/0` sweep.
    #[test]
    fn a_zero_prefix_interface_address_creates_no_subnet() {
        let (_, subnets) = own_ips(vec![nic_with_ip("Ethernet", "10.0.0.5/0")]);
        assert!(subnets.is_empty());
    }

    /// The default bridge, a per-network bridge and a custom-named one: the runtime API types
    /// all three, so the session scans the LAN only. With no runtime to ask, nothing types them
    /// and all four are scanned.
    #[test]
    fn a_session_scans_every_interface_subnet_the_runtime_does_not_own() {
        let nics = vec![
            nic_with_ip("enp6s18", "192.168.1.10/24"),
            nic_with_ip("docker0", "172.17.0.1/16"),
            nic_with_ip("br-0123456789ab", "172.18.0.1/16"),
            nic_with_ip("apps", "172.20.0.1/16"),
        ];
        let (_, host_subnets, _) = own_addresses_from_nics(nics, &HashMap::new(), Uuid::nil());
        let runtime_subnets: Vec<Subnet> = [
            ("bridge", "172.17.0.0/16"),
            ("backend", "172.18.0.0/16"),
            ("apps", "172.20.0.0/16"),
        ]
        .into_iter()
        .filter_map(|(name, cidr)| {
            ContainerRuntime::Docker.subnet_from_network(
                Uuid::nil(),
                IpCidr::from_str(cidr).unwrap(),
                name.to_string(),
                "bridge",
                Uuid::nil(),
            )
        })
        .collect();

        assert_eq!(
            cidrs(&session_subnets(host_subnets.clone(), runtime_subnets)),
            vec!["192.168.1.0/24"]
        );
        assert_eq!(
            cidrs(&session_subnets(host_subnets, Vec::new())),
            vec![
                "172.17.0.0/16",
                "172.18.0.0/16",
                "172.20.0.0/16",
                "192.168.1.0/24"
            ]
        );
    }

    /// A NIC that carries no address Scanopy recorded still becomes an interface row.
    ///
    /// This is the whole point of collecting them. lldpd elects one of the host's MACs as its
    /// chassis id and a switch advertises that MAC back; on a multi-NIC server the elected NIC is
    /// often not one whose address falls in a scanned subnet, so it has no `ip_addresses` row to
    /// be found through. Dropping address-less NICs would leave exactly that MAC unfindable and
    /// the neighbour record unresolved — the bug this exists to close.
    #[test]
    fn a_nic_with_no_recorded_address_still_yields_a_row_carrying_its_mac() {
        let mac = [0x02, 0x42, 0xac, 0x11, 0x00, 0x02];
        let nic = make_nic("ens1f0np0", 7, Some(mac), IFF_UP);

        let entry = nic_to_interface(&nic, None, Uuid::new_v4(), Uuid::new_v4());

        assert_eq!(mac_of(&entry.base.mac_address), Some(MacAddress::new(mac)));
        assert_eq!(entry.base.if_index, Some(7));
        assert_eq!(entry.base.if_name.as_deref(), Some("ens1f0np0"));
    }

    /// No NIC is claimed to be a physical port, because the flags cannot tell us.
    ///
    /// A Mac reports `8863` for its real `en0` and for `bridge0`, `awdl0`, `ap1` and the
    /// `anpi`/Thunderbolt interfaces alike; asserting `ethernetCsmaCd` off the back of that put
    /// fifteen ports on the daemon host in L2, of which one was real. Asserted against
    /// `EXCLUDED_IF_TYPES` rather than the numbers, so it keeps meaning what it says if the list
    /// changes. Whether a NIC is *drawn* is `l2_builder`'s call, and it draws any interface that
    /// has a resolved neighbour whatever its type.
    #[test]
    fn no_nic_is_typed_as_a_physical_port() {
        let site_id = Uuid::new_v4();
        let host_id = Uuid::new_v4();

        for (name, flags) in [
            ("eno1", IFF_UP),
            ("lo", IFF_UP | IFF_LOOPBACK),
            ("utun4", IFF_UP | IFF_POINTOPOINT),
        ] {
            let entry = nic_to_interface(
                &make_nic(name, 2, Some([0, 1, 2, 3, 4, 5]), flags),
                None,
                site_id,
                host_id,
            );
            assert!(
                entry
                    .base
                    .if_type
                    .is_some_and(|t| if_type::EXCLUDED_IF_TYPES.contains(&t)),
                "{name} was typed {:?} — the daemon cannot know a NIC is a physical port",
                entry.base.if_type
            );
        }
    }

    #[test]
    fn no_overlap_keeps_both() {
        let host = vec![make_subnet("192.168.1.0/24", SubnetType::Lan)];
        let docker = vec![make_subnet("10.0.0.0/8", SubnetType::IpVlan)];

        let result = merge_host_and_docker_subnets(host, docker);
        assert_eq!(result.len(), 2);
    }

    #[tokio::test]
    async fn podman_socket_without_path_errors_never_uses_docker_defaults() {
        // Regression: a Podman socket credential with no resolvable socket path must
        // fail cleanly rather than fall back to Docker's local socket (which would
        // discover Docker containers stamped as Podman). The None+Podman arm returns
        // before any connection attempt, so this is deterministic with no I/O.
        let utils = create_system_utils();
        let result = utils
            .new_container_socket_client(ContainerRuntime::Podman, None)
            .await;
        assert!(result.is_err(), "Podman + no socket path must error");
        let msg = result.unwrap_err().to_string();
        assert!(
            msg.contains("Podman socket"),
            "error should name the missing Podman socket, got: {msg}"
        );
    }

    #[test]
    fn mixed_filters_only_overlapping_docker() {
        let host = vec![make_subnet("192.168.1.0/24", SubnetType::Lan)];
        let docker = vec![
            make_subnet("192.168.1.0/24", SubnetType::MacVlan),
            make_subnet("172.17.0.0/16", SubnetType::DockerBridge),
            make_subnet("10.0.0.0/8", SubnetType::IpVlan),
        ];

        let result = merge_host_and_docker_subnets(host, docker);
        // MacVlan dropped (overlaps host), Bridge + IpVlan kept (no overlap)
        assert_eq!(result.len(), 3);
        assert_eq!(result[0].base.subnet_type(), SubnetType::Lan);
        assert_eq!(result[1].base.subnet_type(), SubnetType::DockerBridge);
        assert_eq!(result[2].base.subnet_type(), SubnetType::IpVlan);
    }

    #[test]
    fn apipa_with_bogus_prefix_corrected_to_16() {
        use pnet::ipnetwork::{IpNetwork, Ipv4Network};
        use std::net::Ipv4Addr;

        // Simulate a Windows APIPA interface reporting /0
        let bogus = IpNetwork::V4(Ipv4Network::new(Ipv4Addr::new(169, 254, 1, 100), 0).unwrap());

        let corrected = match bogus {
            IpNetwork::V4(v4)
                if v4.ip().octets()[0] == 169
                    && v4.ip().octets()[1] == 254
                    && v4.prefix() != 16 =>
            {
                IpNetwork::V4(Ipv4Network::new(v4.ip(), 16).unwrap_or(v4))
            }
            other => other,
        };

        match corrected {
            IpNetwork::V4(v4) => assert_eq!(v4.prefix(), 16),
            _ => panic!("Expected V4"),
        }
    }

    #[test]
    fn apipa_with_correct_prefix_unchanged() {
        use pnet::ipnetwork::{IpNetwork, Ipv4Network};
        use std::net::Ipv4Addr;

        let correct = IpNetwork::V4(Ipv4Network::new(Ipv4Addr::new(169, 254, 1, 100), 16).unwrap());

        let result = match correct {
            IpNetwork::V4(v4)
                if v4.ip().octets()[0] == 169
                    && v4.ip().octets()[1] == 254
                    && v4.prefix() != 16 =>
            {
                IpNetwork::V4(Ipv4Network::new(v4.ip(), 16).unwrap_or(v4))
            }
            other => other,
        };

        match result {
            IpNetwork::V4(v4) => assert_eq!(v4.prefix(), 16),
            _ => panic!("Expected V4"),
        }
    }

    #[test]
    fn non_apipa_with_bogus_prefix_not_corrected() {
        use pnet::ipnetwork::{IpNetwork, Ipv4Network};
        use std::net::Ipv4Addr;

        // 10.0.0.1/8 should NOT be corrected (not APIPA)
        let normal = IpNetwork::V4(Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 1), 8).unwrap());

        let result = match normal {
            IpNetwork::V4(v4)
                if v4.ip().octets()[0] == 169
                    && v4.ip().octets()[1] == 254
                    && v4.prefix() != 16 =>
            {
                IpNetwork::V4(Ipv4Network::new(v4.ip(), 16).unwrap_or(v4))
            }
            other => other,
        };

        match result {
            IpNetwork::V4(v4) => assert_eq!(v4.prefix(), 8),
            _ => panic!("Expected V4"),
        }
    }

    /// Listing this host's NICs is the first thing every poll does. On Windows it used to call into
    /// the delay-loaded packet.dll, so on a host without Npcap on the DLL search path this call
    /// killed the whole process (0xC06D007E), taking the test binary with it. Run it on a Windows
    /// host both with and without Npcap.
    #[cfg(windows)]
    #[test]
    fn own_nics_are_listed_whether_or_not_npcap_is_installed() {
        let nics = filtered_own_nics(&[]);
        assert!(
            nics.iter().any(|nic| !nic.ips.is_empty()),
            "expected at least one NIC with an address, got {nics:?}"
        );
    }

    /// Windows adapters as pnet names them, with the names Windows shows the user.
    fn windows_nics() -> (Vec<NetworkInterface>, HashMap<String, String>) {
        let named = [
            (r"\Device\NPF_{A77E386F}", "Ethernet 4", "192.168.1.10/24"),
            (r"\Device\NPF_{C5399CE7}", "Wi-Fi 2", "192.168.2.10/24"),
            (
                r"\Device\NPF_{E1B0F2D4}",
                "vEthernet (Default Switch)",
                "172.20.0.1/20",
            ),
        ];
        (
            named.map(|(name, _, ip)| nic_with_ip(name, ip)).to_vec(),
            named
                .map(|(name, alias, _)| (name.to_string(), alias.to_string()))
                .into(),
        )
    }

    fn selected(
        nics: &[NetworkInterface],
        aliases: &HashMap<String, String>,
        value: &str,
    ) -> Vec<String> {
        select_own_nics(nics.to_vec(), aliases, &[value.to_string()])
            .into_iter()
            .map(|nic| nic.name)
            .collect()
    }

    /// The setting only matched the `\Device\NPF_{GUID}` name, which Windows shows nowhere, so a
    /// daemon set to "Ethernet 4" had no subnet to scan.
    #[test]
    fn a_windows_adapter_is_selected_by_the_name_windows_shows() {
        let (nics, aliases) = windows_nics();
        for value in ["Ethernet 4", "ethernet 4", r"\Device\NPF_{A77E386F}"] {
            assert_eq!(
                selected(&nics, &aliases, value),
                [r"\Device\NPF_{A77E386F}"],
                "{value}"
            );
        }
        assert!(selected(&nics, &aliases, "Ethernet 5").is_empty());
    }

    /// The warning tells the user to set Interfaces to names from its list.
    #[test]
    fn every_name_a_warning_lists_selects_its_nic() {
        let (mut nics, aliases) = windows_nics();
        nics.push(nic_with_ip("eth0", "10.0.0.5/24"));
        for nic in &nics {
            let name = nic_name(nic, &aliases);
            assert_eq!(selected(&nics, &aliases, name), [nic.name.as_str()]);
        }
    }

    /// Linux interface names are case-sensitive.
    #[test]
    fn a_name_without_an_alias_matches_exactly() {
        let nics = [nic_with_ip("eth0", "10.0.0.5/24")];
        assert_eq!(selected(&nics, &HashMap::new(), "eth0"), ["eth0"]);
        assert!(selected(&nics, &HashMap::new(), "ETH0").is_empty());
    }

    #[test]
    fn a_windows_subnet_is_typed_by_the_name_windows_shows() {
        let (nics, aliases) = windows_nics();
        let (addresses, subnets, _) = own_addresses_from_nics(nics, &aliases, Uuid::nil());
        let type_of = |cidr: &str| {
            subnets
                .iter()
                .find(|s| s.base.cidr.to_string() == cidr)
                .map(|s| s.base.subnet_type())
        };
        assert_eq!(type_of("192.168.1.0/24"), Some(SubnetType::Lan));
        assert_eq!(type_of("192.168.2.0/24"), Some(SubnetType::WiFi));
        assert_eq!(addresses[0].base.name.as_deref(), Some("Ethernet 4"));
    }

    /// Joins two Windows calls: the names pnet lists and the aliases that belong to them.
    #[cfg(windows)]
    #[test]
    fn every_windows_alias_selects_the_adapter_it_belongs_to() {
        let aliases = PlatformDaemonUtils::interface_aliases();
        let named: Vec<_> = pnet::datalink::interfaces()
            .into_iter()
            .filter_map(|nic| Some((aliases.get(&nic.name)?.clone(), nic.name)))
            .collect();
        assert!(!named.is_empty(), "no adapter has an alias: {aliases:?}");
        for (alias, name) in named {
            let nics = filtered_own_nics(&[alias]);
            assert_eq!(nics.iter().map(|n| &n.name).collect::<Vec<_>>(), [&name]);
        }
    }
}
