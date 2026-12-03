//! Finding the stored record of a container its runtime recreated (GH #869).
//!
//! A runtime recreates a container under a new container ID: an image pull, `docker compose up`
//! after a config change, a Swarm redeploy. The stored record must be found again, or the run
//! creates a new one and `remove_unreported_guests` deletes the old with its tags. Both matchers
//! here compare [`ContainerIdentity`]: the container ID, then the orchestrator's slot, then the
//! container name, which the runtime keeps unique among its containers.
//!
//! Discovery calls them only after its other matches failed, and only under
//! `ConflictBehavior::Upsert`: an API create never takes a stored container's record.
use uuid::Uuid;

use crate::server::hosts::r#impl::base::Host;
use crate::server::hosts::r#impl::virtualization::HostVirtualization;
use crate::server::services::r#impl::base::Service;

/// The stored service `incoming` is the recreation of: the same definition on the same host, in a
/// container of the same runtime whose ID changed and whose identity
/// ([`ContainerIdentity::same_container`]) did not. A host holds one runtime service per runtime,
/// so the runtime decides which containers' names are unique together.
///
/// The most recently seen wins when several qualify, as duplicates stored before this match
/// existed can.
///
/// [`ContainerIdentity::same_container`]: crate::server::services::r#impl::virtualization::ContainerIdentity::same_container
pub(crate) fn recreated_container<'a>(
    stored: &'a [Service],
    incoming: &Service,
) -> Option<&'a Service> {
    let incoming_virtualization = incoming.base.virtualization_metadata.as_ref()?;
    let incoming_identity = incoming_virtualization.container_identity();
    incoming_identity.id?;
    stored
        .iter()
        .filter(|s| {
            s.id != incoming.id
                && s.base.host_id == incoming.base.host_id
                && s.base.site_id == incoming.base.site_id
                && s.base.service_definition.id() == incoming.base.service_definition.id()
                && s.base
                    .virtualization_metadata
                    .as_ref()
                    .is_some_and(|stored_virtualization| {
                        stored_virtualization.same_runtime(incoming_virtualization)
                            && stored_virtualization.container_id() != incoming_identity.id
                            && stored_virtualization
                                .container_identity()
                                .same_container(&incoming_identity)
                    })
        })
        .max_by_key(|s| s.last_seen_at)
}

/// A container submitted as a host of its own, under the runtime service that owns it. The owner
/// is a stored service id: discovery drops one the server does not hold before matching.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ContainerGuest<'a> {
    pub owner: Uuid,
    pub virtualization: &'a HostVirtualization,
}

impl<'a> ContainerGuest<'a> {
    /// The container `host` submits, when it is one with an owner.
    pub(crate) fn of(host: &'a Host) -> Option<Self> {
        let virtualization = host.base.virtualization_metadata.as_ref()?;
        virtualization.container_identity()?;
        Some(Self {
            owner: host.base.virtualization_service_id?,
            virtualization,
        })
    }
}

/// The stored container host `guest` is: one under the same runtime service, of the same runtime,
/// holding the same container or the one its runtime recreated in its place. Its addresses do not
/// enter into it: a recreated container can come back at another address, and another container
/// at its old one.
///
/// The most recently seen wins when several qualify.
pub(crate) fn stored_container_host(guest: ContainerGuest<'_>, hosts: &[Host]) -> Option<Uuid> {
    let identity = guest.virtualization.container_identity()?;
    hosts
        .iter()
        .filter(|h| {
            h.base.virtualization_service_id == Some(guest.owner)
                && h.base.virtualization_metadata.as_ref().is_some_and(|v| {
                    std::mem::discriminant(v) == std::mem::discriminant(guest.virtualization)
                        && v.container_identity()
                            .is_some_and(|stored| stored.same_container(&identity))
                })
        })
        .max_by_key(|h| h.last_seen_at)
        .map(|h| h.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::hosts::r#impl::base::HostBase;
    use crate::server::hosts::r#impl::virtualization::{
        ContainerHostVirtualization, ContainerNetworkType,
    };
    use crate::server::services::definitions::ServiceDefinitionRegistry;
    use crate::server::services::r#impl::virtualization::{
        DockerVirtualization, PodmanVirtualization, ServiceVirtualization,
    };

    const HOST: Uuid = Uuid::from_u128(1);
    const SITE: Uuid = Uuid::from_u128(2);

    fn docker(name: &str, id: &str) -> ServiceVirtualization {
        ServiceVirtualization::Docker(DockerVirtualization {
            container_name: Some(name.to_string()),
            container_id: Some(id.to_string()),
            orchestration: None,
            image: None,
            state: Default::default(),
        })
    }

    fn service(definition: &str, virtualization: ServiceVirtualization) -> Service {
        let mut service = Service {
            id: Uuid::new_v4(),
            ..Default::default()
        };
        service.base.host_id = HOST;
        service.base.site_id = SITE;
        service.base.service_definition =
            ServiceDefinitionRegistry::find_by_id(definition).unwrap();
        service.base.virtualization_metadata = Some(virtualization);
        service
    }

    #[test]
    fn a_recreated_container_is_found_only_on_its_host_runtime_and_definition() {
        let stored = vec![service("Docker Container", docker("web", "a"))];
        let found = |incoming: &Service| recreated_container(&stored, incoming).map(|s| s.id);

        assert_eq!(
            found(&service("Docker Container", docker("web", "b"))),
            Some(stored[0].id)
        );

        let mut elsewhere = service("Docker Container", docker("web", "b"));
        elsewhere.base.host_id = Uuid::new_v4();
        assert_eq!(found(&elsewhere), None);

        assert_eq!(
            found(&service("Plex Media Server", docker("web", "b"))),
            None
        );

        let podman = ServiceVirtualization::Podman(PodmanVirtualization {
            container_name: Some("web".to_string()),
            container_id: Some("b".to_string()),
            orchestration: None,
            image: None,
            state: Default::default(),
        });
        assert_eq!(found(&service("Docker Container", podman)), None);
    }

    /// The same container ID is `==`'s match, not this one: the fallback leaves it alone.
    #[test]
    fn the_same_container_id_is_not_a_recreation() {
        let stored = vec![service("Docker Container", docker("web", "a"))];
        assert!(
            recreated_container(&stored, &service("Docker Container", docker("web", "a")))
                .is_none()
        );
    }

    fn container_host(owner: Uuid, name: &str, id: &str) -> Host {
        let mut host = Host::new(HostBase {
            site_id: SITE,
            virtualization_service_id: Some(owner),
            virtualization_metadata: Some(HostVirtualization::Docker(
                ContainerHostVirtualization {
                    container_name: Some(name.to_string()),
                    container_id: Some(id.to_string()),
                    orchestration: None,
                    image: None,
                    network_type: ContainerNetworkType::MacVlan,
                    state: Default::default(),
                },
            )),
            ..Default::default()
        });
        host.last_seen_at = crate::server::shared::clock::now();
        host
    }

    #[test]
    fn a_container_host_is_found_under_its_own_runtime_only() {
        let (runtime, other_runtime) = (Uuid::new_v4(), Uuid::new_v4());
        let stored = vec![
            container_host(other_runtime, "pihole", "x"),
            container_host(runtime, "pihole", "a"),
        ];
        let incoming = container_host(runtime, "pihole", "b");

        assert_eq!(
            stored_container_host(ContainerGuest::of(&incoming).unwrap(), &stored),
            Some(stored[1].id)
        );

        let stranger = container_host(Uuid::new_v4(), "pihole", "b");
        assert_eq!(
            stored_container_host(ContainerGuest::of(&stranger).unwrap(), &stored),
            None
        );
    }

    /// A host that is not a container has no container identity to match by.
    #[test]
    fn a_machine_is_no_container_guest() {
        let mut vm = container_host(Uuid::new_v4(), "pihole", "a");
        vm.base.virtualization_metadata = None;
        assert!(ContainerGuest::of(&vm).is_none());
    }
}
