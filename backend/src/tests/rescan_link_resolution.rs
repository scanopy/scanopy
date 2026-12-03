//! A completed rescan resolves the site's links, the way a completed sweep does.
//!
//! Rescans were left out of link resolution from v0.17.14 (`a9b0fb150`), so rescanning a switch
//! never linked the neighbours its walk reported: the port carried the LLDP record and the far end
//! existed, and nothing joined them until the next full sweep. Driven through
//! `DaemonService::process_discovery_progress`, the request a daemon sends when a rescan ends.

use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::daemon::discovery::types::base::DiscoveryPhase;
use crate::server::{
    daemons::r#impl::api::DiscoveryUpdatePayload,
    discovery::r#impl::types::DiscoveryType,
    interface_neighbors::r#impl::base::{InterfaceNeighborEvidence, Neighbor},
    interfaces::r#impl::base::{Interface, InterfaceBase, InterfaceDataComplete, if_type},
    ip_addresses::r#impl::base::{MacEvidence, MacEvidenceValue},
    lldp::{LldpChassisId, LldpPortId},
    shared::{attribution::AttributeSource, storage::traits::Storage},
};

use super::{daemon, host, organization, site, test_services, user};

const FAR_END_MAC: &str = "00:1a:2b:86:3b:01";

#[tokio::test]
async fn a_completed_rescan_links_the_neighbours_its_switch_reported() {
    let (storage, services, _container) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let site = site(&org.id);
    storage.sites.create(&site).await.unwrap();
    let owner = user(&org.id);
    storage.users.create(&owner).await.unwrap();
    let daemon_host = host(&site.id);
    storage.hosts.create(&daemon_host).await.unwrap();
    let mut d = daemon(&site.id, &daemon_host.id);
    d.base.user_id = owner.id;
    storage.daemons.create(&d).await.unwrap();

    // The access point the switch's port names, known by the MAC its uplink carries.
    let access_point = host(&site.id);
    storage.hosts.create(&access_point).await.unwrap();
    let uplink = Interface::new(InterfaceBase {
        site_id: site.id,
        host_id: access_point.id,
        if_name: Some("eth0".to_string()),
        if_type: Some(if_type::ETHERNET_CSMA_CD),
        mac_address: Some(MacEvidence::new(
            MacEvidenceValue(FAR_END_MAC.parse().unwrap()),
            AttributeSource::ArpReply,
        )),
        ..Default::default()
    });
    storage.interfaces.create(&uplink).await.unwrap();

    // The rescanned switch, whose port 11 heard the access point over LLDP.
    let switch = host(&site.id);
    storage.hosts.create(&switch).await.unwrap();
    let port = Interface::new(InterfaceBase {
        site_id: site.id,
        host_id: switch.id,
        if_index: Some(11),
        if_name: Some("Gi0/11".to_string()),
        if_type: Some(if_type::ETHERNET_CSMA_CD),
        ..Default::default()
    });
    storage.interfaces.create(&port).await.unwrap();
    services
        .interface_neighbor_service
        .replace_candidates_from_discovery(
            site.id,
            port.id,
            vec![InterfaceNeighborEvidence {
                lldp_chassis_id: Some(LldpChassisId::MacAddress(FAR_END_MAC.to_string())),
                lldp_port_id: Some(LldpPortId::InterfaceName("eth0".to_string())),
                lldp_sys_name: Some("lobby-ap".to_string()),
                ..Default::default()
            }],
            InterfaceDataComplete::default(),
        )
        .await
        .unwrap();

    let mut update = DiscoveryUpdatePayload::new(
        Uuid::new_v4(),
        d.id,
        site.id,
        DiscoveryType::Rescan {
            host_id: daemon_host.id,
            target_host_ids: vec![switch.id],
            ips: vec![],
            ports: vec![],
            settings: Default::default(),
        },
        None,
    );
    update.phase = DiscoveryPhase::Complete;
    update.progress = 100;
    update.started_at = Some(crate::server::shared::clock::now() - chrono::Duration::minutes(1));
    update.finished_at = Some(crate::server::shared::clock::now());
    services
        .daemon_service
        .process_discovery_progress(d.id, site.id, update)
        .await
        .unwrap();

    // The pass runs in the background after the record, so wait for its row.
    let deadline = Instant::now() + Duration::from_secs(30);
    let rows = loop {
        let rows = services
            .interface_neighbor_service
            .resolved_for_interface(&port.id)
            .await
            .unwrap();
        if !rows.is_empty() || Instant::now() > deadline {
            break rows;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    assert_eq!(
        rows.iter().map(|r| r.neighbor).collect::<Vec<_>>(),
        vec![Neighbor::Interface(uplink.id)],
        "the rescan's pass links port 11 to the access point's uplink"
    );
}
