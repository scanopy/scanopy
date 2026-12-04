//! Starting a transaction that a dropped caller cannot leave open.
//!
//! sqlx 0.8's `begin` counts a transaction only once Postgres answers `BEGIN`. A future dropped
//! between sending `BEGIN` and reading the answer queues no rollback, so the connection goes back
//! to the pool inside a transaction sqlx does not know about. The next caller's autocommit
//! statements then run in it, invisible to every other connection, until some later commit on that
//! connection lands them or a rollback discards them. A request the daemon gave up on is such a
//! drop: under a scan burst, a host insert went into one of these transactions and the insert of
//! its addresses, on another connection, failed `ip_addresses_host_id_fkey`.

use sqlx::{PgPool, Postgres, Transaction};

/// [`PgPool::begin`] whose `BEGIN` finishes even if the caller is dropped, so a dropped caller's
/// transaction is always rolled back. The pool acquire stays in the caller's task, where the
/// request's DB timing counts it.
pub async fn begin(pool: &PgPool) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let conn = pool.acquire().await?;
    tokio::spawn(Transaction::begin(conn, None))
        .await
        .map_err(|e| sqlx::Error::Io(std::io::Error::other(e)))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::setup_test_db;

    /// Poll `fut` until it finishes or has returned `Pending` `budget` times, then drop it.
    async fn run_for_polls<F: std::future::Future>(fut: F, budget: usize) -> bool {
        let mut fut = std::pin::pin!(fut);
        let mut pending = 0;
        std::future::poll_fn(|cx| match fut.as_mut().poll(cx) {
            std::task::Poll::Ready(_) => std::task::Poll::Ready(true),
            std::task::Poll::Pending => {
                pending += 1;
                if pending < budget {
                    std::task::Poll::Pending
                } else {
                    std::task::Poll::Ready(false)
                }
            }
        })
        .await
    }

    /// Whether a row inserted on `pool`'s one connection is at once visible on `other`.
    async fn next_insert_commits(pool: &PgPool, other: &PgPool, n: i32) -> bool {
        sqlx::query("INSERT INTO probe VALUES ($1)")
            .bind(n)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM probe WHERE n = $1")
            .bind(n)
            .fetch_one(other)
            .await
            .unwrap()
            == 1
    }

    /// A caller dropped at any await of `begin` leaves the connection out of any transaction.
    #[tokio::test]
    async fn a_dropped_begin_leaves_no_transaction_open() {
        let (other, url, _db) = setup_test_db().await;
        sqlx::query("CREATE TABLE probe (n int)")
            .execute(&other)
            .await
            .unwrap();
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .unwrap();
        assert!(next_insert_commits(&pool, &other, 0).await);

        for budget in 1.. {
            let finished = run_for_polls(begin(&pool), budget).await;
            assert!(
                next_insert_commits(&pool, &other, budget as i32).await,
                "a begin dropped at poll {budget} left its transaction open"
            );
            if finished {
                break;
            }
        }
    }
}
