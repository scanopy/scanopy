//! Database time, per request and per pool acquire.
//!
//! sqlx emits a tracing event for every statement it runs (`sqlx::query`, with `elapsed_secs`)
//! and, once `acquire_time_level` is set on the pool, for every connection it hands out
//! (`sqlx::pool::acquire`, with `aquired_after_secs`, sqlx's spelling). [`DbTimingLayer`] reads
//! those two fields and adds them to the request running on the current task, so the
//! request-logging middleware can record where a slow request's time went.
//!
//! Requests taking [`SLOW_REQUEST_SECONDS`] or more are counted by route, and only those, so
//! the series count follows the few routes with slow requests rather than every route:
//!
//! - `http_slow_requests_total{path}`
//! - `http_slow_request_milliseconds_total{path, phase}`: `acquire` (waiting for a pool
//!   connection), `query` (statements running, including Postgres row-lock waits), `lock_wait`
//!   (waiting for an advisory lock in `shared/storage/lock.rs`, less the pool acquires its tries
//!   made, which count as `acquire`) and `other` (the rest: CPU,
//!   outbound calls, waiting to be polled)
//! - `http_slow_request_queries_total{path}`: statements run
//!
//! Each divided by `http_slow_requests_total` is the average per slow request.
//! `scanopy_db_pool_acquire_seconds{scope}` times every acquire, `request` inside a request and
//! `other` outside one (jobs, event subscribers, SSE streams, the session store). Work a handler
//! hands to `tokio::spawn` runs on another task and counts as `other`.
//!
//! The field names are sqlx 0.8's. A sqlx upgrade that renames them leaves these metrics at
//! zero, so check `logger.rs` and `pool/inner.rs` in sqlx-core when bumping it.

use std::cell::Cell;
use std::future::Future;
use std::time::Duration;

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::{Context, Layer};

const QUERY_TARGET: &str = "sqlx::query";
const QUERY_ELAPSED_FIELD: &str = "elapsed_secs";
const ACQUIRE_TARGET: &str = "sqlx::pool::acquire";
const ACQUIRE_ELAPSED_FIELD: &str = "aquired_after_secs";

/// A request this long or longer gets its time broken down by phase.
pub const SLOW_REQUEST_SECONDS: f64 = 1.0;

/// Database time accumulated by the request running on this task.
#[derive(Default)]
struct RequestDbTime {
    acquire_secs: Cell<f64>,
    query_secs: Cell<f64>,
    lock_wait_secs: Cell<f64>,
    queries: Cell<u64>,
}

tokio::task_local! {
    static REQUEST_DB_TIME: RequestDbTime;
}

/// What one request spent on the database.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct DbTotals {
    pub acquire_secs: f64,
    pub query_secs: f64,
    pub lock_wait_secs: f64,
    pub queries: u64,
}

/// Run `request` with database time attributed to it, and return that time with its output.
pub async fn measure<F: Future>(request: F) -> (F::Output, DbTotals) {
    REQUEST_DB_TIME
        .scope(RequestDbTime::default(), async {
            let output = request.await;
            let totals = REQUEST_DB_TIME.with(|t| DbTotals {
                acquire_secs: t.acquire_secs.get(),
                query_secs: t.query_secs.get(),
                lock_wait_secs: t.lock_wait_secs.get(),
                queries: t.queries.get(),
            });
            (output, totals)
        })
        .await
}

/// Add to the current request's totals. Returns false outside a request.
fn add_to_request(update: impl FnOnce(&RequestDbTime)) -> bool {
    REQUEST_DB_TIME.try_with(update).is_ok()
}

fn scope_label(in_request: bool) -> &'static str {
    if in_request { "request" } else { "other" }
}

tokio::task_local! {
    /// Set while a post-scan link resolution pass runs, so its lock waits are told apart from
    /// the discovery writes and API creates that take the same locks.
    static IN_LINK_RESOLUTION: ();
}

/// Run `pass` with its advisory-lock waits labelled `caller="link_resolution"`.
pub async fn attribute_to_link_resolution<F: Future>(pass: F) -> F::Output {
    IN_LINK_RESOLUTION.scope((), pass).await
}

/// Pool-acquire time the request on this task has spent so far, or `None` outside a request.
/// A lock wait that acquires connections reads it before and after, so its own acquires count
/// once, as `acquire`, and not again as `lock_wait`.
pub fn request_acquire_secs() -> Option<f64> {
    REQUEST_DB_TIME.try_with(|t| t.acquire_secs.get()).ok()
}

/// `link_resolution` inside [`attribute_to_link_resolution`], otherwise the pool-acquire scope.
fn lock_caller(in_request: bool) -> &'static str {
    if IN_LINK_RESOLUTION.try_with(|_| ()).is_ok() {
        "link_resolution"
    } else {
        scope_label(in_request)
    }
}

/// Record a wait of `secs` for the advisory lock `lock` (a `LockKey` variant name), of which
/// `acquire_secs` went to pool acquires already counted as `acquire`. The histogram takes the
/// whole wait; the request's `lock_wait` phase takes the rest.
pub fn record_lock_wait(lock: &'static str, secs: f64, acquire_secs: f64) {
    let in_request = add_to_request(|t| {
        t.lock_wait_secs
            .set(t.lock_wait_secs.get() + (secs - acquire_secs).max(0.0))
    });
    crate::server::metrics::histogram(
        "scanopy_lock_wait_seconds",
        &[("lock", &lock), ("caller", &lock_caller(in_request))],
    )
    .record(secs);
}

/// Record how many times a wait for `lock` asked Postgres for it. Each try takes a pool
/// connection for three statements.
pub fn record_lock_polls(lock: &'static str, tries: u64) {
    let in_request = REQUEST_DB_TIME.try_with(|_| ()).is_ok();
    crate::server::metrics::counter(
        "scanopy_lock_polls_total",
        &[("lock", &lock), ("caller", &lock_caller(in_request))],
    )
    .increment(tries);
}

/// Record how long `lock` was held.
pub fn record_lock_hold(lock: &'static str, secs: f64) {
    crate::server::metrics::histogram("scanopy_lock_hold_seconds", &[("lock", &lock)]).record(secs);
}

/// Break down a slow request's time by phase under its route. Faster requests record nothing.
pub fn record_request(path: &dyn super::MetricLabel, duration: Duration, totals: DbTotals) {
    let total_secs = duration.as_secs_f64();
    if total_secs < SLOW_REQUEST_SECONDS {
        return;
    }
    // `xact_lock` waits inside a statement, so its wait is in both `query` and `lock_wait`;
    // `other` floors at zero rather than going negative.
    let db_secs = totals.acquire_secs + totals.query_secs + totals.lock_wait_secs;
    let millis = |secs: f64| (secs * 1000.0).round() as u64;

    crate::server::metrics::counter("http_slow_requests_total", &[("path", path)]).increment(1);
    for (phase, secs) in [
        ("acquire", totals.acquire_secs),
        ("query", totals.query_secs),
        ("lock_wait", totals.lock_wait_secs),
        ("other", (total_secs - db_secs).max(0.0)),
    ] {
        crate::server::metrics::counter(
            "http_slow_request_milliseconds_total",
            &[("path", path), ("phase", &phase)],
        )
        .increment(millis(secs));
    }
    crate::server::metrics::counter("http_slow_request_queries_total", &[("path", path)])
        .increment(totals.queries);
}

/// Reads one `f64` field from an event.
struct SecondsField {
    name: &'static str,
    value: Option<f64>,
}

impl Visit for SecondsField {
    fn record_f64(&mut self, field: &Field, value: f64) {
        if field.name() == self.name {
            self.value = Some(value);
        }
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn std::fmt::Debug) {}
}

fn seconds_field(event: &Event<'_>, name: &'static str) -> Option<f64> {
    let mut visitor = SecondsField { name, value: None };
    event.record(&mut visitor);
    visitor.value
}

/// Turns sqlx's statement and acquire events into database-time metrics. Install it with
/// [`DbTimingLayer::filter`], which enables only the two sqlx targets it reads.
pub struct DbTimingLayer;

impl DbTimingLayer {
    pub fn filter() -> Targets {
        Targets::new()
            .with_target(QUERY_TARGET, Level::DEBUG)
            .with_target(ACQUIRE_TARGET, Level::TRACE)
    }
}

impl<S: Subscriber> Layer<S> for DbTimingLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        match event.metadata().target() {
            QUERY_TARGET => {
                if let Some(secs) = seconds_field(event, QUERY_ELAPSED_FIELD) {
                    add_to_request(|t| {
                        t.query_secs.set(t.query_secs.get() + secs);
                        t.queries.set(t.queries.get() + 1);
                    });
                }
            }
            ACQUIRE_TARGET => {
                if let Some(secs) = seconds_field(event, ACQUIRE_ELAPSED_FIELD) {
                    let in_request =
                        add_to_request(|t| t.acquire_secs.set(t.acquire_secs.get() + secs));
                    crate::server::metrics::histogram(
                        "scanopy_db_pool_acquire_seconds",
                        &[("scope", &scope_label(in_request))],
                    )
                    .record(secs);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::layer::SubscriberExt;

    /// Emits events shaped like sqlx 0.8's (same targets, field names and types).
    fn sqlx_query(secs: f64) {
        tracing::event!(
            target: "sqlx::query",
            Level::DEBUG,
            summary = "select …",
            elapsed_secs = secs,
        );
    }

    fn sqlx_acquire(secs: f64) {
        tracing::event!(
            target: "sqlx::pool::acquire",
            Level::TRACE,
            aquired_after_secs = secs,
            "acquired connection"
        );
    }

    #[tokio::test]
    async fn request_gets_its_own_db_time_and_other_tasks_count_as_other() {
        let recorder = crate::server::metrics::dependency::tests::TestRecorder::new();
        let _metrics = recorder.install();
        let subscriber =
            tracing_subscriber::registry().with(DbTimingLayer.with_filter(DbTimingLayer::filter()));
        let _tracing = tracing::subscriber::set_default(subscriber);

        let ((), totals) = measure(async {
            sqlx_acquire(0.5);
            sqlx_query(0.25);
            sqlx_query(0.125);
            record_lock_wait("host_dedup", 1.0, 0.0);
        })
        .await;
        // Outside any request: a background job, and a resolution pass.
        sqlx_acquire(2.0);
        sqlx_query(4.0);
        record_lock_wait("host_dedup", 8.0, 0.0);
        attribute_to_link_resolution(async { record_lock_wait("host_dedup", 16.0, 0.0) }).await;

        assert_eq!(
            totals,
            DbTotals {
                acquire_secs: 0.5,
                query_secs: 0.375,
                lock_wait_secs: 1.0,
                queries: 2,
            }
        );
        let rendered = recorder.render();
        assert!(
            rendered.contains(r#"scanopy_db_pool_acquire_seconds_sum{scope="request"} 0.5"#),
            "{rendered}"
        );
        assert!(
            rendered.contains(r#"scanopy_db_pool_acquire_seconds_sum{scope="other"} 2"#),
            "{rendered}"
        );
        for (caller, secs) in [("request", 1), ("other", 8), ("link_resolution", 16)] {
            let line = format!(
                r#"scanopy_lock_wait_seconds_sum{{lock="host_dedup",caller="{caller}"}} {secs}"#
            );
            assert!(rendered.contains(&line), "missing {line}:\n{rendered}");
        }
    }

    /// A route label built from test text.
    struct Route(String);

    impl crate::server::metrics::MetricLabel for Route {
        fn label_value(&self) -> std::borrow::Cow<'static, str> {
            std::borrow::Cow::Owned(self.0.clone())
        }
    }

    /// Fast requests on many routes add no series; a slow one gets its time split by phase.
    #[test]
    fn only_slow_requests_add_series() {
        let recorder = crate::server::metrics::dependency::tests::TestRecorder::new();
        let _metrics = recorder.install();
        let busy = DbTotals {
            acquire_secs: 0.05,
            query_secs: 0.2,
            lock_wait_secs: 0.0,
            queries: 9,
        };
        for route in 0..50 {
            record_request(
                &Route(format!("/api/fast/{route}")),
                Duration::from_millis(400),
                busy,
            );
        }
        record_request(
            &"/api/daemons/{id}/request-work",
            Duration::from_millis(3000),
            DbTotals {
                acquire_secs: 2.0,
                query_secs: 0.5,
                lock_wait_secs: 0.0,
                queries: 15,
            },
        );

        let rendered = recorder.render();
        assert!(!rendered.contains("/api/fast/"), "{rendered}");
        let slow = r#"path="/api/daemons/{id}/request-work""#;
        for line in [
            format!("http_slow_requests_total{{{slow}}} 1"),
            format!(r#"http_slow_request_milliseconds_total{{{slow},phase="acquire"}} 2000"#),
            format!(r#"http_slow_request_milliseconds_total{{{slow},phase="query"}} 500"#),
            format!(r#"http_slow_request_milliseconds_total{{{slow},phase="other"}} 500"#),
            format!("http_slow_request_queries_total{{{slow}}} 15"),
        ] {
            assert!(rendered.contains(&line), "missing {line}:\n{rendered}");
        }
    }
}
