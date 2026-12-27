use crate::server::hosts::r#impl::name::{HostName, HostNameSources};
use crate::server::shared::attribution::AttributeSource;
use crate::server::subnets::r#impl::base::{SubnetCidr, SubnetCidrValue};
use crate::server::subnets::r#impl::base::{SubnetName, SubnetTypeAttributed};
use crate::server::{
    auth::access::{AccessSet, Assignment},
    config::{AppState, ServerConfig},
    daemons::r#impl::base::{Daemon, DaemonBase, DaemonMode},
    dependencies::r#impl::{
        base::{Dependency, DependencyBase, DependencyMembers},
        types::DependencyType,
    },
    hosts::r#impl::base::{Host, HostBase},
    ip_addresses::r#impl::base::{IPAddress, IPAddressBase},
    organizations::r#impl::base::{Organization, OrganizationBase},
    ports::r#impl::base::{Port, PortBase, PortType},
    services::{
        definitions::ServiceDefinitionRegistry,
        r#impl::base::{Service, ServiceBase},
    },
    shared::{
        services::factory::ServiceFactory,
        storage::{factory::StorageFactory, traits::Storable},
        types::{Color, entities::EntitySource},
    },
    sites::r#impl::{Site, SiteBase},
    subnets::r#impl::{
        base::{Subnet, SubnetBase},
        types::SubnetType,
    },
    topology::types::edges::EdgeStyle,
    users::r#impl::{
        base::{User, UserBase},
        permissions::UserOrgPermissions,
    },
    vlans::r#impl::base::{Vlan, VlanBase, VlanName, VlanNameValue},
};
use axum::Router;
use cidr::IpCidr;
use cidr::Ipv4Cidr;
use sqlx::{Connection, Executor, PgConnection, PgPool};
use std::net::IpAddr;
use std::net::Ipv4Addr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use testcontainers::{GenericImage, ImageExt, core::WaitFor, runners::AsyncRunner};
use tokio::sync::OnceCell;
use uuid::Uuid;

pub mod access_writes;
pub mod api_key_all_sites;
pub mod api_key_refusals;
pub mod api_key_site_access;
pub mod billing_emails_zero_amount;
pub mod billing_period;
pub mod bulk_settle;
pub mod charge_notices;
pub mod cloud_setup;
pub mod credential_assignments;
pub mod credential_daemon_os;
pub mod cross_tenant_probe;
pub mod daemon_check_in_updates;
pub mod daemon_install_reports;
pub mod daemon_poll_writes;
pub mod daemon_polling;
pub mod daemon_report_scope;
pub mod daemon_standby;
pub mod default_credentials;
pub mod deletion_reasons;
pub mod demo_data_seeding;
pub mod dependencies;
pub mod dependency_member_events;
pub mod discovery_container_recreate;
pub mod discovery_finish;
pub mod discovery_port_ownership;
pub mod discovery_removed_children;
pub mod discovery_service_identity;
pub mod discovery_stale_port_guards;
pub mod discovery_stale_port_holders;
pub mod discovery_subnet_targets;
pub mod discovery_unknown_subnet;
pub mod discovery_warnings;
pub mod duplicate_ports;
pub mod email_dispatch;
pub mod email_dispatch_at_scale;
pub mod email_unsubscribe;
pub mod email_verification;
pub mod far_end_advertised_ports;
pub mod fdb_resolution;
pub mod field_search;
pub mod field_values_scope;
pub mod global_search;
pub mod guest_stray_addresses;
pub mod host_create_with_children;
pub mod host_dedup_batching;
pub mod host_dedup_contention;
pub mod host_interface_sync;
pub mod host_mac_ordering;
pub mod host_merge_on_discovery;
pub mod host_naming;
pub mod inactive_organizations;
pub mod inferred_host_absorption;
pub mod interface_neighbor_candidates;
pub mod invite_registration;
pub mod issues_export;
pub mod junction_writes;
pub mod license_plan_issues;
pub mod license_trial;
pub mod link_resolution_contention;
pub mod list_order;
pub mod list_pages;
pub mod lldp_resolution;
mod mcp_fixes;
mod mcp_keys;
pub mod org_provisioning;
pub mod org_reset;
pub mod organization_writes;
pub mod paid_subscription;
pub mod plan_choice;
pub mod pooler;
pub mod prepared_statements;
pub mod provision_eligibility;
pub mod record_access;
pub mod repeated_port_name;
pub mod request_body_ids;
pub mod rescan_link_resolution;
pub mod self_hosted_license_emails;
pub mod self_hosted_licensing;
pub mod server_issues;
pub mod session_gate;
pub mod setup_items;
pub mod setup_record;
pub mod snapshot_close_and_clone;
pub mod snmp_sim_resolution;
pub mod ssh_logins;
mod stand_in_stripe;
pub mod stripe_webhook_retries;
pub mod stripe_webhooks;
pub mod subnet_placement;
pub mod subnet_report_race;
pub mod subnet_vlan_inference;
pub mod tag_names;
pub mod tag_scope;
pub mod tenant_isolation;
pub mod terms_acceptances;
pub mod terms_notices;
pub mod text_matching;
pub mod tier_search;
pub mod topology_starting_view;
pub mod unpaid_plan_change;
pub mod updated_at;
pub mod virtualization_tree;
pub mod virtualizer_cascade;
pub mod vlan_last_seen;

// Absolute, since a test that enters a `figment::Jail` moves the whole process to another folder.
pub const DAEMON_CONFIG_FIXTURE: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/daemon_config.json");
pub const SERVER_DB_FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/scanopy.sql");

/// The test process's one Postgres server, started by the first test that needs it.
static TEST_SERVER_PORT: OnceCell<u16> = OnceCell::const_new();
static TEST_SERVER_CONTAINER_ID: OnceLock<String> = OnceLock::new();
/// The transaction-mode PgBouncer in front of the server, started with it.
static TEST_POOLER_PORT: OnceCell<u16> = OnceCell::const_new();
static TEST_POOLER_CONTAINER_ID: OnceLock<String> = OnceLock::new();
/// A database with every migration applied, which tests clone rather than migrating their own.
static MIGRATED_TEMPLATE: OnceCell<()> = OnceCell::const_new();
const MIGRATED_TEMPLATE_NAME: &str = "scanopy_migrated_template";

/// A test's own database on the shared server. Databases are never dropped during a run: with
/// tests connected, `DROP DATABASE` takes about a second, or stalls for a minute when concurrent,
/// and a full run then takes twice as long. They go with the server at process exit.
pub struct TestDb {
    port: u16,
    name: String,
}

impl TestDb {
    async fn create(template: Option<&str>) -> Self {
        let port = test_server_port().await;
        let name = format!("test_{}", Uuid::new_v4().simple());
        let template = template
            .map(|t| format!(" TEMPLATE \"{t}\""))
            .unwrap_or_default();
        let mut admin = admin_connection(port).await;
        admin
            .execute(format!("CREATE DATABASE \"{name}\"{template}").as_str())
            .await
            .unwrap();
        Self { port, name }
    }

    /// Straight to Postgres. For admin work and for reading a backend's own session state.
    pub fn url(&self) -> String {
        database_url(self.port, &self.name)
    }

    /// Through the transaction-mode pooler, as prod connects.
    pub async fn pooled_url(&self) -> String {
        database_url(test_pooler_port().await, &self.name)
    }
}

fn database_url(port: u16, database: &str) -> String {
    format!("postgresql://postgres:password@localhost:{port}/{database}")
}

fn admin_url(port: u16) -> String {
    database_url(port, "postgres")
}

/// A connection to the server's `postgres` database. The image logs "ready to accept connections"
/// from its init-time server as well as the real one, so the first connect after start can be
/// reset while the init server shuts down.
async fn admin_connection(port: u16) -> PgConnection {
    let mut last = None;
    for _ in 0..40 {
        match PgConnection::connect(&admin_url(port)).await {
            Ok(conn) => return conn,
            Err(e) => last = Some(e),
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    panic!("could not connect to the test server: {last:?}");
}

/// Marks every container the tests start, so a cleanup job can find the ones a killed run left behind.
const TEST_DB_LABEL: &str = "net.scanopy.test-db";

/// The label's value names the run when `SCANOPY_TEST_RUN` is set. A runner that stops its tests
/// midway removes the containers of that run and leaves those of other test runs alone.
#[allow(clippy::disallowed_methods, reason = "Set by the test runner")]
fn test_run_label() -> String {
    std::env::var("SCANOPY_TEST_RUN").unwrap_or_else(|_| "true".to_string())
}

/// Durability is off because nothing outlives the process. Data stays on the container's disk: a
/// full run's databases take about 5 GB, more than a tmpfs should take from the Docker VM's memory.
async fn start_test_server() -> u16 {
    let container = GenericImage::new("postgres", "17-alpine")
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_PASSWORD", "password")
        .with_label(TEST_DB_LABEL, test_run_label())
        .with_cmd([
            "postgres",
            "-c",
            "fsync=off",
            "-c",
            "synchronous_commit=off",
            "-c",
            "full_page_writes=off",
            "-c",
            "max_connections=1000",
            // Connections outlive the tests that opened them, and a full run reaches 1000 without
            // this. A live test's pool checks a connection before use and opens another.
            "-c",
            "idle_session_timeout=10s",
        ])
        .start()
        .await
        .unwrap();
    let port = mapped_port(&container).await;

    // The server outlives every test, and a static is never dropped, so removal moves to process
    // exit. A killed run skips this; the label lets the prune job find what it leaves behind.
    let _ = TEST_SERVER_CONTAINER_ID.set(container.id().to_string());
    std::mem::forget(container);
    extern "C" fn remove_test_containers() {
        let docker = |args: &[&str]| {
            let _ = std::process::Command::new("docker")
                .args(args)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        };
        if let Some(id) = TEST_POOLER_CONTAINER_ID.get() {
            docker(&["rm", "-f", "-v", id]);
        }
        if let Some(id) = TEST_SERVER_CONTAINER_ID.get() {
            docker(&["rm", "-f", "-v", id]);
        }
    }
    // SAFETY: registers a function that takes no arguments and touches only set-once statics.
    #[expect(
        unsafe_code,
        reason = "A static is never dropped, so only an exit handler can remove the containers"
    )]
    unsafe {
        libc::atexit(remove_test_containers)
    };

    port
}

/// A PgBouncer configured as Neon's pooled endpoint, in front of the test server, routing every
/// database by name. Neon's settings (https://neon.com/docs/connect/connection-pooling, "not
/// user-configurable"): `pool_mode=transaction`, `max_prepared_statements=1000`. Round-robin over
/// the server connections makes consecutive messages from one client reach different backends,
/// as a busy pooler does. Idle server connections close before the server's own
/// `idle_session_timeout` ends them, so the pooler never hands out a dead one.
///
/// The pooler reaches the server through the host's mapped port. Docker Desktop doesn't forward a
/// published port of a container on a user-defined network, so the two can't share one.
async fn start_test_pooler() -> u16 {
    let server_port = test_server_port().await;
    let container = GenericImage::new("edoburu/pgbouncer", "v1.26.1-p0")
        .with_wait_for(WaitFor::message_on_stderr("process up"))
        .with_host(
            "host.docker.internal",
            testcontainers::core::Host::HostGateway,
        )
        .with_env_var("DB_HOST", "host.docker.internal")
        .with_env_var("DB_PORT", server_port.to_string())
        .with_env_var("DB_USER", "postgres")
        .with_env_var("DB_PASSWORD", "password")
        .with_env_var("AUTH_TYPE", "scram-sha-256")
        .with_env_var("POOL_MODE", "transaction")
        .with_env_var("MAX_PREPARED_STATEMENTS", "1000")
        .with_env_var("SERVER_ROUND_ROBIN", "1")
        .with_env_var("DEFAULT_POOL_SIZE", "10")
        .with_env_var("MAX_CLIENT_CONN", "10000")
        .with_env_var("SERVER_IDLE_TIMEOUT", "5")
        .with_env_var("AUTODB_IDLE_TIMEOUT", "30")
        // Docker Desktop's host-gateway maps the name to an IPv6 address too, which the pooler
        // can't reach ("Network unreachable"). After a failed connect it waits this long before
        // trying the next address; at the 15 s default every new server connection stalled, and
        // tests timed out on the pool or on a lock held across one.
        .with_env_var("SERVER_LOGIN_RETRY", "0.1")
        .with_label(TEST_DB_LABEL, test_run_label())
        .start()
        .await
        .unwrap();
    let port = mapped_port(&container).await;
    let _ = TEST_POOLER_CONTAINER_ID.set(container.id().to_string());
    std::mem::forget(container);
    port
}

/// The host port a container's 5432 maps to. Docker Desktop can report a running container with
/// no port bindings for a moment after it starts, under load. `running=true` with an empty port
/// map is that case, not a dead container.
async fn mapped_port(container: &testcontainers::ContainerAsync<GenericImage>) -> u16 {
    let mut port = container.get_host_port_ipv4(5432).await;
    for _ in 0..40 {
        if port.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
        port = container.get_host_port_ipv4(5432).await;
    }
    match port {
        Ok(port) => port,
        Err(e) => {
            let running = container.is_running().await;
            let exit_code = container.exit_code().await;
            let logs = container
                .stderr_to_vec()
                .await
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_else(|e| format!("<could not read logs: {e}>"));
            panic!(
                "could not read the test container's mapped port: {e}\n\
                 container {} running={running:?} exit_code={exit_code:?}\n\
                 container stderr:\n{logs}",
                container.id()
            );
        }
    }
}

async fn test_server_port() -> u16 {
    *TEST_SERVER_PORT.get_or_init(start_test_server).await
}

async fn test_pooler_port() -> u16 {
    *TEST_POOLER_PORT.get_or_init(start_test_pooler).await
}

/// Migrates once per process. Closes every connection afterwards: Postgres refuses to clone a
/// template anyone is connected to.
async fn migrated_template() {
    MIGRATED_TEMPLATE
        .get_or_init(|| async {
            let port = test_server_port().await;
            let mut admin = admin_connection(port).await;
            admin
                .execute(format!("CREATE DATABASE \"{MIGRATED_TEMPLATE_NAME}\"").as_str())
                .await
                .unwrap();
            let factory = StorageFactory::new(&database_url(port, MIGRATED_TEMPLATE_NAME), false)
                .await
                .unwrap();
            factory.pool().close().await;
        })
        .await;
}

/// A new, empty database.
pub async fn setup_test_db() -> (PgPool, String, TestDb) {
    let db = TestDb::create(None).await;
    let url = db.url();
    let pool = PgPool::connect(&url).await.unwrap();
    (pool, url, db)
}

/// A new database with every migration applied, reached through the transaction-mode pooler as
/// prod reaches its database. [`TestDb::url`] goes around the pooler when a test needs that.
pub async fn setup_migrated_test_db() -> (PgPool, String, TestDb) {
    migrated_template().await;
    let db = TestDb::create(Some(MIGRATED_TEMPLATE_NAME)).await;
    let url = db.pooled_url().await;
    let pool = PgPool::connect(&url).await.unwrap();
    (pool, url, db)
}

/// A migrated database with a pool straight to Postgres and a pool through the pooler, with
/// `backends` server connections already open behind the pooler so round-robin has backends to
/// rotate consecutive messages across.
pub async fn setup_pooled_test_db(backends: usize) -> (PgPool, PgPool, TestDb) {
    migrated_template().await;
    let db = TestDb::create(Some(MIGRATED_TEMPLATE_NAME)).await;
    let direct = PgPool::connect(&db.url()).await.unwrap();
    let pooled = sqlx::postgres::PgPoolOptions::new()
        .max_connections(backends.max(10) as u32)
        .connect_with(
            crate::server::shared::storage::factory::connect_options(&db.pooled_url().await)
                .unwrap(),
        )
        .await
        .unwrap();
    let mut warm = Vec::new();
    for _ in 0..backends {
        let mut tx = pooled.begin().await.unwrap();
        sqlx::query("SELECT 1").execute(&mut *tx).await.unwrap();
        warm.push(tx);
    }
    for tx in warm {
        tx.commit().await.unwrap();
    }
    (direct, pooled, db)
}

pub async fn test_storage() -> (StorageFactory, TestDb) {
    let (pool, database_url, _container) = setup_migrated_test_db().await;
    pool.close().await;
    let factory = StorageFactory::new(&database_url, false).await.unwrap();
    (factory, _container)
}

pub fn organization() -> Organization {
    Organization::new(OrganizationBase::default())
}

pub fn user(organization_id: &Uuid) -> User {
    let mut user = User::new(UserBase::default());
    user.base.organization_id = *organization_id;
    user
}

pub fn site(organization_id: &Uuid) -> Site {
    Site::new(SiteBase::new(*organization_id))
}

pub fn host(site_id: &Uuid) -> Host {
    Host::new(HostBase {
        name: HostName::manual("Test Host".to_string()),
        hostname: Some(crate::server::shared::attribution::Attributed::new(
            crate::server::hosts::r#impl::attributes::HostHostnameValue("test.local".to_string()),
            AttributeSource::ReverseDns,
        )),
        site_id: *site_id,
        description: None,
        source: EntitySource::System,
        virtualization_metadata: None,
        virtualization_service_id: None,
        tags: Vec::new(),
        ..Default::default()
    })
}

pub fn ip_address(site_id: &Uuid, subnet_id: &Uuid) -> IPAddress {
    IPAddress::new(IPAddressBase {
        site_id: *site_id,
        subnet_id: *subnet_id,
        ip_address: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 100)),
        mac_address: None, // MAC populated during ARP discovery
        position: 0,
        name: Some("eth0".to_string()),
        host_id: Uuid::nil(), // Placeholder - tests will set correct host_id
        ..Default::default()
    })
}

pub fn port(site_id: &Uuid, host_id: &Uuid) -> Port {
    Port::new(PortBase::new(*host_id, *site_id, PortType::default()))
}

pub fn subnet(site_id: &Uuid) -> Subnet {
    Subnet::new(SubnetBase {
        vlan_ids: Vec::new(),
        name: SubnetName::unattributed("Test Subnet".to_string()),
        description: None,
        site_id: *site_id,
        cidr: SubnetCidr::new(
            SubnetCidrValue(IpCidr::V4(
                Ipv4Cidr::new(Ipv4Addr::new(192, 168, 1, 0), 24).unwrap(),
            )),
            AttributeSource::DaemonSelfReport,
        ),
        subnet_type: SubnetTypeAttributed::unattributed(SubnetType::Lan),
        virtualization_service_id: None,
        source: EntitySource::System,
        tags: Vec::new(),
    })
}

pub fn vlan(site_id: &Uuid, vlan_number: u16) -> Vlan {
    Vlan::new(VlanBase {
        vlan_number,
        name: VlanName::new(
            VlanNameValue(format!("vlan-{vlan_number}")),
            AttributeSource::Manual,
        ),
        site_id: *site_id,
        ..Default::default()
    })
}

pub fn service(site_id: &Uuid, host_id: &Uuid) -> Service {
    let service_def = ServiceDefinitionRegistry::find_by_id("Dns Server")
        .unwrap_or_else(|| ServiceDefinitionRegistry::all_service_definitions()[0].clone());

    Service::new(ServiceBase {
        name: "Test Service".to_string(),
        host_id: *host_id,
        bindings: vec![],
        site_id: *site_id,
        service_definition: service_def,
        virtualization_metadata: None,
        virtualization_service_id: None,
        detected_definition: None,
        source: EntitySource::System,
        tags: Vec::new(),
        position: 0,
    })
}

pub fn dependency(site_id: &Uuid) -> Dependency {
    Dependency::new(DependencyBase {
        name: "Test Dependency".to_string(),
        description: None,
        site_id: *site_id,
        color: Color::default(),
        dependency_type: DependencyType::RequestPath,
        members: DependencyMembers::default(),
        source: EntitySource::System,
        edge_style: EdgeStyle::Bezier,
        tags: Vec::new(),
    })
}

pub fn daemon(site_id: &Uuid, host_id: &Uuid) -> Daemon {
    Daemon::new(DaemonBase {
        host_id: *host_id,
        site_id: *site_id,
        tags: Vec::new(),
        name: "daemon".to_string(),
        url: "http://192.168.1.50:60073".to_string(),
        last_seen: Some(crate::server::shared::clock::now()),
        mode: DaemonMode::ServerPoll,
        version: None,
        user_id: Uuid::nil(),
        api_key_id: None,
        is_unreachable: false,
        standby: false,
        standby_cleared_at: None,
        os: None,
        install_report: None,
        listen_port: None,
    })
}

pub async fn test_services() -> (StorageFactory, ServiceFactory, TestDb) {
    let (storage, _container) = test_storage().await;
    let services = ServiceFactory::new(&storage, ServerConfig::default())
        .await
        .unwrap();
    (storage, services, _container)
}
/// [`test_services`] wrapped in an [`AppState`], for code that reads services through the state the
/// handlers get, such as a list page.
pub async fn test_state() -> (StorageFactory, AppState, TestDb) {
    let (storage, services, _container) = test_services().await;
    let state = AppState {
        config: ServerConfig::default(),
        services,
        session_store: storage.sessions.clone(),
        license_service: None,
        license_issuer: None,
        pool: storage.pool().clone(),
        shutdown: tokio_util::sync::CancellationToken::new(),
    };
    (storage, state, _container)
}

pub async fn setup_test_app() -> Router<Arc<AppState>> {
    let config = ServerConfig::default();

    let state = AppState::new(config).await.unwrap();

    let (router, _openapi) = crate::server::shared::handlers::factory::create_router(state.clone());
    router.with_state(state)
}

/// What a principal holding `role` on `site_ids` can do.
pub fn access_on(role: UserOrgPermissions, site_ids: &[Uuid]) -> AccessSet {
    AccessSet::new(role, &Assignment::for_api_key(role, Some(site_ids)), &[])
}

/// The scope of a caller who sees `site_ids` in `organization_id`, with no user behind it.
pub fn list_scope(
    site_ids: &[Uuid],
    organization_id: Uuid,
) -> crate::server::shared::handlers::traits::ListScope {
    crate::server::shared::handlers::traits::ListScope {
        site_ids: site_ids.to_vec(),
        organization_id,
        user_id: None,
        organization_grants: None,
    }
}

/// What `work` returns, and what it logs at `level` and above.
pub(crate) async fn logged<T>(level: tracing::Level, work: impl Future<Output = T>) -> (T, String) {
    let log = tempfile::NamedTempFile::new().unwrap();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(level)
        .with_ansi(false)
        .with_writer(Arc::new(log.reopen().unwrap()))
        .finish();
    // With only one dispatcher alive, tracing asks the thread that first reaches a log line
    // whether it is wanted. That can be another test's thread, which has none, and the answer
    // is kept. A second dispatcher makes it ask them all.
    let _second = tracing::Dispatch::new(tracing_subscriber::registry());
    let logging = tracing::subscriber::set_default(subscriber);
    tracing::callsite::rebuild_interest_cache();
    let output = work.await;
    drop(logging);
    (output, std::fs::read_to_string(log.path()).unwrap())
}
