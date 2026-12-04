//! A bridge's spanning tree state, as BRIDGE-MIB `dot1dStp` reports it.
//!
//! One value per host, carried as an
//! [`Attributed`](crate::server::shared::attribution::Attributed) like the host's other SNMP facts.
//! The L2 map reads it to put the root bridge in the top row and each switch one row below the
//! switch on the far end of its root port (see `topology::service::tiers`).

use serde::{Deserialize, Serialize};
use strum_macros::VariantNames;
use utoipa::ToSchema;

/// The default bridge priority (IEEE 802.1D). A bridge below it was given a priority on purpose,
/// which is how a network's designers mark the switches meant to be its root.
pub const DEFAULT_BRIDGE_PRIORITY: u16 = 32768;

/// A bridge's spanning tree state: its own address and one entry per tree it takes part in.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub struct SpanningTree {
    /// `dot1dBaseBridgeAddress`: the MAC the bridge identifies itself by in spanning tree. Other
    /// bridges name the root by it.
    pub bridge_address: String,
    /// One per spanning tree instance read. A switch running one tree (802.1D, RSTP, or the CIST
    /// of MSTP) has one, with no VLAN. A Cisco switch running PVST+ has one per VLAN it carries.
    pub instances: Vec<SpanningTreeInstance>,
}

/// One spanning tree as one bridge sees it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub struct SpanningTreeInstance {
    /// The VLAN this tree serves, for a per-VLAN tree (PVST+). `None` for the bridge's single
    /// tree, or the CIST on an MSTP bridge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vlan: Option<u16>,
    /// `dot1dStpPriority`: this bridge's priority in this tree. Lower wins the root election.
    pub priority: u16,
    /// `dot1dStpDesignatedRoot`: the bridge this one believes is the root.
    pub designated_root: BridgeId,
    /// `dot1dStpRootCost`: path cost from this bridge to the root.
    pub root_cost: u32,
    /// The ifIndex of `dot1dStpRootPort`, the port that leads toward the root. `None` on the root
    /// itself, and when the root port maps to no interface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_port_if_index: Option<i32>,
    /// The bridge's ports in this tree, by ifIndex.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<SpanningTreePort>,
}

impl SpanningTreeInstance {
    /// Whether this bridge is the root of this tree.
    pub fn is_root(&self, bridge_address: &str) -> bool {
        self.designated_root
            .address
            .eq_ignore_ascii_case(bridge_address)
    }
}

/// A bridge identifier: priority, then MAC. The 8-octet `BridgeId` of RFC 4188.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub struct BridgeId {
    /// The first two octets: the bridge priority, including the VLAN number a PVST+ or MSTP
    /// bridge adds to it.
    pub priority: u16,
    /// The last six octets, as a colon-separated lowercase MAC.
    pub address: String,
}

/// One port of a bridge in one spanning tree.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub struct SpanningTreePort {
    /// The port's ifIndex, mapped from its bridge port number.
    pub if_index: i32,
    /// `dot1dStpPortState`.
    pub state: SpanningTreePortState,
    /// What the port does in the tree, worked out from the root port and the designated bridge.
    pub role: SpanningTreePortRole,
    /// `dot1dStpPortPathCost32`, or `dot1dStpPortPathCost` where the 32-bit column is absent.
    pub path_cost: u32,
}

/// `dot1dStpPortState` (RFC 4188).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, VariantNames,
)]
pub enum SpanningTreePortState {
    Disabled,
    Blocking,
    Listening,
    Learning,
    Forwarding,
    Broken,
}

impl SpanningTreePortState {
    /// The state a `dot1dStpPortState` value names, if it names one.
    pub fn from_mib(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::Disabled),
            2 => Some(Self::Blocking),
            3 => Some(Self::Listening),
            4 => Some(Self::Learning),
            5 => Some(Self::Forwarding),
            6 => Some(Self::Broken),
            _ => None,
        }
    }
}

/// What a port does in a spanning tree.
///
/// BRIDGE-MIB has no role column, but these three follow from what it does report: the root port
/// is named by `dot1dStpRootPort`, a designated port is one whose designated bridge is this
/// bridge, and any other enabled port is an alternate path held in reserve.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, VariantNames,
)]
pub enum SpanningTreePortRole {
    /// The port toward the root.
    Root,
    /// A port this bridge forwards for, away from the root.
    Designated,
    /// A redundant path, blocked while the tree is stable.
    Alternate,
    /// A port that takes no part in the tree.
    Disabled,
}

impl std::fmt::Display for SpanningTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "bridge {}", self.bridge_address)?;
        match self.instances.as_slice() {
            [instance] => write!(f, ", root {}", instance.designated_root.address),
            instances => write!(f, ", {} trees", instances.len()),
        }
    }
}
