//! A container recreated by its runtime (an image pull, `docker compose up --force-recreate`, a
//! redeploy) comes back with a new container ID. The run that sees it must keep the stored record,
//! and every tag on it, instead of creating a new one and deleting the old (GH #869).
//!
//! Each test replays two runs of one Docker host through `discover_host`, then ends the second run
//! the way a full container listing does (`remove_unreported_guests`). Shares
//! `discovery_stale_port_guards`'s `Lab` and `discovery_removed_children`'s run helpers.

use uuid::Uuid;

use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::credentials::r#impl::types::CredentialType;
use crate::server::daemons::r#impl::api::ScannedEntityIds;
use crate::server::hosts::r#impl::base::{Host, HostBase};
use crate::server::hosts::r#impl::virtualization::{
    ContainerHostVirtualization, ContainerNetworkType, HostVirtualization,
};
use crate::server::interfaces::r#impl::base::InterfaceDataComplete;
use crate::server::ip_addresses::r#impl::base::IPAddress;
use crate::server::ports::r#impl::base::Port;
use crate::server::ports::r#impl::coverage::PortCoverage;
use crate::server::services::r#impl::base::Service;
use crate::server::services::r#impl::virtualization::{
    ContainerOrchestration, DockerVirtualization, ServiceVirtualization, SwarmSlot,
};
use crate::server::shared::entities::EntityDiscriminants;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::traits::Storable;
use crate::server::shared::types::entities::EntitySource;
use crate::server::tags::r#impl::base::{Tag, TagBase};

use super::discovery_stale_port_guards::Lab;
use super::test_services;

fn compose(project: &str, service: Option<&str>, number: Option<u32>) -> ContainerOrchestration {
    ContainerOrchestration::Compose {
        project: project.to_string(),
        service: service.map(str::to_string),
        number,
    }
}

fn swarm_replica(service: &str, slot: u64) -> ContainerOrchestration {
    ContainerOrchestration::Swarm {
        cluster: None,
        stack: Some("shop".to_string()),
        service: service.to_string(),
        slot: SwarmSlot::Replica(slot),
    }
}

fn container_id_of(service: &Service) -> Option<&str> {
    service
        .base
        .virtualization_metadata
        .as_ref()
        .and_then(|v| v.container_id())
}

impl Lab<'_> {
    /// A container the daemon identified as `definition`, as the container scan reports it.
    fn container(
        &self,
        definition: &str,
        name: &str,
        container_id: &str,
        orchestration: Option<ContainerOrchestration>,
        runtime: &Service,
    ) -> Service {
        let mut container = self.container_as(definition, name, runtime, vec![]);
        container.base.virtualization_metadata =
            Some(ServiceVirtualization::Docker(DockerVirtualization {
                state: Default::default(),
                container_name: Some(name.to_string()),
                container_id: Some(container_id.to_string()),
                orchestration,
                image: None,
            }));
        container
    }

    async fn organization_id(&self) -> Uuid {
        self.services
            .site_service
            .get_by_id(&self.site_id)
            .await
            .unwrap()
            .unwrap()
            .base
            .organization_id
    }

    /// Put a new tag on the entity and return the tag's id.
    async fn tag(&self, entity_id: Uuid, entity_type: EntityDiscriminants) -> Uuid {
        let organization_id = self.organization_id().await;
        let tag = self
            .services
            .tag_service
            .create(
                Tag::new(TagBase {
                    name: format!("app-{entity_id}"),
                    organization_id,
                    ..Default::default()
                }),
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();
        self.services
            .entity_tag_service
            .set_tags(entity_id, entity_type, vec![tag.id], organization_id)
            .await
            .unwrap();
        tag.id
    }

    async fn tags_of(&self, entity_id: Uuid, entity_type: EntityDiscriminants) -> Vec<Uuid> {
        self.services
            .entity_tag_service
            .get_tags(&entity_id, &entity_type)
            .await
            .unwrap()
    }

    /// Live services holding the container named `name`.
    async fn containers_named(&self, name: &str) -> Vec<Service> {
        self.stored()
            .await
            .into_iter()
            .filter(|s| {
                s.base
                    .virtualization_metadata
                    .as_ref()
                    .and_then(|v| v.container_name())
                    == Some(name)
            })
            .collect()
    }

    /// What a run reports after submitting the runtime and the containers with these ids: the
    /// stored ids the server answered with, which is what the daemon collects.
    async fn reported_containers(
        &self,
        extra_hosts: &[Uuid],
        container_ids: &[&str],
    ) -> ScannedEntityIds {
        let mut host_ids = vec![self.host_id];
        host_ids.extend_from_slice(extra_hosts);
        ScannedEntityIds {
            host_ids,
            service_ids: self
                .stored()
                .await
                .into_iter()
                .filter(|s| {
                    s.base.name == "Docker"
                        || container_id_of(s).is_some_and(|id| container_ids.contains(&id))
                })
                .map(|s| s.id)
                .collect(),
            ..Default::default()
        }
    }

    /// One Docker-socket run of the lab's host: the runtime and these containers, each with the
    /// Compose project alone, as a daemon older than v0.20.2 reports it.
    async fn docker_run(&self, containers: &[(&str, &str, &str, Option<&str>)]) {
        let orchestrated: Vec<_> = containers
            .iter()
            .map(|(definition, name, id, project)| {
                (
                    *definition,
                    *name,
                    *id,
                    project.map(|p| compose(p, None, None)),
                )
            })
            .collect();
        self.docker_run_orchestrated(&orchestrated).await;
    }

    /// One Docker-socket run of the lab's host: the runtime and these containers.
    async fn docker_run_orchestrated(
        &self,
        containers: &[(&str, &str, &str, Option<ContainerOrchestration>)],
    ) {
        let lan = self.lan_ip();
        let runtime = self.runtime(&lan);
        let mut services = vec![runtime.clone()];
        for (definition, name, id, orchestration) in containers {
            services.push(self.container(definition, name, id, orchestration.clone(), &runtime));
        }
        self.scan(vec![lan], vec![], services).await;
    }

    /// The runtime's stored service id.
    pub(super) async fn runtime_id(&self) -> Uuid {
        self.named("Docker").await.expect("runtime stored").id
    }

    /// A macvlan container submitted as a host of its own under the stored runtime, as the
    /// container scan does. Returns the stored host's id.
    async fn submit_lan_container(
        &self,
        name: &str,
        container_id: &str,
        compose_project: Option<&str>,
        address: IPAddress,
        runtime_id: Uuid,
    ) -> Uuid {
        self.submit_lan_host(
            Some((name, container_id, compose_project)),
            address,
            runtime_id,
            vec![],
            vec![],
        )
        .await
    }

    /// The host at `address` with the ports and services found on it: the runtime's report of
    /// `container` (its name, ID and Compose project), or a report without container details.
    pub(super) async fn submit_lan_host(
        &self,
        container: Option<(&str, &str, Option<&str>)>,
        address: IPAddress,
        runtime_id: Uuid,
        ports: Vec<Port>,
        services: Vec<Service>,
    ) -> Uuid {
        let host = Host::new(HostBase {
            site_id: self.site_id,
            source: EntitySource::Discovery,
            virtualization_service_id: container.map(|_| runtime_id),
            virtualization_metadata: container.map(|(name, container_id, compose_project)| {
                HostVirtualization::Docker(ContainerHostVirtualization {
                    state: Default::default(),
                    container_name: Some(name.to_string()),
                    container_id: Some(container_id.to_string()),
                    orchestration: compose_project.map(|project| compose(project, None, None)),
                    image: None,
                    network_type: ContainerNetworkType::MacVlan,
                })
            }),
            ..Default::default()
        });
        self.services
            .host_service
            .discover_host(
                host,
                vec![address],
                ports,
                services,
                vec![],
                vec![],
                false,
                InterfaceDataComplete::none(),
                &PortCoverage::default(),
                None,
                AuthenticatedEntity::System,
                None,
            )
            .await
            .expect("the container host persists")
            .host
            .id
    }

    /// Live hosts the runtime virtualizes.
    async fn guest_hosts(&self, runtime_id: Uuid) -> Vec<Host> {
        self.services
            .host_service
            .get_all(StorableFilter::<Host>::new_from_site_ids(&[self.site_id]).live())
            .await
            .unwrap()
            .into_iter()
            .filter(|h| h.base.virtualization_service_id == Some(runtime_id))
            .collect()
    }
}

// ================================================================================================
// Characterization: paths the fix must leave as they are. Green before the change and after.
// ================================================================================================

/// A rescan reporting the same container ID keeps the stored service and its tag.
#[tokio::test]
async fn the_same_container_id_keeps_its_service() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let docker = lab
        .credential(CredentialType::DockerSocket { socket_path: None })
        .await;
    lab.docker_run(&[("Plex Media Server", "media-plex-1", "aaa", Some("media"))])
        .await;
    let stored = lab.containers_named("media-plex-1").await.remove(0);
    let tag = lab.tag(stored.id, EntityDiscriminants::Service).await;

    lab.docker_run(&[("Plex Media Server", "media-plex-1", "aaa", Some("media"))])
        .await;
    let scanned = lab.reported_containers(&[], &["aaa"]).await;
    lab.finish_run(docker, &[lab.host_id], &scanned).await;

    let live = lab.containers_named("media-plex-1").await;
    assert_eq!(
        live.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![stored.id]
    );
    assert_eq!(
        lab.tags_of(stored.id, EntityDiscriminants::Service).await,
        vec![tag]
    );
}

/// The same container name under another Compose project is another container: a new service,
/// and the old one, no longer listed, goes.
#[tokio::test]
async fn the_same_name_in_another_compose_project_is_a_new_service() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let docker = lab
        .credential(CredentialType::DockerSocket { socket_path: None })
        .await;
    lab.docker_run(&[("Docker Container", "web", "aaa", Some("shop"))])
        .await;
    let stored = lab.containers_named("web").await.remove(0);

    lab.docker_run(&[("Docker Container", "web", "bbb", Some("blog"))])
        .await;
    let scanned = lab.reported_containers(&[], &["bbb"]).await;
    lab.finish_run(docker, &[lab.host_id], &scanned).await;

    let live = lab.containers_named("web").await;
    assert_eq!(live.len(), 1);
    assert_ne!(live[0].id, stored.id);
    assert_eq!(container_id_of(&live[0]), Some("bbb"));
}

/// A service created through the API for a container named like a stored one, under another
/// container ID, is a new service: API creates never take a stored container's record.
#[tokio::test]
async fn an_api_created_container_service_is_a_new_service() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.docker_run(&[("Docker Container", "web", "aaa", None)])
        .await;
    let stored = lab.containers_named("web").await.remove(0);

    let runtime = lab.named("Docker").await.unwrap();
    let mut manual = lab.container("Docker Container", "web", "bbb", None, &runtime);
    manual.base.host_id = lab.host_id;
    manual.base.source = EntitySource::Manual;
    let created = services
        .service_service
        .create(manual, AuthenticatedEntity::System)
        .await
        .expect("manual service stored");

    assert_ne!(created.id, stored.id);
    assert_eq!(lab.containers_named("web").await.len(), 2);
}

/// A macvlan container recreated at the same address keeps its host through the address, as it
/// always has.
#[tokio::test]
async fn a_lan_container_at_the_same_address_keeps_its_host() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.docker_run(&[]).await;
    let runtime_id = lab.runtime_id().await;
    let first = lab
        .submit_lan_container(
            "dns-pihole-1",
            "aaa",
            Some("dns"),
            lab.lan_ip_at("192.168.4.200", "02:42:c0:a8:04:c8"),
            runtime_id,
        )
        .await;

    let second = lab
        .submit_lan_container(
            "dns-pihole-1",
            "bbb",
            Some("dns"),
            lab.lan_ip_at("192.168.4.200", "02:42:c0:a8:04:c8"),
            runtime_id,
        )
        .await;

    assert_eq!(second, first);
}

/// An API host create naming a container that a stored container host also names, at another
/// address, is a new host: the API path never matches by container.
#[tokio::test]
async fn an_api_created_container_host_is_a_new_host() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.docker_run(&[]).await;
    let runtime_id = lab.runtime_id().await;
    let stored = lab
        .submit_lan_container(
            "dns-pihole-1",
            "aaa",
            Some("dns"),
            lab.lan_ip_at("192.168.4.200", "02:42:c0:a8:04:c8"),
            runtime_id,
        )
        .await;

    let mut request = crate::server::shared::types::examples::create_host_request();
    request.site_id = lab.site_id;
    request.ip_addresses = vec![];
    request.ports = vec![];
    request.services = vec![];
    request.interfaces = vec![];
    request.virtualization_service_id = Some(runtime_id);
    request.virtualization_metadata =
        Some(HostVirtualization::Docker(ContainerHostVirtualization {
            state: Default::default(),
            container_name: Some("dns-pihole-1".to_string()),
            container_id: Some("bbb".to_string()),
            orchestration: Some(compose("dns", None, None)),
            image: None,
            network_type: ContainerNetworkType::MacVlan,
        }));
    let created = services
        .host_service
        .create_from_request(request, AuthenticatedEntity::System)
        .await
        .expect("the API host persists");

    assert_ne!(created.id, stored);
}

/// Containers named alike under two runtimes on two hosts are two hosts.
#[tokio::test]
async fn lan_containers_named_alike_under_two_runtimes_stay_apart() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.docker_run(&[]).await;
    let first_runtime = lab.runtime_id().await;
    let other = lab.another_host();
    let other_lan = other.second_lan_ip();
    let other_runtime = other.runtime(&other_lan);
    other
        .scan(vec![other_lan], vec![], vec![other_runtime])
        .await;
    let second_runtime = other
        .stored()
        .await
        .into_iter()
        .find(|s| s.base.name == "Docker" && s.base.host_id == other.host_id)
        .unwrap()
        .id;

    let a = lab
        .submit_lan_container(
            "postgres",
            "aaa",
            None,
            lab.lan_ip_at("192.168.4.200", "02:42:c0:a8:04:c8"),
            first_runtime,
        )
        .await;
    let b = lab
        .submit_lan_container(
            "postgres",
            "bbb",
            None,
            lab.lan_ip_at("192.168.4.201", "02:42:c0:a8:04:c9"),
            second_runtime,
        )
        .await;

    assert_ne!(a, b);
}

// ================================================================================================
// GH #869: red on the code before the fix.
// ================================================================================================

/// A Compose container recreated (new container ID, same project and name) keeps its service and
/// its tag, and the stored container ID becomes the new one.
#[tokio::test]
async fn a_recreated_compose_container_keeps_its_service_and_tag() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let docker = lab
        .credential(CredentialType::DockerSocket { socket_path: None })
        .await;
    lab.docker_run(&[("Plex Media Server", "media-plex-1", "aaa", Some("media"))])
        .await;
    let stored = lab.containers_named("media-plex-1").await.remove(0);
    let tag = lab.tag(stored.id, EntityDiscriminants::Service).await;

    lab.docker_run(&[("Plex Media Server", "media-plex-1", "bbb", Some("media"))])
        .await;
    let scanned = lab.reported_containers(&[], &["bbb"]).await;
    lab.finish_run(docker, &[lab.host_id], &scanned).await;

    let live = lab.containers_named("media-plex-1").await;
    assert_eq!(
        live.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![stored.id]
    );
    assert_eq!(container_id_of(&live[0]), Some("bbb"));
    assert_eq!(
        lab.tags_of(stored.id, EntityDiscriminants::Service).await,
        vec![tag]
    );
}

/// A container the daemon could not identify, started without Compose and recreated under the
/// same name, keeps its service.
#[tokio::test]
async fn a_recreated_plain_container_keeps_its_service() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let docker = lab
        .credential(CredentialType::DockerSocket { socket_path: None })
        .await;
    lab.docker_run(&[("Docker Container", "homepage", "aaa", None)])
        .await;
    let stored = lab.containers_named("homepage").await.remove(0);
    let tag = lab.tag(stored.id, EntityDiscriminants::Service).await;

    lab.docker_run(&[("Docker Container", "homepage", "bbb", None)])
        .await;
    let scanned = lab.reported_containers(&[], &["bbb"]).await;
    lab.finish_run(docker, &[lab.host_id], &scanned).await;

    let live = lab.containers_named("homepage").await;
    assert_eq!(
        live.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![stored.id]
    );
    assert_eq!(
        lab.tags_of(stored.id, EntityDiscriminants::Service).await,
        vec![tag]
    );
}

/// Two replicas of one Compose service stay two services, and each keeps its own record when both
/// are recreated.
#[tokio::test]
async fn recreated_replicas_each_keep_their_own_service() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let docker = lab
        .credential(CredentialType::DockerSocket { socket_path: None })
        .await;
    lab.docker_run(&[
        ("Docker Container", "shop-web-1", "a1", Some("shop")),
        ("Docker Container", "shop-web-2", "a2", Some("shop")),
    ])
    .await;
    let one = lab.containers_named("shop-web-1").await.remove(0);
    let two = lab.containers_named("shop-web-2").await.remove(0);
    assert_ne!(one.id, two.id);

    lab.docker_run(&[
        ("Docker Container", "shop-web-1", "b1", Some("shop")),
        ("Docker Container", "shop-web-2", "b2", Some("shop")),
    ])
    .await;
    let scanned = lab.reported_containers(&[], &["b1", "b2"]).await;
    lab.finish_run(docker, &[lab.host_id], &scanned).await;

    let live_one = lab.containers_named("shop-web-1").await;
    let live_two = lab.containers_named("shop-web-2").await;
    assert_eq!(
        live_one.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![one.id]
    );
    assert_eq!(
        live_two.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![two.id]
    );
    assert_eq!(container_id_of(&live_one[0]), Some("b1"));
    assert_eq!(container_id_of(&live_two[0]), Some("b2"));
}

/// A macvlan container recreated with a new address, MAC and container ID keeps its host and the
/// host's tag.
#[tokio::test]
async fn a_recreated_lan_container_keeps_its_host_and_tag() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let docker = lab
        .credential(CredentialType::DockerSocket { socket_path: None })
        .await;
    lab.docker_run(&[]).await;
    let runtime_id = lab.runtime_id().await;
    let stored = lab
        .submit_lan_container(
            "dns-pihole-1",
            "aaa",
            Some("dns"),
            lab.lan_ip_at("192.168.4.200", "02:42:c0:a8:04:c8"),
            runtime_id,
        )
        .await;
    let tag = lab.tag(stored, EntityDiscriminants::Host).await;

    lab.docker_run(&[]).await;
    let recreated = lab
        .submit_lan_container(
            "dns-pihole-1",
            "bbb",
            Some("dns"),
            lab.lan_ip_at("192.168.4.201", "02:42:c0:a8:04:c9"),
            runtime_id,
        )
        .await;
    let scanned = lab.reported_containers(&[recreated], &[]).await;
    lab.finish_run(docker, &[lab.host_id], &scanned).await;

    assert_eq!(recreated, stored);
    let guests = lab.guest_hosts(runtime_id).await;
    assert_eq!(
        guests.iter().map(|h| h.id).collect::<Vec<_>>(),
        vec![stored]
    );
    assert_eq!(
        guests[0]
            .base
            .virtualization_metadata
            .as_ref()
            .and_then(|v| v.guest_id()),
        Some("bbb")
    );
    assert_eq!(
        lab.tags_of(stored, EntityDiscriminants::Host).await,
        vec![tag]
    );
}

/// Two macvlan containers recreated with their addresses swapped each keep their own host: the
/// container, not the address, says which host it is.
#[tokio::test]
async fn lan_containers_that_swap_addresses_keep_their_own_hosts() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.docker_run(&[]).await;
    let runtime_id = lab.runtime_id().await;
    let dns = lab
        .submit_lan_container(
            "dns-pihole-1",
            "a1",
            Some("dns"),
            lab.lan_ip_at("192.168.4.200", "02:42:c0:a8:04:c8"),
            runtime_id,
        )
        .await;
    let proxy = lab
        .submit_lan_container(
            "edge-caddy-1",
            "a2",
            Some("edge"),
            lab.lan_ip_at("192.168.4.201", "02:42:c0:a8:04:c9"),
            runtime_id,
        )
        .await;

    let dns_again = lab
        .submit_lan_container(
            "dns-pihole-1",
            "b1",
            Some("dns"),
            lab.lan_ip_at("192.168.4.201", "02:42:c0:a8:04:c9"),
            runtime_id,
        )
        .await;
    let proxy_again = lab
        .submit_lan_container(
            "edge-caddy-1",
            "b2",
            Some("edge"),
            lab.lan_ip_at("192.168.4.200", "02:42:c0:a8:04:c8"),
            runtime_id,
        )
        .await;

    assert_eq!(dns_again, dns);
    assert_eq!(proxy_again, proxy);
}

// ================================================================================================
// GH #869, orchestrator slots: red until the match reads them.
// ================================================================================================

/// A Compose container whose `container_name:` was edited keeps its service: the slot (project,
/// service, replica number) is the same.
#[tokio::test]
async fn a_renamed_compose_container_in_the_same_slot_keeps_its_service() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let docker = lab
        .credential(CredentialType::DockerSocket { socket_path: None })
        .await;
    let slot = compose("media", Some("plex"), Some(1));
    lab.docker_run_orchestrated(&[("Plex Media Server", "plex", "aaa", Some(slot.clone()))])
        .await;
    let stored = lab.containers_named("plex").await.remove(0);

    lab.docker_run_orchestrated(&[("Plex Media Server", "media-plex", "bbb", Some(slot))])
        .await;
    let scanned = lab.reported_containers(&[], &["bbb"]).await;
    lab.finish_run(docker, &[lab.host_id], &scanned).await;

    let live = lab.containers_named("media-plex").await;
    assert_eq!(
        live.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![stored.id]
    );
    assert!(lab.containers_named("plex").await.is_empty());
}

/// A Swarm redeploy gives each task a new name and container ID. Each replica keeps its service
/// through its slot, and the two replicas stay apart.
#[tokio::test]
async fn redeployed_swarm_replicas_keep_their_services() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let docker = lab
        .credential(CredentialType::DockerSocket { socket_path: None })
        .await;
    lab.docker_run_orchestrated(&[
        (
            "Docker Container",
            "shop_web.1.task1a",
            "a1",
            Some(swarm_replica("shop_web", 1)),
        ),
        (
            "Docker Container",
            "shop_web.2.task2a",
            "a2",
            Some(swarm_replica("shop_web", 2)),
        ),
    ])
    .await;
    let one = lab.containers_named("shop_web.1.task1a").await.remove(0);
    let two = lab.containers_named("shop_web.2.task2a").await.remove(0);

    lab.docker_run_orchestrated(&[
        (
            "Docker Container",
            "shop_web.1.task1b",
            "b1",
            Some(swarm_replica("shop_web", 1)),
        ),
        (
            "Docker Container",
            "shop_web.2.task2b",
            "b2",
            Some(swarm_replica("shop_web", 2)),
        ),
    ])
    .await;
    let scanned = lab.reported_containers(&[], &["b1", "b2"]).await;
    lab.finish_run(docker, &[lab.host_id], &scanned).await;

    let live_one = lab.containers_named("shop_web.1.task1b").await;
    let live_two = lab.containers_named("shop_web.2.task2b").await;
    assert_eq!(
        live_one.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![one.id]
    );
    assert_eq!(
        live_two.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![two.id]
    );
}

/// A service stored from a daemon older than v0.20.2 holds the Compose project alone. The first
/// run of a current daemon after a recreate reports the full slot, and the name carries the match.
#[tokio::test]
async fn a_service_stored_without_a_slot_is_found_again_by_name() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let docker = lab
        .credential(CredentialType::DockerSocket { socket_path: None })
        .await;
    lab.docker_run(&[("Docker Container", "shop-web-1", "aaa", Some("shop"))])
        .await;
    let stored = lab.containers_named("shop-web-1").await.remove(0);

    lab.docker_run_orchestrated(&[(
        "Docker Container",
        "shop-web-1",
        "bbb",
        Some(compose("shop", Some("web"), Some(1))),
    )])
    .await;
    let scanned = lab.reported_containers(&[], &["bbb"]).await;
    lab.finish_run(docker, &[lab.host_id], &scanned).await;

    let live = lab.containers_named("shop-web-1").await;
    assert_eq!(
        live.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![stored.id]
    );
    assert_eq!(
        live[0]
            .base
            .virtualization_metadata
            .as_ref()
            .and_then(|v| v.orchestration()),
        Some(&compose("shop", Some("web"), Some(1)))
    );
}

/// Characterization, the case-2 rule: a network scan finds the container's SSH on the port the
/// container publishes, with no container details. It is the container's service, not a second
/// one, and the container's details stay on it.
#[tokio::test]
async fn a_network_scan_of_a_containers_port_is_the_containers_service() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let (lan, p22) = (lab.lan_ip(), lab.tcp(22));
    let runtime = lab.runtime(&lan);
    let ssh = lab.container_as("SSH", "bastion", &runtime, vec![(&p22, &lan)]);
    lab.scan(vec![lan], vec![p22], vec![runtime, ssh]).await;
    let stored = lab.containers_named("bastion").await.remove(0);

    let (lan, p22) = (lab.lan_ip(), lab.tcp(22));
    let found = lab.service("SSH", vec![(&p22, &lan)]);
    lab.scan(vec![lan], vec![p22], vec![found]).await;

    let ssh: Vec<Uuid> = lab
        .stored()
        .await
        .into_iter()
        .filter(|s| s.base.service_definition.id() == "SSH")
        .map(|s| s.id)
        .collect();
    assert_eq!(ssh, vec![stored.id]);
    assert_eq!(lab.containers_named("bastion").await.len(), 1);
}
