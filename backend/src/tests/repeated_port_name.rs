//! A device that reports two ports with one name (GH #910). The scan skips the repeated port and
//! writes everything else, on a rescan as on the first scan.

use std::collections::HashSet;

use serde_json::json;
use uuid::Uuid;

use super::discovery_stale_port_guards::Lab;
use super::self_hosted_licensing::cloud_test_state;
use super::tenant_isolation::{put, tenant};
use super::{host, organization, test_services};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::credentials::r#impl::types::{CredentialAssignment, CredentialType};
use crate::server::hosts::r#impl::base::{Host, HostBase};
use crate::server::interfaces::r#impl::base::{
    IfOperStatus, Interface, InterfaceBase, InterfaceDataComplete,
};
use crate::server::ip_addresses::r#impl::base::{MacEvidence, MacEvidenceValue};
use crate::server::ports::r#impl::coverage::PortCoverage;
use crate::server::services::r#impl::patterns::ClientProbe;
use crate::server::shared::attribution::AttributeSource;
use crate::server::shared::events::types::UpdateReason;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::traits::{Storable, Storage};
use crate::server::shared::storage::unique_index::UniqueIndex;
use crate::server::shared::types::api::ValidationError;
use crate::server::shared::types::entities::EntitySource;
use crate::server::tags::groups::base::{TagGroup, TagGroupBase};

/// `internal` (both rows) and `rspan` carry this MAC, and so does the switch's address.
const SHARED_MAC: &str = "02:1c:65:32:e5:dd";
const MGMT_MAC: &str = "02:1c:65:32:e5:d0";

fn port(if_index: i32, if_name: &str, mac: &str, oper_status: IfOperStatus) -> Interface {
    let snmp = AttributeSource::Probe(ClientProbe::Snmp);
    Interface::new(InterfaceBase {
        if_index: Some(if_index),
        if_name: Some(if_name.to_string()),
        if_type: Some(6),
        oper_status: Some(oper_status),
        mac_address: Some(MacEvidence::new(
            MacEvidenceValue(mac.parse().unwrap()),
            snmp,
        )),
        interface_source: snmp,
        ..Default::default()
    })
}

/// The switch's ifTable. `rspan` comes after the repeated `internal`, whose MAC it shares.
fn switch_ports(status: IfOperStatus) -> Vec<Interface> {
    vec![
        port(29, "internal", SHARED_MAC, IfOperStatus::Up),
        port(30, "internal", SHARED_MAC, IfOperStatus::Up),
        port(33, "mgmt", MGMT_MAC, status),
        port(35, "rspan", SHARED_MAC, status),
    ]
}

/// Scan the lab's host with a complete ifTable. `rspan` carries the switch's address.
async fn scan(
    lab: &Lab<'_>,
    mut interfaces: Vec<Interface>,
    credentials: &[Uuid],
) -> anyhow::Result<()> {
    let address = lab.lan_ip();
    for interface in &mut interfaces {
        if interface.base.if_name.as_deref() == Some("rspan") {
            interface.base.ip_address_id = Some(address.id);
        }
    }
    let mut switch = Host::new(HostBase {
        site_id: lab.site_id,
        source: EntitySource::Discovery,
        credential_assignments: credentials
            .iter()
            .map(|credential_id| CredentialAssignment {
                credential_id: *credential_id,
                ip_address_ids: None,
            })
            .collect(),
        ..Default::default()
    });
    switch.id = lab.host_id;
    lab.services
        .host_service
        .discover_host(
            switch,
            vec![address],
            vec![],
            vec![],
            interfaces,
            vec![],
            true,
            InterfaceDataComplete::default(),
            &PortCoverage::default(),
            None,
            AuthenticatedEntity::System,
            None,
        )
        .await
        .map(|_| ())
}

async fn stored(lab: &Lab<'_>) -> Vec<Interface> {
    lab.services
        .interface_service
        .get_for_host(&lab.host_id)
        .await
        .unwrap()
}

/// The one stored port with this name.
fn named<'a>(ports: &'a [Interface], name: &str) -> &'a Interface {
    let matching: Vec<&Interface> = ports
        .iter()
        .filter(|p| p.base.if_name.as_deref() == Some(name))
        .collect();
    let [only] = matching.as_slice() else {
        panic!("expected one port named {name}, found {}", matching.len());
    };
    only
}

#[tokio::test]
async fn a_rescan_skips_the_repeated_port_and_updates_the_rest() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;

    scan(&lab, switch_ports(IfOperStatus::Up), &[])
        .await
        .expect("the first scan persists");
    let first = stored(&lab).await;
    let rspan = named(&first, "rspan");
    assert!(rspan.base.ip_address_id.is_some(), "rspan has its address");
    let ids: HashSet<Uuid> = first.iter().map(|p| p.id).collect();

    for status in [IfOperStatus::Down, IfOperStatus::Dormant] {
        scan(&lab, switch_ports(status), &[])
            .await
            .expect("a rescan persists");

        let ports = stored(&lab).await;
        assert_eq!(ports.iter().map(|p| p.id).collect::<HashSet<_>>(), ids);
        assert_eq!(named(&ports, "internal").base.if_index, Some(29));
        assert_eq!(named(&ports, "mgmt").base.oper_status, Some(status));
        let after = named(&ports, "rspan");
        assert_eq!(after.base.oper_status, Some(status));
        assert_eq!(after.id, rspan.id);
        assert_eq!(after.base.if_index, Some(35));
        assert_eq!(after.base.ip_address_id, rspan.base.ip_address_id);
    }
}

/// Credential assignments are stored after the ports.
#[tokio::test]
async fn a_rescan_stores_what_comes_after_the_repeated_port() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let credential = lab
        .credential(CredentialType::DockerSocket { socket_path: None })
        .await;

    scan(&lab, switch_ports(IfOperStatus::Up), &[])
        .await
        .expect("the first scan persists");
    scan(&lab, switch_ports(IfOperStatus::Up), &[credential])
        .await
        .expect("the rescan persists");

    let assigned: Vec<Uuid> = services
        .credential_service
        .get_credential_assignments_for_host(&lab.host_id)
        .await
        .unwrap()
        .into_iter()
        .map(|a| a.credential_id)
        .collect();
    assert_eq!(assigned, vec![credential]);
}

/// Only an error about the port itself is skipped. Any other one stops the device.
#[tokio::test]
async fn a_broken_reference_on_a_stored_port_stops_the_scan() {
    let (storage, services, _container) = test_services().await;
    let lab = Lab::new(&services, &storage).await;
    let mgmt = || port(33, "mgmt", MGMT_MAC, IfOperStatus::Up);

    scan(&lab, vec![mgmt()], &[])
        .await
        .expect("the first scan persists");
    let mut broken = mgmt();
    broken.last_discovery_id = Some(Uuid::new_v4());
    let error = scan(&lab, vec![broken], &[])
        .await
        .expect_err("the scan stops");

    let Some(sqlx::Error::Database(database)) = error.downcast_ref::<sqlx::Error>() else {
        panic!("expected a database error, got {error:?}");
    };
    assert!(database.is_foreign_key_violation(), "{database}");
}

#[tokio::test]
async fn renaming_a_port_to_a_taken_name_answers_400_and_says_so() {
    let (state, _container) = cloud_test_state().await;
    let own = tenant(&state, "own@example.com").await;
    let interfaces = &state.services.interface_service;
    let switch = state
        .services
        .host_service
        .create(host(&own.site.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let mut rows = Vec::new();
    for (if_index, name) in [(1, "eth0"), (2, "eth1")] {
        let mut row = port(if_index, name, MGMT_MAC, IfOperStatus::Up);
        row.base.host_id = switch.id;
        row.base.site_id = own.site.id;
        let created = interfaces.create(row, AuthenticatedEntity::System).await;
        rows.push(created.unwrap());
    }
    let mut renamed = rows.remove(1);
    renamed.base.if_name = Some("eth0".to_string());

    let path = format!("/api/v1/interfaces/{}", renamed.id);
    let (status, answer) = put(own.addr, &path, &json!(renamed)).await;
    assert_eq!(status, 400, "{answer}");
    assert_eq!(answer["error"], UniqueIndex::InterfaceName.to_string());

    let error = interfaces
        .update(
            &mut renamed,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .expect_err("the name is taken");
    assert!(error.is::<ValidationError>(), "{error:?}");
}

/// The service refuses a taken name first, so only two renames at once reach the index.
#[tokio::test]
async fn a_tag_group_rename_the_index_refuses_is_a_validation_error() {
    let (storage, _services, _container) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let group = |name: &str| {
        TagGroup::new(TagGroupBase {
            name: name.to_string(),
            organization_id: org.id,
            ..Default::default()
        })
    };
    storage.tag_groups.create(&group("Racks")).await.unwrap();
    let mut other = storage.tag_groups.create(&group("Rooms")).await.unwrap();
    other.base.name = "Racks".to_string();

    let error = storage
        .tag_groups
        .update(&mut other)
        .await
        .expect_err("the name is taken");
    assert!(error.is::<ValidationError>(), "{error:?}");
    assert_eq!(error.downcast_ref(), Some(&UniqueIndex::TagGroupName));
}
