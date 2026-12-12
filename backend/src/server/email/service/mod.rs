use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use email_address::EmailAddress;
use uuid::Uuid;

use super::dispatch::{Delivery, DispatchPass};
use super::messages::{
    AirgapRenewal, CancellationInitiated, CheckoutCompleted, DiscoveryDigest, Email,
    EmailAttachment, EmailCategory, EmailChangedOld, InactiveOrganizationDeleted,
    InactiveOrganizationNotice, InstallCommand, Invite, InvoiceCredited, InvoiceFinalizationFailed,
    InvoiceIssued, InvoiceOverdue, LicensedServerUpgrade, OidcLinked, OidcUnlinked,
    OrganizationDeleted, PasswordChanged, PasswordReset, PaymentActionRequired, PaymentFailed,
    PaymentMethodAdded, PaymentMethodRemoved, PaymentRecovered, PlanChanged, ReleaseNotes,
    SelfHostedLicenseEnded, SelfHostedLicenseResumed, SelfHostedPaymentFailed,
    SelfHostedPlanChanged, SelfHostedTrialEnding, SelfHostedWelcome, SubscriptionCancelled,
    SubscriptionPaused, SubscriptionReactivated, SubscriptionResumed, TrialConverted, TrialEnding,
    TrialExpired, TrialExtended, TrialStarted, UsageSummary, Verification,
    install_command::InstallTarget, links,
};
use super::transport::{EmailTransport, ses_message_tags};
use crate::server::shared::outbound::{self, OutboundConnection};
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    billing::types::base::{BillingInvoice, BillingPlan, BillingRate},
    config::DeploymentType,
    daemons::service::DaemonService,
    digest::payload::DiscoveryDigestPayload,
    hosts::service::HostService,
    license::{instances::service::LicenseInstanceService, types::LicenseKeyType},
    organizations::service::OrganizationService,
    services::service::ServiceService,
    shared::{
        events::{
            traits::{Event, OrgScope},
            types::AnalyticsOperation,
        },
        services::traits::{CrudService, EventBusService},
        storage::filter::StorableFilter,
    },
    sites::{r#impl::Site, service::SiteService},
    users::{r#impl::base::User, service::UserService},
};

/// Counts of entities discovered/created during the trial, plus elapsed days
/// since org creation. Populates the trial-ending email and the in-app trial
/// value recap card.
pub struct TrialRecapMetrics {
    pub hosts_count: u64,
    pub sites_count: u64,
    pub daemons_count: u64,
    pub services_count: u64,
    pub days_into_trial: i64,
}

/// Email service: builds the right [`Email`] for each event and hands it to
/// the configured transport (SMTP, or the logging transport in testing).
pub struct EmailService {
    transport: Box<dyn EmailTransport>,
    pub user_service: Arc<UserService>,
    pub organization_service: Arc<OrganizationService>,
    pub host_service: Arc<HostService>,
    pub site_service: Arc<SiteService>,
    pub service_service: Arc<ServiceService>,
    pub daemon_service: Arc<DaemonService>,
    pub public_url: String,
    /// Deployment type of this instance — gates the footer's sender-identity
    /// block (cloud discloses Scanopy LLC; self-hosted does not).
    pub deployment_type: DeploymentType,
    /// HTTP client for fetching invoice PDFs from Stripe's public links before
    /// attaching them to billing emails.
    /// Fetches Stripe invoice PDFs to attach to invoice emails.
    http: outbound::Client,
    /// Records each send's outcome on a self-hosted server, for the `EmailDeliveryFailing` Issue.
    license_instance_service: Arc<LicenseInstanceService>,
}

impl EmailService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        transport: Box<dyn EmailTransport>,
        user_service: Arc<UserService>,
        organization_service: Arc<OrganizationService>,
        host_service: Arc<HostService>,
        site_service: Arc<SiteService>,
        service_service: Arc<ServiceService>,
        daemon_service: Arc<DaemonService>,
        license_instance_service: Arc<LicenseInstanceService>,
        public_url: String,
        deployment_type: DeploymentType,
    ) -> Self {
        Self {
            transport,
            user_service,
            organization_service,
            host_service,
            site_service,
            service_service,
            daemon_service,
            public_url,
            deployment_type,
            http: outbound::client(OutboundConnection::Stripe)
                .build()
                .expect("Failed to create HTTP client"),
            license_instance_service,
        }
    }

    /// Render `email` against the installed `public_url` and send it to `to`.
    ///
    /// Skipped silently when the recipient has paused the email's category,
    /// or when their org is locked out of this app and
    /// [`super::messages::EmailCategory::sent_while_self_hosted_plan_locked`] rules the
    /// category out. A recipient with no account yet (pre-signup) defaults to
    /// sending.
    ///
    /// A pausable email to a known user carries a one-click unsubscribe link
    /// for its category. Required emails and recipients without an account get
    /// none: there is nothing for them to turn off.
    ///
    /// On Scanopy Cloud every send carries SES message tags, which the SES
    /// event archive keeps as the record of who was sent what.
    ///
    /// Refuses a scheduled email ([`Delivery::Scheduled`]): those go through
    /// the dispatcher, which sends them with [`Self::send_scheduled`] in
    /// priority order.
    async fn send(&self, to: EmailAddress, email: &dyn Email) -> Result<()> {
        if let Delivery::Scheduled(scheduled) = email.delivery() {
            anyhow::bail!("{scheduled:?} is a scheduled email: the dispatcher sends it");
        }
        self.deliver(to, email).await.map(|_| ())
    }

    /// Send a scheduled email within a dispatch pass. Returns whether it went
    /// out: `false` when the recipient's preferences or org skipped it.
    pub async fn send_scheduled(
        &self,
        to: EmailAddress,
        email: &dyn Email,
        _pass: &DispatchPass,
    ) -> Result<bool> {
        self.deliver(to, email).await
    }

    /// [`Self::send`] for either delivery. Returns whether the email went
    /// out.
    async fn deliver(&self, to: EmailAddress, email: &dyn Email) -> Result<bool> {
        let recipient = self.user_service.get_by_email(&to).await?;
        let category = email.category();
        let mut unsubscribe_url = None;
        if let Some(user) = &recipient {
            if !user.base.email_settings.allows(category) {
                return Ok(false);
            }
            if !category.sent_while_self_hosted_plan_locked()
                && self
                    .organization_self_hosted_plan_locked(&user.base.organization_id)
                    .await?
            {
                return Ok(false);
            }
            if category.pausable() {
                unsubscribe_url = self.unsubscribe_url(user, category).await;
            }
        }
        // Only Scanopy Cloud relays through SES; another relay would pass the
        // header on to the recipient.
        let ses_tags = (!self.deployment_type.is_self_hosted())
            .then(|| ses_message_tags(email, recipient.as_ref().map(|user| user.id)));
        let sent = self
            .transport
            .send(
                to,
                email,
                &self.public_url,
                self.deployment_type.is_self_hosted(),
                unsubscribe_url.as_deref(),
                ses_tags.as_deref(),
            )
            .await;
        self.record_send(sent.as_ref().err().map(|e| format!("{e:#}")))
            .await;
        sent?;

        // A recipient without an account (verification, invite) has no org
        // to attribute the send to.
        if let Some(user) = recipient {
            self.publish_email_sent(&user, email).await;
        }
        Ok(true)
    }

    /// Record the outcome of a send on a self-hosted server: its error, or `None` for one that
    /// went out. A failure to record is logged and leaves the send's result alone.
    async fn record_send(&self, error: Option<String>) {
        if !self.deployment_type.is_self_hosted() {
            return;
        }
        if let Err(e) = self
            .license_instance_service
            .record_email_outcome(error, crate::server::shared::clock::now())
            .await
        {
            tracing::warn!(error = %e, "Could not record the email send's outcome");
        }
    }

    /// `user`'s unsubscribe link for `category`. Best-effort: if the token
    /// cannot be stored, the email goes out without the header, and the
    /// footer's preferences link still reaches the same setting.
    async fn unsubscribe_url(&self, user: &User, category: EmailCategory) -> Option<String> {
        match self.user_service.ensure_unsubscribe_token(user).await {
            Ok(token) => Some(links::unsubscribe_url(&self.public_url, token, category)),
            Err(e) => {
                tracing::warn!(
                    user_id = %user.id,
                    error = %e,
                    "Could not store an unsubscribe token; sending without List-Unsubscribe",
                );
                None
            }
        }
    }

    /// Record a send for analytics. Best-effort: the email has already gone.
    async fn publish_email_sent(&self, user: &User, email: &dyn Email) {
        self.organization_service
            .event_bus()
            .publish(Event::new(
                OrgScope {
                    organization_id: user.base.organization_id,
                },
                AnalyticsOperation::EmailSent {
                    utm_campaign: email.campaign().to_string().into(),
                    utm_medium: email.utm_medium().to_string().into(),
                    user_id: user.id,
                },
                AuthenticatedEntity::System,
            ))
            .await;
    }

    /// [`self_hosted_plan_locked`] on this deployment.
    fn self_hosted_plan_locked(&self, plan: Option<BillingPlan>) -> bool {
        plan.is_some_and(|plan| self_hosted_plan_locked(self.deployment_type, plan))
    }

    /// [`Self::self_hosted_plan_locked`] for callers that hold only the org id.
    pub async fn organization_self_hosted_plan_locked(&self, org_id: &Uuid) -> Result<bool> {
        let plan = self
            .organization_service
            .get_by_id(org_id)
            .await?
            .map(|organization| organization.base.plan);
        Ok(self.self_hosted_plan_locked(plan))
    }

    // ========================================================================
    // Auth emails
    // ========================================================================

    pub async fn send_password_reset(
        &self,
        to: EmailAddress,
        url: String,
        token: String,
    ) -> Result<()> {
        self.send(
            to,
            &PasswordReset {
                url: &url,
                token: &token,
            },
        )
        .await
    }

    pub async fn send_invite(
        &self,
        to: EmailAddress,
        from: EmailAddress,
        url: String,
    ) -> Result<()> {
        self.send(
            to,
            &Invite {
                url: &url,
                inviter: from.as_str(),
            },
        )
        .await
    }

    pub async fn send_release_notes(
        &self,
        to: EmailAddress,
        email: &ReleaseNotes<'_>,
    ) -> Result<()> {
        self.send(to, email).await
    }

    pub async fn send_licensed_server_upgrade(
        &self,
        to: EmailAddress,
        email: &LicensedServerUpgrade<'_>,
    ) -> Result<()> {
        self.send(to, email).await
    }

    pub async fn send_verification_email(
        &self,
        to: EmailAddress,
        url: String,
        token: String,
    ) -> Result<()> {
        self.send(
            to,
            &Verification {
                url: &url,
                token: &token,
            },
        )
        .await
    }

    pub async fn send_password_changed_email(
        &self,
        to: EmailAddress,
        timestamp: &str,
    ) -> Result<()> {
        self.send(to, &PasswordChanged { timestamp }).await
    }

    pub async fn send_oidc_linked_email(
        &self,
        to: EmailAddress,
        provider_name: &str,
    ) -> Result<()> {
        self.send(to, &OidcLinked { provider_name }).await
    }

    pub async fn send_oidc_unlinked_email(
        &self,
        to: EmailAddress,
        provider_name: &str,
    ) -> Result<()> {
        self.send(to, &OidcUnlinked { provider_name }).await
    }

    pub async fn send_email_changed_old_email(
        &self,
        to: EmailAddress,
        new_email: EmailAddress,
    ) -> Result<()> {
        self.send(
            to,
            &EmailChangedOld {
                new_email: new_email.as_str(),
            },
        )
        .await
    }

    // ========================================================================
    // Billing emails
    // ========================================================================

    pub async fn send_trial_started_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        trial_days: u32,
        billing_period: &str,
    ) -> Result<()> {
        self.send(
            to,
            &TrialStarted {
                plan_name,
                trial_days,
                billing_period,
            },
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn send_trial_ending_email(
        &self,
        to: EmailAddress,
        org_id: Uuid,
        plan_name: &str,
        has_payment: bool,
        billing_period: &str,
        trial_started_at: Option<DateTime<Utc>>,
        can_extend: bool,
    ) -> Result<()> {
        let metrics = self
            .compute_trial_recap_metrics(org_id, trial_started_at)
            .await?;
        self.send(
            to,
            &TrialEnding {
                has_payment,
                plan_name,
                billing_period,
                hosts_count: metrics.hosts_count,
                sites_count: metrics.sites_count,
                daemons_count: metrics.daemons_count,
                services_count: metrics.services_count,
                days_into_trial: metrics.days_into_trial,
                can_extend,
            },
        )
        .await
    }

    /// The self-hosted counterpart of [`Self::send_trial_ending_email`]. It
    /// computes no recap: the hosts and scans a license customer cares about
    /// are on their own server, so the cloud org's counts are all zero.
    pub async fn send_self_hosted_trial_ending_email(
        &self,
        to: EmailAddress,
        email: &SelfHostedTrialEnding<'_>,
    ) -> Result<()> {
        self.send(to, email).await
    }

    pub async fn send_self_hosted_license_ended_email(
        &self,
        to: EmailAddress,
        email: &SelfHostedLicenseEnded<'_>,
    ) -> Result<()> {
        self.send(to, email).await
    }

    /// A lapsed self-hosted org settled the invoice we wrote off, so its plan
    /// and licence are back with the service it was still owed.
    pub async fn send_self_hosted_license_resumed_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        resumes_through: &str,
        air_gapped: bool,
    ) -> Result<()> {
        self.send(
            to,
            &SelfHostedLicenseResumed {
                plan_name,
                resumes_through,
                air_gapped,
            },
        )
        .await
    }

    pub async fn send_self_hosted_plan_changed_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        air_gapped: bool,
    ) -> Result<()> {
        self.send(
            to,
            &SelfHostedPlanChanged {
                plan_name,
                air_gapped,
            },
        )
        .await
    }

    pub async fn send_trial_extended_email(
        &self,
        to: EmailAddress,
        email: &TrialExtended<'_>,
    ) -> Result<()> {
        self.send(to, email).await
    }

    pub async fn send_trial_expired_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        billing_period: &str,
    ) -> Result<()> {
        self.send(
            to,
            &TrialExpired {
                plan_name,
                billing_period,
            },
        )
        .await
    }

    pub async fn send_trial_converted_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        billing_period: &str,
    ) -> Result<()> {
        self.send(
            to,
            &TrialConverted {
                plan_name,
                billing_period,
            },
        )
        .await
    }

    pub async fn send_plan_changed_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        ended_license: Option<LicenseKeyType>,
    ) -> Result<()> {
        self.send(
            to,
            &PlanChanged {
                plan_name,
                ended_license,
            },
        )
        .await
    }

    pub async fn send_subscription_cancelled_email(
        &self,
        to: EmailAddress,
        period_end_date: &str,
    ) -> Result<()> {
        self.send(to, &SubscriptionCancelled { period_end_date })
            .await
    }

    pub async fn send_organization_deleted_email(&self, to: EmailAddress) -> Result<()> {
        self.send(to, &OrganizationDeleted).await
    }

    /// Notice that an inactive organization is deleted on `deletion_date` unless a member signs
    /// in: the 30-day notice, or the 7-day one when `final_notice`.
    pub async fn send_inactive_organization_notice_email(
        &self,
        to: EmailAddress,
        organization_name: &str,
        deletion_date: &str,
        final_notice: bool,
    ) -> Result<()> {
        self.send(
            to,
            &InactiveOrganizationNotice {
                organization_name,
                deletion_date,
                final_notice,
            },
        )
        .await
    }

    pub async fn send_inactive_organization_deleted_email(
        &self,
        to: EmailAddress,
        organization_name: &str,
    ) -> Result<()> {
        self.send(to, &InactiveOrganizationDeleted { organization_name })
            .await
    }

    pub async fn send_payment_method_added_email(&self, to: EmailAddress) -> Result<()> {
        self.send(to, &PaymentMethodAdded).await
    }

    pub async fn send_payment_method_removed_email(&self, to: EmailAddress) -> Result<()> {
        self.send(to, &PaymentMethodRemoved).await
    }

    pub async fn send_payment_recovered_email(&self, to: EmailAddress, amount: &str) -> Result<()> {
        self.send(to, &PaymentRecovered { amount }).await
    }

    pub async fn send_cancellation_initiated_email(
        &self,
        to: EmailAddress,
        period_end: &str,
        licensed: bool,
    ) -> Result<()> {
        self.send(
            to,
            &CancellationInitiated {
                period_end,
                licensed,
            },
        )
        .await
    }

    pub async fn send_subscription_reactivated_email(&self, to: EmailAddress) -> Result<()> {
        self.send(to, &SubscriptionReactivated).await
    }

    pub async fn send_subscription_paused_email(
        &self,
        to: EmailAddress,
        resumes_at: &str,
    ) -> Result<()> {
        self.send(to, &SubscriptionPaused { resumes_at }).await
    }

    pub async fn send_subscription_resumed_email(&self, to: EmailAddress) -> Result<()> {
        self.send(to, &SubscriptionResumed).await
    }

    pub async fn send_checkout_completed_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
    ) -> Result<()> {
        self.send(to, &CheckoutCompleted { plan_name }).await
    }

    pub async fn send_self_hosted_welcome_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        trial_days: Option<u32>,
        onboarding_call: bool,
    ) -> Result<()> {
        self.send(
            to,
            &SelfHostedWelcome {
                plan_name,
                trial_days,
                onboarding_call,
            },
        )
        .await
    }

    pub async fn send_payment_failed_email(&self, to: EmailAddress) -> Result<()> {
        self.send(to, &PaymentFailed).await
    }

    pub async fn send_airgap_renewal_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        current_key_expires: &str,
        renewed_through: &str,
    ) -> Result<()> {
        self.send(
            to,
            &AirgapRenewal {
                plan_name,
                current_key_expires,
                renewed_through,
            },
        )
        .await
    }

    pub async fn send_self_hosted_payment_failed_email(
        &self,
        to: EmailAddress,
        key_expires: &str,
        air_gapped: bool,
    ) -> Result<()> {
        self.send(
            to,
            &SelfHostedPaymentFailed {
                key_expires,
                air_gapped,
            },
        )
        .await
    }

    pub async fn send_payment_action_required_email(
        &self,
        to: EmailAddress,
        hosted_invoice_url: Option<String>,
    ) -> Result<()> {
        let cta_href = hosted_invoice_url.unwrap_or_else(|| links::SETTINGS_BILLING.to_string());
        self.send(
            to,
            &PaymentActionRequired {
                cta_href: &cta_href,
            },
        )
        .await
    }

    /// A plan change that credits more than it charges. Nothing is payable, so
    /// this says what the credit is and where it goes rather than presenting a
    /// negative invoice.
    pub async fn send_invoice_credited_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        invoice: &BillingInvoice,
    ) -> Result<()> {
        let credit = format_cents(invoice.total_cents.abs(), &invoice.currency);
        self.send(
            to,
            &InvoiceCredited {
                plan_name,
                credit: &credit,
            },
        )
        .await
    }

    /// A sent invoice for a self-hosted licence was finalized. Stripe mails the
    /// document; this says what it covers and that the licence keeps working
    /// until it is paid.
    pub async fn send_invoice_issued_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        invoice: &BillingInvoice,
        po_number: Option<String>,
    ) -> Result<()> {
        let amount = format_cents(invoice.amount_due_cents, &invoice.currency);
        let due_date = invoice.due_date.map(format_timestamp).unwrap_or_default();
        let cta_href = invoice
            .hosted_invoice_url
            .0
            .clone()
            .unwrap_or_else(|| links::SETTINGS_BILLING.to_string());
        self.send(
            to,
            &InvoiceIssued {
                plan_name,
                amount: &amount,
                due_date: &due_date,
                po_number: po_number.as_deref(),
                cta_href: &cta_href,
            },
        )
        .await
    }

    /// Stripe refused to finalize a licence invoice, so it was never issued.
    pub async fn send_invoice_finalization_failed_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        reason: &str,
    ) -> Result<()> {
        self.send(to, &InvoiceFinalizationFailed { plan_name, reason })
            .await
    }

    /// A sent invoice passed its due date. The licence still has its grace
    /// period, so this names the date the key stops rather than the due date.
    pub async fn send_invoice_overdue_email(
        &self,
        to: EmailAddress,
        plan_name: &str,
        invoice: &BillingInvoice,
        po_number: Option<String>,
    ) -> Result<()> {
        let amount = format_cents(invoice.amount_due_cents, &invoice.currency);
        let due_date = invoice.due_date.map(format_timestamp).unwrap_or_default();
        let key_expires = invoice
            .provisional_paid_through()
            .map(format_timestamp)
            .unwrap_or_default();
        let cta_href = invoice
            .hosted_invoice_url
            .0
            .clone()
            .unwrap_or_else(|| links::SETTINGS_BILLING.to_string());
        self.send(
            to,
            &InvoiceOverdue {
                plan_name,
                amount: &amount,
                due_date: &due_date,
                key_expires: &key_expires,
                po_number: po_number.as_deref(),
                cta_href: &cta_href,
            },
        )
        .await
    }

    pub async fn send_usage_summary_email(
        &self,
        to: EmailAddress,
        invoice: &BillingInvoice,
    ) -> Result<()> {
        // Use line item period (actual service dates), not invoice-level period
        // (which is when items were added to the invoice)
        let period = invoice
            .line_items
            .first()
            .map(|item| format_invoice_period(item.period_start, item.period_end))
            .unwrap_or_else(|| format_invoice_period(invoice.period_start, invoice.period_end));
        let invoice_date = format_timestamp(invoice.created_at);

        // `amount_paid` already reflects discounts, account credits and pause
        // credits, so this total is authoritative — but we never re-render line
        // items here, because a hand-built table won't reconcile against those
        // separate Stripe credit lines. The canonical breakdown is the invoice
        // itself: attach the PDF, falling back to the hosted link if Stripe
        // hasn't rendered the PDF yet.
        let total = format_cents(invoice.amount_paid_cents, &invoice.currency);
        let attachment = self.fetch_invoice_pdf(invoice).await;

        self.send(
            to,
            &UsageSummary {
                period: &period,
                invoice_date: &invoice_date,
                total: &total,
                attachment,
                hosted_invoice_url: invoice.hosted_invoice_url.as_deref(),
            },
        )
        .await
    }

    /// Best-effort fetch of the Stripe invoice PDF for attaching. Stripe
    /// renders the PDF lazily and `invoice_pdf` is a public signed link, so we
    /// GET it directly with a short timeout; any miss (not ready, slow, error)
    /// returns `None` and the caller falls back to the hosted invoice URL.
    async fn fetch_invoice_pdf(&self, invoice: &BillingInvoice) -> Option<EmailAttachment> {
        let url = invoice.invoice_pdf.as_deref()?;
        let response = self
            .http
            .get(url)
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let bytes = response.bytes().await.ok()?;
        Some(EmailAttachment {
            filename: format!("scanopy-invoice-{}.pdf", invoice.stripe_invoice_id),
            content_type: "application/pdf".to_string(),
            bytes: bytes.to_vec(),
        })
    }

    // ========================================================================
    // Daemon emails
    // ========================================================================

    pub async fn send_install_command_email(
        &self,
        to: EmailAddress,
        install_command: &str,
        target: InstallTarget<'_>,
    ) -> Result<()> {
        self.send(
            to,
            &InstallCommand {
                install_command,
                target,
            },
        )
        .await
    }

    // ========================================================================
    // Digest email
    // ========================================================================

    /// Send a per-discovery-session digest. Routed through the same transport
    /// as every other email.
    pub async fn send_discovery_digest_email(
        &self,
        to: EmailAddress,
        payload: &DiscoveryDigestPayload,
    ) -> Result<()> {
        self.send(
            to,
            &DiscoveryDigest {
                payload,
                base_url: &self.public_url,
            },
        )
        .await
    }

    /// Counts of entities discovered/created during the trial, plus how many
    /// days have elapsed since `trial_started_at` (Stripe's `trial_start`), or
    /// since org creation when Stripe gave none. Used to populate the
    /// trial-ending email.
    async fn compute_trial_recap_metrics(
        &self,
        org_id: Uuid,
        trial_started_at: Option<DateTime<Utc>>,
    ) -> Result<TrialRecapMetrics> {
        let org = self
            .organization_service
            .get_by_id(&org_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("Organization not found"))?;

        let sites = self
            .site_service
            .get_all(StorableFilter::<Site>::new_from_org_id(&org_id))
            .await?;
        let sites_count = sites.len() as u64;
        let site_ids: Vec<Uuid> = sites.iter().map(|n| n.id).collect();

        // count_for_sites narrows SCD2 entities to live rows so snapshot
        // closed-copies don't inflate digest counts.
        let hosts_count = self.host_service.count_for_sites(&site_ids).await?;

        let services_count = self.service_service.count_for_sites(&site_ids).await?;

        let daemons_count = self.daemon_service.count_for_sites(&site_ids).await?;

        let trial_started_at = trial_started_at.unwrap_or(org.created_at);
        let days_into_trial = (crate::server::shared::clock::now() - trial_started_at).num_days();

        Ok(TrialRecapMetrics {
            hosts_count,
            sites_count,
            daemons_count,
            services_count,
            days_into_trial,
        })
    }

    /// Get the owner email for an organization
    pub async fn get_owner_email(&self, org_id: &Uuid) -> Result<EmailAddress> {
        let owners = self.user_service.get_organization_owners(org_id).await?;
        let owner = owners
            .first()
            .ok_or_else(|| anyhow::anyhow!("No owner found for organization {}", org_id))?;
        Ok(owner.base.email.clone())
    }
}

/// True when an org on `plan` is locked out of this cloud app because it
/// bought a self-hosted license here and runs Scanopy on its own server.
/// The same two signals as the lock in `auth/middleware/billing.rs`.
///
/// The deployment clause is what keeps this off the customer's own
/// server: there the org holds the very same plan (`plan_for_license`),
/// and its daemon, digest and limit emails are the ones that matter.
pub fn self_hosted_plan_locked(deployment_type: DeploymentType, plan: BillingPlan) -> bool {
    !deployment_type.is_self_hosted() && plan.license_plan().is_some()
}

/// Format a plan's base price for display in emails (e.g. "$14.99/mo")
pub fn format_plan_price(plan: &BillingPlan) -> String {
    let config = plan.config();
    let amount = format_cents(config.base_cents, "usd");
    match config.rate {
        BillingRate::Month => format!("{}/mo", amount),
        BillingRate::Year => format!("{}/yr", amount),
    }
}

/// Format an amount in cents to a display string (e.g. 2999 → "$29.99")
pub fn format_cents(amount: i64, currency: &str) -> String {
    let dollars = amount as f64 / 100.0;
    match currency {
        "usd" => format!("${:.2}", dollars),
        _ => format!("{:.2} {}", dollars, currency.to_uppercase()),
    }
}

/// Format a chrono timestamp into "February 22, 2026"
pub(crate) fn format_timestamp(dt: chrono::DateTime<chrono::Utc>) -> String {
    dt.format("%B %-d, %Y").to_string()
}

/// Format invoice period timestamps into a human-readable range
fn format_invoice_period(
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> String {
    format!(
        "{} – {}",
        start.format("%b %-d, %Y"),
        end.format("%b %-d, %Y")
    )
}
