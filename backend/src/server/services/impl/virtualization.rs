use serde::{Deserialize, Serialize};
use std::hash::Hash;
use strum_macros::{EnumDiscriminants, EnumIter, IntoStaticStr, VariantNames};
use utoipa::ToSchema;
use validator::Validate;

use crate::server::shared::{
    concepts::Concept,
    types::{
        Color, Icon,
        guest_state::GuestState,
        metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
    },
};

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    IntoStaticStr,
    EnumDiscriminants,
    VariantNames,
    ToSchema,
)]
#[strum_discriminants(derive(IntoStaticStr, EnumIter))]
#[schema(title = "ServiceVirtualization")]
#[serde(tag = "type", content = "details")]
pub enum ServiceVirtualization {
    #[schema(title = "Docker")]
    Docker(DockerVirtualization),
    #[schema(title = "Podman")]
    Podman(PodmanVirtualization),
}

#[derive(Debug, Clone, Serialize, Validate, Deserialize, PartialEq, Eq, Hash, ToSchema)]
#[serde(from = "ContainerDetailsWire")]
pub struct DockerVirtualization {
    /// Container name as reported by Docker.
    pub container_name: Option<String>,
    /// Docker container ID.
    pub container_id: Option<String>,
    /// The orchestrator that started the container, and the slot it gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orchestration: Option<ContainerOrchestration>,
    /// Image reference the container was created from, as the runtime reports it
    /// (`glanceapp/glance:v0.7.4`). Absent from daemons older than v0.20.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Whether the container was running at the last scan.
    #[serde(default)]
    pub state: GuestState,
}

#[derive(Debug, Clone, Serialize, Validate, Deserialize, PartialEq, Eq, Hash, ToSchema)]
#[serde(from = "ContainerDetailsWire")]
pub struct PodmanVirtualization {
    /// Container name as reported by Podman.
    pub container_name: Option<String>,
    /// Podman container ID.
    pub container_id: Option<String>,
    /// The orchestrator that started the container, and the slot it gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orchestration: Option<ContainerOrchestration>,
    /// Image reference the container was created from, as the runtime reports it
    /// (`glanceapp/glance:v0.7.4`). Absent from daemons older than v0.20.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Whether the container was running at the last scan.
    #[serde(default)]
    pub state: GuestState,
}

/// The orchestrator that started a container, with the slot it gave the container. A slot outlives
/// the container: the orchestrator recreates a container into the same slot under a new container
/// ID, and two replicas hold two slots.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
#[serde(tag = "type")]
pub enum ContainerOrchestration {
    /// Docker Compose, or podman-compose, which sets the same labels.
    #[schema(title = "Compose")]
    Compose {
        /// `com.docker.compose.project`.
        project: String,
        /// `com.docker.compose.service`. Absent from records of daemons older than v0.20.2.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        service: Option<String>,
        /// `com.docker.compose.container-number`, the replica's index within its service. Absent
        /// from records of daemons older than v0.20.2.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        number: Option<u32>,
    },
    /// A Docker Swarm task.
    #[schema(title = "Swarm")]
    Swarm {
        /// The swarm's cluster ID. Only a manager node's engine reports it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cluster: Option<String>,
        /// `com.docker.stack.namespace`. Absent for a service created outside a stack.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stack: Option<String>,
        /// `com.docker.swarm.service.name`.
        service: String,
        slot: SwarmSlot,
    },
}

/// The slot of a Swarm task, read from its task name (`<service>.<slot>.<task id>`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
#[serde(tag = "type", content = "value")]
pub enum SwarmSlot {
    /// A replicated service's task slot, counted from 1.
    #[schema(title = "Replica")]
    Replica(u64),
    /// A global service's task, one per node, keyed by the node's ID.
    #[schema(title = "Node")]
    Node(String),
}

impl ContainerOrchestration {
    /// Whether two orchestrations name the same slot. `None` when the answer rests on the
    /// container name: either is a Compose record from a daemon older than v0.20.2, which stored
    /// the project alone, and the projects agree.
    fn same_slot(&self, other: &Self) -> Option<bool> {
        let agree = |a: &Option<String>, b: &Option<String>| match (a, b) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        };
        match (self, other) {
            (
                Self::Compose {
                    project: p1,
                    service: Some(s1),
                    number: Some(n1),
                },
                Self::Compose {
                    project: p2,
                    service: Some(s2),
                    number: Some(n2),
                },
            ) => Some(p1 == p2 && s1 == s2 && n1 == n2),
            (Self::Compose { project: p1, .. }, Self::Compose { project: p2, .. }) => {
                (p1 != p2).then_some(false)
            }
            (
                Self::Swarm {
                    cluster: c1,
                    stack: st1,
                    service: s1,
                    slot: sl1,
                },
                Self::Swarm {
                    cluster: c2,
                    stack: st2,
                    service: s2,
                    slot: sl2,
                },
            ) => Some(s1 == s2 && sl1 == sl2 && agree(c1, c2) && agree(st1, st2)),
            (Self::Compose { .. }, Self::Swarm { .. })
            | (Self::Swarm { .. }, Self::Compose { .. }) => Some(false),
        }
    }

    /// The orchestration a payload or row carries, reading a daemon older than v0.20.2's
    /// top-level `compose_project` as a Compose project with no slot.
    pub(crate) fn or_legacy_compose_project(
        orchestration: Option<Self>,
        compose_project: Option<String>,
    ) -> Option<Self> {
        orchestration.or_else(|| {
            compose_project.map(|project| Self::Compose {
                project,
                service: None,
                number: None,
            })
        })
    }
}

/// What identifies a container across its runtime recreating it: its ID while it lives, then the
/// slot its orchestrator gave it, then its name, which the runtime keeps unique among its
/// containers. Built only for containers of one runtime; the caller scopes the comparison to it.
#[derive(Debug, Clone, Copy)]
pub struct ContainerIdentity<'a> {
    pub id: Option<&'a str>,
    pub name: Option<&'a str>,
    pub orchestration: Option<&'a ContainerOrchestration>,
}

impl ContainerIdentity<'_> {
    /// Whether `other` is this container, or the container its runtime recreated in its place.
    pub fn same_container(&self, other: &ContainerIdentity<'_>) -> bool {
        if let (Some(a), Some(b)) = (self.id, other.id)
            && a == b
        {
            return true;
        }
        if let (Some(a), Some(b)) = (self.orchestration, other.orchestration)
            && let Some(same) = a.same_slot(b)
        {
            return same;
        }
        matches!((self.name, other.name), (Some(a), Some(b)) if a == b)
    }
}

/// The JSON a daemon sends and a row holds. Daemons older than v0.20.2 send the Compose project as
/// a top-level `compose_project`; rows the 2026-11 migration rewrote, and everything written
/// since, carry `orchestration`.
#[derive(Deserialize)]
pub(crate) struct ContainerDetailsWire {
    container_name: Option<String>,
    container_id: Option<String>,
    #[serde(default)]
    orchestration: Option<ContainerOrchestration>,
    #[serde(default)]
    compose_project: Option<String>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    state: GuestState,
}

impl From<ContainerDetailsWire> for DockerVirtualization {
    fn from(wire: ContainerDetailsWire) -> Self {
        Self {
            container_name: wire.container_name,
            container_id: wire.container_id,
            orchestration: ContainerOrchestration::or_legacy_compose_project(
                wire.orchestration,
                wire.compose_project,
            ),
            image: wire.image,
            state: wire.state,
        }
    }
}

impl From<ContainerDetailsWire> for PodmanVirtualization {
    fn from(wire: ContainerDetailsWire) -> Self {
        let DockerVirtualization {
            container_name,
            container_id,
            orchestration,
            image,
            state,
        } = wire.into();
        Self {
            container_name,
            container_id,
            orchestration,
            image,
            state,
        }
    }
}

impl ServiceVirtualization {
    /// Whether the container was running at the last scan; every container runtime reports it.
    pub fn guest_state(&self) -> GuestState {
        match self {
            Self::Docker(docker) => docker.state,
            Self::Podman(podman) => podman.state,
        }
    }

    // The runtime service that owns this container is `Service::virtualization_service_id`, a
    // real foreign key, rather than a field inside each payload — see the note on
    // `HostVirtualization`.

    /// Container id for any container-runtime variant (Docker, Podman, …).
    pub fn container_id(&self) -> Option<&str> {
        match self {
            Self::Docker(d) => d.container_id.as_deref(),
            Self::Podman(p) => p.container_id.as_deref(),
        }
    }

    /// Container name for any container-runtime variant (Docker, Podman, …).
    pub fn container_name(&self) -> Option<&str> {
        match self {
            Self::Docker(d) => d.container_name.as_deref(),
            Self::Podman(p) => p.container_name.as_deref(),
        }
    }

    /// The orchestrator that started the container, for any container-runtime variant.
    pub fn orchestration(&self) -> Option<&ContainerOrchestration> {
        match self {
            Self::Docker(d) => d.orchestration.as_ref(),
            Self::Podman(p) => p.orchestration.as_ref(),
        }
    }

    /// Compose project for any container-runtime variant (Docker, Podman, …).
    pub fn compose_project(&self) -> Option<&str> {
        match self.orchestration()? {
            ContainerOrchestration::Compose { project, .. } => Some(project),
            ContainerOrchestration::Swarm { .. } => None,
        }
    }

    /// What identifies the container across its runtime recreating it.
    pub fn container_identity(&self) -> ContainerIdentity<'_> {
        ContainerIdentity {
            id: self.container_id(),
            name: self.container_name(),
            orchestration: self.orchestration(),
        }
    }

    /// Whether the two containers run under the same container runtime (Docker, Podman).
    pub fn same_runtime(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// Image reference for any container-runtime variant (Docker, Podman, …).
    pub fn image(&self) -> Option<&str> {
        match self {
            Self::Docker(d) => d.image.as_deref(),
            Self::Podman(p) => p.image.as_deref(),
        }
    }

    /// Service-definition id of this container runtime (e.g. `"Docker"`, `"Podman"`).
    /// Used as the logo for a deployment-unit (Stack) grouping container. The variant
    /// discriminant matches the runtime's `ServiceDefinition` id by construction.
    pub fn runtime_service_definition_id(&self) -> &'static str {
        self.into()
    }
}

impl HasId for ServiceVirtualizationDiscriminants {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for ServiceVirtualizationDiscriminants {
    fn color(&self) -> Color {
        Concept::Containerization.color()
    }
    fn icon(&self) -> Icon {
        Concept::Containerization.icon()
    }
}

impl TypeMetadataProvider for ServiceVirtualizationDiscriminants {
    fn name(&self) -> &'static str {
        match self {
            Self::Docker => "Docker",
            Self::Podman => "Podman",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::Docker => "Runs in a Docker container",
            Self::Podman => "Runs in a Podman container",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compose(
        project: &str,
        service: Option<&str>,
        number: Option<u32>,
    ) -> ContainerOrchestration {
        ContainerOrchestration::Compose {
            project: project.to_string(),
            service: service.map(str::to_string),
            number,
        }
    }

    fn swarm(cluster: Option<&str>, service: &str, slot: SwarmSlot) -> ContainerOrchestration {
        ContainerOrchestration::Swarm {
            cluster: cluster.map(str::to_string),
            stack: Some("shop".to_string()),
            service: service.to_string(),
            slot,
        }
    }

    fn identity<'a>(
        id: &'a str,
        name: &'a str,
        orchestration: Option<&'a ContainerOrchestration>,
    ) -> ContainerIdentity<'a> {
        ContainerIdentity {
            id: Some(id),
            name: Some(name),
            orchestration,
        }
    }

    /// A daemon older than v0.20.2 sends the project as a top-level `compose_project`, and rows
    /// written before the migration hold it there. Both read as a Compose project with no slot,
    /// and a container with no orchestrator reads as none.
    #[test]
    fn a_top_level_compose_project_reads_as_compose_orchestration() {
        let legacy: ServiceVirtualization = serde_json::from_value(serde_json::json!({
            "type": "Podman",
            "details": {"container_name": "web", "container_id": "a1", "compose_project": "shop"}
        }))
        .unwrap();
        assert_eq!(legacy.orchestration(), Some(&compose("shop", None, None)));
        assert_eq!(legacy.compose_project(), Some("shop"));

        let plain: ServiceVirtualization = serde_json::from_value(serde_json::json!({
            "type": "Docker",
            "details": {"container_name": "web", "container_id": "a1"}
        }))
        .unwrap();
        assert_eq!(plain.orchestration(), None);
    }

    #[test]
    fn orchestration_survives_a_round_trip() {
        let virt = ServiceVirtualization::Docker(DockerVirtualization {
            container_name: Some("shop_web.2.x9".to_string()),
            container_id: Some("a1".to_string()),
            orchestration: Some(swarm(None, "shop_web", SwarmSlot::Replica(2))),
            image: None,
            state: Default::default(),
        });
        let json = serde_json::to_value(&virt).unwrap();
        assert_eq!(
            serde_json::from_value::<ServiceVirtualization>(json).unwrap(),
            virt
        );
    }

    /// The container ID decides while it is the same; then a full slot decides, whatever the
    /// names; then the name.
    #[test]
    fn a_slot_outranks_the_name_and_an_id_outranks_both() {
        let slot_1 = compose("shop", Some("web"), Some(1));
        let slot_2 = compose("shop", Some("web"), Some(2));

        assert!(
            identity("a", "renamed", Some(&slot_1)).same_container(&identity(
                "a",
                "web",
                Some(&slot_2)
            ))
        );
        assert!(
            identity("a", "shop-web-1", Some(&slot_1)).same_container(&identity(
                "b",
                "web",
                Some(&slot_1)
            ))
        );
        assert!(
            !identity("a", "web", Some(&slot_1)).same_container(&identity(
                "b",
                "web",
                Some(&slot_2)
            ))
        );
    }

    /// A Compose record with no slot (from a daemon older than v0.20.2) falls back to the name,
    /// within the same project only.
    #[test]
    fn a_compose_record_without_a_slot_matches_by_name_within_its_project() {
        let legacy = compose("shop", None, None);
        let current = compose("shop", Some("web"), Some(1));
        let other_project = compose("blog", Some("web"), Some(1));

        assert!(
            identity("a", "shop-web-1", Some(&legacy)).same_container(&identity(
                "b",
                "shop-web-1",
                Some(&current)
            ))
        );
        assert!(
            !identity("a", "shop-web-1", Some(&legacy)).same_container(&identity(
                "b",
                "shop-web-1",
                Some(&other_project)
            ))
        );
        assert!(
            !identity("a", "shop-web-1", Some(&legacy)).same_container(&identity(
                "b",
                "shop-web-2",
                Some(&current)
            ))
        );
    }

    /// A Swarm task matches on service and slot, and on cluster and stack where both sides know
    /// them; a Compose container is never a Swarm task.
    #[test]
    fn swarm_tasks_match_on_service_and_slot() {
        let worker = swarm(None, "shop_web", SwarmSlot::Replica(1));
        let manager = swarm(Some("c1"), "shop_web", SwarmSlot::Replica(1));
        let other_cluster = swarm(Some("c2"), "shop_web", SwarmSlot::Replica(1));
        let replica_2 = swarm(None, "shop_web", SwarmSlot::Replica(2));
        let compose_twin = compose("shop", Some("web"), Some(1));

        assert!(
            identity("a", "shop_web.1.x", Some(&worker)).same_container(&identity(
                "b",
                "shop_web.1.y",
                Some(&manager)
            ))
        );
        assert!(
            !identity("a", "shop_web.1.x", Some(&manager)).same_container(&identity(
                "b",
                "shop_web.1.y",
                Some(&other_cluster)
            ))
        );
        assert!(
            !identity("a", "shop_web.1.x", Some(&worker)).same_container(&identity(
                "b",
                "shop_web.2.y",
                Some(&replica_2)
            ))
        );
        assert!(
            !identity("a", "web", Some(&worker)).same_container(&identity(
                "b",
                "web",
                Some(&compose_twin)
            ))
        );
    }

    /// Without an orchestrator on one side, the name decides.
    #[test]
    fn an_unorchestrated_container_matches_by_name() {
        let slot = compose("shop", Some("web"), Some(1));
        assert!(identity("a", "homepage", None).same_container(&identity("b", "homepage", None)));
        assert!(identity("a", "shop-web-1", None).same_container(&identity(
            "b",
            "shop-web-1",
            Some(&slot)
        )));
        assert!(!identity("a", "homepage", None).same_container(&identity("b", "dashboard", None)));
    }
}
