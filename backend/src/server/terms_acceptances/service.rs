use std::sync::Arc;

use anyhow::Result;
use sqlx::{Postgres, Transaction};
#[cfg(test)]
use uuid::Uuid;

#[cfg(test)]
use crate::server::shared::storage::{filter::StorableFilter, traits::Storage};
use crate::server::{
    shared::storage::generic::GenericPostgresStorage,
    terms_acceptances::r#impl::base::TermsAcceptance,
};

/// Writes acceptance records and nothing else: no update and no delete, so the app only ever
/// appends. `UserService` calls [`Self::record_in_tx`] in the transaction that sets
/// `terms_accepted_at`.
pub struct TermsAcceptanceService {
    /// Read only by tests: the app writes through `record_in_tx` and never reads a record.
    #[cfg_attr(not(test), allow(dead_code))]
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

    /// Every acceptance by `user_id`, oldest first.
    #[cfg(test)]
    pub async fn get_for_user(&self, user_id: &Uuid) -> Result<Vec<TermsAcceptance>> {
        let mut rows = self
            .storage
            .get_all(StorableFilter::<TermsAcceptance>::new_from_user_id(user_id))
            .await?;
        rows.sort_by_key(|row| row.created_at);
        Ok(rows)
    }
}
