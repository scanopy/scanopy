use std::sync::{Arc, Mutex};

use anyhow::Result;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::{ServerInstance, ServerInstanceFacts};
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::generic::GenericPostgresStorage;
use crate::server::shared::storage::lock::{DEFAULT_LOCK_TIMEOUT, LockKey};
use crate::server::shared::storage::traits::{Storable, Storage};

/// How old a stored request fact gets before a request showing the same value records it again.
const REQUEST_FACT_REFRESH: chrono::Duration = chrono::Duration::days(1);

pub struct LicenseInstanceService {
    server_instance: Arc<GenericPostgresStorage<ServerInstance>>,
    /// The id `SCANOPY_INSTANCE_ID` gives a server whose database has none yet.
    adopt: Option<Uuid>,
    /// The request facts this container last wrote, so a request that shows nothing new writes
    /// nothing.
    written: Mutex<WrittenRequestFacts>,
}

#[derive(Debug, Default)]
struct WrittenRequestFacts {
    origin: Option<(String, DateTime<Utc>)>,
    forwarded_header_seen_at: Option<DateTime<Utc>>,
}

impl LicenseInstanceService {
    pub fn new(server_instance: Arc<GenericPostgresStorage<ServerInstance>>) -> Self {
        Self {
            server_instance,
            adopt: None,
            written: Mutex::new(WrittenRequestFacts::default()),
        }
    }

    /// Take `id` as the instance id when this database has none yet.
    pub fn adopting(mut self, id: Option<Uuid>) -> Self {
        self.adopt = id;
        self
    }

    /// The id the install named, when this database already holds another: a reinstall onto a
    /// database a server ran on before. The check-in sends it, so Scanopy Cloud folds the server
    /// the setup created into the one this database is.
    pub fn install_instance_id(&self, instance_id: Uuid) -> Option<Uuid> {
        self.adopt.filter(|adopt| *adopt != instance_id)
    }

    /// This database's instance id, created by the first caller. Serialized
    /// by an advisory lock, so replicas starting together all read one id.
    pub async fn server_instance_id(&self) -> Result<Uuid> {
        let guard = self
            .server_instance
            .session_lock(LockKey::ServerInstance, DEFAULT_LOCK_TIMEOUT)
            .await?;
        let result = self.server_instance_locked().await.map(|i| i.id);
        guard.release().await?;
        result
    }

    /// The row, created if this database has none. Call under the `ServerInstance` lock.
    async fn server_instance_locked(&self) -> Result<ServerInstance> {
        let existing = self
            .server_instance
            .get_all(StorableFilter::new_for_server_wide_job())
            .await?;
        if let Some(instance) = existing.into_iter().next() {
            return Ok(instance);
        }
        let mut instance = ServerInstance::new(());
        if let Some(id) = self.adopt {
            instance.id = id;
        }
        let created = self.server_instance.create(&instance).await?;
        tracing::info!(instance_id = %created.id, "Created this server's instance id");
        Ok(created)
    }

    /// The facts this server recorded about itself. Empty while it has recorded none.
    pub async fn server_facts(&self) -> Result<ServerInstanceFacts> {
        let existing = self
            .server_instance
            .get_all(StorableFilter::new_for_server_wide_job())
            .await?;
        Ok(existing
            .into_iter()
            .next()
            .map(|instance| instance.facts)
            .unwrap_or_default())
    }

    /// Apply `change` to the stored facts under the `ServerInstance` lock, creating the row if
    /// there is none, and save them when `change` returns true.
    async fn update_facts(
        &self,
        change: impl FnOnce(&mut ServerInstanceFacts) -> bool,
    ) -> Result<()> {
        let guard = self
            .server_instance
            .session_lock(LockKey::ServerInstance, DEFAULT_LOCK_TIMEOUT)
            .await?;
        let result = async {
            let mut instance = self.server_instance_locked().await?;
            if change(&mut instance.facts) {
                self.server_instance.update(&mut instance).await?;
            }
            Ok(())
        }
        .await;
        guard.release().await?;
        result
    }

    /// Record what a request shows about the server: the origin a browser reached it at, and
    /// whether the request named its client in a forwarding header while
    /// `SCANOPY_CLIENT_IP_SOURCE` was unset. Writes only a value this container hasn't written,
    /// or wrote more than a day ago, so an ordinary request writes nothing. Self-hosted only.
    pub async fn record_request(
        &self,
        browser_origin: Option<String>,
        forwarded_header: bool,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let stale = |at: DateTime<Utc>| now - at >= REQUEST_FACT_REFRESH;
        let (origin, forwarded) = {
            let mut written = self.written.lock().unwrap_or_else(|e| e.into_inner());
            let origin = browser_origin.filter(|origin| {
                written
                    .origin
                    .as_ref()
                    .is_none_or(|(old, at)| old != origin || stale(*at))
            });
            let forwarded = forwarded_header && written.forwarded_header_seen_at.is_none_or(stale);
            if let Some(origin) = &origin {
                written.origin = Some((origin.clone(), now));
            }
            if forwarded {
                written.forwarded_header_seen_at = Some(now);
            }
            (origin, forwarded)
        };
        if origin.is_none() && !forwarded {
            return Ok(());
        }
        let wrote_origin = origin.is_some();
        let result = self
            .update_facts(|facts| {
                if let Some(origin) = origin {
                    facts.last_request_origin = Some((origin, now));
                }
                if forwarded {
                    facts.forwarded_header_seen_at = Some(now);
                }
                true
            })
            .await;
        if result.is_err() {
            // The next request tries again.
            let mut written = self.written.lock().unwrap_or_else(|e| e.into_inner());
            if wrote_origin {
                written.origin = None;
            }
            if forwarded {
                written.forwarded_header_seen_at = None;
            }
        }
        result
    }

    /// Record an email send's outcome: the error it failed with, or `None` for a send that went
    /// out. Writes only when it differs from the stored outcome. Self-hosted only.
    pub async fn record_email_outcome(
        &self,
        error: Option<String>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        if self.server_facts().await?.email_last_error == error {
            return Ok(());
        }
        self.update_facts(|facts| {
            if facts.email_last_error == error {
                return false;
            }
            facts.email_last_error = error;
            facts.email_last_error_at = Some(now);
            true
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::shared::storage::factory::StorageFactory;
    use crate::tests::test_storage;

    fn service(storage: &StorageFactory) -> LicenseInstanceService {
        LicenseInstanceService::new(storage.server_instance.clone())
    }

    /// Containers starting together on one database, and each restart after,
    /// all get the same instance id.
    #[tokio::test]
    async fn every_container_on_a_database_shares_one_instance_id() {
        let (storage, _container) = test_storage().await;
        let services: Vec<_> = (0..8).map(|_| service(&storage)).collect();
        let ids = futures::future::join_all(services.iter().map(|s| s.server_instance_id())).await;
        let ids: Vec<Uuid> = ids.into_iter().map(Result::unwrap).collect();
        assert!(ids.iter().all(|id| *id == ids[0]));

        let restarted = service(&storage).server_instance_id().await.unwrap();
        assert_eq!(restarted, ids[0]);
    }

    /// A server on an empty database takes the id its install named. A reinstall onto a database
    /// that already has one keeps it, and names the install's id for the fold.
    #[tokio::test]
    async fn an_empty_database_adopts_the_install_id_and_an_existing_one_keeps_its_own() {
        let (storage, _container) = test_storage().await;
        let install = Uuid::new_v4();
        let first = service(&storage).adopting(Some(install));
        let id = first.server_instance_id().await.unwrap();
        assert_eq!(id, install);
        assert_eq!(first.install_instance_id(id), None);

        let reinstall = Uuid::new_v4();
        let second = service(&storage).adopting(Some(reinstall));
        let id = second.server_instance_id().await.unwrap();
        assert_eq!(id, install);
        assert_eq!(second.install_instance_id(id), Some(reinstall));
    }

    /// A request showing the origin this container recorded under a day ago writes nothing, a
    /// day later it records it again, and a new origin is recorded at once.
    #[tokio::test]
    async fn a_request_records_its_origin_once_a_day_or_when_it_changes() {
        let (storage, _container) = test_storage().await;
        let service = service(&storage);
        let start = crate::server::shared::clock::now();
        let origin = |o: &str| Some(o.to_string());
        let recorded = || async { service.server_facts().await.unwrap().last_request_origin };

        service
            .record_request(origin("https://a.example"), false, start)
            .await
            .unwrap();
        let hour = start + chrono::Duration::hours(1);
        service
            .record_request(origin("https://a.example"), false, hour)
            .await
            .unwrap();
        assert_eq!(recorded().await, Some(("https://a.example".into(), start)));

        let day = start + chrono::Duration::hours(25);
        service
            .record_request(origin("https://a.example"), false, day)
            .await
            .unwrap();
        assert_eq!(recorded().await, Some(("https://a.example".into(), day)));

        let later = day + chrono::Duration::minutes(1);
        service
            .record_request(origin("https://b.example"), true, later)
            .await
            .unwrap();
        let facts = service.server_facts().await.unwrap();
        assert_eq!(
            facts.last_request_origin,
            Some(("https://b.example".into(), later))
        );
        assert_eq!(facts.forwarded_header_seen_at, Some(later));
    }

    /// A send that goes out from one container clears the failure another recorded, since both
    /// compare against the stored outcome.
    #[tokio::test]
    async fn a_success_on_any_container_clears_a_recorded_send_failure() {
        let (storage, _container) = test_storage().await;
        let (failing, working) = (service(&storage), service(&storage));
        let now = crate::server::shared::clock::now();

        working.record_email_outcome(None, now).await.unwrap();
        failing
            .record_email_outcome(Some("535 authentication failed".into()), now)
            .await
            .unwrap();
        assert_eq!(
            working
                .server_facts()
                .await
                .unwrap()
                .email_last_error
                .as_deref(),
            Some("535 authentication failed")
        );

        let later = now + chrono::Duration::minutes(5);
        working.record_email_outcome(None, later).await.unwrap();
        let facts = failing.server_facts().await.unwrap();
        assert_eq!(facts.email_last_error, None);
        assert_eq!(facts.email_last_error_at, Some(later));
    }
}
