//! Per-VLAN spanning trees on Cisco PVST+ switches.
//!
//! A PVST+ switch runs one spanning tree per VLAN and serves each one's `dot1dStp` only in that
//! VLAN's bridge view: `community@<vlan>` for v1/v2c, the `vlan-<vlan>` context for v3. Its default
//! view serves VLAN 1's tree, which is often the one tree nobody configured a root priority for.

use super::*;
use crate::daemon::discovery::service::warnings::ShortfallReason;
use crate::server::hosts::r#impl::spanning_tree::SpanningTreeInstance;
use queries::query_spanning_tree;
use snmp2::v3::KeyExtension;

/// Cisco's enterprise subtree. Its switches run PVST+ (or Rapid PVST+) unless set to MST.
const CISCO_ENTERPRISE: &str = "1.3.6.1.4.1.9.";

/// Whether this agent serves one spanning tree per VLAN in per-VLAN bridge views.
pub(super) fn runs_per_vlan_trees(sys_object_id: Option<&str>) -> bool {
    sys_object_id.is_some_and(|oid| oid.trim_start_matches('.').starts_with(CISCO_ENTERPRISE))
}

/// Whether a VLAN can have a spanning tree. 1002 to 1005 are Cisco's reserved FDDI and Token Ring
/// VLANs, which exist on every switch and carry no tree.
pub(super) fn carries_spanning_tree(vlan: u16) -> bool {
    (1..=4094).contains(&vlan) && !(1002..=1005).contains(&vlan)
}

/// Read each VLAN's tree in its own session. A VLAN whose session or walk fails marks
/// `outcome` incomplete with the first cause, and the VLANs that answered are still returned.
pub(super) async fn read_vlan_trees(
    ctx: &IntegrationContext<'_>,
    ip: IpAddr,
    credential: &SnmpQueryCredential,
    port: u16,
    key_extension: Option<KeyExtension>,
    vlans: &[u16],
    outcome: &mut SnmpGroupOutcome,
) -> Vec<SpanningTreeInstance> {
    let mut trees = Vec::new();
    for &vlan in vlans {
        if ctx.cancel.is_cancelled() {
            break;
        }
        let mut session = match create_session(
            ip,
            credential,
            port,
            SnmpContext::Vlan(vlan),
            key_extension,
        )
        .await
        {
            Ok(mut session) => {
                session.watch_cancel(ctx.cancel.clone());
                session
            }
            Err(e) => {
                debug!(ip = %ip, vlan, error = %e, "Could not open the VLAN's bridge view");
                fall_short(outcome, ShortfallReason::Failed(queries::cause_of(&e)));
                continue;
            }
        };
        let bridge_ports = query_or_failed(
            ctx.ops,
            ip,
            "vlan_bridge_port_mapping",
            query_bridge_port_mapping(&mut session, ip),
        )
        .await;
        let tree = query_or_failed(
            ctx.ops,
            ip,
            "vlan_spanning_tree",
            query_spanning_tree(&mut session, ip, &bridge_ports, Some(vlan)),
        )
        .await;
        if !tree.complete
            && let Some(reason) = tree.reason
        {
            fall_short(outcome, reason);
        }
        if let Some(instance) = tree.records.instance {
            outcome.observed += instance.ports.len();
            trees.push(instance);
        }
    }
    trees
}

/// Mark the group short, keeping the first reason: a session that has gone wrong tends to stay
/// wrong, so the first failure explains the rest.
fn fall_short(outcome: &mut SnmpGroupOutcome, reason: ShortfallReason) {
    outcome.complete = false;
    outcome.reason.get_or_insert(reason);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cisco_agents_serve_per_vlan_trees() {
        assert!(runs_per_vlan_trees(Some("1.3.6.1.4.1.9.1.2066")));
        assert!(runs_per_vlan_trees(Some(".1.3.6.1.4.1.9.1.2066")));
        assert!(!runs_per_vlan_trees(Some("1.3.6.1.4.1.11.2.3.7.11.1")));
        assert!(!runs_per_vlan_trees(Some("1.3.6.1.4.1.90.1")));
        assert!(!runs_per_vlan_trees(None));
    }
}
