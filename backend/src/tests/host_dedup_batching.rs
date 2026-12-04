//! `create_with_children` and its batch form `create_with_children_holding_dedup`, which the
//! far-end and forwarding-table mints use to take the site's `HostDedup` lock once per pass.
//!
//! Pins what the split must not change for the callers that still take the lock per host
//! (discovery, API create), and what the batch form must keep for the mints.

use std::net::{IpAddr, Ipv4Addr};

use uuid::Uuid;

use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    hosts::{
        r#impl::{
            api::ConflictBehavior,
            attributes::HostChassisIdValue,
            base::{Host, HostBase},
        },
        service::HostService,
    },
    interfaces::r#impl::base::InterfaceDataComplete,
    ip_addresses::r#impl::base::IPAddress,
    ports::r#impl::coverage::PortCoverage,
    shared::{
        attribution::{AttributeSource, Attributed},
        storage::{factory::StorageFactory, filter::StorableFilter, traits::Storage},
        types::entities::{EntitySource, InferredVia},
    },
};

use super::{host, ip_address, organization, site, subnet, test_services};

struct Lab {
    hosts: std::sync::Arc<HostService>,
    storage: StorageFactory,
    site_id: Uuid,
    subnet_id: Uuid,
    _container: super::TestDb,
}

impl Lab {
    async fn new() -> Self {
        let (storage, services, _container) = test_services().await;
        let org = organization();
        storage.organizations.create(&org).await.unwrap();
        let site = site(&org.id);
        storage.sites.create(&site).await.unwrap();
        let subnet = subnet(&site.id);
        storage.subnets.create(&subnet).await.unwrap();
        Self {
            hosts: services.host_service.clone(),
            storage,
            site_id: site.id,
            subnet_id: subnet.id,
            _container,
        }
    }

    fn address(&self, last: u8) -> IPAddress {
        let mut ip = ip_address(&self.site_id, &self.subnet_id);
        ip.base.ip_address = IpAddr::V4(Ipv4Addr::new(192, 168, 1, last));
        ip
    }

    /// A far end a neighbour advertised, the shape `mint_far_end_hosts` builds.
    fn far_end(&self, chassis_id: &str) -> Host {
        Host::new(HostBase {
            site_id: self.site_id,
            source: EntitySource::Inferred {
                via: InferredVia::Neighbour,
            },
            chassis_id: Some(Attributed::new(
                HostChassisIdValue(chassis_id.to_string()),
                AttributeSource::LldpChassisId,
            )),
            ..Default::default()
        })
    }

    async fn create(
        &self,
        host: Host,
        ip_addresses: Vec<IPAddress>,
        conflict: ConflictBehavior,
    ) -> anyhow::Result<Uuid> {
        self.hosts
            .create_with_children(
                host,
                ip_addresses,
                vec![],
                vec![],
                vec![],
                vec![],
                conflict,
                AuthenticatedEntity::System,
                None,
                false,
                InterfaceDataComplete::none(),
                &PortCoverage::default(),
            )
            .await
            .map(|created| created.host.id)
    }

    async fn mint_batch(&self, guard_site: Uuid, far_ends: Vec<Host>) -> Vec<anyhow::Result<Uuid>> {
        let guard = self.hosts.lock_host_dedup(guard_site).await.unwrap();
        let mut created = Vec::new();
        for far_end in far_ends {
            created.push(
                self.hosts
                    .create_with_children_holding_dedup(
                        &guard,
                        far_end,
                        vec![],
                        vec![],
                        vec![],
                        vec![],
                        vec![],
                        ConflictBehavior::Upsert,
                        AuthenticatedEntity::System,
                        None,
                        false,
                        InterfaceDataComplete::none(),
                        &PortCoverage::default(),
                    )
                    .await
                    .map(|created| created.host.id),
            );
        }
        guard.release().await.unwrap();
        created
    }

    async fn assert_no_orphan_addresses(&self) {
        let hosts: std::collections::HashSet<Uuid> = self
            .storage
            .hosts
            .get_all(StorableFilter::<Host>::new_from_site_ids(&[self.site_id]))
            .await
            .unwrap()
            .into_iter()
            .map(|h| h.id)
            .collect();
        for address in self
            .storage
            .ip_addresses
            .get_all(StorableFilter::<IPAddress>::new_from_site_ids(&[
                self.site_id
            ]))
            .await
            .unwrap()
        {
            assert!(
                hosts.contains(&address.base.host_id),
                "{} names a missing host",
                address.base.ip_address
            );
        }
    }

    async fn live_hosts(&self) -> Vec<Host> {
        self.storage
            .hosts
            .get_all(StorableFilter::<Host>::new_from_site_ids(&[self.site_id]).live())
            .await
            .unwrap()
    }
}

fn discovered(site_id: Uuid) -> Host {
    let mut h = host(&site_id);
    h.base.source = EntitySource::Discovery;
    h
}

/// Discovery: two submissions of one new device, racing with fresh ids, still make one host.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_discovery_of_one_new_device_makes_one_host() {
    let lab = Lab::new().await;
    let (a, b) = tokio::join!(
        lab.create(
            discovered(lab.site_id),
            vec![lab.address(50)],
            ConflictBehavior::Upsert
        ),
        lab.create(
            discovered(lab.site_id),
            vec![lab.address(50)],
            ConflictBehavior::Upsert
        ),
    );
    assert_eq!(a.unwrap(), b.unwrap());
    assert_eq!(lab.live_hosts().await.len(), 1);
}

/// API create: a host whose address another host holds is still refused.
#[tokio::test]
async fn api_create_matching_an_existing_host_is_refused() {
    let lab = Lab::new().await;
    lab.create(
        discovered(lab.site_id),
        vec![lab.address(60)],
        ConflictBehavior::Upsert,
    )
    .await
    .unwrap();

    let mut manual = host(&lab.site_id);
    manual.base.source = EntitySource::Manual;
    let refused = lab
        .create(manual, vec![lab.address(60)], ConflictBehavior::Error)
        .await;

    assert!(refused.is_err());
    assert_eq!(lab.live_hosts().await.len(), 1);
}

/// A batch mints one host per far end, and a far end named twice in it is one host.
#[tokio::test]
async fn a_mint_batch_dedups_by_chassis_id_under_one_lock() {
    let lab = Lab::new().await;
    let created = lab
        .mint_batch(
            lab.site_id,
            vec![
                lab.far_end("core-sw"),
                lab.far_end("edge-sw"),
                lab.far_end("core-sw"),
            ],
        )
        .await;

    let ids: Vec<Uuid> = created.into_iter().map(Result::unwrap).collect();
    assert_eq!(ids[0], ids[2], "the second sighting matches the first mint");
    assert_ne!(ids[0], ids[1]);
    assert_eq!(lab.live_hosts().await.len(), 2);
}

/// A batch that matches a far end the site already holds updates it rather than duplicating it.
#[tokio::test]
async fn a_mint_batch_matches_a_far_end_already_on_the_site() {
    let lab = Lab::new().await;
    let existing = lab
        .create(lab.far_end("core-sw"), vec![], ConflictBehavior::Upsert)
        .await
        .unwrap();

    let created = lab
        .mint_batch(lab.site_id, vec![lab.far_end("core-sw")])
        .await;

    assert_eq!(created.into_iter().next().unwrap().unwrap(), existing);
    assert_eq!(lab.live_hosts().await.len(), 1);
}

/// The batch form refuses a guard for another site and writes nothing.
#[tokio::test]
async fn a_guard_for_another_site_is_refused() {
    let lab = Lab::new().await;
    let created = lab
        .mint_batch(Uuid::new_v4(), vec![lab.far_end("core-sw")])
        .await;

    assert!(created.into_iter().next().unwrap().is_err());
    assert!(lab.live_hosts().await.is_empty());
}

/// A discovery write that arrives while a batch holds the lock waits for it and then lands, and
/// it still matches what the batch minted.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_discovery_write_waits_for_a_mint_batch_and_matches_it() {
    let lab = Lab::new().await;
    let guard = lab.hosts.lock_host_dedup(lab.site_id).await.unwrap();

    let mut scanned = discovered(lab.site_id);
    scanned.base.chassis_id = lab.far_end("core-sw").base.chassis_id;
    let write = {
        let hosts = lab.hosts.clone();
        tokio::spawn(async move {
            hosts
                .create_with_children(
                    scanned,
                    vec![],
                    vec![],
                    vec![],
                    vec![],
                    vec![],
                    ConflictBehavior::Upsert,
                    AuthenticatedEntity::System,
                    None,
                    false,
                    InterfaceDataComplete::none(),
                    &PortCoverage::default(),
                )
                .await
                .map(|created| created.host.id)
        })
    };

    let minted = lab
        .hosts
        .create_with_children_holding_dedup(
            &guard,
            lab.far_end("core-sw"),
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            ConflictBehavior::Upsert,
            AuthenticatedEntity::System,
            None,
            false,
            InterfaceDataComplete::none(),
            &PortCoverage::default(),
        )
        .await
        .unwrap()
        .host
        .id;
    assert!(
        !write.is_finished(),
        "the write waits while the batch holds the lock"
    );
    guard.release().await.unwrap();

    assert_eq!(write.await.unwrap().unwrap(), minted);
    assert_eq!(lab.live_hosts().await.len(), 1);
}

/// Poll `fut` until it finishes or has returned `Pending` `budget` times, then drop it there,
/// mid-await with its I/O in flight. `true` if it finished.
async fn run_for_polls<F: std::future::Future>(fut: F, budget: usize) -> bool {
    let mut fut = std::pin::pin!(fut);
    let mut pending = 0;
    std::future::poll_fn(|cx| match fut.as_mut().poll(cx) {
        std::task::Poll::Ready(_) => std::task::Poll::Ready(true),
        std::task::Poll::Pending => {
            pending += 1;
            if pending >= budget {
                std::task::Poll::Ready(false)
            } else {
                std::task::Poll::Pending
            }
        }
    })
    .await
}

/// A create dropped at any await, as when the daemon gives up on a request and the server drops
/// it, leaves nothing that fails the next create on the site, and no address naming a missing
/// host. Every await is tried in turn, so the result does not depend on how fast the machine is.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_create_dropped_part_way_leaves_the_next_one_working() {
    let mut lab = Lab::new().await;
    let mut last: u8 = 0;
    for budget in 1.. {
        if last >= 250 {
            lab.assert_no_orphan_addresses().await;
            lab = Lab::new().await;
            last = 0;
        }
        let finished = run_for_polls(
            lab.create(
                discovered(lab.site_id),
                vec![lab.address(last + 1)],
                ConflictBehavior::Upsert,
            ),
            budget,
        )
        .await;
        lab.create(
            discovered(lab.site_id),
            vec![lab.address(last + 2)],
            ConflictBehavior::Upsert,
        )
        .await
        .unwrap_or_else(|e| panic!("the create after one dropped at poll {budget} failed: {e:#}"));
        last += 2;
        if finished {
            break;
        }
    }
    lab.assert_no_orphan_addresses().await;
}
