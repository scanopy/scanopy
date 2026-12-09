use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Months, Utc};
use sqlx::{Postgres, Transaction};

use crate::server::{
    shared::storage::{filter::StorableFilter, generic::GenericPostgresStorage, traits::Storage},
    terms_acceptances::r#impl::base::TermsAcceptance,
};

/// How long a record outlives its user: New York's limit on contract claims (CPLR 213(2)), the law
/// the Terms choose.
pub const TERMS_ACCEPTANCE_RETENTION: Months = Months::new(6 * 12);

/// Appends acceptance records and runs their retention. Nothing else updates or deletes one.
/// `UserService` calls [`Self::record_in_tx`] in the transaction that sets `terms_accepted_at`.
pub struct TermsAcceptanceService {
    storage: Arc<GenericPostgresStorage<TermsAcceptance>>,
}

impl TermsAcceptanceService {
    pub fn new(storage: Arc<GenericPostgresStorage<TermsAcceptance>>) -> Self {
        Self { storage }
    }

    /// Append `acceptance` in the caller's transaction.
    pub async fn record_in_tx(
        &self,
        acceptance: &TermsAcceptance,
        tx: &mut Transaction<'_, Postgres>,
    ) -> Result<()> {
        GenericPostgresStorage::<TermsAcceptance>::create_with_executor(acceptance, &mut **tx)
            .await?;
        Ok(())
    }

    /// Daily entry point. Stamps `user_deleted_at = now` on each record whose user has been
    /// deleted since the last pass (`user_id` cleared by `ON DELETE SET NULL`), then deletes the
    /// records whose user was deleted more than [`TERMS_ACCEPTANCE_RETENTION`] before `now`.
    /// Finding deletions by the cleared id covers every way a user goes, a cascade from their
    /// organization included. Idempotent.
    pub async fn run_retention(&self, now: DateTime<Utc>) -> Result<()> {
        let mut newly_deleted = self
            .storage
            .get_all(
                StorableFilter::<TermsAcceptance>::new_for_retention_sweep()
                    .user_id_null()
                    .user_deleted_at_null(),
            )
            .await?;
        for record in &mut newly_deleted {
            record.base.user_deleted_at = Some(now);
        }
        self.storage.update_many(&newly_deleted).await?;

        let cutoff = now - TERMS_ACCEPTANCE_RETENTION;
        let purged = self
            .storage
            .delete_by_filter(
                StorableFilter::<TermsAcceptance>::new_for_retention_sweep()
                    .user_deleted_before(cutoff),
            )
            .await?;
        if !newly_deleted.is_empty() || purged > 0 {
            tracing::info!(
                stamped = newly_deleted.len(),
                purged,
                "Terms acceptance retention pass"
            );
        }
        Ok(())
    }

    /// Every acceptance recorded under `email`, oldest first. Reads records whose user is gone.
    #[cfg(test)]
    pub async fn get_for_email(
        &self,
        email: &email_address::EmailAddress,
    ) -> Result<Vec<TermsAcceptance>> {
        let mut rows = self
            .storage
            .get_all(StorableFilter::<TermsAcceptance>::new_from_email(email))
            .await?;
        rows.sort_by_key(|row| row.created_at);
        Ok(rows)
    }
}
