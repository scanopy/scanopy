//! The daily Cloud sweep that warns, then deletes, organizations none of whose users has signed
//! in for 24 months. The schedule is [`next_inactivity_step`].

use std::collections::HashSet;

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use super::OrganizationLifecycleService;
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    config::DeploymentType,
    organizations::r#impl::{
        base::Organization,
        inactivity::{
            FIRST_NOTICE_DAYS, INACTIVITY_PERIOD, InactivityDeletionCancelReason, InactivityNotice,
            InactivityStep, next_inactivity_step,
        },
    },
    shared::{
        events::{
            traits::{Event, OrgScope},
            types::{AnalyticsOperation, DeletionReason},
        },
        services::traits::CrudService,
        storage::filter::StorableFilter,
    },
    users::r#impl::base::User,
};

/// Days of slack in the shortcut that skips recently active organizations.
const RECENT_SIGN_IN_SLACK_DAYS: i64 = 7;

impl OrganizationLifecycleService {
    /// Take each organization one step through [`next_inactivity_step`]: warn it, delete it, or
    /// cancel its deletion after a sign-in. Only on Scanopy Cloud: a self-hosted server never
    /// deletes organizations on its own. Returns how many organizations it acted on.
    pub async fn sweep_inactive_organizations(&self, now: DateTime<Utc>) -> Result<usize> {
        if self.deployment_type != DeploymentType::Cloud {
            return Ok(0);
        }
        let recently_signed_in = self.organizations_signed_in_since(now).await?;
        let organizations = self
            .organization_service
            .get_all(StorableFilter::<Organization>::new())
            .await?;

        let mut acted = 0;
        for org in organizations {
            let recent = recently_signed_in.contains(&org.id);
            match self.sweep_inactive_organization(&org, recent, now).await {
                Ok(true) => acted += 1,
                Ok(false) => {}
                Err(e) => tracing::warn!(
                    organization_id = %org.id,
                    error = %e,
                    "Inactive organization sweep failed for this organization"
                ),
            }
        }
        Ok(acted)
    }

    /// Organizations with a sign-in too recent for any notice to be due, which the sweep skips
    /// without reading their users. Subtracting months doesn't invert adding them at a month's
    /// end, so the cutoff keeps [`RECENT_SIGN_IN_SLACK_DAYS`] of slack: an organization near the
    /// boundary is read and [`next_inactivity_step`] decides it exactly.
    async fn organizations_signed_in_since(&self, now: DateTime<Utc>) -> Result<HashSet<Uuid>> {
        let since = now
            .checked_sub_months(INACTIVITY_PERIOD)
            .unwrap_or(DateTime::<Utc>::MIN_UTC)
            + Duration::days(FIRST_NOTICE_DAYS + RECENT_SIGN_IN_SLACK_DAYS);
        Ok(self
            .user_service
            .count_by_group(
                StorableFilter::<User>::new().last_login_since(since),
                "users.organization_id::text",
            )
            .await?
            .into_iter()
            .filter_map(|group| group.value?.parse().ok())
            .collect())
    }

    /// One organization's step. `true` when it sent, cancelled or deleted.
    async fn sweep_inactive_organization(
        &self,
        org: &Organization,
        recently_signed_in: bool,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let notices = org.base.notifications.inactivity_notices;
        if !org.eligible_for_inactivity_deletion() {
            if notices.is_some() {
                self.cancel_inactivity_deletion(
                    org.id,
                    InactivityDeletionCancelReason::PlanChanged,
                )
                .await?;
                return Ok(true);
            }
            return Ok(false);
        }
        if recently_signed_in && notices.is_none() {
            return Ok(false);
        }

        let users = self
            .user_service
            .get_all(StorableFilter::<User>::new_from_org_id(&org.id))
            .await?;
        let Some(last_login_at) = users.iter().map(|u| u.base.last_login_at).max() else {
            return Ok(false);
        };

        match next_inactivity_step(last_login_at, notices.as_ref(), now) {
            InactivityStep::Wait => Ok(false),
            InactivityStep::Cancel => {
                self.cancel_inactivity_deletion(org.id, InactivityDeletionCancelReason::SignedIn)
                    .await?;
                Ok(true)
            }
            InactivityStep::SendNotice {
                notice,
                deletion_at,
            } => {
                self.send_inactivity_notice(org, &users, notice, last_login_at, deletion_at, now)
                    .await
            }
            InactivityStep::Delete => {
                self.delete_inactive_organization(org, &users).await?;
                Ok(true)
            }
        }
    }

    /// Email `notice` to every user, then record it. Nothing is recorded when every email
    /// failed, so the next pass sends it again and deletion waits for it.
    async fn send_inactivity_notice(
        &self,
        org: &Organization,
        users: &[User],
        notice: InactivityNotice,
        last_login_at: DateTime<Utc>,
        deletion_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let Some(email_service) = &self.email_service else {
            anyhow::bail!("No email service: the deletion notice can't be sent");
        };
        let deletion_date = deletion_at.format("%B %-d, %Y").to_string();
        let mut recipients = 0;
        for user in users {
            match email_service
                .send_inactive_organization_notice_email(
                    user.base.email.clone(),
                    &org.base.name,
                    &deletion_date,
                    notice == InactivityNotice::Final,
                )
                .await
            {
                Ok(()) => recipients += 1,
                Err(e) => tracing::warn!(
                    organization_id = %org.id,
                    user_id = %user.id,
                    error = %e,
                    "Could not send the inactive organization notice"
                ),
            }
        }
        if recipients == 0 {
            tracing::warn!(
                organization_id = %org.id,
                ?notice,
                "No inactive organization notice went out; retrying on the next pass"
            );
            return Ok(false);
        }

        let Some(mut locked) = self.organization_service.lock_for_update(org.id).await? else {
            return Ok(false);
        };
        locked
            .org
            .record_inactivity_notice(notice, last_login_at, now);
        locked.save_quietly().await?;

        self.publish(
            org.id,
            AnalyticsOperation::InactiveOrganizationNoticeSent {
                notice,
                deletion_at,
                recipients,
            },
        )
        .await;
        Ok(true)
    }

    /// Clear the organization's notices, so a later stretch of inactivity starts them again.
    async fn cancel_inactivity_deletion(
        &self,
        organization_id: Uuid,
        reason: InactivityDeletionCancelReason,
    ) -> Result<()> {
        let Some(mut locked) = self
            .organization_service
            .lock_for_update(organization_id)
            .await?
        else {
            return Ok(());
        };
        locked.org.base.notifications.inactivity_notices = None;
        locked.save_quietly().await?;
        self.publish(
            organization_id,
            AnalyticsOperation::InactiveOrganizationDeletionCancelled { reason },
        )
        .await;
        Ok(())
    }

    /// Delete the organization, then tell each of its former users.
    async fn delete_inactive_organization(&self, org: &Organization, users: &[User]) -> Result<()> {
        self.delete_organization(
            org,
            AuthenticatedEntity::System,
            DeletionReason::OrganizationInactive,
        )
        .await?;

        let Some(email_service) = &self.email_service else {
            return Ok(());
        };
        for user in users {
            if let Err(e) = email_service
                .send_inactive_organization_deleted_email(user.base.email.clone(), &org.base.name)
                .await
            {
                tracing::warn!(
                    organization_id = %org.id,
                    user_id = %user.id,
                    error = %e,
                    "Could not send the inactive organization deletion email"
                );
            }
        }
        Ok(())
    }

    async fn publish(&self, organization_id: Uuid, operation: AnalyticsOperation) {
        self.event_bus
            .publish(Event::new(
                OrgScope { organization_id },
                operation,
                AuthenticatedEntity::System,
            ))
            .await;
    }
}
