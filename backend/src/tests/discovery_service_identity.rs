//! A service keeps its record when a scan identifies the same software differently (GH #934).
//!
//! The same container is the same software, whatever a scan calls it, so its service takes the new
//! type and keeps its id. A type a person chose stays, and scans keep finding the service by the
//! type they detect. Something else on the port of an uncorrected service without a container is a
//! new service. Shares the `Lab` in `discovery_stale_port_guards`.

use std::collections::HashSet;

use uuid::Uuid;

use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::dependencies::r#impl::base::DependencyMembers;
use crate::server::hosts::r#impl::api::{ServiceInput, UpdateHostRequest};
use crate::server::ip_addresses::r#impl::base::IPAddress;
use crate::server::ports::r#impl::base::Port;
use crate::server::services::definitions::ServiceDefinitionRegistry;
use crate::server::services::r#impl::base::Service;
use crate::server::services::r#impl::patterns::{MatchConfidence, MatchDetails, MatchReason};
use crate::server::services::r#impl::virtualization::{
    DockerVirtualization, ServiceVirtualization,
};
use crate::server::shared::events::types::{DeletionReason, UpdateReason};
use crate::server::shared::relations as R;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::traits::Storage;
use crate::server::shared::types::api::ValidationError;
use crate::server::shared::types::entities::EntitySource;
use crate::server::shared::types::guest_state::GuestState;

use super::discovery_stale_port_guards::{LAN_IP, Lab};
use super::discovery_stale_port_holders::covering;
use super::updated_at::update_request;
use super::virtualizer_cascade::as_input;
use super::{dependency, test_services};

const PORT: u16 = 8080;

/// One service a scan reports on `PORT`.
#[derive(Clone, Copy)]
struct Report {
    definition: &'static str,
    /// The container's ID, or `None` for a report without container details.
    container: Option<&'static str>,
}

fn in_container(definition: &'static str, container: &'static str) -> Report {
    Report {
        definition,
        container: Some(container),
    }
}

fn without_container(definition: &'static str) -> Report {
    Report {
        definition,
        container: None,
    }
}

/// The dependencies of one service: on the service, and on its port binding.
struct Dependents {
    members: Vec<(Uuid, DependencyMembers)>,
}

impl Lab<'_> {
    /// `definition` as the daemon reports an identified service: named after its type. Its
    /// container is always named "web", so a new container ID is a recreated container.
    fn report(&self, report: Report, runtime: &Service, port: &Port, ip: &IPAddress) -> Service {
        let mut service = match report.container {
            Some(id) => {
                let mut service =
                    self.container_as(report.definition, "web", runtime, vec![(port, ip)]);
                if let Some(ServiceVirtualization::Docker(docker)) =
                    &mut service.base.virtualization_metadata
                {
                    docker.container_id = Some(id.to_string());
                }
                if !service.is_container_placeholder() {
                    service.base.name = report.definition.to_string();
                }
                service
            }
            None => self.service(report.definition, vec![(port, ip)]),
        };
        service.base.source = EntitySource::DiscoveryWithMatch {
            details: MatchDetails::new_certain(report.definition),
        };
        service
    }

    /// A current daemon's scan that covers `PORT` and finds the runtime and `reports` on it.
    async fn scan_reporting(&self, reports: &[Report]) {
        let (lan, port) = (self.lan_ip(), self.tcp(PORT));
        let runtime = self.runtime(&lan);
        let mut services = vec![runtime.clone()];
        services.extend(
            reports
                .iter()
                .map(|r| self.report(*r, &runtime, &port, &lan)),
        );
        self.scan_covering(vec![lan], vec![port], services, covering(LAN_IP, &[PORT]))
            .await;
    }

    /// Every stored service on `PORT`, by type.
    async fn on_port(&self) -> Vec<Service> {
        let port = self.stored_tcp(PORT).await;
        let mut services: Vec<Service> = self
            .stored()
            .await
            .into_iter()
            .filter(|s| s.base.bindings.iter().any(|b| b.port_id() == Some(port.id)))
            .collect();
        services.sort_by_key(|s| s.base.service_definition.id().to_string());
        services
    }

    async fn only_service(&self) -> Service {
        let services = self.on_port().await;
        assert_eq!(services.len(), 1, "one service on the port: {services:?}");
        services.into_iter().next().unwrap()
    }

    /// What the app and the API do when a person picks a type.
    pub(super) async fn person_sets_type(&self, service: &Service, definition: &str) {
        let mut edited = service.clone();
        edited.base.service_definition = ServiceDefinitionRegistry::find_by_id(definition).unwrap();
        self.services
            .service_service
            .update(
                &mut edited,
                AuthenticatedEntity::System,
                UpdateReason::EntityRequested,
            )
            .await
            .expect("the edit is stored");
    }

    async fn add_dependents(&self, service: &Service) -> Dependents {
        let mut members = Vec::new();
        for on in [
            DependencyMembers::Services {
                service_ids: vec![service.id],
            },
            DependencyMembers::Bindings {
                binding_ids: vec![service.base.bindings[0].id()],
            },
        ] {
            let mut dependency = dependency(&self.site_id);
            dependency.base.members = on.clone();
            let id = self
                .services
                .dependency_service
                .create(dependency, AuthenticatedEntity::System)
                .await
                .unwrap()
                .id;
            members.push((id, on));
        }
        Dependents { members }
    }

    /// The dependencies name what they named, and `service` still has it.
    async fn assert_dependents_kept(&self, dependents: &Dependents, service: &Service) {
        for (id, expected) in &dependents.members {
            let stored = self
                .services
                .dependency_service
                .get_by_id(id)
                .await
                .unwrap()
                .expect("dependency stored");
            assert_eq!(&stored.base.members, expected);
            match expected {
                DependencyMembers::Services { service_ids } => {
                    assert_eq!(service_ids, &vec![service.id])
                }
                DependencyMembers::Bindings { binding_ids } => assert!(
                    service.get_binding(binding_ids[0]).is_some(),
                    "the bound port is still there"
                ),
            }
        }
    }
}

fn type_of(service: &Service) -> &str {
    service.base.service_definition.id()
}

/// The dependencies keep their members too.
#[tokio::test]
async fn a_type_a_person_chose_stays_through_rescans_and_a_recreated_container() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
    let zabbix = lab.only_service().await;
    lab.person_sets_type(&zabbix, "AudioBookShelf").await;
    let dependents = lab.add_dependents(&zabbix).await;

    for container in ["a", "a", "b", "b"] {
        lab.scan_reporting(&[in_container("Zabbix", container)])
            .await;
        let stored = lab.only_service().await;
        assert_eq!(stored.id, zabbix.id);
        assert_eq!(type_of(&stored), "AudioBookShelf");
        lab.assert_dependents_kept(&dependents, &stored).await;
    }
}

/// The name was the old type's, so it follows.
#[tokio::test]
async fn a_container_reported_as_another_type_keeps_its_service() {
    for new_container in ["a", "b"] {
        let (storage, services, _container) = test_services().await;
        let lab = Lab::new(&services, &storage).await;
        lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
        let zabbix = lab.only_service().await;
        let dependents = lab.add_dependents(&zabbix).await;

        lab.scan_reporting(&[in_container("AudioBookShelf", new_container)])
            .await;

        let stored = lab.only_service().await;
        assert_eq!(stored.id, zabbix.id);
        assert_eq!(type_of(&stored), "AudioBookShelf");
        assert_eq!(stored.base.name, "AudioBookShelf");
        assert_eq!(
            stored.base.source,
            EntitySource::DiscoveryWithMatch {
                details: MatchDetails::new_certain("AudioBookShelf")
            }
        );
        lab.assert_dependents_kept(&dependents, &stored).await;
    }
}

/// The network scan reads the published port without container details, as the new type or still as
/// the old one. It arrives in the same submission as the container report, before or after it.
#[tokio::test]
async fn the_network_scan_of_a_containers_port_does_not_take_its_service() {
    let new = without_container("AudioBookShelf");
    let old = without_container("Zabbix");
    let container = in_container("AudioBookShelf", "a");
    for reports in [
        [new, container],
        [container, new],
        [old, container],
        [container, old],
    ] {
        let (storage, services, _container) = test_services().await;
        let lab = Lab::new(&services, &storage).await;
        lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
        let zabbix = lab.only_service().await;

        lab.scan_reporting(&reports).await;

        let stored = lab.only_service().await;
        assert_eq!(stored.id, zabbix.id);
        assert_eq!(type_of(&stored), "AudioBookShelf");
        assert!(stored.base.virtualization_metadata.is_some());
    }
}

/// The first scan of a container already stores one service for both reports.
#[tokio::test]
async fn a_first_scan_stores_one_service_for_the_network_and_container_reports() {
    let network = without_container("AudioBookShelf");
    let container = in_container("AudioBookShelf", "a");
    for reports in [[network, container], [container, network]] {
        let (storage, services, _container) = test_services().await;
        let lab = Lab::new(&services, &storage).await;
        lab.scan_reporting(&reports).await;
        assert!(
            lab.only_service()
                .await
                .base
                .virtualization_metadata
                .is_some()
        );
    }
}

/// Without container details, a corrected service keeps its record
/// whatever type scans report on its port.
#[tokio::test]
async fn a_corrected_service_without_a_container_keeps_its_record() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[without_container("Zabbix")]).await;
    let zabbix = lab.only_service().await;
    lab.person_sets_type(&zabbix, "AudioBookShelf").await;
    let dependents = lab.add_dependents(&zabbix).await;

    for reported in ["Zabbix", "Grafana", "AudioBookShelf"] {
        lab.scan_reporting(&[without_container(reported)]).await;
        let stored = lab.only_service().await;
        assert_eq!(stored.id, zabbix.id, "reported as {reported}");
        assert_eq!(type_of(&stored), "AudioBookShelf");
        lab.assert_dependents_kept(&dependents, &stored).await;
    }
}

/// Nobody corrected it, so another product on its port is a new service.
#[tokio::test]
async fn another_product_on_an_uncorrected_port_is_a_new_service() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[without_container("Zabbix")]).await;
    let zabbix = lab.only_service().await;

    lab.scan_reporting(&[without_container("Grafana")]).await;

    let stored = lab.only_service().await;
    assert_ne!(stored.id, zabbix.id);
    assert_eq!(type_of(&stored), "Grafana");
}

/// An unidentified container that a later scan identifies is the same container.
#[tokio::test]
async fn an_identified_container_keeps_its_placeholders_record() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Docker Container", "a")])
        .await;
    let placeholder = lab.only_service().await;
    let dependents = lab.add_dependents(&placeholder).await;

    lab.scan_reporting(&[in_container("AudioBookShelf", "a")])
        .await;

    let stored = lab.only_service().await;
    assert_eq!(stored.id, placeholder.id);
    assert_eq!(type_of(&stored), "AudioBookShelf");
    lab.assert_dependents_kept(&dependents, &stored).await;
}

/// A real product reported beside a service a
/// person gave that product's type is a service of its own.
#[tokio::test]
async fn two_services_in_one_container_stay_two() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let scan = async |types: &[(&'static str, u16)]| {
        let lan = lab.lan_ip();
        let runtime = lab.runtime(&lan);
        let ports: Vec<Port> = types.iter().map(|(_, number)| lab.tcp(*number)).collect();
        let mut reported = vec![runtime.clone()];
        for ((definition, _), port) in types.iter().zip(&ports) {
            reported.push(lab.report(in_container(definition, "a"), &runtime, port, &lan));
        }
        let numbers: Vec<u16> = types.iter().map(|(_, number)| *number).collect();
        lab.scan_covering(vec![lan], ports, reported, covering(LAN_IP, &numbers))
            .await;
    };
    let in_containers = async || {
        let mut types: Vec<(Uuid, String)> = lab
            .stored()
            .await
            .into_iter()
            .filter(|s| s.base.virtualization_metadata.is_some())
            .map(|s| (s.id, type_of(&s).to_string()))
            .collect();
        types.sort_by_key(|(_, name)| name.clone());
        types
    };

    scan(&[("Zabbix", PORT)]).await;
    let zabbix = lab.only_service().await;
    lab.person_sets_type(&zabbix, "Grafana").await;

    let mut ids = Vec::new();
    for _ in 0..3 {
        scan(&[("Zabbix", PORT), ("Grafana", 3000)]).await;
        let stored = in_containers().await;
        assert_eq!(stored.len(), 2, "{stored:?}");
        assert!(stored.iter().any(|(id, _)| *id == zabbix.id));
        ids.push(stored.into_iter().map(|(id, _)| id).collect::<HashSet<_>>());
    }
    assert!(ids.windows(2).all(|pair| pair[0] == pair[1]));
}

/// A runtime owns what it runs, so scans never change its type. A service only a person calls a
/// runtime is still what scans detect.
#[tokio::test]
async fn a_service_a_person_calls_a_runtime_keeps_its_record() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
    let zabbix = lab.only_service().await;
    lab.person_sets_type(&zabbix, "Podman").await;

    lab.scan_reporting(&[in_container("Grafana", "a")]).await;

    let stored = lab.only_service().await;
    assert_eq!(stored.id, zabbix.id);
    assert_eq!(type_of(&stored), "Podman");
    assert_eq!(stored.scanned_definition().id(), "Grafana");
}

/// A daemon newer than this server can report a type the server has no definition for. The service
/// keeps the last type the server knows, shown or detected.
#[tokio::test]
async fn an_unknown_reported_type_replaces_no_known_one() {
    for corrected in [false, true] {
        let (storage, services, _container) = test_services().await;
        let lab = Lab::new(&services, &storage).await;
        lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
        let zabbix = lab.only_service().await;
        if corrected {
            lab.person_sets_type(&zabbix, "AudioBookShelf").await;
        }

        let (lan, port) = (lab.lan_ip(), lab.tcp(PORT));
        let runtime = lab.runtime(&lan);
        let mut unknown = lab.report(in_container("Grafana", "a"), &runtime, &port, &lan);
        unknown.base.service_definition = serde_json::from_str("\"No Such Type\"").unwrap();
        lab.scan_covering(
            vec![lan],
            vec![port],
            vec![runtime, unknown],
            covering(LAN_IP, &[PORT]),
        )
        .await;

        let stored = lab.only_service().await;
        assert_eq!(stored.id, zabbix.id);
        assert_eq!(stored.scanned_definition().id(), "Zabbix");
        assert_eq!(stored.has_chosen_type(), corrected);
    }
}

/// Two hosts stored one unidentified container, which is named after itself. A correction on one
/// copy renamed it after its type, and the two are still one service.
#[test]
fn a_corrected_copy_of_an_unidentified_container_is_a_duplicate() {
    let container = |name: &str| {
        let mut service = Service::default();
        service.base.name = name.to_string();
        service.base.service_definition =
            ServiceDefinitionRegistry::find_by_id("Docker Container").unwrap();
        service.base.virtualization_metadata =
            Some(ServiceVirtualization::Docker(DockerVirtualization {
                state: Default::default(),
                container_name: Some(name.to_string()),
                container_id: None,
                orchestration: None,
                image: None,
            }));
        service
    };
    let mut corrected = container("web");
    corrected.base.detected_definition = Some(corrected.base.service_definition.clone());
    corrected.base.service_definition =
        ServiceDefinitionRegistry::find_by_id("AudioBookShelf").unwrap();
    corrected.base.name = "AudioBookShelf".to_string();

    assert!(corrected.is_duplicate_of(&container("web")));
    assert!(container("web").is_duplicate_of(&corrected));
    assert!(!corrected.is_duplicate_of(&container("db")));
}

/// Nothing identified this container, and a person did. Recreated, it only shows a generic protocol,
/// which says more than nothing and less than the person.
#[tokio::test]
async fn a_corrected_unidentified_container_keeps_its_record_when_recreated() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Docker Container", "a")])
        .await;
    let placeholder = lab.only_service().await;
    lab.person_sets_type(&placeholder, "AudioBookShelf").await;

    lab.scan_reporting(&[in_container("PostgreSQL", "b")]).await;

    let stored = lab.only_service().await;
    assert_eq!(stored.id, placeholder.id);
    assert_eq!(type_of(&stored), "AudioBookShelf");
    assert_eq!(stored.scanned_definition().id(), "PostgreSQL");
}

/// Choosing the type scans detect hands the type back to them.
#[tokio::test]
async fn choosing_the_detected_type_returns_the_service_to_scans() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
    let zabbix = lab.only_service().await;
    lab.person_sets_type(&zabbix, "Grafana").await;
    assert!(lab.only_service().await.has_chosen_type());

    lab.person_sets_type(&lab.only_service().await, "Zabbix")
        .await;
    assert!(!lab.only_service().await.has_chosen_type());

    lab.scan_reporting(&[in_container("AudioBookShelf", "a")])
        .await;
    let stored = lab.only_service().await;
    assert_eq!(stored.id, zabbix.id);
    assert_eq!(type_of(&stored), "AudioBookShelf");
}

/// A save that names no type, or repeats the stored one, is no choice. The host editor sends every
/// service, from a copy that can be older than the last scan.
#[tokio::test]
async fn an_edit_without_a_new_type_is_no_choice() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
    let mut renamed = lab.only_service().await;
    renamed.base.name = "Monitoring".to_string();
    lab.person_sets_type(&renamed, "Zabbix").await;
    assert!(!lab.only_service().await.has_chosen_type());

    lab.scan_reporting(&[in_container("AudioBookShelf", "a")])
        .await;
    let stored = lab.only_service().await;
    assert_eq!(type_of(&stored), "AudioBookShelf");
    assert_eq!(stored.base.name, "Monitoring", "a name a person set stays");
}

/// A type this server has no definition for reads as the fallback one. No scan would
/// replace it once a person asked for it, so an edit and a new service with one are refused.
#[tokio::test]
async fn an_unknown_type_is_refused() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
    let mut edited = lab.only_service().await;
    edited.base.service_definition = serde_json::from_str("\"No Such Type\"").unwrap();
    let refused = services
        .service_service
        .update(
            &mut edited,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await;
    assert!(refused.is_err_and(|e| e.is::<ValidationError>()));

    let mut added = edited.clone();
    added.id = Uuid::new_v4();
    added.base.bindings.clear();
    added.base.source = EntitySource::Manual;
    let refused = services
        .service_service
        .create(added, AuthenticatedEntity::System)
        .await;
    assert!(refused.is_err_and(|e| e.is::<ValidationError>()));

    let stored = lab.only_service().await;
    assert_eq!(type_of(&stored), "Zabbix");
    assert!(!stored.has_chosen_type());
}

/// A stored service can have a type this server no longer defines. Saving it, or its host, for
/// another reason still works. A host save that adds one is refused before it writes anything.
#[tokio::test]
async fn a_service_whose_type_is_gone_can_still_be_saved() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
    let mut gone = lab.only_service().await;
    gone.base.service_definition = serde_json::from_str("\"No Such Type\"").unwrap();
    storage.services.update(&mut gone).await.unwrap();
    let mut edited = lab.only_service().await;
    edited.base.name = "Books".to_string();
    services
        .service_service
        .update(
            &mut edited,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .expect("the service is saved");

    let save_host = |inputs: Vec<ServiceInput>| async {
        let host = services
            .host_service
            .get_by_id(&lab.host_id)
            .await
            .unwrap()
            .unwrap();
        let request = UpdateHostRequest {
            services: Some(inputs),
            ..update_request(&host, host.updated_at)
        };
        services
            .host_service
            .update_from_request(request, AuthenticatedEntity::System)
            .await
    };
    let mut inputs: Vec<ServiceInput> = lab.stored().await.iter().map(as_input).collect();
    let books = inputs.iter_mut().find(|i| i.id == edited.id).unwrap();
    books.name = "Audiobooks".to_string();
    save_host(inputs.clone()).await.expect("the host is saved");
    assert_eq!(lab.only_service().await.base.name, "Audiobooks");

    let mut added = as_input(&edited);
    added.id = Uuid::new_v4();
    added.bindings.clear();
    let refused = save_host(vec![added]).await;
    assert!(refused.is_err_and(|e| e.is::<ValidationError>()));
    assert_eq!(
        lab.stored().await.len(),
        inputs.len(),
        "nothing was deleted"
    );
}

/// Discovery writes back rows it read earlier. One read before a correction must not undo it.
#[tokio::test]
async fn a_scans_older_copy_does_not_undo_a_correction() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
    let read_before = lab.only_service().await;
    lab.person_sets_type(&read_before, "AudioBookShelf").await;

    services
        .service_service
        .update(
            &mut read_before.clone(),
            AuthenticatedEntity::System,
            UpdateReason::ServiceContainerAdopted,
        )
        .await
        .unwrap();
    let after_adoption = lab.only_service().await;
    assert_eq!(type_of(&after_adoption), "AudioBookShelf");
    assert!(after_adoption.has_chosen_type());

    services
        .service_service
        .upsert_service(
            read_before.clone(),
            read_before,
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    assert_eq!(type_of(&lab.only_service().await), "AudioBookShelf");
}

/// A person deletes a service while a scan still holds its copy. The scan's write fails, and does
/// not store bindings for a service that is gone.
#[tokio::test]
async fn a_scans_copy_of_a_deleted_service_is_not_written() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
    let zabbix = lab.only_service().await;
    services
        .service_service
        .delete(
            &zabbix.id,
            AuthenticatedEntity::System,
            DeletionReason::EntityRequested,
        )
        .await
        .unwrap();

    let written = services
        .service_service
        .upsert_service(zabbix.clone(), zabbix, AuthenticatedEntity::System)
        .await;

    assert!(written.is_err());
    assert!(lab.on_port().await.is_empty());
}

/// A corrected service goes stale like any other once nothing answers, and counts
/// as seen while its port does, though no scan recognizes it.
#[tokio::test]
async fn a_corrected_service_is_seen_only_while_its_port_answers() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[without_container("Zabbix")]).await;
    let zabbix = lab.only_service().await;
    lab.person_sets_type(&zabbix, "AudioBookShelf").await;
    let before = lab.only_service().await.last_seen_at;

    lab.scan_covering(
        vec![lab.lan_ip()],
        vec![],
        vec![],
        covering(LAN_IP, &[PORT]),
    )
    .await;
    assert_eq!(lab.only_service().await.last_seen_at, before);

    lab.scan_reporting(&[]).await;
    assert!(lab.only_service().await.last_seen_at > before);

    lab.age_port(PORT).await;
    lab.scan_covering(
        vec![lab.lan_ip()],
        vec![],
        vec![],
        covering(LAN_IP, &[PORT]),
    )
    .await;
    assert!(lab.on_port().await.is_empty(), "released once stale");
}

/// Containers on one port number share the host's port row. One answering doesn't make a corrected
/// one that is gone count as seen.
#[tokio::test]
async fn another_container_on_the_port_number_does_not_keep_a_corrected_one_seen() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let (lan, port) = (lab.lan_ip(), lab.tcp(PORT));
    let (first, second) = (lab.bridge_ip("172.17.0.2"), lab.bridge_ip("172.17.0.3"));
    let runtime = lab.runtime(&lan);
    let gone = lab.container_as("Zabbix", "gone", &runtime, vec![(&port, &first)]);
    let stays = lab.container_as("Grafana", "stays", &runtime, vec![(&port, &second)]);
    lab.scan(
        vec![lan.clone(), first, second.clone()],
        vec![port],
        vec![runtime.clone(), gone, stays.clone()],
    )
    .await;
    let zabbix = lab.named("gone").await.unwrap();
    lab.person_sets_type(&zabbix, "AudioBookShelf").await;
    let before = lab.named("gone").await.unwrap().last_seen_at;

    lab.scan(vec![lan, second], vec![port], vec![runtime, stays.clone()])
        .await;

    assert!(lab.named("stays").await.unwrap().last_seen_at > before);
    assert_eq!(lab.named("gone").await.unwrap().last_seen_at, before);
}

/// A person adding the detected type beside a corrected service gets a service of their own.
#[tokio::test]
async fn an_api_create_of_the_detected_type_is_a_new_service() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let (lan, port, other) = (lab.lan_ip(), lab.tcp(PORT), lab.tcp(3000));
    let zabbix = lab.report(without_container("Zabbix"), &lab.runtime(&lan), &port, &lan);
    lab.scan(vec![lan], vec![port, other], vec![zabbix]).await;
    let corrected = lab.only_service().await;
    lab.person_sets_type(&corrected, "AudioBookShelf").await;

    let created = lab.create_manual("Zabbix", 3000, LAN_IP).await;

    assert_ne!(created.id, corrected.id);
    assert_eq!(type_of(&lab.only_service().await), "AudioBookShelf");
}

/// What a daemon or an API caller sends as the detected type is ignored.
#[test]
fn a_payload_cannot_set_the_detected_type() {
    let mut service = Service::default();
    service.base.detected_definition = ServiceDefinitionRegistry::find_by_id("Zabbix");
    let sent = serde_json::to_value(&service).unwrap();
    assert_eq!(sent["detected_definition"], "Zabbix");
    let read: Service = serde_json::from_value(sent).unwrap();
    assert!(!read.has_chosen_type());
}

/// A container found by its page, then by its image alone: the second report binds no port, so only
/// the container says the two are one service.
#[tokio::test]
async fn a_report_without_a_port_keeps_its_containers_service() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Grafana", "a")]).await;
    let grafana = lab.only_service().await;
    let dependents = lab.add_dependents(&grafana).await;

    let (lan, port) = (lab.lan_ip(), lab.tcp(PORT));
    let runtime = lab.runtime(&lan);
    let mut by_image = lab.report(in_container("AudioBookShelf", "a"), &runtime, &port, &lan);
    by_image.base.bindings.clear();
    lab.scan_covering(
        vec![lan],
        vec![port],
        vec![runtime, by_image],
        covering(LAN_IP, &[PORT]),
    )
    .await;

    let containers: Vec<Service> = lab
        .stored()
        .await
        .into_iter()
        .filter(|s| s.base.virtualization_metadata.is_some())
        .collect();
    assert_eq!(containers.len(), 1, "{containers:?}");
    assert_eq!(containers[0].id, grafana.id);
    assert_eq!(type_of(&containers[0]), "AudioBookShelf");
    lab.assert_dependents_kept(&dependents, &containers[0])
        .await;
}

/// A container with its own LAN address is a host, and its services carry no container details.
struct LanContainer<'a> {
    lab: &'a Lab<'a>,
    runtime_id: Uuid,
}

impl<'a> LanContainer<'a> {
    async fn new(lab: &'a Lab<'a>) -> Self {
        let lan = lab.lan_ip();
        let runtime = lab.runtime(&lan);
        lab.scan(vec![lan], vec![], vec![runtime]).await;
        let runtime_id = lab.runtime_id().await;
        Self { lab, runtime_id }
    }

    /// Scan the address with `reports`, each on a port or on none, and return its host's services.
    async fn scan(
        &self,
        container: Option<(&str, &str)>,
        reports: &[(&str, Option<u16>)],
    ) -> Vec<Service> {
        let lab = self.lab;
        let ip = lab.lan_ip_at("192.168.4.200", "02:42:c0:a8:04:c8");
        let mut ports = Vec::new();
        let mut services = Vec::new();
        for (definition, number) in reports {
            let port = number.map(|number| lab.tcp(number));
            services.push(lab.service(definition, port.iter().map(|p| (p, &ip)).collect()));
            ports.extend(port);
        }
        let host_id = lab
            .submit_lan_host(
                container.map(|(name, id)| (name, id, None)),
                ip,
                self.runtime_id,
                ports,
                services,
            )
            .await;
        lab.services
            .service_service
            .get_for(&R::SERVICE_HOST.at(host_id))
            .await
            .unwrap()
    }
}

fn ids_and_types(services: &[Service]) -> HashSet<(Uuid, String)> {
    services
        .iter()
        .map(|s| (s.id, type_of(s).to_string()))
        .collect()
}

#[tokio::test]
async fn a_lan_container_reported_as_another_type_keeps_its_service() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let lan = LanContainer::new(&lab).await;
    let first = lan
        .scan(Some(("web", "a")), &[("Zabbix", Some(PORT))])
        .await;
    let dependents = lab.add_dependents(&first[0]).await;

    // The same container, then the one its runtime recreated.
    for (id, reported) in [("a", "AudioBookShelf"), ("b", "Grafana")] {
        let stored = lan.scan(Some(("web", id)), &[(reported, Some(PORT))]).await;
        assert_eq!(
            ids_and_types(&stored),
            HashSet::from([(first[0].id, reported.to_string())])
        );
        lab.assert_dependents_kept(&dependents, &stored[0]).await;
    }
}

/// Another container at the address, and a scan that names no container, prove nothing about the
/// stored service, which keeps its type.
#[tokio::test]
async fn a_lan_address_alone_does_not_change_a_type() {
    for container in [Some(("other", "b")), None] {
        let (storage, services, _container) = test_services().await;
        let lab = Lab::new(&services, &storage).await;
        let lan = LanContainer::new(&lab).await;
        let first = lan
            .scan(Some(("web", "a")), &[("Zabbix", Some(PORT))])
            .await;

        let stored = lan.scan(container, &[("AudioBookShelf", Some(PORT))]).await;

        assert!(
            ids_and_types(&stored).is_superset(&ids_and_types(&first)),
            "{container:?}: {stored:?}"
        );
    }
}

/// Either of two services could be the one reported without a port, so neither is.
#[tokio::test]
async fn a_report_without_a_port_takes_neither_of_two_services() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let lan = LanContainer::new(&lab).await;
    let first = lan
        .scan(
            Some(("web", "a")),
            &[("Zabbix", Some(PORT)), ("Grafana", Some(3000))],
        )
        .await;
    assert_eq!(first.len(), 2);

    let stored = lan
        .scan(Some(("web", "a")), &[("AudioBookShelf", None)])
        .await;

    assert_eq!(stored.len(), 3, "{stored:?}");
    assert!(ids_and_types(&stored).is_superset(&ids_and_types(&first)));
}

/// A type a person chose, and a service a person added, are theirs.
#[tokio::test]
async fn a_lan_containers_scan_leaves_what_a_person_set() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let lan = LanContainer::new(&lab).await;
    let first = lan
        .scan(Some(("web", "a")), &[("Zabbix", Some(PORT))])
        .await;
    lab.person_sets_type(&first[0], "AudioBookShelf").await;
    let mut added = lab.service("Prometheus", vec![]);
    added.base.host_id = first[0].base.host_id;
    added.base.source = EntitySource::Manual;
    let added = services
        .service_service
        .create(added, AuthenticatedEntity::System)
        .await
        .unwrap();

    let stored = lan
        .scan(Some(("web", "a")), &[("Grafana", Some(PORT))])
        .await;

    assert_eq!(
        ids_and_types(&stored),
        HashSet::from([
            (first[0].id, "AudioBookShelf".to_string()),
            (added.id, "Prometheus".to_string()),
        ])
    );
}

/// A type matched by a page that only wrote the requested path back (GH #933).
fn matched_by_its_request_path(mut service: Service) -> Service {
    service.base.source = EntitySource::DiscoveryWithMatch {
        details: MatchDetails {
            reason: MatchReason::Reason(
                "Response for http://192.168.4.63:8080/zabbix contained \"zabbix\" in body"
                    .to_string(),
            ),
            confidence: MatchConfidence::High,
        },
    };
    service
}

/// How a scan reported the type now stored for the container.
#[derive(Clone, Copy, Debug)]
enum FoundBy {
    Container,
    /// Without container details, so the placeholder report brings the container.
    Network,
}

impl Lab<'_> {
    /// Store Zabbix, matched by its request path, on `PORT`.
    async fn scan_a_false_zabbix(&self, by: FoundBy) -> Service {
        let (lan, port) = (self.lan_ip(), self.tcp(PORT));
        let runtime = self.runtime(&lan);
        let report = match by {
            FoundBy::Container => in_container("Zabbix", "a"),
            FoundBy::Network => without_container("Zabbix"),
        };
        let zabbix = matched_by_its_request_path(self.report(report, &runtime, &port, &lan));
        self.scan_covering(
            vec![lan],
            vec![port],
            vec![runtime, zabbix],
            covering(LAN_IP, &[PORT]),
        )
        .await;
        self.only_service().await
    }

    /// A scan that finds the container in `state` and identifies nothing in it.
    async fn scan_unidentified(&self, state: GuestState) {
        let (lan, port) = (self.lan_ip(), self.tcp(PORT));
        let runtime = self.runtime(&lan);
        let mut report = self.report(in_container("Docker Container", "a"), &runtime, &port, &lan);
        if let Some(ServiceVirtualization::Docker(docker)) =
            &mut report.base.virtualization_metadata
        {
            docker.state = state;
        }
        self.scan_covering(
            vec![lan],
            vec![port],
            vec![runtime, report],
            covering(LAN_IP, &[PORT]),
        )
        .await;
    }
}

/// A running container that scans no longer identify loses a false type, and gets it back should
/// the product be there after all. Its record and dependencies stay through both.
#[tokio::test]
async fn an_unidentified_running_container_loses_a_false_type() {
    for by in [FoundBy::Container, FoundBy::Network] {
        let (storage, services, _container) = test_services().await;
        let lab = Lab::new(&services, &storage).await;
        let zabbix = lab.scan_a_false_zabbix(by).await;
        let dependents = lab.add_dependents(&zabbix).await;

        lab.scan_unidentified(GuestState::Running).await;
        let stored = lab.only_service().await;
        assert_eq!(stored.id, zabbix.id, "{by:?}");
        assert!(stored.is_container_placeholder(), "{by:?}: {stored:?}");
        assert_eq!(stored.base.name, "web");
        lab.assert_dependents_kept(&dependents, &stored).await;

        lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
        let stored = lab.only_service().await;
        assert_eq!(stored.id, zabbix.id);
        assert_eq!(type_of(&stored), "Zabbix");
        lab.assert_dependents_kept(&dependents, &stored).await;
    }
}

/// Only a running container and a false match say a type is wrong.
#[tokio::test]
async fn an_unidentified_container_otherwise_keeps_its_type() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_a_false_zabbix(FoundBy::Container).await;
    lab.scan_unidentified(GuestState::Stopped).await;
    assert_eq!(type_of(&lab.only_service().await), "Zabbix");

    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    lab.scan_reporting(&[in_container("Zabbix", "a")]).await;
    lab.scan_unidentified(GuestState::Running).await;
    assert_eq!(type_of(&lab.only_service().await), "Zabbix");
}

/// A type and a name a person set stay when the detected type goes.
#[tokio::test]
async fn an_unidentified_container_keeps_what_a_person_set() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let mut zabbix = lab.scan_a_false_zabbix(FoundBy::Container).await;
    zabbix.base.name = "Books".to_string();
    lab.person_sets_type(&zabbix, "AudioBookShelf").await;

    lab.scan_unidentified(GuestState::Running).await;

    let stored = lab.only_service().await;
    assert_eq!(stored.id, zabbix.id);
    assert_eq!(type_of(&stored), "AudioBookShelf");
    assert_eq!(stored.base.name, "Books");
    assert_eq!(stored.scanned_definition().id(), "Docker Container");
}
