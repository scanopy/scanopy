//! BRIDGE-MIB `dot1dStp`: a bridge's spanning tree state.

use super::*;
use crate::server::hosts::r#impl::spanning_tree::{
    BridgeId, SpanningTreeInstance, SpanningTreePort, SpanningTreePortRole, SpanningTreePortState,
};

/// What one spanning tree walk read: the bridge's own address and its view of one tree.
#[derive(Debug, Default, Clone)]
pub struct SpanningTreeReading {
    /// `dot1dBaseBridgeAddress`, canonical lowercase MAC.
    pub bridge_address: Option<String>,
    /// The tree, when the agent answered `dot1dStp` at all.
    pub instance: Option<SpanningTreeInstance>,
}

/// Parse an 8-octet BridgeId: two octets of priority, then the MAC.
pub fn value_to_bridge_id(value: &Value) -> Option<BridgeId> {
    match value {
        Value::OctetString(bytes) if bytes.len() == 8 => {
            let address = canonical_mac(&format!(
                "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7]
            ))?;
            Some(BridgeId {
                priority: u16::from_be_bytes([bytes[0], bytes[1]]),
                address,
            })
        }
        _ => None,
    }
}

/// In-progress `dot1dStpPortEntry` row, assembled column by column.
#[derive(Default)]
struct PortBuilder {
    state: Option<i32>,
    path_cost: Option<u32>,
    path_cost_32: Option<u32>,
    designated_bridge: Option<BridgeId>,
}

/// Read the bridge's spanning tree: the `dot1dStp` scalars, then the port table, with bridge
/// ports resolved to ifIndex through the shared `dot1dBasePortIfIndex` map.
///
/// `vlan` labels the tree when the session reads one VLAN's tree (PVST+); it does not change what
/// is asked. A device that answers neither the priority nor the designated root does not run
/// spanning tree over SNMP, and the collection says so with `unsupported`.
pub async fn query_spanning_tree<T: SnmpWalkTransport>(
    session: &mut T,
    ip: IpAddr,
    bridge_ports: &SnmpCollection<HashMap<i32, i32>>,
    vlan: Option<u16>,
) -> Result<SnmpCollection<SpanningTreeReading>> {
    let bridge_address = session
        .get_scalar(&oids::oid_parts(oids::bridge::DOT1D_BASE_BRIDGE_ADDRESS))
        .await
        .ok()
        .flatten()
        .and_then(|value| value_to_mac(&value))
        .and_then(|mac| canonical_mac(&mac.to_string()));
    let priority = session
        .get_scalar(&oids::oid_parts(oids::bridge::stp::DOT1D_STP_PRIORITY))
        .await
        .ok()
        .flatten()
        .and_then(|value| value_to_u16(&value));
    let designated_root = session
        .get_scalar(&oids::oid_parts(
            oids::bridge::stp::DOT1D_STP_DESIGNATED_ROOT,
        ))
        .await
        .ok()
        .flatten()
        .and_then(|value| value_to_bridge_id(&value));
    let root_cost = session
        .get_scalar(&oids::oid_parts(oids::bridge::stp::DOT1D_STP_ROOT_COST))
        .await
        .ok()
        .flatten()
        .and_then(|value| value_to_u64(&value))
        .and_then(|cost| u32::try_from(cost).ok());
    let root_port = session
        .get_scalar(&oids::oid_parts(oids::bridge::stp::DOT1D_STP_ROOT_PORT))
        .await
        .ok()
        .flatten()
        .and_then(|value| value_to_i32(&value));

    let (Some(priority), Some(designated_root)) = (priority, designated_root) else {
        return Ok(SnmpCollection {
            records: SpanningTreeReading {
                bridge_address,
                instance: None,
            },
            complete: true,
            unsupported: true,
            reason: None,
            discarded: 0,
            discard_reason: None,
            claim: None,
            local_port_is_if_index: false,
        });
    };

    let mut shortfall = Shortfall::default();
    let mut ports: HashMap<i32, PortBuilder> = HashMap::new();
    walk_column(
        session,
        ip,
        oids::bridge::stp::port_entry::DOT1D_STP_PORT_STATE,
        &mut shortfall,
        |suffix, value| {
            if let Some(&port) = suffix.last() {
                ports.entry(port as i32).or_default().state = value_to_i32(value);
            }
        },
    )
    .await;
    walk_column(
        session,
        ip,
        oids::bridge::stp::port_entry::DOT1D_STP_PORT_PATH_COST,
        &mut shortfall,
        |suffix, value| {
            if let Some(&port) = suffix.last() {
                ports.entry(port as i32).or_default().path_cost =
                    value_to_u64(value).and_then(|c| u32::try_from(c).ok());
            }
        },
    )
    .await;
    walk_column(
        session,
        ip,
        oids::bridge::stp::port_entry::DOT1D_STP_PORT_DESIGNATED_BRIDGE,
        &mut shortfall,
        |suffix, value| {
            if let Some(&port) = suffix.last() {
                ports.entry(port as i32).or_default().designated_bridge = value_to_bridge_id(value);
            }
        },
    )
    .await;
    // Optional: agents that predate RFC 4188 have no 32-bit column, and its absence is not a
    // shortfall of the table.
    let mut optional = Shortfall::default();
    walk_column(
        session,
        ip,
        oids::bridge::stp::port_entry::DOT1D_STP_PORT_PATH_COST_32,
        &mut optional,
        |suffix, value| {
            if let Some(&port) = suffix.last() {
                ports.entry(port as i32).or_default().path_cost_32 =
                    value_to_u64(value).and_then(|c| u32::try_from(c).ok());
            }
        },
    )
    .await;

    let port_to_if_index = &bridge_ports.records;
    let mut discarded = 0;
    let mut port_rows: Vec<SpanningTreePort> = ports
        .into_iter()
        .filter_map(|(bridge_port, row)| {
            let Some(&if_index) = port_to_if_index.get(&bridge_port) else {
                discarded += 1;
                return None;
            };
            let state = row.state.and_then(SpanningTreePortState::from_mib)?;
            let role = port_role(
                bridge_port,
                root_port,
                state,
                row.designated_bridge.as_ref(),
                bridge_address.as_deref(),
            );
            Some(SpanningTreePort {
                if_index,
                state,
                role,
                path_cost: row.path_cost_32.or(row.path_cost).unwrap_or(0),
            })
        })
        .collect();
    port_rows.sort_by_key(|p| p.if_index);

    let root_port_if_index = root_port
        .filter(|port| *port > 0)
        .and_then(|port| port_to_if_index.get(&port).copied());

    debug!(
        "Spanning tree from {} (vlan {:?}): priority {}, root {}, {} ports",
        ip,
        vlan,
        priority,
        designated_root.address,
        port_rows.len()
    );

    Ok(SnmpCollection {
        records: SpanningTreeReading {
            bridge_address,
            instance: Some(SpanningTreeInstance {
                vlan,
                priority,
                designated_root,
                root_cost: root_cost.unwrap_or(0),
                root_port_if_index,
                ports: port_rows,
            }),
        },
        complete: shortfall.complete,
        unsupported: false,
        reason: shortfall.reason,
        discarded,
        discard_reason: None,
        claim: None,
        local_port_is_if_index: false,
    })
}

/// What a port does in the tree. BRIDGE-MIB has no role column; RFC 4188's port state and
/// designated bridge, with the bridge's root port, are enough to tell the three roles apart.
fn port_role(
    bridge_port: i32,
    root_port: Option<i32>,
    state: SpanningTreePortState,
    designated_bridge: Option<&BridgeId>,
    bridge_address: Option<&str>,
) -> SpanningTreePortRole {
    if matches!(
        state,
        SpanningTreePortState::Disabled | SpanningTreePortState::Broken
    ) {
        return SpanningTreePortRole::Disabled;
    }
    if root_port == Some(bridge_port) {
        return SpanningTreePortRole::Root;
    }
    match (designated_bridge, bridge_address) {
        (Some(designated), Some(own)) if designated.address.eq_ignore_ascii_case(own) => {
            SpanningTreePortRole::Designated
        }
        // A forwarding port that isn't the root port forwards for its segment, whichever bridge
        // the agent names as designated: some agents report a stale designated bridge.
        _ if state == SpanningTreePortState::Forwarding => SpanningTreePortRole::Designated,
        _ => SpanningTreePortRole::Alternate,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(address: &str) -> BridgeId {
        BridgeId {
            priority: 32768,
            address: address.to_string(),
        }
    }

    #[test]
    fn a_bridge_id_splits_into_priority_and_address() {
        let bytes = [0x10, 0x00, 0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e];
        let parsed = value_to_bridge_id(&Value::OctetString(&bytes)).unwrap();
        assert_eq!(parsed.priority, 4096);
        assert_eq!(parsed.address, "00:1a:2b:3c:4d:5e");
        assert!(value_to_bridge_id(&Value::OctetString(&bytes[..6])).is_none());
    }

    #[test]
    fn a_blocked_port_another_bridge_serves_is_an_alternate() {
        let own = "00:00:00:00:00:02";
        let role = port_role(
            3,
            Some(1),
            SpanningTreePortState::Blocking,
            Some(&id("00:00:00:00:00:09")),
            Some(own),
        );
        assert_eq!(role, SpanningTreePortRole::Alternate);
        assert_eq!(
            port_role(
                1,
                Some(1),
                SpanningTreePortState::Forwarding,
                None,
                Some(own)
            ),
            SpanningTreePortRole::Root
        );
        assert_eq!(
            port_role(
                2,
                Some(1),
                SpanningTreePortState::Forwarding,
                Some(&id(own)),
                Some(own)
            ),
            SpanningTreePortRole::Designated
        );
    }
}
