//! The daily Cloud sweep that deletes a self-hosted license's check-in records (each server's
//! address and version) once the license has been over for [`LICENSE_CHECK_IN_RETENTION`].

use anyhow::Result;
use chrono::{DateTime, Months, Utc};

use super::OrganizationLifecycleService;
use crate::server::{
    config::DeploymentType, organizations::r#impl::base::Organization,
    shared::services::traits::CrudService, shared::storage::filter::StorableFilter,
};

/// How long check-ins are kept after the license ends.
pub const LICENSE_CHECK_IN_RETENTION: Months = Months::new(12);

impl OrganizationLifecycleService {
    /// Delete the check-ins of every license that stopped working
    /// [`LICENSE_CHECK_IN_RETENTION`] or more before `now`. A license stops working at its
    /// lockout date, which a paid license moves forward with every renewal. One that lapsed, or
    /// whose organization moved to a cloud plan, keeps its last one. A server still checking in
    /// after that is recorded again and deleted on the next pass. Only on Scanopy Cloud, which
    /// is where check-ins are recorded. Returns how many were deleted.
    pub async fn expire_license_check_ins(&self, now: DateTime<Utc>) -> Result<usize> {
        if self.deployment_type != DeploymentType::Cloud {
            return Ok(0);
        }
        let Some(cutoff) = now.checked_sub_months(LICENSE_CHECK_IN_RETENTION) else {
            return Ok(0);
        };
        let organizations = self
            .organization_service
            .get_all(StorableFilter::<Organization>::new())
            .await?;

        let mut deleted = 0;
        for org in organizations {
            if !org
                .license_lockout_at()
                .is_some_and(|ended| ended <= cutoff)
            {
                continue;
            }
            let count = self.license_instance_service.delete_all(org.id).await?;
            if count > 0 {
                tracing::info!(
                    organization_id = %org.id,
                    count,
                    "Deleted the check-ins of a license that ended 12 months ago"
                );
            }
            deleted += count;
        }
        Ok(deleted)
    }
}
