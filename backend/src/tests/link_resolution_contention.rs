//! Many sessions on one site completing together while discovery writes land on the same site
//! (2026-11-23: 25 freshly provisioned daemons ran their first scans at once).
//!
//! Every far-end mint and every discovery write takes the site's `HostDedup` lock. Each completion
//! used to run a full site-wide resolution pass inside its own request, under a 10 s budget, and a
//! pass cut short by the budget lost its findings. Driven through
//! `DaemonService::process_discovery_progress`, the request a daemon sends.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::daemon::discovery::types::base::DiscoveryPhase;
use crate::daemon::discovery::types::warnings::DiscoveryWarning;
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    daemons::r#impl::api::DiscoveryUpdatePayload,
    discovery::r#impl::{base::Discovery, types::DiscoveryType},
    hosts::r#impl::{
        base::Host,
        name::{HostName, HostNameSources},
    },
    interface_neighbors::r#impl::base::InterfaceNeighborEvidence,
    interfaces::r#impl::base::{Interface, InterfaceBase, InterfaceDataComplete, if_type},
    lldp::{LldpChassisId, LldpPortId},
    shared::{
        services::{factory::ServiceFactory, traits::CrudService},
        storage::{factory::StorageFactory, filter::StorableFilter, traits::Storage},
        types::entities::{EntitySource, InferredVia},
    },
};

use super::{daemon, host, ip_address, organization, site, subnet, test_services, user};

const SESSIONS: usize = 25;
const WRITERS: usize = 25;
const FAR_ENDS: usize = 40;

struct Lab {
    storage: StorageFactory,
    services: ServiceFactory,
    site_id: Uuid,
    subnet_id: Uuid,
    daemons: Vec<Uuid>,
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
        let owner = user(&org.id);
        storage.users.create(&owner).await.unwrap();

        let mut daemons = Vec::new();
        for _ in 0..SESSIONS {
            let h = host(&site.id);
            storage.hosts.create(&h).await.unwrap();
            let mut d = daemon(&site.id, &h.id);
            d.base.user_id = owner.id;
            storage.daemons.create(&d).await.unwrap();
            daemons.push(d.id);
        }

        let lab = Self {
            storage,
            services,
            site_id: site.id,
            subnet_id: subnet.id,
            daemons,
            _container,
        };
        // Switch ports naming far ends nothing on the site matches, so every pass mints.
        for n in 0..FAR_ENDS {
            lab.neighbour(&format!("access-{n}"), &format!("far-end-{n}"))
                .await;
        }
        lab
    }

    async fn neighbour(&self, name: &str, chassis_id: &str) {
        let mut h = host(&self.site_id);
        h.base.name = HostName::manual(name.to_string());
        self.storage.hosts.create(&h).await.unwrap();
        let port = Interface::new(InterfaceBase {
            site_id: self.site_id,
            host_id: h.id,
            if_index: Some(1),
            if_descr: Some(format!("{name}:ge-0/0/1")),
            if_name: Some(format!("{name}:ge-0/0/1")),
            if_type: Some(if_type::ETHERNET_CSMA_CD),
            ..Default::default()
        });
        self.storage.interfaces.create(&port).await.unwrap();
        self.services
            .interface_neighbor_service
            .replace_candidates_from_discovery(
                self.site_id,
                port.id,
                vec![InterfaceNeighborEvidence {
                    lldp_chassis_id: Some(LldpChassisId::LocallyAssigned(chassis_id.to_string())),
                    lldp_port_id: Some(LldpPortId::InterfaceName("ge-0/0/24".to_string())),
                    ..Default::default()
                }],
                InterfaceDataComplete::default(),
            )
            .await
            .unwrap();
    }

    /// Discovery writes on the site until `stop`, each through `discover_host`, the path every
    /// `hosts/discovery` request takes.
    fn writers(
        &self,
        stop: Arc<AtomicBool>,
        writes: Arc<AtomicU32>,
    ) -> Vec<tokio::task::JoinHandle<()>> {
        (0..WRITERS)
            .map(|w| {
                let hosts = self.services.host_service.clone();
                let (site_id, subnet_id) = (self.site_id, self.subnet_id);
                let (stop, writes) = (stop.clone(), writes.clone());
                tokio::spawn(async move {
                    let mut n: u32 = 0;
                    while !stop.load(Ordering::Relaxed) {
                        let mut h = host(&site_id);
                        h.base.source = EntitySource::Discovery;
                        let mut ip = ip_address(&site_id, &subnet_id);
                        // One address per writer and round, so most writes create a host.
                        ip.base.ip_address = IpAddr::V4(Ipv4Addr::new(
                            10,
                            w as u8,
                            (n / 250) as u8,
                            (n % 250) as u8 + 1,
                        ));
                        n += 1;
                        let _ = hosts
                            .discover_host(
                                h,
                                vec![ip],
                                vec![],
                                vec![],
                                vec![],
                                vec![],
                                false,
                                InterfaceDataComplete::default(),
                                &crate::server::ports::r#impl::coverage::PortCoverage::default(),
                                None,
                                AuthenticatedEntity::System,
                                None,
                            )
                            .await;
                        writes.fetch_add(1, Ordering::Relaxed);
                    }
                })
            })
            .collect()
    }

    fn completion(&self, daemon_id: Uuid) -> DiscoveryUpdatePayload {
        let mut update = DiscoveryUpdatePayload::new(
            Uuid::new_v4(),
            daemon_id,
            self.site_id,
            DiscoveryType::Unified {
                host_id: Uuid::nil(),
                subnet_ids: None,
                host_naming_fallback: Default::default(),
                scan_settings: Default::default(),
            },
            None,
        );
        update.phase = DiscoveryPhase::Complete;
        update.progress = 100;
        update.started_at =
            Some(crate::server::shared::clock::now() - chrono::Duration::minutes(5));
        update.finished_at = Some(crate::server::shared::clock::now());
        update
    }

    async fn runs(&self) -> Vec<Discovery> {
        self.services
            .discovery_service
            .get_all(
                StorableFilter::<Discovery>::new_from_site_ids(&[self.site_id])
                    .historical_discovery(),
            )
            .await
            .unwrap()
    }

    async fn minted_far_ends(&self) -> Vec<Host> {
        self.storage
            .hosts
            .get_all(StorableFilter::<Host>::new_from_site_ids(&[self.site_id]).live())
            .await
            .unwrap()
            .into_iter()
            .filter(|h| {
                h.base.source
                    == EntitySource::Inferred {
                        via: InferredVia::Neighbour,
                    }
            })
            .collect()
    }

    /// Until every run is recorded and carries the unconfirmed far ends resolution reports, or
    /// `limit` passes.
    async fn settle(&self, limit: Duration) -> Vec<Discovery> {
        let deadline = Instant::now() + limit;
        loop {
            let runs = self.runs().await;
            let reported = runs.iter().all(|run| unconfirmed_far_ends(run) == FAR_ENDS);
            if (runs.len() == SESSIONS && reported) || Instant::now() > deadline {
                return runs;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}

fn warnings(run: &Discovery) -> &[DiscoveryWarning] {
    run.base
        .run_type
        .historical_results()
        .map(|r| r.warnings.as_slice())
        .unwrap_or_default()
}

fn unconfirmed_far_ends(run: &Discovery) -> usize {
    warnings(run)
        .iter()
        .filter(|w| matches!(w, DiscoveryWarning::UnconfirmedHostInferred(u) if u.via == InferredVia::Neighbour))
        .count()
}

fn cut_short(run: &Discovery) -> bool {
    warnings(run).iter().any(|w| {
        matches!(
            w,
            DiscoveryWarning::NeighbourResolutionIncomplete { .. }
                | DiscoveryWarning::FdbResolutionIncomplete { .. }
        )
    })
}

/// 25 completions on one site under 25 concurrent discovery writers. Every request returns well
/// inside the daemon's 30 s timeout, every session is recorded, no pass is cut short, each far end
/// is minted once and attributed to a run, and every run reports all of them.
///
/// Before the background pass: every completion waited 10.6 s, all 25 runs carried
/// `NeighbourResolutionIncomplete`, and 25 of the 40 far ends were minted.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_completions_on_one_site_keep_every_finding() {
    let lab = Lab::new().await;
    let stop = Arc::new(AtomicBool::new(false));
    let writes = Arc::new(AtomicU32::new(0));
    let writers = lab.writers(stop.clone(), writes.clone());
    // Let the writers queue on the lock first, as the scans' own writes did.
    tokio::time::sleep(Duration::from_millis(500)).await;

    let started = Instant::now();
    let completions: Vec<_> = lab
        .daemons
        .iter()
        .map(|&daemon_id| {
            let daemons = lab.services.daemon_service.clone();
            let update = lab.completion(daemon_id);
            let site_id = lab.site_id;
            tokio::spawn(async move {
                let t = Instant::now();
                daemons
                    .process_discovery_progress(daemon_id, site_id, update)
                    .await
                    .unwrap();
                t.elapsed()
            })
        })
        .collect();
    let mut took = Vec::new();
    for c in completions {
        took.push(c.await.unwrap());
    }
    let requests_done = started.elapsed();

    let runs = lab.settle(Duration::from_secs(120)).await;
    stop.store(true, Ordering::Relaxed);
    for w in writers {
        w.await.unwrap();
    }

    took.sort();
    let minted = lab.minted_far_ends().await;
    let cut = runs.iter().filter(|r| cut_short(r)).count();
    eprintln!(
        "completions: slowest {:?}, median {:?}, all returned after {:?}; settled after {:?}; \
         {} discovery writes; {} of {} runs cut short; {} far ends minted",
        took.last().unwrap(),
        took[took.len() / 2],
        requests_done,
        started.elapsed(),
        writes.load(Ordering::Relaxed),
        cut,
        runs.len(),
        minted.len(),
    );
    // The recorder is process-wide, so tests running beside this one add to it. Printed for the
    // record, not asserted.
    for line in lab
        .services
        .metrics_service
        .handle
        .render()
        .lines()
        .filter(|l| {
            l.starts_with(r#"scanopy_lock_wait_seconds_sum{lock="host_dedup""#)
                || l.starts_with(r#"scanopy_lock_wait_seconds_count{lock="host_dedup""#)
                || l.starts_with("scanopy_link_resolution_duration_seconds_sum")
                || l.starts_with("scanopy_link_resolution_duration_seconds_count")
        })
    {
        eprintln!("{line}");
    }

    assert_eq!(runs.len(), SESSIONS, "every session is recorded");
    assert!(
        *took.last().unwrap() < Duration::from_secs(10),
        "a completion waited {:?}",
        took.last().unwrap()
    );
    assert_eq!(cut, 0, "no pass is cut short");
    assert_eq!(minted.len(), FAR_ENDS, "each far end is minted once");
    let run_ids: Vec<Uuid> = runs.iter().map(|r| r.id).collect();
    for far_end in &minted {
        assert!(
            far_end
                .first_discovery_id
                .is_some_and(|id| run_ids.contains(&id)),
            "a minted far end is attributed to a run that found it"
        );
    }
    for run in &runs {
        assert_eq!(
            unconfirmed_far_ends(run),
            FAR_ENDS,
            "every run reports every far end"
        );
    }
}
