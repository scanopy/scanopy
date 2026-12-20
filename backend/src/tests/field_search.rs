//! Free-text search runs the SQL each searchable `EntityField` derives: columns, paths into JSON
//! columns, and one hop to related rows, read live or inside one snapshot.

use chrono::Duration;
use uuid::Uuid;

use super::{host, ip_address, organization, service, site, subnet, test_services};
use crate::server::{
    hosts::r#impl::base::Host,
    interfaces::r#impl::base::{Interface, InterfaceBase},
    ip_addresses::r#impl::base::{MacEvidence, MacEvidenceValue},
    services::r#impl::{
        base::Service,
        virtualization::{DockerVirtualization, ServiceVirtualization},
    },
    shared::{
        attribution::AttributeSource,
        storage::{
            factory::StorageFactory,
            filter::{RowScope, StorableFilter},
            generic::GenericPostgresStorage,
            traits::{Entity, Storage},
        },
        types::guest_state::GuestState,
    },
    snapshots::types::base::Snapshot,
};

const IMAGE: &str = "alpine/socat:1.8";
const INTERFACE_MAC: &str = "02:42:ac:11:00:02";
const IP_MAC: &str = "02:42:ac:11:00:03";
const CLOSED_MAC: &str = "02:42:ac:11:00:09";

fn mac(value: &str) -> MacEvidence {
    MacEvidence::new(
        MacEvidenceValue(value.parse().unwrap()),
        AttributeSource::Unspecified,
    )
}

/// The ids of `T`'s rows matching `text`, live or inside `snapshot`.
async fn matches<T: Entity + std::fmt::Display>(
    storage: &StorageFactory,
    text: &str,
    snapshot: Option<Uuid>,
) -> Vec<Uuid> {
    let filter = match snapshot {
        None => StorableFilter::<T>::new()
            .live()
            .text_search_in(text, RowScope::Live),
        Some(id) => StorableFilter::<T>::new()
            .snapshot_id(&id)
            .text_search_in(text, RowScope::Snapshot),
    };
    GenericPostgresStorage::<T>::new(storage.pool().clone())
        .get_all(filter)
        .await
        .unwrap()
        .iter()
        .map(Entity::id)
        .collect()
}

#[tokio::test]
async fn hosts_and_services_are_found_by_stored_and_related_fields_live_and_in_a_snapshot() {
    let (storage, services, _container) = test_services().await;

    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let s = site(&org.id);
    storage.sites.create(&s).await.unwrap();
    let h = host(&s.id);
    storage.hosts.create(&h).await.unwrap();
    let sn = subnet(&s.id);
    storage.subnets.create(&sn).await.unwrap();

    let mut ip = ip_address(&s.id, &sn.id);
    ip.base.host_id = h.id;
    ip.base.mac_address = Some(mac(IP_MAC));
    storage.ip_addresses.create(&ip).await.unwrap();

    let interface = Interface::new(InterfaceBase {
        host_id: h.id,
        site_id: s.id,
        mac_address: Some(mac(INTERFACE_MAC)),
        ..Default::default()
    });
    storage.interfaces.create(&interface).await.unwrap();

    // A closed copy still keyed to the live host: the interface it describes is gone.
    let mut closed = Interface::new(InterfaceBase {
        host_id: h.id,
        site_id: s.id,
        mac_address: Some(mac(CLOSED_MAC)),
        ..Default::default()
    });
    closed.valid_to = Some(crate::server::shared::clock::now() - Duration::hours(1));
    storage.interfaces.create(&closed).await.unwrap();

    let mut container = service(&s.id, &h.id);
    container.base.virtualization_metadata =
        Some(ServiceVirtualization::Docker(DockerVirtualization {
            container_name: Some("docker-api-proxy".to_string()),
            container_id: None,
            orchestration: None,
            image: Some(IMAGE.to_string()),
            state: GuestState::Running,
        }));
    storage.services.create(&container).await.unwrap();

    // A path into the service's JSON column.
    assert_eq!(
        matches::<Service>(&storage, "socat", None).await,
        vec![container.id]
    );
    // One hop: the host's services, its interfaces and its IP addresses.
    assert_eq!(matches::<Host>(&storage, "socat", None).await, vec![h.id]);
    assert_eq!(
        matches::<Host>(&storage, INTERFACE_MAC, None).await,
        vec![h.id]
    );
    assert_eq!(matches::<Host>(&storage, IP_MAC, None).await, vec![h.id]);
    assert_eq!(
        matches::<Host>(&storage, "192.168.1.100", None).await,
        vec![h.id]
    );
    // Not back: a service isn't found by its host's name, or naming a host would list everything
    // on it.
    assert!(
        matches::<Service>(&storage, "Test Host", None)
            .await
            .is_empty()
    );
    // A closed related row no longer describes the host.
    assert!(matches::<Host>(&storage, CLOSED_MAC, None).await.is_empty());

    let taken_at = crate::server::shared::clock::now() + Duration::seconds(1);
    let snapshot = Snapshot::new(s.id, taken_at, None);
    storage.snapshots.create(&snapshot).await.unwrap();
    services
        .snapshot_service
        .run_close_and_clone(s.id, taken_at, snapshot.id)
        .await
        .unwrap();

    // Inside the snapshot, the copies are found through the snapshot's own related copies.
    let snapshot_hosts = matches::<Host>(&storage, INTERFACE_MAC, Some(snapshot.id)).await;
    assert_eq!(snapshot_hosts.len(), 1);
    assert_ne!(snapshot_hosts[0], h.id);
    assert_eq!(
        matches::<Host>(&storage, "socat", Some(snapshot.id)).await,
        snapshot_hosts
    );
    let snapshot_services = matches::<Service>(&storage, "socat", Some(snapshot.id)).await;
    assert_eq!(snapshot_services.len(), 1);
    assert_ne!(snapshot_services[0], container.id);
    // The live search still finds only the live rows.
    assert_eq!(
        matches::<Host>(&storage, INTERFACE_MAC, None).await,
        vec![h.id]
    );
}

/// Every entity's derived search runs against the migrated schema, live and in a snapshot: a field
/// the registry declares stored, where no column holds it, fails here rather than in a search.
#[tokio::test]
async fn every_derived_search_runs_against_the_schema() {
    use strum::IntoEnumIterator;

    use crate::server::shared::{
        entities::EntityDiscriminants,
        storage::filter::{PATTERN, fragments},
    };

    let (pool, _url, _db) = super::setup_migrated_test_db().await;
    let mut failures = Vec::new();
    for entity in EntityDiscriminants::iter() {
        for scope in [RowScope::Live, RowScope::Snapshot] {
            for condition in fragments(entity, scope) {
                let sql = format!(
                    "SELECT 1 FROM {} WHERE {} LIMIT 0",
                    entity.table().name,
                    condition.replace(PATTERN, "$1")
                );
                if let Err(e) = sqlx::query(&sql).bind("%x%").execute(&pool).await {
                    failures.push(format!("{entity} ({scope:?}): {e}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
