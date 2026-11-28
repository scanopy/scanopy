//! Email subscriber for entity (Host/Site/User Created/Deleted) and setup (the first daemon
//! connecting) events, and failed discovery runs.
//!
//! Triggers transactional emails: plan-limit notifications on entity
//! create/delete, and post-onboarding guides (discovery walkthrough,
//! topology-ready notification).

use anyhow::Error;
use async_trait::async_trait;
use secrecy::ExposeSecret;
use std::collections::HashMap;

use crate::daemon::discovery::types::base::{DiscoveryPhase, DiscoveryPhaseDiscriminants};
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    billing::types::base::BillingReason,
    digest::payload::{DiscoveryDigestOperation, DiscoveryDigestOperationDiscriminants},
    email::{
        messages::{
            ExtendedTrialEnd, SelfHostedLicenseEnded, SelfHostedTrialEnding, TrialExtended,
        },
        service::{EmailService, format_cents},
    },
    license::types::LicenseKeyType,
    setup::types::{SetupItemDiscriminants, SetupOperation, SetupOperationDiscriminants},
    shared::{
        entities::{Entity, EntityDiscriminants},
        events::{
            registry::SubscriberRegistration,
            traits::{
                EntityEventFilter, Event, EventFilter, EventScope, NonRetryable, ScopeOrganization,
                Subscriber,
            },
            types::{
                AuthOperation, AuthOperationDiscriminants, BillingOperation,
                BillingOperationDiscriminants, EntityOperation, EntityOperationDiscriminants,
                TrialExtensionSource,
            },
        },
        services::traits::CrudService,
        types::metadata::TypeMetadataProvider,
    },
};

impl EmailService {
    /// Formatted date a lapsed org's licence runs to: the period it paid or
    /// trialled for. The org keeps its plan, so the cloud serves its
    /// entitlement until then.
    ///
    /// Deliberately the paid-through date and not the key's own expiry. Keys
    /// are minted with a buffer and a further silent grace on top, so this is
    /// up to a fortnight early; naming the later date instead left one card
    /// showing two dates for the same licence. Understating is the safe
    /// direction, and both windows stay invisible.
    async fn license_key_expires(&self, organization_id: uuid::Uuid) -> Result<String, Error> {
        Ok(self.license_state(organization_id).await?.key_expires)
    }

    /// [`Self::license_key_expires`], and whether the org runs a server on its key.
    async fn license_state(&self, organization_id: uuid::Uuid) -> Result<LicenseState, Error> {
        let org = self
            .organization_service
            .get_by_id(&organization_id)
            .await?;
        Ok(LicenseState {
            key_expires: org
                .as_ref()
                .and_then(|org| org.base.license_paid_through)
                .map(|at| at.format("%B %-d, %Y").to_string())
                .unwrap_or_else(|| "the end of the period you paid for".to_string()),
            // An online key shows a server by its check-in. An offline key never checks in, so
            // its org counts as running one.
            server_connected: org.is_some_and(|org| {
                org.base.license_checkin_at.is_some()
                    || org.base.license_key_type == Some(LicenseKeyType::Offline)
            }),
        })
    }
}

struct LicenseState {
    key_expires: String,
    server_connected: bool,
}

/// Records a billing email left unsent because the customer pays nothing, so
/// "why didn't I get an email" can be answered from the logs. The event itself
/// was published and every other subscriber saw it.
fn skip_zero_dollar(email: &str, organization_id: uuid::Uuid) {
    tracing::debug!(
        email,
        organization_id = %organization_id,
        "Skipping billing email for a customer paying nothing"
    );
}

#[async_trait]
impl Subscriber<BillingOperation> for EmailService {
    fn filter(&self) -> EventFilter<BillingOperation> {
        EventFilter::ops(vec![
            BillingOperationDiscriminants::TrialStarted,
            BillingOperationDiscriminants::TrialEnded,
            BillingOperationDiscriminants::TrialWillEnd,
            BillingOperationDiscriminants::TrialExtended,
            BillingOperationDiscriminants::PlanChanged,
            BillingOperationDiscriminants::SubscriptionCancelled,
            BillingOperationDiscriminants::PaymentFailed,
            BillingOperationDiscriminants::PaymentActionRequired,
            BillingOperationDiscriminants::PaymentRecovered,
            BillingOperationDiscriminants::PaymentSucceeded,
            BillingOperationDiscriminants::InvoiceIssued,
            BillingOperationDiscriminants::InvoiceOverdue,
            BillingOperationDiscriminants::InvoiceFinalizationFailed,
            BillingOperationDiscriminants::PaymentMethodAdded,
            BillingOperationDiscriminants::PaymentMethodRemoved,
            BillingOperationDiscriminants::CancellationInitiated,
            BillingOperationDiscriminants::CheckoutCompleted,
            BillingOperationDiscriminants::Reactivated,
            BillingOperationDiscriminants::Paused,
            BillingOperationDiscriminants::Resumed,
            BillingOperationDiscriminants::LicenseResumed,
            BillingOperationDiscriminants::LicenseServerMissing,
        ])
    }

    async fn handle(&self, events: Vec<Event<BillingOperation>>) -> Result<(), Error> {
        for event in events {
            // The filter narrows to discriminants that produce email; safe to
            // load the owner email up front. A failure here is a plain `Err` the bus retries:
            // nothing has been sent yet, because with no debounce window the bus hands this
            // subscriber exactly one event per call.
            let org_owner = self
                .get_owner_email(&event.scope.organization_id)
                .await
                .map_err(|e| {
                    e.context(format!(
                        "resolve owner email for org {}",
                        event.scope.organization_id
                    ))
                })?;

            let zero_dollar = event.operation.is_zero_dollar_notice();
            match event.operation {
                BillingOperation::TrialStarted {
                    plan, trial_days, ..
                } => {
                    // A self-hosted trial fires CheckoutCompleted alongside
                    // this, and that arm sends the self-hosted welcome. The
                    // cloud trial email would be a second, wrong-footed
                    // message about scanning your network.
                    if plan.license_plan().is_none() {
                        self.send_trial_started_email(
                            org_owner,
                            plan.name(),
                            trial_days,
                            plan.billing_period(),
                        )
                        .await?;
                    }
                }
                BillingOperation::TrialEnded {
                    plan,
                    next_renewal_at: _,
                } => {
                    if zero_dollar {
                        skip_zero_dollar("trial_converted", event.scope.organization_id);
                    } else {
                        self.send_trial_converted_email(
                            org_owner,
                            plan.name(),
                            plan.billing_period(),
                        )
                        .await?;
                    }
                }
                BillingOperation::PlanChanged {
                    from,
                    to,
                    license_key_type,
                    ..
                } => {
                    match (from.license_plan().is_some(), to.license_plan().is_some()) {
                        // Moving from a cloud plan onto a self-hosted one is
                        // the third way an org ends up needing a license key,
                        // and the only one that raises no checkout.
                        (false, true) => {
                            self.send_self_hosted_welcome_email(
                                org_owner,
                                to.name(),
                                None,
                                to.features().onboarding_call,
                            )
                            .await?;
                        }
                        // Between two self-hosted plans the org stays locked
                        // out of the cloud app, so the cloud email's "Open
                        // Scanopy" button leads nowhere.
                        (true, true) => {
                            self.send_self_hosted_plan_changed_email(
                                org_owner,
                                to.name(),
                                license_key_type == Some(LicenseKeyType::Offline),
                            )
                            .await?;
                        }
                        // Leaving a self-hosted plan ends the license, which
                        // the cloud email has to say.
                        (from_licensed, false) => {
                            // An org that never minted a key gets the online
                            // wording; nothing is running on its key.
                            let ended_license = from_licensed
                                .then(|| license_key_type.unwrap_or(LicenseKeyType::Online));
                            self.send_plan_changed_email(org_owner, to.name(), ended_license)
                                .await?;
                        }
                    }
                }
                BillingOperation::TrialWillEnd {
                    plan,
                    has_payment_method,
                    trial_started_at,
                    can_extend,
                } => {
                    // The cloud email recaps hosts, sites, daemons and
                    // services found during the trial. A self-hosted trial's
                    // are on the customer's own server, so the recap would be
                    // four zeros.
                    if plan.license_plan().is_some() {
                        let license = self.license_state(event.scope.organization_id).await?;
                        self.send_self_hosted_trial_ending_email(
                            org_owner,
                            &SelfHostedTrialEnding {
                                plan_name: plan.name(),
                                billing_period: plan.billing_period(),
                                has_payment: has_payment_method,
                                key_expires: &license.key_expires,
                                can_extend,
                                server_connected: license.server_connected,
                            },
                        )
                        .await?;
                    } else {
                        self.send_trial_ending_email(
                            org_owner,
                            event.scope.organization_id,
                            plan.name(),
                            has_payment_method,
                            plan.billing_period(),
                            trial_started_at,
                            can_extend,
                        )
                        .await?;
                    }
                }
                // The plan change's success message states the new end.
                BillingOperation::TrialExtended {
                    source: TrialExtensionSource::PlanSwitch,
                    ..
                } => {}
                BillingOperation::TrialExtended {
                    plan,
                    days_added,
                    new_trial_end,
                    source,
                    has_payment_method,
                    cancellation_scheduled,
                } => {
                    // Same reading of the end state as `TrialWillEnd`. For a
                    // license plan the key runs to `license_paid_through`,
                    // which applying this event already moved to the new end.
                    let key_expires = match plan.license_plan() {
                        Some(_) => Some(
                            self.license_key_expires(event.scope.organization_id)
                                .await?,
                        ),
                        None => None,
                    };
                    let end = if cancellation_scheduled {
                        ExtendedTrialEnd::CancellationScheduled
                    } else if has_payment_method {
                        ExtendedTrialEnd::Converts
                    } else {
                        ExtendedTrialEnd::NoPaymentMethod
                    };
                    self.send_trial_extended_email(
                        org_owner,
                        &TrialExtended {
                            source,
                            plan_name: plan.name(),
                            billing_period: plan.billing_period(),
                            days_added,
                            new_trial_end: &new_trial_end.format("%B %-d, %Y").to_string(),
                            end,
                            key_expires: key_expires.as_deref(),
                        },
                    )
                    .await?;
                }
                BillingOperation::SubscriptionCancelled {
                    plan,
                    period_end,
                    was_trialing,
                    license_key_type,
                    defaulted,
                    ..
                } => {
                    // Decided on the plan the event carries. An unconverted
                    // trial arrives here too, as `was_trialing`: Stripe ends a
                    // card-less trial by deleting the subscription, so the
                    // trial-expired email is sent from this arm.
                    if plan.license_plan().is_some() {
                        let license = self.license_state(event.scope.organization_id).await?;
                        self.send_self_hosted_license_ended_email(
                            org_owner,
                            &SelfHostedLicenseEnded {
                                plan_name: plan.name(),
                                was_trial: was_trialing,
                                air_gapped: license_key_type == Some(LicenseKeyType::Offline),
                                key_expires: &license.key_expires,
                                defaulted,
                                server_connected: license.server_connected,
                            },
                        )
                        .await?;
                    } else if was_trialing {
                        self.send_trial_expired_email(
                            org_owner,
                            plan.name(),
                            plan.billing_period(),
                        )
                        .await?;
                    } else {
                        let period_end_str = period_end.format("%B %-d, %Y").to_string();
                        self.send_subscription_cancelled_email(org_owner, &period_end_str)
                            .await?;
                    }
                }
                BillingOperation::PaymentFailed {
                    plan,
                    attempt_count,
                    ..
                } => {
                    // Stripe retries a failed invoice several times over about
                    // three weeks and raises this each time; one email is
                    // enough, and the past-due banner carries the rest.
                    if plan.license_plan().is_some() {
                        if attempt_count <= 1 {
                            let organization = self
                                .organization_service
                                .get_by_id(&event.scope.organization_id)
                                .await?;
                            let key_expires = organization
                                .as_ref()
                                .and_then(|org| org.base.license_paid_through)
                                .map(|at| at.format("%B %-d, %Y").to_string())
                                .unwrap_or_else(|| "your renewal date".to_string());
                            let air_gapped = organization.is_some_and(|org| {
                                org.base.license_key_type == Some(LicenseKeyType::Offline)
                            });
                            self.send_self_hosted_payment_failed_email(
                                org_owner,
                                &key_expires,
                                air_gapped,
                            )
                            .await?;
                        }
                    } else {
                        self.send_payment_failed_email(org_owner).await?;
                    }
                }
                BillingOperation::PaymentActionRequired {
                    hosted_invoice_url, ..
                } => {
                    self.send_payment_action_required_email(org_owner, hosted_invoice_url)
                        .await?;
                }
                BillingOperation::InvoiceIssued { invoice, .. } => {
                    // Stripe mails the invoice itself; this one says what it
                    // covers and that the licence keeps working meanwhile.
                    // Guarded on a due date so only a sent invoice qualifies.
                    if invoice.due_date.is_some() {
                        let plan_name = self
                            .organization_service
                            .get_by_id(&event.scope.organization_id)
                            .await?
                            .map(|org| org.base.plan)
                            .map(|plan| plan.name())
                            .unwrap_or("Scanopy");
                        // A downgrade credits more than it charges, so nothing
                        // is payable and the invoice total is negative. That is
                        // money owed to the customer, not a bill.
                        if invoice.amount_due_cents > 0 {
                            self.send_invoice_issued_email(
                                org_owner,
                                plan_name,
                                &invoice,
                                invoice.po_number.clone(),
                            )
                            .await?;
                        } else if invoice.total_cents < 0 {
                            self.send_invoice_credited_email(org_owner, plan_name, &invoice)
                                .await?;
                        }
                    }
                }
                BillingOperation::InvoiceFinalizationFailed { reason, .. } => {
                    // Nothing was issued, so there is no amount or due date to
                    // quote: the owner needs the reason and the way to fix it.
                    let plan_name = self
                        .organization_service
                        .get_by_id(&event.scope.organization_id)
                        .await?
                        .map(|org| org.base.plan)
                        .map(|plan| plan.name())
                        .unwrap_or("Scanopy");
                    self.send_invoice_finalization_failed_email(org_owner, plan_name, &reason)
                        .await?;
                }
                BillingOperation::InvoiceOverdue { invoice } => {
                    // Nobody attempted a charge, so the card-decline copy
                    // would be wrong. This one tells the buyer their finance
                    // team still holds the bill and when the key stops.
                    let plan_name = self
                        .organization_service
                        .get_by_id(&event.scope.organization_id)
                        .await?
                        .map(|org| org.base.plan)
                        .map(|plan| plan.name())
                        .unwrap_or("Scanopy");
                    self.send_invoice_overdue_email(
                        org_owner,
                        plan_name,
                        &invoice,
                        invoice.po_number.clone(),
                    )
                    .await?;
                }
                BillingOperation::PaymentSucceeded {
                    invoice,
                    previous_license_paid_through,
                } => {
                    // Send usage summary for recurring billing cycles only
                    // (skip the initial subscription invoice and one-off
                    // charges). Self-hosted license renewals have no cloud
                    // usage to summarize.
                    if invoice.billing_reason == BillingReason::SubscriptionCycle {
                        match invoice.license_paid_through() {
                            None if zero_dollar => {
                                skip_zero_dollar("usage_summary", event.scope.organization_id);
                            }
                            None => self.send_usage_summary_email(org_owner, &invoice).await?,
                            // A renewed self-hosted licence. An online key
                            // picks this up at its next check-in; an
                            // air-gapped key carries its expiry inside it, so
                            // its owner has to copy the new key by hand.
                            Some(renewed_through) => {
                                let Some(organization) = self
                                    .organization_service
                                    .get_by_id(&event.scope.organization_id)
                                    .await?
                                else {
                                    continue;
                                };
                                if organization.base.license_key_type
                                    == Some(LicenseKeyType::Offline)
                                {
                                    // The key on their server predates this
                                    // renewal, so it still runs to the
                                    // paid-through as it stood before this
                                    // payment, plus the buffer and grace. The
                                    // event carries that value because the
                                    // org row has already moved on by the
                                    // time this runs.
                                    let current_key_expires = previous_license_paid_through
                                        .map(|at| at.format("%B %-d, %Y").to_string())
                                        .unwrap_or_else(|| "its current expiry".to_string());
                                    let plan_name = organization.base.plan.name();
                                    self.send_airgap_renewal_email(
                                        org_owner,
                                        plan_name,
                                        &current_key_expires,
                                        &renewed_through.format("%B %-d, %Y").to_string(),
                                    )
                                    .await?;
                                }
                            }
                        }
                    }
                }
                BillingOperation::PaymentMethodAdded => {
                    self.send_payment_method_added_email(org_owner).await?;
                }
                BillingOperation::PaymentMethodRemoved => {
                    self.send_payment_method_removed_email(org_owner).await?;
                }
                BillingOperation::PaymentRecovered { amount_cents, .. } => {
                    let amount = format_cents(amount_cents, "usd");
                    self.send_payment_recovered_email(org_owner, &amount)
                        .await?;
                }
                BillingOperation::LicenseResumed {
                    plan,
                    resumed_through,
                    ..
                } => {
                    let Some(organization) = self
                        .organization_service
                        .get_by_id(&event.scope.organization_id)
                        .await?
                    else {
                        continue;
                    };
                    self.send_self_hosted_license_resumed_email(
                        org_owner,
                        plan.name(),
                        &resumed_through.format("%B %-d, %Y").to_string(),
                        organization.base.license_key_type == Some(LicenseKeyType::Offline),
                    )
                    .await?;
                }
                BillingOperation::LicenseServerMissing { .. } => {
                    let Some(organization) = self
                        .organization_service
                        .get_by_id(&event.scope.organization_id)
                        .await?
                    else {
                        continue;
                    };
                    self.send_server_install_nudge_email(org_owner, organization.base.plan.name())
                        .await?;
                }
                BillingOperation::CancellationInitiated {
                    plan,
                    planned_period_end,
                    ..
                } => {
                    // The licence runs to the period end, which is also the
                    // cancellation date, so the email names one date rather
                    // than two a week apart. Computed from the event, so no
                    // org read.
                    let period_end_str = planned_period_end.format("%B %-d, %Y").to_string();
                    self.send_cancellation_initiated_email(
                        org_owner,
                        &period_end_str,
                        plan.is_some_and(|plan| plan.license_plan().is_some()),
                    )
                    .await?;
                }
                BillingOperation::CheckoutCompleted {
                    plan, is_trialing, ..
                } => {
                    // Covers both self-hosted signup paths: a trial start and
                    // an outright purchase.
                    if plan.license_plan().is_some() {
                        self.send_self_hosted_welcome_email(
                            org_owner,
                            plan.name(),
                            is_trialing.then(|| plan.current_trial_days()),
                            plan.features().onboarding_call,
                        )
                        .await?;
                    } else if is_trialing {
                        // A cloud trial gets `trial_started` instead; "your
                        // subscription is active" arrives as `trial_converted`
                        // once a card is charged.
                    } else if zero_dollar {
                        skip_zero_dollar("checkout_completed", event.scope.organization_id);
                    } else {
                        self.send_checkout_completed_email(org_owner, plan.name())
                            .await?;
                    }
                }
                BillingOperation::Reactivated { .. } => {
                    self.send_subscription_reactivated_email(org_owner).await?;
                }
                BillingOperation::Paused { resumes_at, .. } => {
                    let resumes_at_str = resumes_at.format("%B %-d, %Y").to_string();
                    self.send_subscription_paused_email(org_owner, &resumes_at_str)
                        .await?;
                }
                BillingOperation::Resumed { .. } => {
                    self.send_subscription_resumed_email(org_owner).await?;
                }
                _ => {}
            }
        }

        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<EmailService, BillingOperation>());

#[async_trait]
impl Subscriber<AuthOperation> for EmailService {
    fn filter(&self) -> EventFilter<AuthOperation> {
        EventFilter::ops(vec![
            AuthOperationDiscriminants::Register,
            AuthOperationDiscriminants::EmailChangeRequested,
            AuthOperationDiscriminants::EmailVerificationRequested,
            AuthOperationDiscriminants::EmailChanged,
            AuthOperationDiscriminants::PasswordChanged,
            AuthOperationDiscriminants::PasswordResetRequested,
            AuthOperationDiscriminants::OidcLinked,
            AuthOperationDiscriminants::OidcUnlinked,
        ])
    }

    async fn handle(&self, events: Vec<Event<AuthOperation>>) -> Result<(), Error> {
        for event in events {
            match event.operation {
                AuthOperation::Register {
                    email_and_token: Some(params),
                    ..
                } => {
                    self.send_verification_email(
                        params.email,
                        self.public_url.clone(),
                        params.token.expose_secret().to_string(),
                    )
                    .await?
                }
                AuthOperation::EmailChangeRequested { email_and_token } => {
                    self.send_verification_email(
                        email_and_token.email,
                        self.public_url.clone(),
                        email_and_token.token.expose_secret().to_string(),
                    )
                    .await?
                }
                AuthOperation::EmailVerificationRequested { email_and_token } => {
                    self.send_verification_email(
                        email_and_token.email,
                        self.public_url.clone(),
                        email_and_token.token.expose_secret().to_string(),
                    )
                    .await?
                }
                AuthOperation::EmailChanged {
                    old_email,
                    new_email,
                } => {
                    self.send_email_changed_old_email(old_email, new_email)
                        .await?;
                }
                AuthOperation::PasswordChanged {
                    email, timestamp, ..
                } => {
                    self.send_password_changed_email(
                        email,
                        &timestamp.format("%Y-%m-%d %H:%M UTC").to_string(),
                    )
                    .await?;
                }
                AuthOperation::PasswordResetRequested { email_and_token } => {
                    self.send_password_reset(
                        email_and_token.email,
                        self.public_url.clone(),
                        email_and_token.token.expose_secret().to_string(),
                    )
                    .await?;
                }
                AuthOperation::OidcLinked { provider, email } => {
                    self.send_oidc_linked_email(email, &provider.name).await?;
                }
                AuthOperation::OidcUnlinked { provider, email } => {
                    self.send_oidc_unlinked_email(email, &provider.name).await?;
                }
                _ => {}
            }
        }

        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<EmailService, AuthOperation>());

#[async_trait]
impl Subscriber<EntityOperation> for EmailService {
    fn filter(&self) -> EntityEventFilter {
        let create_or_delete = Some(vec![
            EntityOperationDiscriminants::Created,
            EntityOperationDiscriminants::Deleted,
        ]);
        EntityEventFilter::by_entity(HashMap::from([
            (EntityDiscriminants::Host, create_or_delete.clone()),
            (EntityDiscriminants::Site, create_or_delete.clone()),
            (EntityDiscriminants::User, create_or_delete.clone()),
            // Organization deletion sends a confirmation email to the
            // initiating user.
            (
                EntityDiscriminants::Organization,
                Some(vec![EntityOperationDiscriminants::Deleted]),
            ),
        ]))
    }

    /// With no debounce window the bus passes one event per call, so a plain `Err` re-runs only
    /// that event. `check_plan_limits` sends emails and writes the notification level, so its
    /// failure is `NonRetryable`. For an org deletion it runs with emails suppressed and only
    /// recomputes the same level, so retrying a failed org-deleted email is safe.
    async fn handle(&self, events: Vec<Event<EntityOperation>>) -> Result<(), Error> {
        let mut plan_limit_failures = Vec::new();
        let mut send_failure = None;
        for event in events {
            let org_id = match event.scope.organization() {
                Some(ScopeOrganization::Org(org_id)) => Some(org_id),
                Some(ScopeOrganization::Site(site_id)) => self
                    .site_service
                    .get_by_id(&site_id)
                    .await?
                    .map(|n| n.base.organization_id),
                None => None,
            };

            if let Some(org_id) = org_id
                && let Err(e) = self
                    .check_plan_limits(
                        org_id,
                        matches!(event.operation, EntityOperation::Deleted { .. }),
                    )
                    .await
            {
                plan_limit_failures
                    .push(anyhow::anyhow!("check plan limits for org {org_id}: {e:#}"));
            }

            // Org-deleted confirmation email to the initiator. Skipped for
            // non-User auth (System / Anonymous have no recipient).
            if matches!(event.scope.entity_type(), Entity::Organization(_))
                && matches!(event.operation, EntityOperation::Deleted { .. })
                && let AuthenticatedEntity::User { email, .. } = &event.authentication
                && let Err(e) = self.send_organization_deleted_email(email.clone()).await
            {
                send_failure.get_or_insert(e.context("send organization-deleted email"));
            }
        }
        if !plan_limit_failures.is_empty() {
            if let Some(e) = send_failure {
                plan_limit_failures.push(anyhow::anyhow!("{e:#}"));
            }
            return NonRetryable::from_failures(plan_limit_failures)
                .map_or(Ok(()), |e| Err(e.into()));
        }
        send_failure.map_or(Ok(()), Err)
    }
}
inventory::submit!(SubscriberRegistration::new::<EmailService, EntityOperation>());

#[async_trait]
impl Subscriber<SetupOperation> for EmailService {
    fn filter(&self) -> EventFilter<SetupOperation> {
        EventFilter::ops(vec![SetupOperationDiscriminants::Completed])
    }

    /// The discovery guide goes out when the org's first daemon connects. One send per event, and
    /// with no debounce window the bus passes one event per call, so a failure is a plain `Err`
    /// the bus retries.
    async fn handle(&self, events: Vec<Event<SetupOperation>>) -> Result<(), Error> {
        for event in events {
            let org_id = event.scope.organization_id;
            let SetupOperation::Completed {
                item_type: SetupItemDiscriminants::InstallDaemon,
                subject_id,
                ..
            } = &event.operation
            else {
                continue;
            };
            let daemon = match subject_id {
                Some(daemon_id) => self.daemon_service.get_by_id(daemon_id).await?,
                None => None,
            };
            let site = match &daemon {
                Some(daemon) => self.site_service.get_by_id(&daemon.base.site_id).await?,
                None => None,
            };
            let daemon_name = daemon.map_or_else(|| "your daemon".to_string(), |d| d.base.name);
            let site_name = site.map_or_else(|| "your site".to_string(), |s| s.base.name);
            self.send_discovery_guide_for_org(org_id, &daemon_name, &site_name)
                .await
                .map_err(|e| e.context(format!("send discovery guide for org {org_id}")))?;
        }
        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<EmailService, SetupOperation>());

#[async_trait]
impl Subscriber<DiscoveryDigestOperation> for EmailService {
    fn filter(&self) -> EventFilter<DiscoveryDigestOperation> {
        EventFilter::ops(vec![DiscoveryDigestOperationDiscriminants::Computed])
    }

    async fn handle(&self, events: Vec<Event<DiscoveryDigestOperation>>) -> Result<(), Error> {
        let mut failures = Vec::new();
        for event in events {
            let DiscoveryDigestOperation::Computed { payload } = event.operation;
            if !payload.should_send() {
                continue;
            }
            // A scan on a cloud org that has moved to a self-hosted plan comes
            // from a daemon left behind, and every link in the digest leads
            // into an app the org is locked out of.
            if self
                .organization_self_hosted_plan_locked(&event.scope.organization_id)
                .await?
            {
                continue;
            }
            // Send to every recipient; a re-run would mail the ones that already got it.
            for recipient in &payload.recipients {
                if !recipient.discovery_digest_enabled {
                    continue;
                }
                if let Err(e) = self
                    .send_discovery_digest_email(recipient.email.clone(), &payload)
                    .await
                {
                    failures.push(anyhow::anyhow!(
                        "discovery digest for session {} to user {}: {e:#}",
                        payload.session_id,
                        recipient.user_id
                    ));
                }
            }
        }
        NonRetryable::from_failures(failures).map_or(Ok(()), |e| Err(e.into()))
    }
}
inventory::submit!(SubscriberRegistration::new::<
    EmailService,
    DiscoveryDigestOperation,
>());

#[async_trait]
impl Subscriber<DiscoveryPhase> for EmailService {
    fn filter(&self) -> EventFilter<DiscoveryPhase> {
        EventFilter::ops(vec![DiscoveryPhaseDiscriminants::Failed])
    }

    /// A failed run that brings its daemon to several failures in a row emails the daemon's
    /// recipients. Every `Failed` event is a finished run, published once its historical row is
    /// written. Not retried: a re-run would mail recipients that already got it.
    async fn handle(&self, events: Vec<Event<DiscoveryPhase>>) -> Result<(), Error> {
        let mut failures = Vec::new();
        for event in events {
            if let Err(e) = self
                .daemon_service
                .send_failure_streak_notification(
                    event.scope.session_id,
                    event.scope.daemon_id,
                    self,
                )
                .await
            {
                failures.push(anyhow::anyhow!(
                    "failure streak email for session {}: {e:#}",
                    event.scope.session_id
                ));
            }
        }
        NonRetryable::from_failures(failures).map_or(Ok(()), |e| Err(e.into()))
    }
}
inventory::submit!(SubscriberRegistration::new::<EmailService, DiscoveryPhase>());
