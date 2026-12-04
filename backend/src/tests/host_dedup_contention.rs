//! A network scan's host submissions to one site, through `discover_host`, against a pool of the
//! size prod runs (2026-12-03: p99 reached 23 to 28 s on every route while two scans ran).
//!
//! A sweep posts an early host stub per live address, one spawn every 100 ms with no bound, so a
//! /24 with ~230 live hosts has ~230 submissions in flight at once. Each takes the site's
//! `HostDedup` lock, and `session_lock` polls for it with a pool connection per try.
//!
//! Each burst prints where each submission's time went and how a bystander read fared, and checks
//! that no address lands on two hosts. One test asserts how 230 stubs drain. The full matrix of
//! sizes and pool limits takes about a minute and a half, so it runs only on request:
//! `cargo test --lib tests::host_dedup_contention -- --ignored --nocapture`.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mac_address::MacAddress;
use tracing_subscriber::layer::{Layer, SubscriberExt};
use uuid::Uuid;

use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    bindings::r#impl::base::Binding,
    config::ServerConfig,
    hosts::{
        r#impl::{
            api::ConflictBehavior,
            base::{Host, HostBase},
        },
        service::HostService,
    },
    interfaces::r#impl::base::InterfaceDataComplete,
    ip_addresses::r#impl::base::{IPAddress, IPAddressBase, MacEvidence, MacEvidenceValue},
    metrics::db::{DbTimingLayer, DbTotals, measure},
    ports::r#impl::{
        base::{Port, PortBase, PortType},
        coverage::PortCoverage,
    },
    services::{
        definitions::ServiceDefinitionRegistry,
        r#impl::base::{Service, ServiceBase},
    },
    shared::{
        attribution::AttributeSource,
        services::factory::ServiceFactory,
        storage::{
            factory::StorageFactory,
            filter::StorableFilter,
            traits::{Storable, Storage},
        },
        types::entities::EntitySource,
    },
    sites::r#impl::{Site, SiteBase},
    subnets::r#impl::{
        base::{Subnet, SubnetBase, SubnetCidr, SubnetCidrValue, SubnetName, SubnetTypeAttributed},
        types::SubnetType,
    },
};

use super::{organization, setup_migrated_test_db};

/// The daemon's HTTP client gives up on a request after this long.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(30);
/// How often the bystander reads, standing in for `request-work` polls and page loads.
const BYSTANDER_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug)]
enum Payload {
    /// What `scan.rs` posts as soon as a sweep answers: one address with its MAC.
    Stub,
    /// A deep-scanned host: one address, 10 open ports, 3 services bound to them.
    Full,
}

struct Lab {
    storage: StorageFactory,
    services: ServiceFactory,
    site_id: Uuid,
    subnet_id: Uuid,
    _db: super::TestDb,
}

impl Lab {
    async fn new(max_connections: u32) -> Self {
        let (pool, url, db) = setup_migrated_test_db().await;
        pool.close().await;
        let storage = StorageFactory::with_max_connections(&url, max_connections)
            .await
            .unwrap();
        let services = ServiceFactory::new(&storage, ServerConfig::default())
            .await
            .unwrap();
        let org = organization();
        storage.organizations.create(&org).await.unwrap();
        let site = Site::new(SiteBase::new(org.id));
        storage.sites.create(&site).await.unwrap();
        let subnet = Subnet::new(SubnetBase {
            name: SubnetName::unattributed("10.0.0.0/16".to_string()),
            site_id: site.id,
            cidr: SubnetCidr::new(
                SubnetCidrValue("10.0.0.0/16".parse().unwrap()),
                AttributeSource::DaemonSelfReport,
            ),
            subnet_type: SubnetTypeAttributed::unattributed(SubnetType::Lan),
            source: EntitySource::Discovery,
            ..Default::default()
        });
        storage.subnets.create(&subnet).await.unwrap();
        Self {
            storage,
            services,
            site_id: site.id,
            subnet_id: subnet.id,
            _db: db,
        }
    }

    fn hosts(&self) -> Arc<HostService> {
        self.services.host_service.clone()
    }

    /// Host number `n`, with its own address and MAC.
    fn submission(&self, n: u32, payload: Payload) -> Submission {
        let address = IpAddr::V4(Ipv4Addr::new(10, 0, (n / 250) as u8, (n % 250) as u8 + 1));
        let mac = MacAddress::new([0x02, 0, 0, 0, (n >> 8) as u8, n as u8]);
        let ip = IPAddress::new(IPAddressBase {
            site_id: self.site_id,
            subnet_id: self.subnet_id,
            ip_address: address,
            mac_address: Some(MacEvidence::new(
                MacEvidenceValue(mac),
                AttributeSource::ArpReply,
            )),
            ..Default::default()
        });
        let host = Host::new(HostBase {
            site_id: self.site_id,
            source: EntitySource::Discovery,
            ..Default::default()
        });
        let (ports, services) = match payload {
            Payload::Stub => (vec![], vec![]),
            Payload::Full => {
                let ports: Vec<Port> = [22, 53, 80, 443, 3000, 5432, 6379, 8080, 8443, 9090]
                    .into_iter()
                    .map(|number| {
                        Port::new(PortBase::new(
                            Uuid::nil(),
                            self.site_id,
                            PortType::new_tcp(number),
                        ))
                    })
                    .collect();
                let services = [("SSH", 0), ("PostgreSQL", 5), ("Redis", 6)]
                    .into_iter()
                    .map(|(definition, port)| {
                        let mut service = Service::new(ServiceBase {
                            name: definition.to_string(),
                            site_id: self.site_id,
                            service_definition: ServiceDefinitionRegistry::find_by_id(definition)
                                .unwrap_or_else(|| panic!("{definition} is registered")),
                            source: EntitySource::Discovery,
                            ..Default::default()
                        });
                        let port: &Port = &ports[port];
                        service.base.bindings =
                            vec![Binding::new_port_serviceless(port.id, Some(ip.id))];
                        service
                    })
                    .collect();
                (ports, services)
            }
        };
        Submission {
            host,
            ip_addresses: vec![ip],
            ports,
            services,
        }
    }
}

struct Submission {
    host: Host,
    ip_addresses: Vec<IPAddress>,
    ports: Vec<Port>,
    services: Vec<Service>,
}

async fn discover(hosts: &HostService, s: Submission) -> anyhow::Result<()> {
    hosts
        .discover_host(
            s.host,
            s.ip_addresses,
            s.ports,
            s.services,
            vec![],
            vec![],
            false,
            InterfaceDataComplete::default(),
            &PortCoverage::default(),
            None,
            AuthenticatedEntity::System,
            None,
        )
        .await
        .map(|_| ())
}

/// One host created under a `HostDedup` lock the probe already holds: how long the lock stays
/// held, and how much of that is waiting for pool connections.
struct Hold {
    lock_wait: Duration,
    held: Duration,
    totals: DbTotals,
    error: Option<String>,
}

async fn hold_probe(hosts: &HostService, site_id: Uuid, s: Submission) -> Hold {
    let started = Instant::now();
    let guard = hosts.lock_host_dedup(site_id).await.unwrap();
    let lock_wait = started.elapsed();
    let held_from = Instant::now();
    let (result, totals) = measure(hosts.create_with_children_holding_dedup(
        &guard,
        s.host,
        s.ip_addresses,
        s.ports,
        s.services,
        vec![],
        vec![],
        ConflictBehavior::Upsert,
        AuthenticatedEntity::System,
        None,
        false,
        InterfaceDataComplete::default(),
        &PortCoverage::default(),
    ))
    .await;
    guard.release().await.unwrap();
    let held = held_from.elapsed();
    Hold {
        lock_wait,
        held,
        totals,
        error: result.err().map(|e| format!("{e:#}")),
    }
}

struct Outcome {
    wall: Duration,
    /// `None` when the daemon would have given up first.
    totals: Option<DbTotals>,
    error: Option<String>,
}

fn percentile(sorted: &[Duration], p: f64) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    let i = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[i]
}

fn ms(d: Duration) -> u128 {
    d.as_millis()
}

/// What one burst came to.
struct Burst {
    /// Submissions still waiting when the daemon would have given up.
    abandoned: usize,
    p99: Duration,
    mean_statements: f64,
    /// How long a submission arriving 1 s into the burst waited for the lock.
    probe_lock_wait: Duration,
    errors: Vec<String>,
}

/// `n` submissions to one site at once, with a bystander reading the site's hosts and a probe
/// timing one lock hold mid-burst.
async fn burst(max_connections: u32, n: u32, payload: Payload) -> Burst {
    let lab = Lab::new(max_connections).await;
    let hosts = lab.hosts();

    // Lock hold with nothing else running.
    let quiet = hold_probe(&hosts, lab.site_id, lab.submission(100_000, payload)).await;

    let stop = Arc::new(AtomicBool::new(false));
    let bystander = {
        let storage_hosts = lab.storage.hosts.clone();
        let site_id = lab.site_id;
        let stop = stop.clone();
        tokio::spawn(async move {
            let mut samples = Vec::new();
            while !stop.load(Ordering::Relaxed) {
                let t = Instant::now();
                let (result, totals) = measure(
                    storage_hosts.get_all(StorableFilter::<Host>::new_from_site_ids(&[site_id])),
                )
                .await;
                result.unwrap();
                samples.push((t.elapsed(), totals.acquire_secs));
                tokio::time::sleep(BYSTANDER_INTERVAL).await;
            }
            samples
        })
    };
    tokio::time::sleep(Duration::from_millis(500)).await;

    let started = Instant::now();
    let submissions: Vec<_> = (0..n)
        .map(|i| {
            let hosts = hosts.clone();
            let s = lab.submission(i, payload);
            tokio::spawn(async move {
                let t = Instant::now();
                let (totals, error) = match tokio::time::timeout(
                    CLIENT_TIMEOUT,
                    measure(discover(&hosts, s)),
                )
                .await
                {
                    Ok((result, totals)) => (Some(totals), result.err().map(|e| format!("{e:#}"))),
                    Err(_) => (None, None),
                };
                Outcome {
                    wall: t.elapsed(),
                    totals,
                    error,
                }
            })
        })
        .collect();

    // One hold timed while the burst queues on the lock.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let loaded = hold_probe(&hosts, lab.site_id, lab.submission(100_001, payload)).await;

    let mut outcomes = Vec::new();
    for s in submissions {
        outcomes.push(s.await.unwrap());
    }
    let drained = started.elapsed();
    stop.store(true, Ordering::Relaxed);
    let bystander = bystander.await.unwrap();

    let mut walls: Vec<Duration> = outcomes.iter().map(|o| o.wall).collect();
    walls.sort();
    let finished: Vec<DbTotals> = outcomes.iter().filter_map(|o| o.totals).collect();
    let abandoned = outcomes.len() - finished.len();
    let mean = |f: fn(&DbTotals) -> f64| {
        finished.iter().map(f).sum::<f64>() / finished.len().max(1) as f64
    };
    let mut by_wall: Vec<Duration> = bystander.iter().map(|(w, _)| *w).collect();
    by_wall.sort();
    let mut by_acquire: Vec<Duration> = bystander
        .iter()
        .map(|(_, a)| Duration::from_secs_f64(*a))
        .collect();
    by_acquire.sort();
    let by_slow = by_wall
        .iter()
        .filter(|w| **w >= Duration::from_secs(1))
        .count();

    eprintln!(
        "\n== pool {max_connections}, {n} x {payload:?} ==\n\
         submissions: p50 {} ms, p99 {} ms, max {} ms; abandoned at {}s: {abandoned}; \
         all done after {} ms ({:.2} finished/s)\n\
         per finished submission (mean): acquire {:.0} ms, lock_wait {:.0} ms (includes its \
         own acquires), query {:.0} ms, statements {:.1}\n\
         lock hold, quiet: {} ms (acquire {:.0} ms, query {:.0} ms, {} statements)\n\
         lock hold, loaded: {} ms (acquire {:.0} ms, query {:.0} ms, {} statements), \
         probe waited {} ms for the lock\n\
         bystander reads: {} samples, wall p50 {} ms, p99 {} ms, max {} ms, {by_slow} over 1 s; \
         acquire p50 {} ms, p99 {} ms",
        ms(percentile(&walls, 0.5)),
        ms(percentile(&walls, 0.99)),
        ms(*walls.last().unwrap()),
        CLIENT_TIMEOUT.as_secs(),
        ms(drained),
        finished.len() as f64 / drained.as_secs_f64(),
        mean(|t| t.acquire_secs) * 1000.0,
        mean(|t| t.lock_wait_secs) * 1000.0,
        mean(|t| t.query_secs) * 1000.0,
        mean(|t| t.queries as f64),
        ms(quiet.held),
        quiet.totals.acquire_secs * 1000.0,
        quiet.totals.query_secs * 1000.0,
        quiet.totals.queries,
        ms(loaded.held),
        loaded.totals.acquire_secs * 1000.0,
        loaded.totals.query_secs * 1000.0,
        loaded.totals.queries,
        ms(loaded.lock_wait),
        bystander.len(),
        ms(percentile(&by_wall, 0.5)),
        ms(percentile(&by_wall, 0.99)),
        ms(*by_wall.last().unwrap_or(&Duration::ZERO)),
        ms(percentile(&by_acquire, 0.5)),
        ms(percentile(&by_acquire, 0.99)),
    );

    let mut errors: HashMap<String, usize> = HashMap::new();
    for e in outcomes.iter().filter_map(|o| o.error.clone()) {
        *errors.entry(format!("submission: {e}")).or_default() += 1;
    }
    for (name, probe) in [("quiet probe", &quiet), ("loaded probe", &loaded)] {
        if let Some(e) = &probe.error {
            *errors.entry(format!("{name}: {e}")).or_default() += 1;
        }
    }
    for (error, count) in &errors {
        eprintln!("failed x{count}: {error}");
    }

    // Wait out abandoned submissions' rollbacks before reading what landed.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let addresses = lab
        .storage
        .ip_addresses
        .get_all(StorableFilter::<IPAddress>::new_from_site_ids(&[lab.site_id]).live())
        .await
        .unwrap();
    let mut hosts_per_address: HashMap<IpAddr, Vec<Uuid>> = HashMap::new();
    for a in addresses {
        hosts_per_address
            .entry(a.base.ip_address)
            .or_default()
            .push(a.base.host_id);
    }
    for (address, owners) in hosts_per_address {
        assert_eq!(owners.len(), 1, "{address} is on {} hosts", owners.len());
    }

    Burst {
        abandoned,
        p99: percentile(&walls, 0.99),
        mean_statements: mean(|t| t.queries as f64),
        probe_lock_wait: loaded.lock_wait,
        errors: errors.into_iter().map(|(e, _)| e).collect(),
    }
}

/// A multi-thread runtime whose every thread records sqlx's statement and acquire events, so
/// `measure` sees them on whichever worker polls the task.
fn measured_runtime() -> tokio::runtime::Runtime {
    let dispatch = tracing::Dispatch::new(
        tracing_subscriber::registry().with(DbTimingLayer.with_filter(DbTimingLayer::filter())),
    );
    let on_worker = dispatch.clone();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(8)
        .thread_stack_size(8 * 1024 * 1024)
        .enable_all()
        .on_thread_start(move || {
            std::mem::forget(tracing::dispatcher::set_default(&on_worker));
        })
        .build()
        .unwrap();
    std::mem::forget(tracing::dispatcher::set_default(&dispatch));
    tracing::callsite::rebuild_interest_cache();
    runtime
}

/// Run `body` on [`measured_runtime`], on a thread with room for debug-build futures this deep
/// (they overflow the test thread's default stack).
fn run_measured<F, T>(body: F) -> T
where
    F: FnOnce() -> std::pin::Pin<Box<dyn std::future::Future<Output = T>>> + Send + 'static,
    T: Send + 'static,
{
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || measured_runtime().block_on(body()))
        .unwrap()
        .join()
        .unwrap()
}

/// A sweep's early posts, about 230 at once on one site, against prod's pool size. Every
/// submission finishes well inside the daemon's 30 s timeout, waiting for the lock costs a
/// waiter almost no statements, and a submission arriving 1 s in is not starved (arrival order
/// itself is `lock::tests::waiters_acquire_in_arrival_order`).
///
/// Before waiters queued in process: p99 30 s, 2 to 192 abandoned, 662 statements per
/// submission, and the 1 s arrival waited 25 to 29 s.
#[test]
fn a_sweeps_early_posts_drain_without_polling_the_pool() {
    let burst = run_measured(|| Box::pin(burst(10, 230, Payload::Stub)));
    assert!(burst.errors.is_empty(), "failures: {:?}", burst.errors);
    assert_eq!(burst.abandoned, 0, "submissions abandoned at 30 s");
    assert!(burst.p99 < Duration::from_secs(10), "p99 {:?}", burst.p99);
    assert!(
        burst.mean_statements < 60.0,
        "{:.0} statements per submission",
        burst.mean_statements
    );
    assert!(
        burst.probe_lock_wait < Duration::from_secs(10),
        "an early arrival waited {:?} for the lock",
        burst.probe_lock_wait
    );
}

#[test]
#[ignore = "measurement; run with --ignored --nocapture"]
fn host_submissions_to_one_site() {
    run_measured(|| {
        Box::pin(async {
            for (pool, n, payload) in [
                (10, 15, Payload::Stub),
                (10, 60, Payload::Stub),
                (10, 230, Payload::Stub),
                (10, 15, Payload::Full),
                (10, 60, Payload::Full),
                (40, 230, Payload::Stub),
                (40, 60, Payload::Full),
            ] {
                burst(pool, n, payload).await;
            }
        })
    });
}
