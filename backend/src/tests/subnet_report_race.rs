//! Daemons on one site reporting the same interfaced range at the same time (GH #906).
//!
//! `SubnetService::resolve_reported` reads the site's subnets and inserts what it doesn't find.
//! Without a lock around that read and the insert, each report reads no match and each inserts a
//! row. Discovery then files a host's address once per subnet row, so the host lists it twice.

use std::sync::Arc;

use tokio::sync::Barrier;
use uuid::Uuid;

use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    shared::{
        attribution::AttributeSource,
        services::traits::CrudService,
        storage::{filter::StorableFilter, traits::Storage},
        types::entities::EntitySource,
    },
    subnets::r#impl::base::{Subnet, SubnetCidr, SubnetCidrValue, SubnetName},
};

use super::{organization, site, test_services};

/// A daemon's report of its own interface on `cidr`, as it arrives in a status report.
fn reported(site_id: &Uuid, cidr: &str) -> Subnet {
    let mut subnet = super::subnet(site_id);
    subnet.base.cidr = SubnetCidr::new(
        SubnetCidrValue(cidr.parse().expect("valid test CIDR")),
        AttributeSource::DaemonSelfReport,
    );
    subnet.base.name = SubnetName::unattributed(cidr.to_string());
    subnet.base.source = EntitySource::Discovery;
    subnet
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_reports_of_one_range_record_one_subnet() {
    let (storage, services, _container) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let net = site(&org.id);
    storage.sites.create(&net).await.unwrap();

    const DAEMONS: usize = 6;
    // Several ranges, so a race that one round happens to miss still shows.
    for octet in 0..8 {
        let cidr = format!("172.16.{}.0/24", 100 + octet);
        let start = Arc::new(Barrier::new(DAEMONS));
        let reports: Vec<_> = (0..DAEMONS)
            .map(|_| {
                let subnets = services.subnet_service.clone();
                let start = start.clone();
                let report = reported(&net.id, &cidr);
                let site_id = net.id;
                tokio::spawn(async move {
                    start.wait().await;
                    subnets
                        .resolve_reported(site_id, vec![report], AuthenticatedEntity::System)
                        .await
                        .expect("the report resolves")
                })
            })
            .collect();
        let mut resolved = Vec::new();
        for report in reports {
            resolved.extend(report.await.unwrap());
        }

        let rows: Vec<Subnet> = services
            .subnet_service
            .get_all(StorableFilter::<Subnet>::new_from_site_ids(&[net.id]).live())
            .await
            .unwrap()
            .into_iter()
            .filter(|s| s.base.cidr.to_string() == cidr)
            .collect();
        assert_eq!(rows.len(), 1, "one live row for {cidr}: {rows:?}");
        assert_eq!(resolved.len(), DAEMONS);
        assert!(
            resolved.iter().all(|id| *id == rows[0].id),
            "every daemon resolves {cidr} to that row"
        );
    }
}
