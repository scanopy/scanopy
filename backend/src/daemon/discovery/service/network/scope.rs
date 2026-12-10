//! What a network scan may enumerate, and how its pre-loop phases stop.
//!
//! A scan walks a subnet one address at a time, so a subnet with more addresses than any scan
//! could visit (an IPv6 /64 holds 2^64) has to be refused before anything iterates it. The size
//! guard here is the only constructor of [`EnumerableCidr`], and [`scan_addresses`] takes nothing
//! else, so no code path can iterate a CIDR the guard has not passed.

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::net::IpAddr;
use std::ops::Deref;

use cidr::IpCidr;
use mac_address::MacAddress;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::daemon::discovery::types::warnings::DiscoveryWarning;
use crate::server::subnets::r#impl::base::Subnet;

/// The most addresses a scan walks in one subnet: an IPv4 /8, or an IPv6 /104.
pub(crate) const MAX_ENUMERABLE_ADDRESSES: u64 = 1 << 24;

/// Every address in `cidr`, network and broadcast included, saturating at `u64::MAX` for IPv6
/// prefixes shorter than /65.
pub(crate) fn cidr_address_count(cidr: &IpCidr) -> u64 {
    let bits: u32 = if cidr.is_ipv4() { 32 } else { 128 };
    let host_bits = bits - u32::from(cidr.network_length());
    1u64.checked_shl(host_bits).unwrap_or(u64::MAX)
}

/// The addresses one subnet of a scan visits: the whole CIDR when the size guard passed it, or a
/// rescan's targets inside it. Built only by [`split_by_size`].
#[derive(Debug, Clone)]
pub(crate) struct EnumerableCidr {
    cidr: IpCidr,
    /// A rescan's targets inside `cidr`, sorted. `None` walks the whole CIDR.
    targets: Option<Vec<IpAddr>>,
}

/// A subnet in a scan's scope, with the addresses the scan visits in it.
#[derive(Debug, Clone)]
pub(crate) struct EnumerableSubnet {
    subnet: Subnet,
    addresses: EnumerableCidr,
}

impl EnumerableSubnet {
    pub(crate) fn subnet(&self) -> &Subnet {
        &self.subnet
    }

    pub(crate) fn addresses(&self) -> &EnumerableCidr {
        &self.addresses
    }
}

#[cfg(test)]
impl EnumerableSubnet {
    /// Tests only: wraps `subnet` without the size guard, so a test can prove a sweep builder
    /// stays bounded on a subnet the guard would have refused.
    pub(crate) fn unguarded(subnet: Subnet) -> Self {
        let cidr = *subnet.base.cidr;
        Self {
            subnet,
            addresses: EnumerableCidr {
                cidr,
                targets: None,
            },
        }
    }
}

impl Deref for EnumerableSubnet {
    type Target = Subnet;

    fn deref(&self) -> &Subnet {
        &self.subnet
    }
}

impl Borrow<Subnet> for EnumerableSubnet {
    fn borrow(&self) -> &Subnet {
        &self.subnet
    }
}

/// Split a scan's subnets into those it can walk and a warning for each it skips.
///
/// A whole-subnet scan skips every subnet larger than [`MAX_ENUMERABLE_ADDRESSES`]. A rescan
/// (`target_ips`) keeps every subnet, because it visits only the named addresses inside each.
pub(crate) fn split_by_size(
    subnets: Vec<Subnet>,
    target_ips: Option<&HashSet<IpAddr>>,
) -> (Vec<EnumerableSubnet>, Vec<DiscoveryWarning>) {
    let mut kept = Vec::with_capacity(subnets.len());
    let mut skipped = Vec::new();
    for subnet in subnets {
        let cidr = *subnet.base.cidr;
        let targets = match target_ips {
            Some(targets) => {
                let mut inside: Vec<IpAddr> = targets
                    .iter()
                    .copied()
                    .filter(|ip| cidr.contains(ip))
                    .collect();
                inside.sort();
                Some(inside)
            }
            None => {
                let addresses = cidr_address_count(&cidr);
                if addresses > MAX_ENUMERABLE_ADDRESSES {
                    skipped.push(DiscoveryWarning::SubnetTooLargeToScan {
                        subnet_id: Some(subnet.id),
                        cidr: cidr.to_string(),
                        addresses,
                    });
                    continue;
                }
                None
            }
        };
        kept.push(EnumerableSubnet {
            subnet,
            addresses: EnumerableCidr { cidr, targets },
        });
    }
    (kept, skipped)
}

/// The addresses a scan visits in `cidr`, in order: all of them, or for a rescan only the targets
/// inside it. A rescan of one address on a routed /16 would otherwise walk 65,536 addresses to
/// find it.
pub(crate) fn scan_addresses(
    cidr: &EnumerableCidr,
) -> Box<dyn Iterator<Item = IpAddr> + Send + '_> {
    match &cidr.targets {
        Some(targets) => Box::new(targets.iter().copied()),
        None => Box::new(cidr.cidr.iter().map(|a| a.address())),
    }
}

/// Number of addresses a scan probes across `subnets`.
///
/// Without a target filter this is the full address space of each CIDR, derived from the prefix
/// so nothing is materialized, and saturating rather than overflowing for IPv6. With one (a
/// rescan, which substitutes its /32 for the real subnet containing it) the prefix says nothing
/// about the work: counting it would seed the progress budget with a whole subnet's worth of
/// scanning for a single address, pinning the bar near zero and reporting an ETA in minutes for a
/// job that takes seconds.
pub(crate) fn count_scan_ips<S: Borrow<Subnet>>(
    subnets: &[S],
    target_ips: Option<&HashSet<IpAddr>>,
) -> u64 {
    subnets
        .iter()
        .map(|s| {
            let cidr = &*s.borrow().base.cidr;
            match target_ips {
                Some(targets) => targets.iter().filter(|ip| cidr.contains(ip)).count() as u64,
                None => cidr_address_count(cidr),
            }
        })
        .fold(0u64, u64::saturating_add)
}

/// The interfaced network a scan reaches `cidr` through, with the MAC of the daemon's interface
/// on it.
///
/// An exact match comes first, so a subnet the daemon has an interface on keeps its own entry (and
/// stays non-interfaced if that interface has no MAC). Otherwise the smallest interfaced network of
/// the same IP family that contains `cidr` and has a MAC: a listed range inside the daemon's LAN is
/// ARP-swept through the NIC on that LAN.
pub(crate) fn interfaced_parent(
    cidr: &IpCidr,
    subnet_cidr_to_mac: &HashMap<IpCidr, Option<MacAddress>>,
) -> Option<(IpCidr, MacAddress)> {
    if let Some(mac) = subnet_cidr_to_mac.get(cidr) {
        return mac.map(|mac| (*cidr, mac));
    }
    subnet_cidr_to_mac
        .iter()
        .filter_map(|(parent, mac)| Some((*parent, (*mac)?)))
        .filter(|(parent, _)| {
            parent.is_ipv4() == cidr.is_ipv4()
                && parent.network_length() < cidr.network_length()
                && parent.contains(&cidr.first_address())
        })
        .max_by_key(|(parent, _)| parent.network_length())
}

/// How an await before the scan's main loop ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum PreLoop<T> {
    Done(T),
    /// The scan's time limit passed first.
    TimeLimit,
    Cancelled,
}

/// Run `work` until it finishes, the scan's deadline passes, or the scan is cancelled, whichever
/// comes first. Cancellation wins a tie, then the deadline.
pub(super) async fn before_deadline<T>(
    work: impl Future<Output = T>,
    deadline: Instant,
    cancel: &CancellationToken,
) -> PreLoop<T> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => PreLoop::Cancelled,
        _ = tokio::time::sleep_until(deadline) => PreLoop::TimeLimit,
        value = work => PreLoop::Done(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::shared::attribution::AttributeSource;
    use crate::server::shared::storage::traits::Storable;
    use crate::server::shared::types::entities::EntitySource;
    use crate::server::subnets::r#impl::base::{
        SubnetBase, SubnetCidr, SubnetCidrValue, SubnetName, SubnetTypeAttributed,
    };
    use crate::server::subnets::r#impl::types::SubnetType;
    use std::str::FromStr;
    use std::time::Duration;
    use uuid::Uuid;

    fn subnet(cidr: &str) -> Subnet {
        Subnet::new(SubnetBase {
            vlan_ids: Vec::new(),
            cidr: SubnetCidr::new(
                SubnetCidrValue(IpCidr::from_str(cidr).unwrap()),
                AttributeSource::DaemonSelfReport,
            ),
            site_id: Uuid::new_v4(),
            name: SubnetName::unattributed(cidr.to_string()),
            description: None,
            subnet_type: SubnetTypeAttributed::unattributed(SubnetType::Lan),
            virtualization_service_id: None,
            source: EntitySource::System,
            tags: Vec::new(),
        })
    }

    fn cidr(s: &str) -> IpCidr {
        IpCidr::from_str(s).unwrap()
    }

    fn ip(s: &str) -> IpAddr {
        IpAddr::from_str(s).unwrap()
    }

    fn mac(last: u8) -> MacAddress {
        MacAddress::new([0x02, 0, 0, 0, 0, last])
    }

    #[test]
    fn a_whole_subnet_scan_skips_a_slash_64_with_a_warning_and_keeps_a_slash_16() {
        let v6 = subnet("fd00::/64");
        let v4 = subnet("10.1.0.0/16");
        let (kept, skipped) = split_by_size(vec![v6.clone(), v4.clone()], None);

        assert_eq!(kept.iter().map(|s| s.id).collect::<Vec<_>>(), vec![v4.id]);
        assert_eq!(
            skipped,
            vec![DiscoveryWarning::SubnetTooLargeToScan {
                subnet_id: Some(v6.id),
                cidr: "fd00::/64".to_string(),
                addresses: u64::MAX,
            }]
        );
        assert_eq!(scan_addresses(kept[0].addresses()).count(), 65_536);
    }

    #[test]
    fn the_size_limit_keeps_a_slash_8_and_skips_anything_wider() {
        let (kept, skipped) = split_by_size(vec![subnet("10.0.0.0/8"), subnet("fd00::/103")], None);

        assert_eq!(kept.len(), 1);
        assert_eq!(*kept[0].base.cidr, cidr("10.0.0.0/8"));
        assert_eq!(skipped.len(), 1);
    }

    #[test]
    fn a_rescan_keeps_a_slash_64_and_visits_only_its_targets() {
        let targets: HashSet<IpAddr> = [ip("fd00::9"), ip("fd00::2"), ip("10.0.0.1")].into();
        let (kept, skipped) = split_by_size(vec![subnet("fd00::/64")], Some(&targets));

        assert!(skipped.is_empty());
        assert_eq!(
            scan_addresses(kept[0].addresses()).collect::<Vec<_>>(),
            vec![ip("fd00::2"), ip("fd00::9")]
        );
    }

    #[test]
    fn counting_a_slash_64_saturates_instead_of_overflowing() {
        let subnets = [subnet("fd00::/64"), subnet("10.0.0.0/24")];
        assert_eq!(count_scan_ips(&subnets, None), u64::MAX);
        assert_eq!(count_scan_ips(&[subnet("fd00::/120")], None), 256);
    }

    #[test]
    fn unfiltered_count_is_the_whole_address_space() {
        let subnets = [subnet("10.0.0.0/24"), subnet("10.0.1.0/30")];
        assert_eq!(count_scan_ips(&subnets, None), 256 + 4);
    }

    #[test]
    fn a_rescan_costs_one_address_not_the_subnet_it_sits_in() {
        let subnets = [subnet("10.0.0.0/16")];
        let targets: HashSet<IpAddr> = [ip("10.0.4.7")].into();
        assert_eq!(count_scan_ips(&subnets, Some(&targets)), 1);
    }

    #[test]
    fn targets_outside_the_scanned_subnets_are_not_counted() {
        let subnets = [subnet("10.0.0.0/24")];
        let targets: HashSet<IpAddr> = [ip("10.0.0.5"), ip("192.168.1.1")].into();
        assert_eq!(count_scan_ips(&subnets, Some(&targets)), 1);
    }

    #[test]
    fn multiple_targets_in_one_subnet_each_count() {
        let subnets = [subnet("10.0.0.0/24")];
        let targets: HashSet<IpAddr> = [ip("10.0.0.5"), ip("10.0.0.6")].into();
        assert_eq!(count_scan_ips(&subnets, Some(&targets)), 2);
    }

    #[test]
    fn an_interfaced_network_is_its_own_parent() {
        let map = HashMap::from([
            (cidr("10.1.0.0/16"), Some(mac(1))),
            (cidr("10.1.2.0/23"), Some(mac(2))),
        ]);
        assert_eq!(
            interfaced_parent(&cidr("10.1.2.0/23"), &map),
            Some((cidr("10.1.2.0/23"), mac(2)))
        );
    }

    #[test]
    fn an_exact_match_without_a_mac_stays_non_interfaced() {
        let map = HashMap::from([
            (cidr("10.1.0.0/16"), Some(mac(1))),
            (cidr("10.1.2.0/23"), None),
        ]);
        assert_eq!(interfaced_parent(&cidr("10.1.2.0/23"), &map), None);
    }

    #[test]
    fn a_nested_range_takes_the_smallest_interfaced_network_containing_it() {
        let map = HashMap::from([
            (cidr("10.0.0.0/8"), Some(mac(1))),
            (cidr("10.1.0.0/16"), Some(mac(2))),
            (cidr("10.1.4.0/22"), None),
            (cidr("10.2.0.0/16"), Some(mac(3))),
        ]);
        assert_eq!(
            interfaced_parent(&cidr("10.1.4.0/24"), &map),
            Some((cidr("10.1.0.0/16"), mac(2)))
        );
    }

    #[test]
    fn a_range_outside_every_interfaced_network_has_no_parent() {
        let map = HashMap::from([(cidr("10.1.0.0/16"), Some(mac(1)))]);
        assert_eq!(interfaced_parent(&cidr("192.168.1.0/24"), &map), None);
        // Wider than the interfaced network, so not inside it.
        assert_eq!(interfaced_parent(&cidr("10.0.0.0/8"), &map), None);
    }

    #[test]
    fn an_ipv4_range_never_takes_an_ipv6_parent() {
        let map = HashMap::from([(cidr("::/0"), Some(mac(1)))]);
        assert_eq!(interfaced_parent(&cidr("10.1.2.0/24"), &map), None);
    }

    #[tokio::test]
    async fn a_pre_loop_await_stops_at_the_deadline() {
        let cancel = CancellationToken::new();
        let deadline = Instant::now() + Duration::from_millis(20);
        let outcome = before_deadline(std::future::pending::<()>(), deadline, &cancel).await;
        assert_eq!(outcome, PreLoop::TimeLimit);
    }

    #[tokio::test]
    async fn a_pre_loop_await_stops_on_cancel_before_its_deadline() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let deadline = Instant::now() + Duration::from_secs(3600);
        let outcome = before_deadline(std::future::pending::<()>(), deadline, &cancel).await;
        assert_eq!(outcome, PreLoop::Cancelled);
    }

    #[tokio::test]
    async fn a_pre_loop_await_that_finishes_in_time_returns_its_value() {
        let cancel = CancellationToken::new();
        let deadline = Instant::now() + Duration::from_secs(3600);
        let outcome = before_deadline(async { 7 }, deadline, &cancel).await;
        assert_eq!(outcome, PreLoop::Done(7));
    }
}
