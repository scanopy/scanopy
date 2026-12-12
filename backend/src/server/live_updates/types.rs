use crate::server::auth::access::{AccessSet, Action, Resource};
use crate::server::daemons::r#impl::api::DiscoveryUpdatePayload;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// An event on the live-update stream (`GET /api/v1/live-updates/stream`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ToSchema)]
#[serde(tag = "type", content = "data")]
pub enum LiveUpdate {
    /// Progress or an end state of a discovery session.
    #[schema(title = "Discovery")]
    Discovery(Box<DiscoveryUpdatePayload>),
    /// A site's live entity set changed, so its topology needs refetching.
    #[schema(title = "Topology")]
    Topology(LiveTopologyUpdate),
    /// A daemon checked in with a new version or health, so the daemons list and Home need refetching.
    #[schema(title = "Daemon")]
    Daemon(LiveDaemonUpdate),
    /// A licensed server's row changed: an install report, a check-in, or its settings. Scanopy
    /// Cloud only.
    #[schema(title = "Server")]
    Server(LiveServerUpdate),
}

/// A site whose live topology changed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct LiveTopologyUpdate {
    /// The site whose live entities changed.
    pub site_id: Uuid,
}

/// A daemon whose version or health changed when it checked in.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct LiveDaemonUpdate {
    /// The daemon that checked in.
    pub id: Uuid,
    /// The daemon's site, which decides who receives the update.
    pub site_id: Uuid,
}

/// A licensed server whose row changed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct LiveServerUpdate {
    /// The server.
    pub id: Uuid,
    /// The server's organization, which decides who receives the update.
    pub organization_id: Uuid,
}

impl LiveUpdate {
    /// The site the update is about. `None` for a server, which belongs to the organization.
    pub fn site_id(&self) -> Option<Uuid> {
        match self {
            LiveUpdate::Discovery(update) => Some(update.site_id),
            LiveUpdate::Topology(update) => Some(update.site_id),
            LiveUpdate::Daemon(update) => Some(update.site_id),
            LiveUpdate::Server(_) => None,
        }
    }

    /// The resource this event reports on.
    fn resource(&self) -> Resource {
        match self {
            LiveUpdate::Discovery(_) => Resource::Discovery,
            LiveUpdate::Topology(_) => Resource::Topology,
            LiveUpdate::Daemon(_) => Resource::Daemon,
            LiveUpdate::Server(_) => Resource::License,
        }
    }

    /// Whether a subscriber in `organization_id` should get this event: they must be able to read
    /// its resource on its site, or in their organization for a server, and topology events need
    /// the topology view on their plan.
    pub fn is_visible_to(
        &self,
        organization_id: Uuid,
        access: &AccessSet,
        topology_on_plan: bool,
    ) -> bool {
        if matches!(self, LiveUpdate::Topology(_)) && !topology_on_plan {
            return false;
        }
        match (self, self.site_id()) {
            (LiveUpdate::Server(update), _) => {
                update.organization_id == organization_id
                    && access.can(self.resource(), Action::Read)
            }
            (_, Some(site_id)) => access
                .site_ids(self.resource(), Action::Read)
                .contains(&site_id),
            (_, None) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::discovery::r#impl::types::DiscoveryType;
    use crate::server::users::r#impl::permissions::UserOrgPermissions;

    const ORG: Uuid = Uuid::from_u128(1);

    fn viewer_of(site_id: Uuid) -> AccessSet {
        crate::tests::access_on(UserOrgPermissions::Viewer, &[site_id])
    }

    fn discovery(site_id: Uuid) -> LiveUpdate {
        LiveUpdate::Discovery(Box::new(DiscoveryUpdatePayload::new(
            Uuid::new_v4(),
            Uuid::new_v4(),
            site_id,
            DiscoveryType::default(),
            None,
        )))
    }

    fn topology(site_id: Uuid) -> LiveUpdate {
        LiveUpdate::Topology(LiveTopologyUpdate { site_id })
    }

    fn daemon(site_id: Uuid) -> LiveUpdate {
        LiveUpdate::Daemon(LiveDaemonUpdate {
            id: Uuid::new_v4(),
            site_id,
        })
    }

    #[test]
    fn subscribers_get_only_their_sites() {
        let mine = Uuid::new_v4();
        let other = Uuid::new_v4();

        for update in [discovery(mine), topology(mine), daemon(mine)] {
            assert!(update.is_visible_to(ORG, &viewer_of(mine), true));
        }
        for update in [discovery(other), topology(other), daemon(other)] {
            assert!(!update.is_visible_to(ORG, &viewer_of(mine), true));
        }
    }

    /// A server's update reaches its own organization's owner, and no one who can't read the
    /// license or belongs to another organization.
    #[test]
    fn a_server_update_reaches_its_organization_s_license_readers() {
        let update = LiveUpdate::Server(LiveServerUpdate {
            id: Uuid::new_v4(),
            organization_id: ORG,
        });
        let site = Uuid::new_v4();
        let owner = crate::tests::access_on(UserOrgPermissions::Owner, &[site]);

        assert!(update.is_visible_to(ORG, &owner, true));
        assert!(!update.is_visible_to(Uuid::new_v4(), &owner, true));
        assert!(!update.is_visible_to(ORG, &viewer_of(site), true));
    }

    #[test]
    fn a_plan_without_topology_gets_discovery_only() {
        let site = Uuid::new_v4();

        assert!(discovery(site).is_visible_to(ORG, &viewer_of(site), false));
        assert!(!topology(site).is_visible_to(ORG, &viewer_of(site), false));
    }
}
