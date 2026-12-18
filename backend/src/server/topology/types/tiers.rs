//! A host's row in the tiered L2 map.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// Where a host sits in the L2 map's top-down hierarchy. See `topology::service::tiers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct HostTier {
    /// The row the host is drawn in, 0 at the top.
    pub rank: u32,
    /// The host this one hangs under: the far end of its spanning tree root port, or the
    /// neighbor link distance reached it from. `None` on a top row.
    pub parent_host_id: Option<Uuid>,
    /// Which rule set the row.
    pub source: TierSource,
    /// The Network Tier tag that names the row: the host's own tag when a tag placed it, otherwise
    /// the group's tag at this rank. `None` when the group has fewer tags than rows.
    pub tag_id: Option<Uuid>,
}

/// Which rule placed a host, first match wins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type")]
pub enum TierSource {
    /// A person tagged the host with a Network Tier tag.
    #[schema(title = "Tag")]
    Tag {
        /// The row spanning tree would have given the host, when it differs from the tag's.
        spanning_tree_rank: Option<u32>,
    },
    /// The host's spanning tree root port, followed up to the root bridge.
    #[schema(title = "SpanningTree")]
    SpanningTree {
        /// The root bridge's host, when it was discovered.
        root_host_id: Option<Uuid>,
        /// The VLAN whose tree set the rows, on per-VLAN spanning tree. `None` for a single tree.
        vlan: Option<u16>,
    },
    /// Neighbor links counted from the nearest host placed by a tag or spanning tree, or from the
    /// middle of the host's linked group when none is.
    #[schema(title = "LinkDistance")]
    LinkDistance,
}

impl HostTier {
    /// The row as a person counts it, 1 at the top.
    pub fn network_tier(&self) -> u32 {
        self.rank + 1
    }

    /// The spanning tree's root bridge, for a host spanning tree placed.
    pub fn root_bridge_host_id(&self) -> Option<Uuid> {
        match self.source {
            TierSource::SpanningTree { root_host_id, .. } => root_host_id,
            TierSource::Tag { .. } | TierSource::LinkDistance => None,
        }
    }
}
