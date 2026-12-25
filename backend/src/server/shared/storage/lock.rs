//! DB-level entity locks: typed Postgres advisory locks that serialize
//! entity operations across all backend instances sharing the database.
//!
//! Replaces the per-process in-memory lock maps (`host_locks`,
//! `service_locks`, `dependency_update_lock`) documented in
//! `LOCK_AUDIT.md`. Two scopes, one key type:
//!
//! - [`session_lock`] — RAII guard on a dedicated pool connection, for
//!   multi-service critical sections that run pool-based storage calls and
//!   cannot become a single transaction (host/service create/update/delete).
//!   The guard holds `pg_try_advisory_xact_lock` inside an open transaction
//!   on its own connection; the critical section's storage calls run on other
//!   pool connections. Waiters in one process queue per key in arrival order
//!   ([`LockQueues`]), and only the queue's head polls Postgres, taking a pool
//!   connection per try. Polling every waiter let a scan's ~230 concurrent
//!   host submissions to one site take ~580 connections a second from a pool
//!   of 10 and leave the lock idle between holders (2026-12-03). Instances
//!   still exclude each other through Postgres, each with its own head
//!   polling.
//!
//!   Not a session-level lock (`pg_advisory_lock` / `pg_advisory_unlock`):
//!   behind a transaction-mode pooler (Neon's pooled endpoint, PgBouncer) two
//!   statements from one client can run on different backends, so the unlock
//!   lands on a backend that holds nothing and the lock stays held until the
//!   pooler recycles the first one. An open transaction stays on one backend,
//!   and commit or rollback releases the lock there.
//! - [`xact_lock`] — `pg_advisory_xact_lock` on an existing transaction,
//!   auto-released at commit/rollback, for tx-local read-modify-writes
//!   (position assignment, junction-table syncs).
//!
//! Key derivation reuses sqlx's [`PgAdvisoryLock`] HKDF scheme (stable
//! across processes and releases — required for rolling deploys where old
//! and new instances contend on the same entities).

use crate::server::metrics::db as db_metrics;
use crate::server::shared::entities::EntityDiscriminants;
use sqlx::postgres::{PgAdvisoryLock, PgAdvisoryLockKey};
use sqlx::{PgPool, Postgres};
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::sync::OwnedMutexGuard;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub const DEFAULT_LOCK_TIMEOUT: Duration = Duration::from_secs(30);
/// A merge locks two hosts and is user-interactive; fail faster.
pub const MERGE_LOCK_TIMEOUT: Duration = Duration::from_secs(10);
const RETRY_INTERVAL: Duration = Duration::from_millis(50);
/// How often [`SessionLockGuard::keep_alive_while`] uses the lock's connection. Postgres ends a
/// transaction idle for its `idle_in_transaction_session_timeout`, 5 minutes on Neon.
const KEEP_ALIVE_EVERY: Duration = if cfg!(test) {
    Duration::from_millis(200)
} else {
    Duration::from_secs(60)
};
/// How long one keep-alive query may take before the connection counts as gone.
const KEEP_ALIVE_TIMEOUT: Duration = Duration::from_secs(10);

/// Closed registry of every DB-level lock in the system. Adding a lock site
/// means adding a variant here — keys are never built from ad-hoc strings,
/// so every lock scope is auditable in one place and two sites can't
/// accidentally mint overlapping keys.
/// The variant name (snake_case) is the `lock` label on `scanopy_lock_wait_seconds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum LockKey {
    /// Serialize update/delete/merge of one host.
    Host(Uuid),
    /// Serialize host discovery dedup within a site. Scope-keyed (not
    /// id-keyed) because two concurrent submissions of the same NEW device
    /// carry distinct fresh UUIDs — an id key would never contend.
    HostDedup { site_id: Uuid },
    /// Serialize update/delete/transfer of one service.
    Service(Uuid),
    /// Serialize service create-dedup and position assignment. Host-scoped:
    /// both the natural-key match and `next_position` read the per-host
    /// service list.
    ServiceDedup { host_id: Uuid },
    /// Serialize dependency-members read-modify-write loops (replaces the
    /// old process-global `dependency_update_lock`), per site.
    DependencyMembers { site_id: Uuid },
    /// Serialize MAX+1 position assignment for IP addresses on a host
    /// (the row being positioned doesn't exist yet, so `FOR UPDATE`
    /// cannot cover this).
    IpPositions { host_id: Uuid },
    /// Serialize a junction-table read-diff-write sync, keyed by the
    /// parent entity row.
    JunctionSync {
        parent: EntityDiscriminants,
        parent_id: Uuid,
    },
    /// Serialize API key rotation (read → set_key → update).
    ApiKey(Uuid),
    /// Serialize read-modify-writes of one organization row: the billing
    /// event mirror, license key regeneration, and license check-ins.
    Organization(Uuid),
    /// Serialize creating an organization's tag groups and reordering any group's tags.
    TagGroups { organization_id: Uuid },
    /// Serialize an organization's cloud setup (site, system subnets, live topology, starter
    /// tags), so registration and a billing event landing together can't both create a site.
    /// Taken before `SiteSetup` and `TagGroups`, never after.
    CloudSetup { organization_id: Uuid },
    /// Serialize changes to who holds Owner in an organization (deleting, demoting or moving a
    /// user out), so two of them can't each count the other and leave no Owner. The owners and
    /// the targets are read under it. Taken before `JunctionSync`, never after.
    OrganizationOwners { organization_id: Uuid },
    /// Serialize filling in one site's system subnets and live topology, so the org's cloud
    /// setup and the site's Created event can't both create them.
    SiteSetup { site_id: Uuid },
    /// Serialize the once-per-version release announcement across containers
    /// starting at the same time. One server-wide key.
    ReleaseAnnouncement,
    /// Serialize creating this database's server instance id across containers
    /// starting at the same time. One server-wide key.
    ServerInstance,
    /// Serialize recording license check-ins from an organization's server
    /// instances, so two first check-ins from one instance can't both insert it.
    LicenseInstances { organization_id: Uuid },
    /// Serialize the email dispatch pass across containers, so one pass at a time sends the
    /// scheduled emails and each user gets at most one of them per pass. One server-wide key.
    EmailDispatch,
    /// Serialize post-scan link resolution passes on one site across server
    /// instances. Each instance already runs one pass per site at a time.
    LinkResolution { site_id: Uuid },
    /// Serialize matching a recorded subnet against the site's live subnets and writing it, so two
    /// daemons reporting one range together can't each insert a row (GH #906). Taken after
    /// `HostDedup` (discovery records subnets under it), never before.
    SubnetDedup { site_id: Uuid },
}

impl LockKey {
    /// Canonical string form; the sole input to key derivation and the
    /// total order used by [`session_lock_many`]. Changing an existing
    /// prefix breaks lock compatibility across a rolling deploy — don't.
    fn canonical(&self) -> String {
        match self {
            LockKey::Host(id) => format!("host:{id}"),
            LockKey::HostDedup { site_id } => format!("host-dedup:{site_id}"),
            LockKey::Service(id) => format!("service:{id}"),
            LockKey::ServiceDedup { host_id } => format!("service-dedup:{host_id}"),
            LockKey::DependencyMembers { site_id } => {
                format!("dependency-members:{site_id}")
            }
            LockKey::IpPositions { host_id } => format!("ip-positions:{host_id}"),
            LockKey::JunctionSync { parent, parent_id } => {
                let parent: &'static str = parent.into();
                format!("junction-sync:{parent}:{parent_id}")
            }
            LockKey::ApiKey(id) => format!("api-key:{id}"),
            LockKey::Organization(id) => format!("organization:{id}"),
            LockKey::TagGroups { organization_id } => format!("tag-groups:{organization_id}"),
            LockKey::CloudSetup { organization_id } => format!("cloud-setup:{organization_id}"),
            LockKey::OrganizationOwners { organization_id } => {
                format!("organization-owners:{organization_id}")
            }
            LockKey::SiteSetup { site_id } => format!("site-setup:{site_id}"),
            LockKey::ReleaseAnnouncement => "release-announcement".to_string(),
            LockKey::ServerInstance => "server-instance".to_string(),
            LockKey::EmailDispatch => "email-dispatch".to_string(),
            LockKey::LicenseInstances { organization_id } => {
                format!("license-instances:{organization_id}")
            }
            LockKey::LinkResolution { site_id } => format!("link-resolution:{site_id}"),
            LockKey::SubnetDedup { site_id } => format!("subnet-dedup:{site_id}"),
        }
    }

    fn to_pg_lock(self) -> PgAdvisoryLock {
        PgAdvisoryLock::new(self.canonical())
    }

    /// The 64-bit Postgres advisory-lock key (sqlx HKDF derivation).
    pub fn pg_key(self) -> i64 {
        match self.to_pg_lock().key() {
            PgAdvisoryLockKey::BigInt(key) => *key,
            // `PgAdvisoryLock::new` always produces the BigInt keyspace.
            other => unreachable!("PgAdvisoryLock::new produced non-BigInt key {other:?}"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LockError {
    #[error("timed out after {0:?} waiting for DB lock {1:?}")]
    Timeout(Duration, LockKey),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

/// The queues [`session_lock`] waiters in one process wait in, one per key, so a key's waiters
/// take turns in arrival order and only the one whose turn it is polls Postgres. Each storage
/// owns one. A key taken through two storages gets two queues, which stays correct because
/// Postgres decides who holds the lock; it only adds a poller.
#[derive(Default)]
pub struct LockQueues(std::sync::Mutex<HashMap<i64, Weak<tokio::sync::Mutex<()>>>>);

/// Past this many keys, a new queue first drops the ones nobody waits in.
const PRUNE_QUEUES_ABOVE: usize = 64;

impl LockQueues {
    /// The queue for `pg_key`. It lives while a waiter or holder keeps it.
    fn queue(&self, pg_key: i64) -> Arc<tokio::sync::Mutex<()>> {
        let mut queues = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(queue) = queues.get(&pg_key).and_then(Weak::upgrade) {
            return queue;
        }
        if queues.len() >= PRUNE_QUEUES_ABOVE {
            queues.retain(|_, queue| queue.strong_count() > 0);
        }
        let queue = Arc::new(tokio::sync::Mutex::new(()));
        queues.insert(pg_key, Arc::downgrade(&queue));
        queue
    }
}

/// Holds a transaction-scoped advisory lock in an open transaction on a
/// dedicated pool connection, and the key's turn in its [`LockQueues`].
///
/// Call [`release`](Self::release) on success paths; it commits. `Drop`
/// covers error/cancel paths: the dropped transaction rolls back when the
/// pool takes its connection back, which releases the lock. Fields drop in
/// order, so the turn passes on after the rollback has been started.
///
/// Work that can take minutes runs inside [`keep_alive_while`](Self::keep_alive_while), or
/// Postgres ends the idle transaction, and the lock with it.
pub struct SessionLockGuard {
    key: LockKey,
    /// `None` once released, or once [`keep_alive_while`](Self::keep_alive_while) found the
    /// connection gone.
    tx: Option<sqlx::Transaction<'static, Postgres>>,
    turn: Option<OwnedMutexGuard<()>>,
    held_since: tokio::time::Instant,
}

impl Drop for SessionLockGuard {
    /// Released or dropped, the hold ends here.
    fn drop(&mut self) {
        db_metrics::record_lock_hold(self.key.into(), self.held_since.elapsed().as_secs_f64());
    }
}

impl SessionLockGuard {
    /// Run `work` and keep the lock's connection in use until it ends, however long it takes.
    ///
    /// The token `work` is given is cancelled if the connection ends first. Another instance can
    /// take the lock from then on, so `work` stops where it safely can.
    pub async fn keep_alive_while<F: Future>(
        &mut self,
        work: impl FnOnce(CancellationToken) -> F,
    ) -> F::Output {
        let (lost, done) = (CancellationToken::new(), CancellationToken::new());
        let work = work(lost.clone());
        let (output, ()) = tokio::join!(
            async {
                let output = work.await;
                done.cancel();
                output
            },
            self.keep_alive(&done, &lost)
        );
        output
    }

    /// Query the lock's connection every [`KEEP_ALIVE_EVERY`] until `done`, or until a query fails,
    /// which cancels `lost`.
    async fn keep_alive(&mut self, done: &CancellationToken, lost: &CancellationToken) {
        while let Some(tx) = &mut self.tx
            && done
                .run_until_cancelled(tokio::time::sleep(KEEP_ALIVE_EVERY))
                .await
                .is_some()
        {
            let query = sqlx::query("SELECT 1").execute(&mut **tx);
            let kept = tokio::time::timeout(KEEP_ALIVE_TIMEOUT, query).await;
            if let Err(error) = kept.map_err(anyhow::Error::from).and_then(|r| Ok(r?)) {
                tracing::warn!(lock = ?self.key, %error, "A lock ended before its work did");
                self.tx = None;
                lost.cancel();
            }
        }
    }

    /// Release the lock and return the connection to the pool. The turn passes on after the
    /// commit, so the next waiter in this process finds the advisory lock free on its first try.
    /// A lock that already ended has nothing to release.
    pub async fn release(mut self) -> Result<(), LockError> {
        if let Some(tx) = self.tx.take() {
            tx.commit().await?;
        }
        self.turn.take();
        Ok(())
    }

    pub fn key(&self) -> LockKey {
        self.key
    }
}

/// Acquire an advisory lock held until the guard is released or dropped. The
/// caller first waits its turn in `queues`, then polls
/// `pg_try_advisory_xact_lock` until `timeout`, which counts from the call.
/// A zero timeout tries once. The returned guard holds one pool connection
/// for the duration of the critical section.
pub async fn session_lock(
    pool: &PgPool,
    queues: &LockQueues,
    key: LockKey,
    timeout: Duration,
) -> Result<SessionLockGuard, LockError> {
    let started = tokio::time::Instant::now();
    let acquire_before = db_metrics::request_acquire_secs();
    let mut tries = 0;
    let result = wait_for_lock(pool, queues, key, timeout, started, &mut tries).await;
    // The tries' own pool acquires already count as `acquire` in the request's breakdown.
    let acquire_during = match (acquire_before, db_metrics::request_acquire_secs()) {
        (Some(before), Some(after)) => after - before,
        _ => 0.0,
    };
    record_lock_wait(key, started.elapsed(), acquire_during);
    if tries > 0 {
        db_metrics::record_lock_polls(key.into(), tries);
    }
    result
}

/// Wait for `key`'s turn in `queues`, then poll Postgres for it until the deadline, counting
/// the polls in `tries`.
async fn wait_for_lock(
    pool: &PgPool,
    queues: &LockQueues,
    key: LockKey,
    timeout: Duration,
    started: tokio::time::Instant,
    tries: &mut u64,
) -> Result<SessionLockGuard, LockError> {
    let pg_key = key.pg_key();
    let deadline = started + timeout;
    let queue = queues.queue(pg_key);
    let turn = if timeout.is_zero() {
        queue.try_lock_owned().ok()
    } else {
        tokio::time::timeout_at(deadline, queue.lock_owned())
            .await
            .ok()
    };
    let Some(turn) = turn else {
        return Err(LockError::Timeout(timeout, key));
    };
    loop {
        *tries += 1;
        let mut tx = super::transaction::begin(pool).await?;
        let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1)")
            .bind(pg_key)
            .fetch_one(&mut *tx)
            .await?;
        if acquired {
            return Ok(SessionLockGuard {
                key,
                tx: Some(tx),
                turn: Some(turn),
                held_since: tokio::time::Instant::now(),
            });
        }
        // Not acquired, so another instance holds it, or a holder here dropped its guard and
        // the rollback hasn't landed yet. The connection goes straight back to the pool.
        tx.rollback().await?;
        if tokio::time::Instant::now() + RETRY_INTERVAL > deadline {
            return Err(LockError::Timeout(timeout, key));
        }
        tokio::time::sleep(RETRY_INTERVAL).await;
    }
}

fn record_lock_wait(key: LockKey, waited: Duration, acquire_secs: f64) {
    db_metrics::record_lock_wait(key.into(), waited.as_secs_f64(), acquire_secs);
}

/// Acquire several session locks in the process-wide canonical order
/// (sorted by [`LockKey::canonical`]), so concurrent multi-lock sites can
/// never deadlock/livelock each other. Always use this — never nest
/// individual [`session_lock`] calls.
pub async fn session_lock_many(
    pool: &PgPool,
    queues: &LockQueues,
    keys: &[LockKey],
    timeout: Duration,
) -> Result<Vec<SessionLockGuard>, LockError> {
    let mut sorted = keys.to_vec();
    sorted.sort_by_key(|k| k.canonical());
    let mut guards = Vec::with_capacity(sorted.len());
    for key in sorted {
        // On failure, already-acquired guards drop and release.
        guards.push(session_lock(pool, queues, key, timeout).await?);
    }
    Ok(guards)
}

/// Release a batch of guards on the success path.
pub async fn release_all(guards: Vec<SessionLockGuard>) -> Result<(), LockError> {
    for guard in guards {
        guard.release().await?;
    }
    Ok(())
}

/// Acquire a transaction-scoped advisory lock (`pg_advisory_xact_lock`) —
/// auto-released at commit/rollback. Blocks server-side up to `timeout`
/// (bounded via `SET LOCAL lock_timeout`, restored right after so later
/// row-lock waits in the transaction keep their configured behavior).
pub async fn xact_lock(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    key: LockKey,
    timeout: Duration,
) -> Result<(), LockError> {
    let millis = timeout.as_millis().max(1);
    // `SET LOCAL` doesn't support bind parameters; the value is a plain
    // integer derived from a Duration, not user input.
    sqlx::query(&format!("SET LOCAL lock_timeout = '{millis}ms'"))
        .execute(&mut **tx)
        .await?;
    // Postgres blocks inside this statement, so the wait also counts as query time.
    let started = tokio::time::Instant::now();
    let result = sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(key.pg_key())
        .execute(&mut **tx)
        .await;
    // No pool acquire inside: the wait runs on the transaction's own connection.
    record_lock_wait(key, started.elapsed(), 0.0);
    match result {
        Ok(_) => {
            sqlx::query("SET LOCAL lock_timeout = DEFAULT")
                .execute(&mut **tx)
                .await?;
            Ok(())
        }
        Err(e) => {
            // SQLSTATE 55P03: lock_not_available (lock_timeout elapsed).
            let is_lock_timeout = e
                .as_database_error()
                .and_then(|db| db.code())
                .is_some_and(|code| code == "55P03");
            if is_lock_timeout {
                Err(LockError::Timeout(timeout, key))
            } else {
                Err(LockError::Db(e))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{setup_pooled_test_db, setup_test_db};

    fn uuid_a() -> Uuid {
        Uuid::parse_str("11111111-2222-3333-4444-555555555555").unwrap()
    }

    /// Lock keys must be stable across releases: a rolling deploy has old
    /// and new instances contending on the same entities. Fails if the
    /// canonical string format or sqlx's HKDF derivation ever changes —
    /// either would silently break cross-version mutual exclusion.
    #[test]
    fn test_pg_key_stable_across_releases() {
        assert_eq!(LockKey::Host(uuid_a()).pg_key(), -3647068583662342453);
    }

    /// Distinct variants over the same UUID must produce distinct keys —
    /// otherwise unrelated operations on one entity would falsely contend.
    #[test]
    fn test_distinct_variants_distinct_keys() {
        let keys = [
            LockKey::Host(uuid_a()).pg_key(),
            LockKey::HostDedup { site_id: uuid_a() }.pg_key(),
            LockKey::Service(uuid_a()).pg_key(),
            LockKey::ServiceDedup { host_id: uuid_a() }.pg_key(),
            LockKey::DependencyMembers { site_id: uuid_a() }.pg_key(),
            LockKey::IpPositions { host_id: uuid_a() }.pg_key(),
            LockKey::JunctionSync {
                parent: EntityDiscriminants::Host,
                parent_id: uuid_a(),
            }
            .pg_key(),
            LockKey::ApiKey(uuid_a()).pg_key(),
            LockKey::Organization(uuid_a()).pg_key(),
            LockKey::TagGroups {
                organization_id: uuid_a(),
            }
            .pg_key(),
            LockKey::CloudSetup {
                organization_id: uuid_a(),
            }
            .pg_key(),
            LockKey::OrganizationOwners {
                organization_id: uuid_a(),
            }
            .pg_key(),
            LockKey::SiteSetup { site_id: uuid_a() }.pg_key(),
            LockKey::LinkResolution { site_id: uuid_a() }.pg_key(),
            LockKey::SubnetDedup { site_id: uuid_a() }.pg_key(),
        ];
        let unique: std::collections::HashSet<i64> = keys.iter().copied().collect();
        assert_eq!(unique.len(), keys.len(), "lock key collision: {keys:?}");
    }

    #[tokio::test]
    async fn test_session_lock_mutual_exclusion_and_release() {
        let (pool, _url, _container) = setup_test_db().await;
        let queues = LockQueues::default();
        let key = LockKey::Host(Uuid::new_v4());
        let other_key = LockKey::Host(Uuid::new_v4());

        let guard = session_lock(&pool, &queues, key, DEFAULT_LOCK_TIMEOUT)
            .await
            .unwrap();

        // Same key: times out while held.
        let contended = session_lock(&pool, &queues, key, Duration::from_millis(200)).await;
        assert!(matches!(contended, Err(LockError::Timeout(_, _))));

        // Different key: acquires immediately.
        let other = session_lock(&pool, &queues, other_key, Duration::from_millis(200))
            .await
            .unwrap();
        other.release().await.unwrap();

        // After release: acquires.
        guard.release().await.unwrap();
        let reacquired = session_lock(&pool, &queues, key, Duration::from_millis(500))
            .await
            .unwrap();
        reacquired.release().await.unwrap();
    }

    #[tokio::test]
    async fn test_session_guard_drop_releases() {
        let (pool, _url, _container) = setup_test_db().await;
        let queues = LockQueues::default();
        let key = LockKey::Service(Uuid::new_v4());

        let guard = session_lock(&pool, &queues, key, DEFAULT_LOCK_TIMEOUT)
            .await
            .unwrap();
        drop(guard);

        // The rollback lands when the pool takes the connection back; poll until it does.
        let reacquired = session_lock(&pool, &queues, key, Duration::from_secs(5))
            .await
            .expect("lock should be released after guard drop");
        reacquired.release().await.unwrap();
    }

    #[tokio::test]
    async fn test_xact_lock_auto_release_on_commit_and_rollback() {
        let (pool, _url, _container) = setup_test_db().await;
        let key = LockKey::IpPositions {
            host_id: Uuid::new_v4(),
        };

        // Held by tx1 → tx2 times out.
        let mut tx1 = pool.begin().await.unwrap();
        xact_lock(&mut tx1, key, DEFAULT_LOCK_TIMEOUT)
            .await
            .unwrap();
        let mut tx2 = pool.begin().await.unwrap();
        let contended = xact_lock(&mut tx2, key, Duration::from_millis(200)).await;
        assert!(matches!(contended, Err(LockError::Timeout(_, _))));
        drop(tx2); // aborted by the 55P03 error; discard

        // Commit tx1 → acquirable again.
        tx1.commit().await.unwrap();
        let mut tx3 = pool.begin().await.unwrap();
        xact_lock(&mut tx3, key, Duration::from_millis(500))
            .await
            .unwrap();

        // Rollback (via drop) also releases.
        drop(tx3);
        let mut tx4 = pool.begin().await.unwrap();
        xact_lock(&mut tx4, key, Duration::from_millis(500))
            .await
            .unwrap();
        tx4.rollback().await.unwrap();
    }

    /// Sorted acquisition in session_lock_many must prevent the classic
    /// AB/BA deadlock (with try-polling it would present as livelock until
    /// timeout). Two tasks repeatedly grab the same pair passed in opposite
    /// orders; every round must complete well within the timeout.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_session_lock_many_ordering_prevents_deadlock() {
        let (pool, _url, _container) = setup_test_db().await;
        let a = LockKey::Host(uuid_a());
        let b = LockKey::HostDedup { site_id: uuid_a() };

        let spawn_looper = |pool: PgPool, queues: Arc<LockQueues>, keys: [LockKey; 2]| {
            tokio::spawn(async move {
                for _ in 0..20 {
                    let guards = session_lock_many(&pool, &queues, &keys, Duration::from_secs(10))
                        .await
                        .expect("ordered acquisition must not deadlock");
                    release_all(guards).await.unwrap();
                }
            })
        };

        // Both in one process, then as two instances.
        let shared = Arc::new(LockQueues::default());
        for (first, second) in [(shared.clone(), shared), (Arc::default(), Arc::default())] {
            let t1 = spawn_looper(pool.clone(), first, [a, b]);
            let t2 = spawn_looper(pool.clone(), second, [b, a]);
            t1.await.unwrap();
            t2.await.unwrap();
        }
    }

    /// Behind a transaction-mode pooler (prod's Neon endpoint), a released lock must be free.
    /// A session-level lock taken on one backend and unlocked from another stays held until the
    /// pooler recycles the first, which is how registration's `TagGroups` lock outlived its
    /// guard and timed out the billing run's cloud setup on 2026-10-19.
    #[tokio::test]
    async fn test_released_lock_is_free_behind_transaction_pooler() {
        let (direct, pooled, _db) = setup_pooled_test_db(4).await;
        // Two instances, one per pool.
        let (pooled_queues, direct_queues) = (LockQueues::default(), LockQueues::default());

        for _ in 0..10 {
            let key = LockKey::TagGroups {
                organization_id: Uuid::new_v4(),
            };
            let guard = session_lock(&pooled, &pooled_queues, key, DEFAULT_LOCK_TIMEOUT)
                .await
                .unwrap();
            guard.release().await.unwrap();

            let reacquired = session_lock(&direct, &direct_queues, key, Duration::from_secs(2))
                .await
                .expect("a released lock must be free on every backend");
            reacquired.release().await.unwrap();
        }
    }

    /// Work longer than the server's idle-in-transaction limit keeps its lock, straight to
    /// Postgres and through the pooler. Production's hourly email pass outlived Neon's 5 minutes
    /// and lost its lock with the pass still running on 2026-12-24.
    #[tokio::test]
    async fn a_lock_outlives_the_idle_limit_while_its_work_runs() {
        let (direct, pooled, _db) = setup_pooled_test_db(4).await;
        for pool in [&direct, &pooled] {
            let key = LockKey::EmailDispatch;
            let mut guard = session_lock(pool, &LockQueues::default(), key, DEFAULT_LOCK_TIMEOUT)
                .await
                .unwrap();
            sqlx::query("SET LOCAL idle_in_transaction_session_timeout = '1s'")
                .execute(&mut **guard.tx.as_mut().unwrap())
                .await
                .unwrap();

            let lost = guard
                .keep_alive_while(|lost| async move {
                    tokio::time::sleep(Duration::from_millis(2500)).await;
                    lost.is_cancelled()
                })
                .await;
            assert!(!lost);
            // Another instance, with its own queues.
            let other = LockQueues::default();
            let contended = session_lock(&direct, &other, key, Duration::ZERO).await;
            assert!(matches!(contended, Err(LockError::Timeout(..))));
            guard.release().await.unwrap();
            session_lock(&direct, &other, key, Duration::from_secs(2))
                .await
                .expect("released after the work")
                .release()
                .await
                .unwrap();
        }
    }

    /// The whole point: exclusion must hold across separate pools (i.e.
    /// separate backend instances), not just within one process.
    #[tokio::test]
    async fn test_exclusion_across_pools() {
        let (pool_a, url, _container) = setup_test_db().await;
        let pool_b = PgPool::connect(&url).await.unwrap();
        // Separate queues, as separate instances have, so Postgres alone excludes.
        let (queues_a, queues_b) = (LockQueues::default(), LockQueues::default());
        let key = LockKey::HostDedup {
            site_id: Uuid::new_v4(),
        };

        let guard = session_lock(&pool_a, &queues_a, key, DEFAULT_LOCK_TIMEOUT)
            .await
            .unwrap();
        let contended = session_lock(&pool_b, &queues_b, key, Duration::from_millis(200)).await;
        assert!(
            matches!(contended, Err(LockError::Timeout(_, _))),
            "lock held via pool A must exclude pool B"
        );

        // And a session lock must block an xact lock on the same key from
        // the other pool (shared keyspace).
        let mut tx = pool_b.begin().await.unwrap();
        let xact_contended = xact_lock(&mut tx, key, Duration::from_millis(200)).await;
        assert!(matches!(xact_contended, Err(LockError::Timeout(_, _))));
        drop(tx);

        guard.release().await.unwrap();
        let from_b = session_lock(&pool_b, &queues_b, key, Duration::from_millis(500))
            .await
            .unwrap();
        from_b.release().await.unwrap();
    }

    /// Waiters on a held key in one process get it in the order they asked.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn waiters_acquire_in_arrival_order() {
        let (pool, _url, _container) = setup_test_db().await;
        let queues = Arc::new(LockQueues::default());
        let key = LockKey::HostDedup {
            site_id: Uuid::new_v4(),
        };
        let holder = session_lock(&pool, &queues, key, DEFAULT_LOCK_TIMEOUT)
            .await
            .unwrap();

        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut waiters = Vec::new();
        for n in 0..5 {
            let (pool, queues, order) = (pool.clone(), queues.clone(), order.clone());
            waiters.push(tokio::spawn(async move {
                let guard = session_lock(&pool, &queues, key, DEFAULT_LOCK_TIMEOUT)
                    .await
                    .unwrap();
                order.lock().unwrap().push(n);
                guard.release().await.unwrap();
            }));
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        holder.release().await.unwrap();
        for w in waiters {
            w.await.unwrap();
        }
        assert_eq!(*order.lock().unwrap(), vec![0, 1, 2, 3, 4]);
    }

    /// Twenty waiters on a key held for a second cost about what one poller does. Before the
    /// queue, each polled with its own connection every 50 ms: about 1,200 statements.
    #[tokio::test]
    async fn only_one_waiter_per_key_polls() {
        use crate::server::metrics::db::{DbTimingLayer, measure};
        use tracing_subscriber::{Layer, layer::SubscriberExt, registry};

        // Current-thread runtime: every waiter runs on this thread, under this dispatcher.
        let subscriber = registry().with(DbTimingLayer.with_filter(DbTimingLayer::filter()));
        let _tracing = tracing::subscriber::set_default(subscriber);
        let (pool, _url, _container) = setup_test_db().await;
        tracing::callsite::rebuild_interest_cache();
        let queues = Arc::new(LockQueues::default());
        let key = LockKey::HostDedup {
            site_id: Uuid::new_v4(),
        };
        let holder = session_lock(&pool, &queues, key, DEFAULT_LOCK_TIMEOUT)
            .await
            .unwrap();

        let waiters: Vec<_> = (0..20)
            .map(|_| {
                let (pool, queues) = (pool.clone(), queues.clone());
                tokio::spawn(async move {
                    let (guard, totals) =
                        measure(session_lock(&pool, &queues, key, DEFAULT_LOCK_TIMEOUT)).await;
                    guard.unwrap().release().await.unwrap();
                    totals.queries
                })
            })
            .collect();
        tokio::time::sleep(Duration::from_secs(1)).await;
        holder.release().await.unwrap();
        let mut statements = 0;
        for w in waiters {
            statements += w.await.unwrap();
        }
        assert!(
            statements < 300,
            "20 waiters ran {statements} statements while the key was held"
        );
    }

    /// A waiter that gives up in the queue doesn't hold up the ones behind it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_waiter_cancelled_in_the_queue_frees_its_place() {
        let (pool, _url, _container) = setup_test_db().await;
        let queues = Arc::new(LockQueues::default());
        let key = LockKey::HostDedup {
            site_id: Uuid::new_v4(),
        };
        let holder = session_lock(&pool, &queues, key, DEFAULT_LOCK_TIMEOUT)
            .await
            .unwrap();
        let spawn_waiter = || {
            let (pool, queues) = (pool.clone(), queues.clone());
            tokio::spawn(async move {
                session_lock(&pool, &queues, key, DEFAULT_LOCK_TIMEOUT)
                    .await
                    .unwrap()
                    .release()
                    .await
                    .unwrap();
            })
        };
        let first = spawn_waiter();
        tokio::time::sleep(Duration::from_millis(20)).await;
        let second = spawn_waiter();
        tokio::time::sleep(Duration::from_millis(20)).await;
        first.abort();
        holder.release().await.unwrap();

        tokio::time::timeout(Duration::from_secs(1), second)
            .await
            .expect("the waiter behind a cancelled one gets the lock")
            .unwrap();
    }

    /// The timeout counts from the call, time spent queued included.
    #[tokio::test]
    async fn a_timeout_counts_time_spent_queued() {
        let (pool, _url, _container) = setup_test_db().await;
        let queues = LockQueues::default();
        let key = LockKey::HostDedup {
            site_id: Uuid::new_v4(),
        };
        let holder = session_lock(&pool, &queues, key, DEFAULT_LOCK_TIMEOUT)
            .await
            .unwrap();
        let started = std::time::Instant::now();
        let waited = session_lock(&pool, &queues, key, Duration::from_millis(200)).await;
        assert!(matches!(waited, Err(LockError::Timeout(_, _))));
        assert!(
            started.elapsed() < Duration::from_millis(400),
            "timed out after {:?}",
            started.elapsed()
        );
        holder.release().await.unwrap();
    }

    /// A zero timeout tries once: a held key fails at once, and a free one is taken. The email
    /// dispatch pass skips a round this way while another container runs one.
    #[tokio::test]
    async fn a_zero_timeout_tries_once() {
        let (pool, _url, _container) = setup_test_db().await;
        let key = LockKey::EmailDispatch;
        let (here, elsewhere) = (LockQueues::default(), LockQueues::default());

        let free = session_lock(&pool, &here, key, Duration::ZERO)
            .await
            .expect("a free key is taken");

        // Held in this process, then by another instance.
        for queues in [&here, &elsewhere] {
            let started = std::time::Instant::now();
            let held = session_lock(&pool, queues, key, Duration::ZERO).await;
            assert!(matches!(held, Err(LockError::Timeout(_, _))));
            assert!(started.elapsed() < Duration::from_millis(100));
        }
        free.release().await.unwrap();
    }

    /// A wait whose tries queue for pool connections counts that queueing once, as `acquire`, so
    /// a request's phases add up to no more than its time. Before, `lock_wait` held the whole
    /// wait, acquires included, and `acquire` held them again.
    #[tokio::test]
    async fn a_lock_wait_does_not_count_its_pool_acquires_twice() {
        use crate::server::metrics::db::{DbTimingLayer, measure};
        use tracing_subscriber::{Layer, layer::SubscriberExt, registry};

        let subscriber = registry().with(DbTimingLayer.with_filter(DbTimingLayer::filter()));
        let _tracing = tracing::subscriber::set_default(subscriber);
        let (_pool, url, _container) = setup_test_db().await;
        tracing::callsite::rebuild_interest_cache();
        // Two connections: the holder's, and one the waiter has to queue for.
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .acquire_time_level("trace".parse().unwrap())
            .connect(&url)
            .await
            .unwrap();
        let key = LockKey::HostDedup {
            site_id: Uuid::new_v4(),
        };
        // Another instance holds the lock, so the waiter polls.
        let holder = session_lock(&pool, &LockQueues::default(), key, DEFAULT_LOCK_TIMEOUT)
            .await
            .unwrap();
        let busy = pool.begin().await.unwrap();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            drop(busy);
            tokio::time::sleep(Duration::from_millis(200)).await;
            holder.release().await.unwrap();
        });

        let started = std::time::Instant::now();
        let (guard, totals) = measure(session_lock(
            &pool,
            &LockQueues::default(),
            key,
            DEFAULT_LOCK_TIMEOUT,
        ))
        .await;
        let wall = started.elapsed().as_secs_f64();
        guard.unwrap().release().await.unwrap();

        assert!(
            totals.acquire_secs > 0.2,
            "the first try waited {:.3} s for a connection",
            totals.acquire_secs
        );
        assert!(
            totals.lock_wait_secs + totals.acquire_secs <= wall + 0.01,
            "lock_wait {:.3} s + acquire {:.3} s exceed the {wall:.3} s waited",
            totals.lock_wait_secs,
            totals.acquire_secs
        );
    }
}
