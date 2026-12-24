//! The email dispatch pass over many organizations: what a pass costs when nothing is due, and
//! what happens when two servers run one together or a pass loses its lock.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use axum::Router;
use axum::routing::get;
use chrono::Duration;
use email_address::EmailAddress;
use futures::{StreamExt, stream};
use sqlx::PgPool;
use tokio::sync::Notify;

use super::email_dispatch::{create_unreachable_daemon, dispatch_reading, grant};
use super::self_hosted_license_emails::{email_service_for, email_service_with};
use super::self_hosted_licensing::{test_state_with_email_dir, whole_seconds_from_now};
use super::stripe_webhooks::{EMPTY_LIST, billing_with};
use super::{organization, site, user};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::billing::plans::{get_enterprise_plan, get_self_hosted_plus_plan};
use crate::server::billing::service::BillingService;
use crate::server::billing::types::base::PlanStatus;
use crate::server::config::{AppState, DeploymentType};
use crate::server::email::EmailService;
use crate::server::email::dispatch::EmailDispatchService;
use crate::server::email::messages::Email;
use crate::server::email::transport::EmailTransport;
use crate::server::issues::service::IssueService;
use crate::server::metrics::db::{DbTimingLayer, measure};
use crate::server::shared::services::traits::CrudService;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

/// Enough that one query for each of them passes the limit the test sets.
const ORGANIZATIONS: usize = 80;

/// What a generated organization has open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// No open Issue.
    Quiet,
    /// An unreachable daemon, whose Issue alerts at once.
    UnreachableDaemon,
    /// A license trial without a card, whose Issues are read with a Stripe call.
    LicenseTrial,
}

impl Shape {
    /// The mix on Scanopy Cloud, near enough: a quarter with an open Issue, one in forty on a
    /// license trial.
    fn of(index: usize) -> Self {
        if index.is_multiple_of(40) {
            Self::LicenseTrial
        } else if index % 4 == 1 {
            Self::UnreachableDaemon
        } else {
            Self::Quiet
        }
    }
}

fn address(index: usize) -> String {
    format!("owner{index}@example.test")
}

/// An organization of `shape` with one owner.
async fn create_shaped(state: &AppState, index: usize, shape: Shape) {
    let services = &state.services;
    let mut org = organization();
    org.base.plan = get_enterprise_plan();
    if shape == Shape::LicenseTrial {
        org.base.plan = get_self_hosted_plus_plan();
        org.base.plan_status = Some(PlanStatus::Trialing);
        org.base.trial_end_date = Some(whole_seconds_from_now(10));
        org.base.stripe_customer_id = Some(format!("cus_{index}"));
    }
    let org = services
        .organization_service
        .create(org, AuthenticatedEntity::System)
        .await
        .unwrap();
    let mut owner = user(&org.id);
    owner.base.email = EmailAddress::new_unchecked(address(index));
    owner.base.permissions = UserOrgPermissions::Owner;
    owner.base.email_verified = true;
    let owner = services
        .user_service
        .create(owner, AuthenticatedEntity::System)
        .await
        .unwrap();
    grant(state, owner.id, UserOrgPermissions::Owner, &[]).await;
    if shape != Shape::UnreachableDaemon {
        return;
    }
    let site = services
        .site_service
        .create(site(&org.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    create_unreachable_daemon(state, site.id, owner.id).await;
}

/// A Stripe with no quote out, counting what it is asked.
fn stripe_without_quotes(asked: Arc<AtomicUsize>) -> Router {
    Router::new().route(
        "/v1/quotes",
        get(move || async move {
            asked.fetch_add(1, Ordering::SeqCst);
            EMPTY_LIST
        }),
    )
}

/// The state's Issue service as Scanopy Cloud runs it, reading quotes from `billing`.
fn cloud_issues(state: &AppState, billing: Arc<BillingService>) -> Arc<IssueService> {
    Arc::new(IssueService {
        billing_service: Some(billing),
        license_service: None,
        deployment_type: DeploymentType::Cloud,
        ..(*state.services.issue_service).clone()
    })
}

fn cloud_dispatch(
    state: &AppState,
    email_service: EmailService,
    billing: Arc<BillingService>,
) -> EmailDispatchService {
    let issues = cloud_issues(state, billing.clone());
    dispatch_reading(state, email_service, Some(billing), issues)
}

/// How many emails each address was sent.
fn received(dir: &Path) -> HashMap<String, usize> {
    let mut received = HashMap::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "html") {
            continue;
        }
        let html = std::fs::read_to_string(path).unwrap();
        let to = html
            .lines()
            .find_map(|line| line.split_once("To: "))
            .map(|(_, to)| to.trim().to_string())
            .expect("a logged email names its recipient");
        *received.entry(to).or_default() += 1;
    }
    received
}

/// Two servers' passes at once send each due email once. The next hour's pass, with nothing due,
/// reads the database a few times for all the organizations together and doesn't ask Stripe.
#[tokio::test]
async fn a_pass_over_many_organizations_reads_only_what_can_be_due() {
    use tracing_subscriber::{Layer, layer::SubscriberExt, registry};
    let subscriber = registry().with(DbTimingLayer.with_filter(DbTimingLayer::filter()));
    let _tracing = tracing::subscriber::set_default(subscriber);

    let dir = tempfile::tempdir().unwrap();
    let (state, _db) = test_state_with_email_dir(None).await;
    // The second server: its own pool and lock queues on the same database.
    let other = AppState::new(state.config.clone()).await.unwrap();
    stream::iter(0..ORGANIZATIONS)
        .for_each_concurrent(8, |index| create_shaped(&state, index, Shape::of(index)))
        .await;

    let asked = Arc::new(AtomicUsize::new(0));
    let mut servers = Vec::new();
    for state in [&state, &other] {
        let billing = Arc::new(billing_with(state, stripe_without_quotes(asked.clone())).await);
        let emails = email_service_for(state, dir.path(), DeploymentType::Cloud);
        servers.push((
            cloud_issues(state, billing.clone()),
            cloud_dispatch(state, emails, billing),
        ));
    }
    let now = crate::server::shared::clock::now();
    servers[0].0.sweep_all(now).await.unwrap();

    let (first, second) = tokio::join!(servers[0].1.run_pass(now), servers[1].1.run_pass(now));
    let received = received(dir.path());
    let with_issue = (0..ORGANIZATIONS).filter(|i| Shape::of(*i) != Shape::Quiet);
    for index in with_issue.clone() {
        assert_eq!(received.get(&address(index)), Some(&1), "{index}");
    }
    assert_eq!(received.len(), with_issue.count());
    assert_eq!(first.unwrap() + second.unwrap(), received.len());

    asked.store(0, Ordering::SeqCst);
    tracing::callsite::rebuild_interest_cache();
    let (sent, totals) = measure(servers[0].1.run_pass(now + Duration::hours(1))).await;
    assert_eq!(sent.unwrap(), 0);
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    assert!(
        (1..20).contains(&totals.queries),
        "{} queries for {ORGANIZATIONS} organizations",
        totals.queries
    );
}

/// A relay that holds the first email until it is told to go on.
struct WaitingRelay {
    reached: Arc<Notify>,
    go_on: Arc<Notify>,
    waited: AtomicBool,
}

#[async_trait::async_trait]
impl EmailTransport for WaitingRelay {
    async fn send(
        &self,
        _to: EmailAddress,
        _email: &dyn Email,
        _base_url: &str,
        _self_hosted: bool,
        _unsubscribe_url: Option<&str>,
        _ses_tags: Option<&str>,
    ) -> Result<(), anyhow::Error> {
        if !self.waited.swap(true, Ordering::SeqCst) {
            self.reached.notify_one();
            self.go_on.notified().await;
        }
        Ok(())
    }
}

/// A second server that starts while the first is in its pass runs none, though emails are due
/// that the first hasn't claimed yet.
#[tokio::test]
async fn a_server_runs_no_pass_during_another_servers() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _db) = test_state_with_email_dir(None).await;
    let other = AppState::new(state.config.clone()).await.unwrap();
    for index in 0..3 {
        create_shaped(&state, index, Shape::UnreachableDaemon).await;
    }
    let (reached, go_on) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let relay = WaitingRelay {
        reached: reached.clone(),
        go_on: go_on.clone(),
        waited: AtomicBool::new(false),
    };
    let first = cloud_dispatch(
        &state,
        email_service_with(&state, Box::new(relay), DeploymentType::Cloud),
        Arc::new(billing_with(&state, Router::new()).await),
    );
    let second = cloud_dispatch(
        &other,
        email_service_for(&other, dir.path(), DeploymentType::Cloud),
        Arc::new(billing_with(&other, Router::new()).await),
    );
    let now = crate::server::shared::clock::now();
    state.services.issue_service.sweep_all(now).await.unwrap();

    let (sent, during) = tokio::join!(first.run_pass(now), async {
        reached.notified().await;
        let during = second.run_pass(now).await;
        go_on.notify_one();
        during
    });
    assert_eq!(during.unwrap(), 0);
    assert!(received(dir.path()).is_empty());
    assert_eq!(sent.unwrap(), 3);
}

/// A relay that closes the pass lock's connection on the first send, then takes the email late
/// enough for the pass to notice.
struct LockEndingRelay {
    pool: PgPool,
    sent: Arc<Mutex<Vec<String>>>,
    ended: AtomicBool,
}

#[async_trait::async_trait]
impl EmailTransport for LockEndingRelay {
    async fn send(
        &self,
        to: EmailAddress,
        _email: &dyn Email,
        _base_url: &str,
        _self_hosted: bool,
        _unsubscribe_url: Option<&str>,
        _ses_tags: Option<&str>,
    ) -> Result<(), anyhow::Error> {
        self.sent.lock().unwrap().push(to.to_string());
        if !self.ended.swap(true, Ordering::SeqCst) {
            sqlx::query(
                "SELECT pg_terminate_backend(l.pid) FROM pg_locks l
                 JOIN pg_database d ON d.oid = l.database
                 WHERE l.locktype = 'advisory' AND l.granted AND d.datname = current_database()",
            )
            .execute(&self.pool)
            .await?;
            tokio::time::sleep(StdDuration::from_secs(1)).await;
        }
        Ok(())
    }
}

/// A pass whose lock ends stops before the next organization and reports what it sent, since
/// another server can start a pass from then on. The next pass sends the rest.
#[tokio::test]
async fn a_pass_that_loses_its_lock_leaves_the_rest_to_the_next() {
    let (state, db) = test_state_with_email_dir(None).await;
    for index in 0..3 {
        create_shaped(&state, index, Shape::UnreachableDaemon).await;
    }
    let sent = Arc::new(Mutex::new(Vec::new()));
    let relay = LockEndingRelay {
        pool: PgPool::connect(&db.url()).await.unwrap(),
        sent: sent.clone(),
        ended: AtomicBool::new(false),
    };
    let billing = Arc::new(billing_with(&state, Router::new()).await);
    let dispatch = cloud_dispatch(
        &state,
        email_service_with(&state, Box::new(relay), DeploymentType::Cloud),
        billing,
    );
    let now = crate::server::shared::clock::now();
    state.services.issue_service.sweep_all(now).await.unwrap();

    assert_eq!(dispatch.run_pass(now).await.unwrap(), 1);
    assert_eq!(dispatch.run_pass(now).await.unwrap(), 2);
    let mut sent = sent.lock().unwrap().clone();
    sent.sort();
    assert_eq!(sent, [address(0), address(1), address(2)]);
}
