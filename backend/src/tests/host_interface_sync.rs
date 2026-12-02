//! `UpdateHostRequest.interfaces` — manual interface sync via the host update endpoint.
//!
//! Mirrors `ip_addresses`/`ports`/`services` over the interfaces a person made: a client-provided
//! `id` that exists on the host is updated, one that doesn't is created, and an existing row
//! missing from the list is deleted. A discovered interface is left alone. `None` preserves whatever
//! is already there. Newly wired —
//! `InterfaceInput` existed but nothing constructed it from a request before this.

use uuid::Uuid;

use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::hosts::r#impl::api::{
    InterfaceInput, InterfaceNeighboursInput, ManualNeighbourInput, UpdateHostRequest,
};
use crate::server::hosts::r#impl::base::{Host, HostBase};
use crate::server::hosts::r#impl::name::{HostName, HostNameSources};
use crate::server::shared::services::factory::ServiceFactory;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::traits::{Storable, Storage};
use crate::server::shared::types::entities::EntitySource;
use crate::server::sites::r#impl::{Site, SiteBase};

use super::{organization, test_services};

async fn make_host(services: &ServiceFactory, site_id: Uuid) -> Host {
    services
        .host_service
        .create(
            Host::new(HostBase {
                site_id,
                source: EntitySource::Manual,
                ..Default::default()
            }),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap()
}

fn update_request(id: Uuid, interfaces: Option<Vec<InterfaceInput>>) -> UpdateHostRequest {
    UpdateHostRequest {
        id,
        name: HostName::unnamed().value().as_str().to_string(),
        hostname: None,
        description: None,
        virtualization_metadata: None,
        virtualization_service_id: None,
        virtualization_interface_id: None,
        tags: vec![],
        expected_updated_at: None,
        manufacturer: None,
        model: None,
        serial_number: None,
        asset_tag: None,
        sys_location: None,
        sys_contact: None,
        management_url: None,
        os: None,
        device_type: None,
        ip_addresses: None,
        ports: None,
        services: None,
        interfaces,
        interface_neighbours: None,
        credential_assignments: None,
    }
}

fn interface_input(id: Uuid, if_descr: &str) -> InterfaceInput {
    InterfaceInput {
        id,
        if_index: Some(1),
        if_descr: Some(if_descr.to_string()),
        if_name: None,
        if_alias: None,
        if_type: None,
        speed_bps: None,
        admin_status: None,
        oper_status: None,
        mac_address: None,
        ip_address_id: None,
    }
}

#[tokio::test]
async fn a_provided_interface_is_created() {
    let (storage, services, _container) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let site = services
        .site_service
        .create(
            Site::new(SiteBase::new(org.id)),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();

    let host = make_host(&services, site.id).await;
    let interface_id = Uuid::new_v4();

    services
        .host_service
        .update_from_request(
            update_request(host.id, Some(vec![interface_input(interface_id, "eth0")])),
            AuthenticatedEntity::System,
        )
        .await
        .expect("the update must succeed");

    let persisted = services
        .interface_service
        .get_for_host(&host.id)
        .await
        .unwrap();
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].id, interface_id);
    assert_eq!(persisted[0].base.if_descr.as_deref(), Some("eth0"));
}

#[tokio::test]
async fn omitting_interfaces_preserves_existing_ones() {
    let (storage, services, _container) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let site = services
        .site_service
        .create(
            Site::new(SiteBase::new(org.id)),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();

    let host = make_host(&services, site.id).await;
    let interface_id = Uuid::new_v4();
    services
        .host_service
        .update_from_request(
            update_request(host.id, Some(vec![interface_input(interface_id, "eth0")])),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();

    // A second update that says nothing about interfaces at all.
    services
        .host_service
        .update_from_request(update_request(host.id, None), AuthenticatedEntity::System)
        .await
        .expect("the update must succeed");

    let persisted = services
        .interface_service
        .get_for_host(&host.id)
        .await
        .unwrap();
    assert_eq!(
        persisted.len(),
        1,
        "omitting the field must preserve the existing interface, not delete it"
    );
    assert_eq!(persisted[0].id, interface_id);
}

#[tokio::test]
async fn a_provided_list_deletes_what_it_omits_and_updates_what_it_names() {
    let (storage, services, _container) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let site = services
        .site_service
        .create(
            Site::new(SiteBase::new(org.id)),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();

    let host = make_host(&services, site.id).await;
    let kept_id = Uuid::new_v4();
    let removed_id = Uuid::new_v4();
    services
        .host_service
        .update_from_request(
            update_request(
                host.id,
                Some(vec![
                    interface_input(kept_id, "eth0"),
                    interface_input(removed_id, "eth1"),
                ]),
            ),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();

    // Second update: renames the kept one, omits the other entirely.
    services
        .host_service
        .update_from_request(
            update_request(host.id, Some(vec![interface_input(kept_id, "renamed")])),
            AuthenticatedEntity::System,
        )
        .await
        .expect("the update must succeed");

    let persisted = services
        .interface_service
        .get_for_host(&host.id)
        .await
        .unwrap();
    assert_eq!(persisted.len(), 1, "the omitted interface must be deleted");
    assert_eq!(persisted[0].id, kept_id);
    assert_eq!(persisted[0].base.if_descr.as_deref(), Some("renamed"));
}

/// A port a scan reported is not the list's to change: the input carries none of its discovered
/// fields, so writing it back would erase its forwarding table. Omitting it leaves it as it is.
#[tokio::test]
async fn a_discovered_interface_is_left_alone_by_the_sync() {
    use crate::server::interfaces::r#impl::base::{
        FdbMacs, FdbMacsValue, Interface, InterfaceBase,
    };
    use crate::server::services::r#impl::patterns::ClientProbe;
    use crate::server::shared::attribution::AttributeSource;

    let (storage, services, _container) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let site = services
        .site_service
        .create(
            Site::new(SiteBase::new(org.id)),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    let host = make_host(&services, site.id).await;

    let snmp = AttributeSource::Probe(ClientProbe::Snmp);
    let walked = services
        .interface_service
        .create(
            Interface::new(InterfaceBase {
                host_id: host.id,
                site_id: site.id,
                if_index: Some(8),
                if_descr: Some("Port 8".to_string()),
                fdb_macs: Some(FdbMacs::new(
                    FdbMacsValue(vec!["50:c7:bf:30:34:01".to_string()]),
                    snmp,
                )),
                interface_source: snmp,
                ..Default::default()
            }),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();

    let radio_id = Uuid::new_v4();
    services
        .host_service
        .update_from_request(
            update_request(host.id, Some(vec![interface_input(radio_id, "wlan0")])),
            AuthenticatedEntity::System,
        )
        .await
        .expect("the update must succeed");

    let persisted = services
        .interface_service
        .get_for_host(&host.id)
        .await
        .unwrap();
    assert_eq!(
        persisted.len(),
        2,
        "the walked port survives beside the new one"
    );
    let kept = persisted.iter().find(|i| i.id == walked.id).unwrap();
    assert_eq!(kept.base.fdb_macs(), walked.base.fdb_macs());
    assert_eq!(kept.base.interface_source, snmp);
}

// =============================================================================
// `UpdateHostRequest.interface_neighbours`: the devices a person set at the other end of a port
// =============================================================================

mod connected_devices {
    use super::*;
    use crate::server::interface_neighbors::r#impl::base::Neighbor;
    use crate::server::interface_neighbors::service::DesiredNeighbor;
    use crate::server::interfaces::r#impl::base::{Interface, InterfaceBase};
    use crate::server::services::r#impl::patterns::ClientProbe;
    use crate::server::shared::attribution::AttributeSource;

    const SNMP: AttributeSource = AttributeSource::Probe(ClientProbe::Snmp);

    struct Site3 {
        services: ServiceFactory,
        _container: crate::tests::TestDb,
        site_id: Uuid,
        switch: Host,
        port: Interface,
        access_point: Host,
        laptop: Host,
    }

    /// A switch with one walked port, and two other devices on its site.
    async fn site() -> Site3 {
        let (storage, services, container) = test_services().await;
        let org = organization();
        storage.organizations.create(&org).await.unwrap();
        let site = services
            .site_service
            .create(
                Site::new(SiteBase::new(org.id)),
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();
        let switch = make_host(&services, site.id).await;
        let access_point = make_host(&services, site.id).await;
        let laptop = make_host(&services, site.id).await;
        let port = services
            .interface_service
            .create(
                Interface::new(InterfaceBase {
                    host_id: switch.id,
                    site_id: site.id,
                    if_index: Some(8),
                    if_descr: Some("Port 8".to_string()),
                    interface_source: SNMP,
                    ..Default::default()
                }),
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();
        Site3 {
            services,
            _container: container,
            site_id: site.id,
            switch,
            port,
            access_point,
            laptop,
        }
    }

    fn with_neighbours(
        id: Uuid,
        interfaces: Option<Vec<InterfaceInput>>,
        neighbours: Vec<InterfaceNeighboursInput>,
    ) -> UpdateHostRequest {
        UpdateHostRequest {
            interface_neighbours: Some(neighbours),
            ..update_request(id, interfaces)
        }
    }

    fn device(host_id: Uuid, interface_id: Option<Uuid>) -> ManualNeighbourInput {
        ManualNeighbourInput {
            host_id,
            interface_id,
        }
    }

    async fn rows(site: &Site3, interface_id: Uuid) -> Vec<(Neighbor, AttributeSource)> {
        let mut rows: Vec<_> = site
            .services
            .interface_neighbor_service
            .resolved_for_interface(&interface_id)
            .await
            .unwrap()
            .into_iter()
            .map(|row| (row.neighbor, row.source))
            .collect();
        rows.sort_by_key(|(n, _)| format!("{n:?}"));
        rows
    }

    /// A device set on a walked port, and one set on a port this same save creates, are both
    /// written as set by a person.
    #[tokio::test]
    async fn saving_writes_each_staged_device() {
        let site = site().await;
        let radio_id = Uuid::new_v4();
        site.services
            .host_service
            .update_from_request(
                with_neighbours(
                    site.switch.id,
                    Some(vec![interface_input(radio_id, "wlan0")]),
                    vec![
                        InterfaceNeighboursInput {
                            interface_id: site.port.id,
                            neighbours: vec![device(site.access_point.id, None)],
                        },
                        InterfaceNeighboursInput {
                            interface_id: radio_id,
                            neighbours: vec![device(site.laptop.id, None)],
                        },
                    ],
                ),
                AuthenticatedEntity::System,
            )
            .await
            .expect("the update must succeed");

        assert_eq!(
            rows(&site, site.port.id).await,
            vec![(
                Neighbor::Host(site.access_point.id),
                AttributeSource::Manual
            )]
        );
        assert_eq!(
            rows(&site, radio_id).await,
            vec![(Neighbor::Host(site.laptop.id), AttributeSource::Manual)]
        );
    }

    /// A device left out of the port's list is removed. A link discovery resolved on the same port
    /// stays, and so does a port the save doesn't list.
    #[tokio::test]
    async fn a_device_left_out_is_removed_and_discovered_links_stay() {
        let site = site().await;
        site.services
            .interface_neighbor_service
            .reconcile_interface_neighbors(
                site.site_id,
                site.port.id,
                &[DesiredNeighbor {
                    neighbor: Neighbor::Host(site.laptop.id),
                    seen_at: None,
                    source: SNMP,
                }],
                crate::server::shared::clock::now(),
                None,
            )
            .await
            .unwrap();
        let set = |neighbours| {
            with_neighbours(
                site.switch.id,
                None,
                vec![InterfaceNeighboursInput {
                    interface_id: site.port.id,
                    neighbours,
                }],
            )
        };
        site.services
            .host_service
            .update_from_request(
                set(vec![device(site.access_point.id, None)]),
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();

        // A save that lists no ports keeps what each port has.
        site.services
            .host_service
            .update_from_request(
                with_neighbours(site.switch.id, None, vec![]),
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();
        assert_eq!(rows(&site, site.port.id).await.len(), 2);

        site.services
            .host_service
            .update_from_request(set(vec![]), AuthenticatedEntity::System)
            .await
            .expect("the update must succeed");
        assert_eq!(
            rows(&site, site.port.id).await,
            vec![(Neighbor::Host(site.laptop.id), SNMP)]
        );
    }

    /// Choosing the device's interface replaces the device-level link with a port-to-port one.
    #[tokio::test]
    async fn choosing_the_device_interface_replaces_the_link() {
        let site = site().await;
        let uplink = site
            .services
            .interface_service
            .create(
                Interface::new(InterfaceBase {
                    host_id: site.access_point.id,
                    site_id: site.site_id,
                    if_descr: Some("eth0".to_string()),
                    interface_source: AttributeSource::Manual,
                    ..Default::default()
                }),
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();
        for interface_id in [None, Some(uplink.id)] {
            site.services
                .host_service
                .update_from_request(
                    with_neighbours(
                        site.switch.id,
                        None,
                        vec![InterfaceNeighboursInput {
                            interface_id: site.port.id,
                            neighbours: vec![device(site.access_point.id, interface_id)],
                        }],
                    ),
                    AuthenticatedEntity::System,
                )
                .await
                .unwrap();
        }
        assert_eq!(
            rows(&site, site.port.id).await,
            vec![(Neighbor::Interface(uplink.id), AttributeSource::Manual)]
        );
    }

    /// An interface that isn't the host's is refused.
    #[tokio::test]
    async fn another_hosts_interface_is_refused() {
        let site = site().await;
        let result = site
            .services
            .host_service
            .update_from_request(
                with_neighbours(
                    site.access_point.id,
                    None,
                    vec![InterfaceNeighboursInput {
                        interface_id: site.port.id,
                        neighbours: vec![device(site.laptop.id, None)],
                    }],
                ),
                AuthenticatedEntity::System,
            )
            .await;
        assert!(result.is_err());
        assert!(rows(&site, site.port.id).await.is_empty());
    }

    /// One device set twice on a port, or a new entry that repeats a link discovery found there,
    /// is refused, and the port keeps what it had. An entry set before discovery reached it
    /// still saves.
    #[tokio::test]
    async fn an_entry_the_port_already_has_is_refused() {
        let site = site().await;
        let uplink = site
            .services
            .interface_service
            .create(
                Interface::new(InterfaceBase {
                    host_id: site.access_point.id,
                    site_id: site.site_id,
                    if_descr: Some("eth0".to_string()),
                    interface_source: SNMP,
                    ..Default::default()
                }),
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();
        let save = |neighbours| {
            site.services.host_service.update_from_request(
                with_neighbours(
                    site.switch.id,
                    None,
                    vec![InterfaceNeighboursInput {
                        interface_id: site.port.id,
                        neighbours,
                    }],
                ),
                AuthenticatedEntity::System,
            )
        };

        let twice = vec![
            device(site.access_point.id, None),
            device(site.access_point.id, Some(uplink.id)),
        ];
        assert!(save(twice).await.is_err());
        assert!(rows(&site, site.port.id).await.is_empty());

        // Set before discovery reaches it: it stays, and saving it again passes.
        save(vec![device(site.access_point.id, None)])
            .await
            .expect("a device set on an empty port saves");
        site.services
            .interface_neighbor_service
            .reconcile_interface_neighbors(
                site.site_id,
                site.port.id,
                &[DesiredNeighbor {
                    neighbor: Neighbor::Interface(uplink.id),
                    seen_at: None,
                    source: SNMP,
                }],
                crate::server::shared::clock::now(),
                None,
            )
            .await
            .unwrap();
        save(vec![device(site.access_point.id, None)])
            .await
            .expect("an entry stored before discovery reached it still saves");

        // A new entry discovery already covers: the same interface, or the device with none.
        // Discovery doesn't cover the laptop, so that one goes through.
        assert!(
            save(vec![device(site.access_point.id, Some(uplink.id))])
                .await
                .is_err()
        );
        save(vec![device(site.laptop.id, None)])
            .await
            .expect("a device discovery didn't find saves");
        assert!(
            save(vec![device(site.access_point.id, None)])
                .await
                .is_err()
        );
        assert_eq!(
            rows(&site, site.port.id).await,
            vec![
                (Neighbor::Host(site.laptop.id), AttributeSource::Manual),
                (Neighbor::Interface(uplink.id), SNMP),
            ]
        );
    }

    /// A run that read a port warns about the device a person set on it when the port is down, or
    /// when its forwarding table was read and holds none of the device's MACs. A port the run
    /// didn't read, and a device the table did learn, raise nothing.
    #[tokio::test]
    async fn a_run_warns_about_a_set_device_its_port_contradicts() {
        use crate::daemon::discovery::types::warnings::DiscoveryWarning;
        use crate::server::interfaces::r#impl::base::{FdbMacs, FdbMacsValue, IfOperStatus};
        use crate::server::ip_addresses::r#impl::base::{MacEvidence, MacEvidenceValue};
        use std::collections::HashSet;

        const AP_MAC: &str = "00:1a:2b:86:3a:01";
        let site = site().await;
        // The access point carries its MAC on an interface of its own.
        let ap_port = site
            .services
            .interface_service
            .create(
                Interface::new(InterfaceBase {
                    host_id: site.access_point.id,
                    site_id: site.site_id,
                    mac_address: Some(MacEvidence::new(
                        MacEvidenceValue(AP_MAC.parse().unwrap()),
                        AttributeSource::ArpReply,
                    )),
                    interface_source: AttributeSource::ForwardingTable,
                    ..Default::default()
                }),
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();
        let port = |if_index: i32, down: bool, learned: &[&str]| {
            Interface::new(InterfaceBase {
                host_id: site.switch.id,
                site_id: site.site_id,
                if_index: Some(if_index),
                if_descr: Some(format!("Port {if_index}")),
                oper_status: Some(if down {
                    IfOperStatus::Down
                } else {
                    IfOperStatus::Up
                }),
                fdb_macs: Some(FdbMacs::new(
                    FdbMacsValue(learned.iter().map(|m| m.to_string()).collect()),
                    SNMP,
                )),
                interface_source: SNMP,
                ..Default::default()
            })
        };
        let down = port(9, true, &[]);
        let elsewhere = port(10, false, &["3c:22:fb:30:35:01"]);
        let learned = port(12, false, &[AP_MAC]);
        let unread = port(14, true, &[]);
        let mut neighbours = Vec::new();
        for p in [&down, &elsewhere, &learned, &unread] {
            site.services
                .interface_service
                .create(p.clone(), AuthenticatedEntity::System)
                .await
                .unwrap();
            neighbours.push(InterfaceNeighboursInput {
                interface_id: p.id,
                neighbours: vec![device(site.access_point.id, None)],
            });
        }
        site.services
            .host_service
            .update_from_request(
                with_neighbours(site.switch.id, None, neighbours),
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();

        // Discovery also found the access point on the port that learned it.
        site.services
            .interface_neighbor_service
            .reconcile_interface_neighbors(
                site.site_id,
                learned.id,
                &[DesiredNeighbor {
                    neighbor: Neighbor::Interface(ap_port.id),
                    seen_at: None,
                    source: AttributeSource::ForwardingTable,
                }],
                crate::server::shared::clock::now(),
                None,
            )
            .await
            .unwrap();

        let run: HashSet<Uuid> = [down.id, elsewhere.id, learned.id].into();
        let warnings = site
            .services
            .host_service
            .connected_device_warnings(site.site_id, &run)
            .await
            .unwrap();

        let mut seen: Vec<(String, &str)> = warnings
            .iter()
            .map(|w| match w {
                DiscoveryWarning::ConnectedDevicePortDown(d) => (d.if_descr.clone(), "down"),
                DiscoveryWarning::ConnectedDeviceNotLearned(d) => {
                    (d.if_descr.clone(), "not learned")
                }
                DiscoveryWarning::ConnectedDeviceDiscovered(d) => {
                    (d.if_descr.clone(), "discovered")
                }
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        seen.sort();
        assert_eq!(
            seen,
            vec![
                ("Port 10".to_string(), "not learned"),
                ("Port 12".to_string(), "discovered"),
                // An empty table is one the scan didn't read, so the down port says only that.
                ("Port 9".to_string(), "down"),
            ]
        );
        for w in &warnings {
            let (DiscoveryWarning::ConnectedDevicePortDown(d)
            | DiscoveryWarning::ConnectedDeviceNotLearned(d)
            | DiscoveryWarning::ConnectedDeviceDiscovered(d)) = w
            else {
                unreachable!()
            };
            assert_eq!(d.host_id, Some(site.switch.id));
            assert_eq!(d.remote_host_id, Some(site.access_point.id));
        }
    }
}
