//! The orchestrator that started a container, read from the labels it sets.
//!
//! Compose (and podman-compose, which sets the same labels) names a container's project, service
//! and replica number. Swarm names the task's service and the task itself as
//! `<service>.<slot>.<task id>`, where the slot is the replica number, or the node ID for a global
//! service. The engine serves a task's slot as a field only to a manager node, so the label is the
//! source on every node.

use std::collections::HashMap;

use crate::server::services::r#impl::virtualization::{ContainerOrchestration, SwarmSlot};

const COMPOSE_PROJECT: &str = "com.docker.compose.project";
const COMPOSE_SERVICE: &str = "com.docker.compose.service";
const COMPOSE_NUMBER: &str = "com.docker.compose.container-number";
const STACK_NAMESPACE: &str = "com.docker.stack.namespace";
const SWARM_SERVICE: &str = "com.docker.swarm.service.name";
const SWARM_TASK_NAME: &str = "com.docker.swarm.task.name";
const SWARM_TASK_ID: &str = "com.docker.swarm.task.id";
const SWARM_NODE_ID: &str = "com.docker.swarm.node.id";

/// The orchestration these container labels describe. `swarm_cluster` is the engine's swarm
/// cluster ID, which only a manager node reports.
///
/// A Swarm task whose name does not parse is reported with no orchestration, so the server matches
/// it by container name. A Compose number that does not parse is left out, which does the same.
pub fn orchestration_from_labels(
    labels: &HashMap<String, String>,
    swarm_cluster: Option<&str>,
) -> Option<ContainerOrchestration> {
    if let Some(service) = labels.get(SWARM_SERVICE) {
        return Some(ContainerOrchestration::Swarm {
            cluster: swarm_cluster.map(str::to_string),
            stack: labels.get(STACK_NAMESPACE).cloned(),
            service: service.clone(),
            slot: swarm_slot(labels, service)?,
        });
    }
    let project = labels.get(COMPOSE_PROJECT)?;
    Some(ContainerOrchestration::Compose {
        project: project.clone(),
        service: labels.get(COMPOSE_SERVICE).cloned(),
        number: labels.get(COMPOSE_NUMBER).and_then(|n| n.parse().ok()),
    })
}

/// The slot in the task name `<service>.<slot>.<task id>`: a replica number, or the node ID the
/// node label confirms.
fn swarm_slot(labels: &HashMap<String, String>, service: &str) -> Option<SwarmSlot> {
    let slot = labels
        .get(SWARM_TASK_NAME)?
        .strip_prefix(service)?
        .strip_prefix('.')?
        .strip_suffix(labels.get(SWARM_TASK_ID)?.as_str())?
        .strip_suffix('.')?;
    match slot.parse() {
        Ok(replica) => Some(SwarmSlot::Replica(replica)),
        Err(_) if labels.get(SWARM_NODE_ID).map(String::as_str) == Some(slot) => {
            Some(SwarmSlot::Node(slot.to_string()))
        }
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    /// The labels Compose v2 sets, and podman-compose's (same keys, `_` in the default name).
    #[test]
    fn compose_labels_give_the_project_service_and_replica() {
        let compose = labels(&[
            (COMPOSE_PROJECT, "shop"),
            (COMPOSE_SERVICE, "web"),
            (COMPOSE_NUMBER, "2"),
        ]);
        assert_eq!(
            orchestration_from_labels(&compose, None),
            Some(ContainerOrchestration::Compose {
                project: "shop".to_string(),
                service: Some("web".to_string()),
                number: Some(2),
            })
        );

        let unnumbered = labels(&[(COMPOSE_PROJECT, "shop"), (COMPOSE_NUMBER, "two")]);
        assert_eq!(
            orchestration_from_labels(&unnumbered, None),
            Some(ContainerOrchestration::Compose {
                project: "shop".to_string(),
                service: None,
                number: None,
            })
        );
    }

    #[test]
    fn a_replicated_swarm_task_gives_its_slot() {
        let task = labels(&[
            (STACK_NAMESPACE, "shop"),
            (SWARM_SERVICE, "shop_web"),
            (SWARM_TASK_NAME, "shop_web.3.k2x8m1q0z7r4v6b9n5c3d1f2"),
            (SWARM_TASK_ID, "k2x8m1q0z7r4v6b9n5c3d1f2"),
            (SWARM_NODE_ID, "n0de1d"),
        ]);
        assert_eq!(
            orchestration_from_labels(&task, Some("c1u5ter")),
            Some(ContainerOrchestration::Swarm {
                cluster: Some("c1u5ter".to_string()),
                stack: Some("shop".to_string()),
                service: "shop_web".to_string(),
                slot: SwarmSlot::Replica(3),
            })
        );
    }

    /// A service name containing dots still parses: the slot is read between the service name and
    /// the task ID, not by splitting on dots.
    #[test]
    fn a_global_swarm_task_gives_its_node() {
        let task = labels(&[
            (SWARM_SERVICE, "monitoring.agent"),
            (SWARM_TASK_NAME, "monitoring.agent.n0de1d.t4sk1d"),
            (SWARM_TASK_ID, "t4sk1d"),
            (SWARM_NODE_ID, "n0de1d"),
        ]);
        assert!(matches!(
            orchestration_from_labels(&task, None),
            Some(ContainerOrchestration::Swarm { slot: SwarmSlot::Node(node), .. }) if node == "n0de1d"
        ));
    }

    #[test]
    fn an_unparseable_task_name_or_no_labels_gives_nothing() {
        let foreign = labels(&[
            (SWARM_SERVICE, "shop_web"),
            (SWARM_TASK_NAME, "renamed-by-hand"),
            (SWARM_TASK_ID, "t4sk1d"),
        ]);
        let unknown_middle = labels(&[
            (SWARM_SERVICE, "shop_web"),
            (SWARM_TASK_NAME, "shop_web.elsewhere.t4sk1d"),
            (SWARM_TASK_ID, "t4sk1d"),
            (SWARM_NODE_ID, "n0de1d"),
        ]);
        assert_eq!(orchestration_from_labels(&foreign, None), None);
        assert_eq!(orchestration_from_labels(&unknown_middle, None), None);
        assert_eq!(orchestration_from_labels(&HashMap::new(), None), None);
    }
}
