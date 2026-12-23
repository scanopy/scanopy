//! The dispatch pass: reads each org's state, lists the emails due, and claims and sends them in
//! priority order.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use strum::IntoEnumIterator;
use uuid::Uuid;

use super::due::{limit_level, setup_digest_due, setup_steps, terms_due};
use super::render::{IssueLists, Rendered, RenderedIssue};
use super::{Candidate, Covers, DispatchPass, LimitResource, ScheduledEmail, deferred, queue};
use crate::server::{
    auth::{access_service::AccessService, middleware::auth::AuthenticatedEntity},
    billing::{service::BillingService, types::base::PlanStatus},
    config::DeploymentType,
    daemons::service::DaemonService,
    email::{
        messages::{
            AnnualRenewalReminder, ComingCharge, ConvertingLicense, InlineImage, SetupLine,
            TrialConverting, links,
        },
        rate_limit,
        service::{EmailService, format_timestamp, self_hosted_plan_locked},
    },
    hosts::service::HostService,
    issues::{
        email::{digest_due, issue_line, recipients},
        items::IssueSite,
        service::IssueService,
        sweep::{Account, deadlines, listed, record_stuck, stuck},
        types::{IssueEntry, IssueKey, IssuePriority},
    },
    license::types::LicenseKeyType,
    organizations::{
        r#impl::base::{LimitNotificationLevel, Organization},
        service::OrganizationService,
    },
    release_notes::terms::TermsCatalog,
    setup::{
        service::SetupService,
        types::{SetupItemDiscriminants, SetupItemState},
    },
    shared::{
        events::{
            traits::{Event, OrgScope},
            types::UpdateReason,
        },
        services::traits::{CrudService, EventBusService},
        storage::{
            filter::StorableFilter,
            lock::{LockError, LockKey},
        },
        types::metadata::{EntityMetadataProvider, TypeMetadataProvider},
    },
    sites::{r#impl::Site, service::SiteService},
    users::{
        r#impl::{base::User, permissions::UserOrgPermissions},
        service::UserService,
    },
};

/// How long a notice waits for Stripe before it names the plan's price instead.
const PREVIEW_TIMEOUT: StdDuration = StdDuration::from_secs(10);

/// How many days before the charge a notice stops waiting for Stripe's amount and names the plan's
/// price.
const PREVIEW_RETRY_UNTIL_DAYS: i64 = 3;

/// After this many sends of a notice with no answer from the relay, it is tried once a day: the relay
/// may be delivering each one.
const UNANSWERED_BEFORE_DAILY: u32 = 3;

/// A notice of a charge: the organization, the email and the date it is for.
type NoticeKey = (Uuid, ScheduledEmail, DateTime<Utc>);

/// Sends of one notice that got no answer from the relay.
struct Unanswered {
    sends: u32,
    last: DateTime<Utc>,
}

/// Sends the scheduled emails ([`ScheduledEmail`]).
pub struct EmailDispatchService {
    /// `None` on a server without email: the pass still claims what is due, so the markers and
    /// the Stuck reports move as they would with email.
    email_service: Option<Arc<EmailService>>,
    /// `None` on a server without Stripe: a notice of a coming charge names the plan's price.
    billing_service: Option<Arc<BillingService>>,
    organization_service: Arc<OrganizationService>,
    user_service: Arc<UserService>,
    daemon_service: Arc<DaemonService>,
    site_service: Arc<SiteService>,
    host_service: Arc<HostService>,
    issue_service: Arc<IssueService>,
    setup_service: Arc<SetupService>,
    /// Builds each Issue email recipient's access, which decides the Issues they are sent.
    access_service: Arc<AccessService>,
    deployment_type: DeploymentType,
    terms: &'static TermsCatalog,
    /// Paces the pass's sends at half the relay's rate, so other email keeps the rest.
    bulk_limiter: DefaultDirectRateLimiter,
    /// Held in memory: a restart starts the count again.
    unanswered: Mutex<HashMap<NoticeKey, Unanswered>>,
}

/// What Stripe says of the charge a notice would announce.
enum ChargeAhead {
    Coming(ComingCharge),
    Nothing,
    /// Stripe couldn't be read, and the notice can wait for a pass that reads it.
    Unknown,
}

/// A count a plan limits, read for the plan-limit emails.
struct LimitCount {
    resource: LimitResource,
    count: u64,
    limit: Option<u64>,
    has_overage: bool,
}

/// What a pass reads of one org.
struct OrgSnapshot {
    org: Organization,
    users: Vec<User>,
    /// The first owner.
    owner: Option<Uuid>,
    issues: Vec<IssueEntry>,
    listed: BTreeMap<IssueKey, IssuePriority>,
    /// Each listed Issue's date, which sets a Deadline Issue's alert window.
    deadlines: BTreeMap<IssueKey, DateTime<Utc>>,
    sites: Vec<IssueSite>,
    /// The user who installed each daemon an Issue names, when still in the org.
    installers: HashMap<Uuid, Uuid>,
    /// The Setup steps the digest lists ([`setup_steps`]).
    setup_steps: Vec<SetupLine>,
    /// The Open steps on the list, which the digest's subject counts.
    setup_steps_left: usize,
    /// A license-plan org on Scanopy Cloud, whose one step is its server.
    license_server: bool,
    /// Empty for an org locked to its license on Scanopy Cloud, whose limits govern its own
    /// server.
    limits: Vec<LimitCount>,
}

impl OrgSnapshot {
    fn user(&self, id: &Uuid) -> Option<&User> {
        self.users.iter().find(|user| user.id == *id)
    }

    /// The owner, then the installer of each daemon `entries` names.
    fn issue_recipients<'a>(&self, entries: impl Iterator<Item = &'a IssueEntry>) -> Vec<Uuid> {
        recipients(
            self.owner,
            entries
                .filter_map(|entry| entry.item.daemon_id())
                .filter_map(|daemon_id| self.installers.get(&daemon_id).copied()),
        )
    }
}

impl EmailDispatchService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        email_service: Option<Arc<EmailService>>,
        billing_service: Option<Arc<BillingService>>,
        organization_service: Arc<OrganizationService>,
        user_service: Arc<UserService>,
        daemon_service: Arc<DaemonService>,
        site_service: Arc<SiteService>,
        host_service: Arc<HostService>,
        issue_service: Arc<IssueService>,
        setup_service: Arc<SetupService>,
        access_service: Arc<AccessService>,
        deployment_type: DeploymentType,
        bulk_quota: Quota,
    ) -> Self {
        Self {
            email_service,
            billing_service,
            organization_service,
            user_service,
            daemon_service,
            site_service,
            host_service,
            issue_service,
            setup_service,
            access_service,
            deployment_type,
            terms: TermsCatalog::embedded(),
            bulk_limiter: RateLimiter::direct(bulk_quota),
            unanswered: Mutex::default(),
        }
    }

    /// The same service reading terms updates from `terms` instead of the ones this build carries.
    pub fn with_terms_catalog(mut self, terms: &'static TermsCatalog) -> Self {
        self.terms = terms;
        self
    }

    /// One pass at `now`. Returns how many emails went out. A container that finds another
    /// container's pass running skips this one.
    pub async fn run_pass(&self, now: DateTime<Utc>) -> Result<usize> {
        let guard = match self
            .user_service
            .storage()
            .session_lock(LockKey::EmailDispatch, StdDuration::ZERO)
            .await
        {
            Ok(guard) => guard,
            Err(LockError::Timeout(..)) => {
                tracing::info!("Another server is running the email dispatch pass");
                return Ok(0);
            }
            Err(e) => return Err(e.into()),
        };
        let result = self.run_locked(now).await;
        guard.release().await?;
        result
    }

    async fn run_locked(&self, now: DateTime<Utc>) -> Result<usize> {
        let organizations = self
            .organization_service
            .get_all(StorableFilter::<Organization>::new())
            .await?;
        let mut pass = DispatchPass::new();
        let mut sent = 0;
        for org in organizations {
            let organization_id = org.id;
            match self.dispatch_org(org, &mut pass, now).await {
                Ok(count) => sent += count,
                // A relay that keeps refusing (a daily quota, an outage) stops the pass, and the
                // next one sends what is still due. The email in flight
                // is lost unless `release` puts it back to due.
                Err(e) if rate_limit::is_transient(&e) => {
                    tracing::error!(error = %e, sent, "The relay keeps refusing; the next dispatch pass sends the rest");
                    break;
                }
                Err(e) => tracing::warn!(
                    organization_id = %organization_id,
                    error = %e,
                    "Email dispatch failed for an organization"
                ),
            }
        }
        Ok(sent)
    }

    async fn dispatch_org(
        &self,
        org: Organization,
        pass: &mut DispatchPass,
        now: DateTime<Utc>,
    ) -> Result<usize> {
        let snapshot = self.snapshot(org).await?;
        self.lower_limit_markers(&snapshot).await?;
        let mut sent = 0;
        for candidate in queue(self.due(&snapshot, now)) {
            if self.email_service.is_some() && deferred(&candidate, &pass.served) {
                continue;
            }
            // Read before the claim: a notice skipped here stays due, so a charge that comes back (a
            // resumed subscription, a discount that ends) still gets one.
            let charge = match candidate.covers.charge_date() {
                Some(expected_at) => {
                    if self.waits_a_day(
                        &(candidate.organization_id, candidate.email, expected_at),
                        now,
                    ) {
                        continue;
                    }
                    // An air-gapped key stops with or without a charge, so its owner is always told.
                    let key_stops = matches!(candidate.covers, Covers::PaidThrough(_));
                    match self.charge_ahead(&snapshot.org, expected_at, now).await {
                        ChargeAhead::Coming(charge) if key_stops || !charge.is_free() => {
                            Some(charge)
                        }
                        ChargeAhead::Nothing if key_stops => None,
                        _ => continue,
                    }
                }
                None => None,
            };
            let Some(claimed) = self.claim(&snapshot, &candidate, now).await? else {
                continue;
            };
            let Some(email_service) = &self.email_service else {
                continue;
            };
            let rendered = self.render(&snapshot, &candidate, &claimed, charge)?;
            for recipient in &candidate.recipients {
                let Some(user) = snapshot.user(recipient) else {
                    continue;
                };
                let lists = self.issue_lists_for(&rendered, user).await?;
                let Some(email) = rendered.email_for(user, &lists) else {
                    continue;
                };
                self.bulk_limiter.until_ready().await;
                match email_service
                    .send_scheduled(user.base.email.clone(), email.as_ref(), pass)
                    .await
                {
                    Ok(true) => {
                        sent += 1;
                        pass.served.insert(user.id);
                    }
                    Ok(false) => {}
                    // The relay may take it later.
                    Err(e) if rate_limit::is_transient(&e) => {
                        self.release(&snapshot, user, &candidate.covers).await?;
                        return Err(e);
                    }
                    // A notice of a charge is sent on a later pass, even when a timeout leaves it
                    // unknown whether the relay took it: two notices are better than none. Any other
                    // email is not retried: its claim stands.
                    Err(e) => {
                        let charge_date = candidate.covers.charge_date();
                        let retried = charge_date.is_some() && !rate_limit::is_refused(&e);
                        if let Some(date) = charge_date
                            && rate_limit::is_unanswered(&e)
                        {
                            self.count_unanswered(
                                (candidate.organization_id, candidate.email, date),
                                now,
                            );
                        }
                        tracing::warn!(
                            user_id = %user.id,
                            email = ?candidate.email,
                            retried,
                            error = %e,
                            "Scheduled email not sent"
                        );
                        if retried {
                            self.release(&snapshot, user, &candidate.covers).await?;
                        }
                    }
                }
            }
        }
        Ok(sent)
    }

    fn count_unanswered(&self, notice: NoticeKey, now: DateTime<Utc>) {
        let mut unanswered = self.unanswered.lock().unwrap();
        // A notice whose date has passed is never due again.
        unanswered.retain(|(_, _, date), _| *date > now);
        let entry = unanswered.entry(notice).or_insert(Unanswered {
            sends: 0,
            last: now,
        });
        entry.sends += 1;
        entry.last = now;
    }

    /// Whether `notice` went unanswered [`UNANSWERED_BEFORE_DAILY`] times, the last under a day ago.
    fn waits_a_day(&self, notice: &NoticeKey, now: DateTime<Utc>) -> bool {
        self.unanswered
            .lock()
            .unwrap()
            .get(notice)
            .is_some_and(|unanswered| {
                unanswered.sends >= UNANSWERED_BEFORE_DAILY
                    && now - unanswered.last < Duration::days(1)
            })
    }

    /// The charge a notice announces for `expected_at`, with what Stripe would bill.
    async fn charge_ahead(
        &self,
        org: &Organization,
        expected_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> ChargeAhead {
        if !org.expects_renewal() {
            return ChargeAhead::Nothing;
        }
        let charge = ComingCharge {
            plan: org.base.plan,
            bills_by_invoice: org.base.bills_by_invoice,
            expected_at,
            upcoming: None,
        };
        let (Some(billing_service), Some(_)) = (&self.billing_service, &self.email_service) else {
            return ChargeAhead::Coming(charge);
        };
        let upcoming =
            tokio::time::timeout(PREVIEW_TIMEOUT, billing_service.upcoming_invoice(org)).await;
        match upcoming.map_err(anyhow::Error::from).and_then(|read| read) {
            Ok(Some(invoice)) => {
                if invoice.bills_at.date_naive() != expected_at.date_naive() {
                    tracing::warn!(
                        organization_id = %org.id,
                        %expected_at,
                        bills_at = %invoice.bills_at,
                        "Stripe bills on another date than the organization's row; the notice names Stripe's"
                    );
                }
                ChargeAhead::Coming(ComingCharge {
                    upcoming: Some(invoice),
                    ..charge
                })
            }
            Ok(None) => {
                tracing::info!(
                    organization_id = %org.id,
                    %expected_at,
                    "Stripe has no charge ahead"
                );
                ChargeAhead::Nothing
            }
            // A later pass may read the amount, until the notice can't wait and names the plan's
            // price. The row can't say whether a paused subscription is charged, so its notice
            // waits for Stripe however long that takes.
            Err(e) => {
                let waits = org.base.plan_status == Some(PlanStatus::Paused)
                    || expected_at - now > Duration::days(PREVIEW_RETRY_UNTIL_DAYS);
                tracing::warn!(
                    organization_id = %org.id,
                    %expected_at,
                    waits,
                    error = %e,
                    "Could not read the next invoice from Stripe"
                );
                if waits {
                    ChargeAhead::Unknown
                } else {
                    ChargeAhead::Coming(charge)
                }
            }
        }
    }

    /// Put an unsent notice back to due, so the next pass sends it: a terms notice, or a notice
    /// of a coming charge, which can't be dropped the way a digest can. Any other email stays
    /// claimed. A marker something else has moved since the claim is left alone.
    async fn release(&self, snapshot: &OrgSnapshot, user: &User, covers: &Covers) -> Result<()> {
        if let Covers::TermsVersion(version) = covers {
            return self
                .user_service
                .release_terms_notice(&user.id, *version, user.base.terms_notice_version)
                .await;
        }
        if covers.charge_date().is_none() {
            return Ok(());
        }
        let Some(mut locked) = self
            .organization_service
            .lock_for_update(snapshot.org.id)
            .await?
        else {
            return Ok(());
        };
        let mut before = snapshot.org.base.notifications.clone();
        let previous = covers
            .date_marker(&mut before)
            .and_then(|(marker, _)| *marker);
        match covers.date_marker(&mut locked.org.base.notifications) {
            Some((marker, claimed)) if *marker == Some(claimed) => *marker = previous,
            _ => {
                locked.release().await?;
                return Ok(());
            }
        }
        locked
            .save(
                AuthenticatedEntity::System,
                UpdateReason::OrganizationNotificationRecorded,
            )
            .await?;
        Ok(())
    }

    /// The Issues `user` may read of `rendered`, by the access a session of theirs holds: their
    /// role and their sites. Empty for an email that lists no Issue, with no access read.
    async fn issue_lists_for(&self, rendered: &Rendered<'_>, user: &User) -> Result<IssueLists> {
        if !matches!(rendered, Rendered::Issues { .. }) {
            return Ok(IssueLists::default());
        }
        let reader = AuthenticatedEntity::User {
            user_id: user.id,
            organization_id: user.base.organization_id,
            permissions: user.base.permissions,
            access: self.access_service.user_access(user).await?,
            email: user.base.email.clone(),
            email_verified: user.base.email_verified,
            terms_accepted_at: user.base.terms_accepted_at,
        };
        Ok(rendered.issue_lists(|issue| issue.readable_by(&reader)))
    }

    async fn snapshot(&self, org: Organization) -> Result<OrgSnapshot> {
        let issue_ctx = self.issue_service.gather(&org, None).await?;
        let issues = IssueService::list(&issue_ctx);
        // The sweep's view: the owner can act on every step, and a sweep passes every write check.
        let setup_ctx = self.setup_service.gather(&org, None).await?;
        let setup_entries = SetupService::list(&setup_ctx);
        let setup_steps_left = setup_entries
            .iter()
            .filter(|entry| entry.state == SetupItemState::Open)
            .count();
        let setup_lines = setup_steps(&setup_entries, |item_type| setup_ctx.list_rank(item_type))
            .into_iter()
            .map(|entry| {
                let item_type = SetupItemDiscriminants::from(&entry.item);
                SetupLine {
                    name: item_type.name(),
                    description: item_type.description(),
                    action: item_type.action_label(),
                    link: links::app_path(&entry.fix_path),
                    tile: InlineImage::tile(item_type.icon(), item_type.color()),
                }
            })
            .collect();

        let users = self
            .user_service
            .get_all(StorableFilter::<User>::new_from_org_id(&org.id))
            .await?;
        let owner = users
            .iter()
            .filter(|user| user.base.permissions == UserOrgPermissions::Owner)
            .min_by_key(|user| user.created_at)
            .map(|user| user.id);

        let mut installers = HashMap::new();
        for daemon_id in issues.iter().filter_map(|entry| entry.item.daemon_id()) {
            if installers.contains_key(&daemon_id) {
                continue;
            }
            if let Some(daemon) = self.daemon_service.get_by_id(&daemon_id).await?
                && users.iter().any(|user| user.id == daemon.base.user_id)
            {
                installers.insert(daemon_id, daemon.base.user_id);
            }
        }

        let limits = if self_hosted_plan_locked(self.deployment_type, org.base.plan) {
            Vec::new()
        } else {
            self.limit_counts(&org).await?
        };

        Ok(OrgSnapshot {
            listed: listed(&issues),
            deadlines: deadlines(&issues),
            sites: issue_ctx.sites,
            license_server: setup_ctx.license_server.is_some(),
            org,
            users,
            owner,
            issues,
            installers,
            setup_steps: setup_lines,
            setup_steps_left,
            limits,
        })
    }

    async fn limit_counts(&self, org: &Organization) -> Result<Vec<LimitCount>> {
        let plan = org.base.plan;
        let config = plan.config();
        let sites = self
            .site_service
            .get_all(StorableFilter::<Site>::new_from_org_id(&org.id))
            .await?;
        let site_ids: Vec<Uuid> = sites.iter().map(|site| site.id).collect();
        // Live rows only, so snapshot copies don't count against the limit.
        let hosts = self.host_service.count_for_sites(&site_ids).await?;
        let seats = self.user_service.count_for_org(&org.id).await?;
        Ok(LimitResource::iter()
            .map(|resource| match resource {
                LimitResource::Hosts => LimitCount {
                    resource,
                    count: hosts,
                    limit: plan.host_limit(),
                    has_overage: config.host_cents.is_some(),
                },
                LimitResource::Sites => LimitCount {
                    resource,
                    count: sites.len() as u64,
                    limit: plan.site_limit(),
                    has_overage: config.site_cents.is_some(),
                },
                LimitResource::Seats => LimitCount {
                    resource,
                    count: seats,
                    limit: plan.seat_limit(),
                    has_overage: config.seat_cents.is_some(),
                },
            })
            .collect())
    }

    /// Lower the plan-limit marker of each count back under its level, so crossing it again
    /// sends its email again.
    async fn lower_limit_markers(&self, snapshot: &OrgSnapshot) -> Result<()> {
        let lower = |notifications: &mut _| {
            let mut changed = false;
            for limit in &snapshot.limits {
                let level = limit_level(limit.count, limit.limit);
                let marker = limit.resource.marker(notifications);
                if level < *marker {
                    *marker = level;
                    changed = true;
                }
            }
            changed
        };
        if !lower(&mut snapshot.org.base.notifications.clone()) {
            return Ok(());
        }
        let Some(mut locked) = self
            .organization_service
            .lock_for_update(snapshot.org.id)
            .await?
        else {
            return Ok(());
        };
        if lower(&mut locked.org.base.notifications) {
            locked
                .save(
                    AuthenticatedEntity::System,
                    UpdateReason::OrganizationNotificationRecorded,
                )
                .await?;
        } else {
            locked.release().await?;
        }
        Ok(())
    }

    /// Every email due for the org at `now`, from the snapshot and the markers it holds.
    fn due(&self, snapshot: &OrgSnapshot, now: DateTime<Utc>) -> Vec<Candidate> {
        let org = &snapshot.org;
        let notifications = &org.base.notifications;
        let alert = stuck(notifications, &snapshot.listed, &snapshot.deadlines, now);
        let mut due = Vec::new();
        for email in ScheduledEmail::iter() {
            match email {
                ScheduledEmail::UrgentIssueAlert | ScheduledEmail::IssueAlert => {
                    if alert.is_empty()
                        || ScheduledEmail::for_alert(
                            alert.iter().map(|issue| (issue.priority, issue.window)),
                        ) != email
                    {
                        continue;
                    }
                    let keys: Vec<IssueKey> = alert.iter().map(|issue| issue.key.clone()).collect();
                    let recipients = snapshot.issue_recipients(
                        snapshot
                            .issues
                            .iter()
                            .filter(|entry| keys.contains(&entry.key)),
                    );
                    due.push(Candidate {
                        email,
                        organization_id: org.id,
                        recipients,
                        covers: Covers::Issues {
                            alert: keys,
                            digest: false,
                        },
                    });
                }
                ScheduledEmail::IssueDigest => {
                    if snapshot.issues.is_empty()
                        || !digest_due(notifications.issue_digest_sent_at, now)
                    {
                        continue;
                    }
                    due.push(Candidate {
                        email,
                        organization_id: org.id,
                        recipients: snapshot.issue_recipients(snapshot.issues.iter()),
                        covers: Covers::Issues {
                            alert: Vec::new(),
                            digest: true,
                        },
                    });
                }
                // Scanopy Cloud only: a self-hosted server's users have no agreement with Scanopy.
                ScheduledEmail::TermsUpdate => {
                    if self.deployment_type.is_self_hosted() {
                        continue;
                    }
                    for update in self.terms.sending_on(now.date_naive()) {
                        for user in &snapshot.users {
                            if terms_due(user, update) {
                                due.push(Candidate {
                                    email,
                                    organization_id: org.id,
                                    recipients: vec![user.id],
                                    covers: Covers::TermsVersion(update.effective),
                                });
                            }
                        }
                    }
                }
                ScheduledEmail::AirGapKeyExpiring => {
                    if let Some(paid_through) = org.airgap_key_expiring(now)
                        && notifications.airgap_expiry_notified_through != Some(paid_through)
                        && let Some(owner) = snapshot.owner
                    {
                        due.push(Candidate {
                            email,
                            organization_id: org.id,
                            recipients: vec![owner],
                            covers: Covers::PaidThrough(paid_through),
                        });
                    }
                }
                // Scanopy Cloud only: a self-hosted server has no Stripe subscription of its own.
                ScheduledEmail::AnnualRenewalReminder => {
                    if self.deployment_type.is_self_hosted() {
                        continue;
                    }
                    if let Some(renews_at) = org.annual_renewal_due(now)
                        && notifications.renewal_reminder_sent_for != Some(renews_at)
                        && let Some(owner) = snapshot.owner
                    {
                        due.push(Candidate {
                            email,
                            organization_id: org.id,
                            recipients: vec![owner],
                            covers: Covers::RenewalDate(renews_at),
                        });
                    }
                }
                // Scanopy Cloud only, as the renewal reminder.
                ScheduledEmail::TrialConverting => {
                    if self.deployment_type.is_self_hosted() {
                        continue;
                    }
                    if let Some(converts_at) = org.trial_converting(now)
                        && notifications.trial_notice_sent_for != Some(converts_at)
                        && let Some(owner) = snapshot.owner
                    {
                        due.push(Candidate {
                            email,
                            organization_id: org.id,
                            recipients: vec![owner],
                            covers: Covers::TrialEnd(converts_at),
                        });
                    }
                }
                ScheduledEmail::PlanLimitReached | ScheduledEmail::PlanLimitApproaching => {
                    let target = if email == ScheduledEmail::PlanLimitReached {
                        LimitNotificationLevel::Reached
                    } else {
                        LimitNotificationLevel::Approaching
                    };
                    let Some(owner) = snapshot.owner else {
                        continue;
                    };
                    for limit in &snapshot.limits {
                        let level = limit_level(limit.count, limit.limit);
                        let mut stored = notifications.clone();
                        if level == target && level > *limit.resource.marker(&mut stored) {
                            due.push(Candidate {
                                email,
                                organization_id: org.id,
                                recipients: vec![owner],
                                covers: Covers::PlanLimit(limit.resource, level),
                            });
                        }
                    }
                }
                ScheduledEmail::SetupDigest => {
                    if let Some(owner) = snapshot.owner
                        && setup_digest_due(
                            org.created_at,
                            notifications.setup_digest_sent_at,
                            snapshot.setup_steps.len(),
                            now,
                        )
                    {
                        due.push(Candidate {
                            email,
                            organization_id: org.id,
                            recipients: vec![owner],
                            covers: Covers::SetupDigest,
                        });
                    }
                }
            }
        }
        due
    }

    /// Record `candidate` as sent, after checking under the lock that it is still due: another
    /// writer may have moved its marker since the snapshot. Returns what was recorded, which for
    /// an alert merged with the digest can be either part alone, or `None` when nothing was still
    /// due. An Issue alert's claim publishes a Stuck report for each Issue it records.
    async fn claim(
        &self,
        snapshot: &OrgSnapshot,
        candidate: &Candidate,
        now: DateTime<Utc>,
    ) -> Result<Option<Covers>> {
        if let Covers::TermsVersion(version) = candidate.covers {
            let mut claimed = false;
            for user_id in &candidate.recipients {
                claimed |= self
                    .user_service
                    .mark_terms_notified(user_id, version)
                    .await?;
            }
            return Ok(claimed.then_some(candidate.covers.clone()));
        }

        let Some(mut locked) = self
            .organization_service
            .lock_for_update(candidate.organization_id)
            .await?
        else {
            return Ok(None);
        };
        let account = Account::of(&locked.org);
        let created_at = locked.org.created_at;
        let notifications = &mut locked.org.base.notifications;
        let mut reported = Vec::new();
        let claimed = match &candidate.covers {
            Covers::Issues { alert, digest } => {
                reported = stuck(notifications, &snapshot.listed, &snapshot.deadlines, now)
                    .into_iter()
                    .filter(|issue| alert.contains(&issue.key))
                    .collect();
                record_stuck(notifications, &reported);
                let digest = *digest && digest_due(notifications.issue_digest_sent_at, now);
                if digest {
                    notifications.issue_digest_sent_at = Some(now);
                }
                (digest || !reported.is_empty()).then(|| Covers::Issues {
                    alert: reported.iter().map(|issue| issue.key.clone()).collect(),
                    digest,
                })
            }
            Covers::SetupDigest => {
                setup_digest_due(created_at, notifications.setup_digest_sent_at, 1, now).then(
                    || {
                        notifications.setup_digest_sent_at = Some(now);
                        Covers::SetupDigest
                    },
                )
            }
            covers @ (Covers::PaidThrough(_) | Covers::RenewalDate(_) | Covers::TrialEnd(_)) => {
                covers.date_marker(notifications).and_then(|(marker, at)| {
                    (*marker != Some(at)).then(|| {
                        *marker = Some(at);
                        covers.clone()
                    })
                })
            }
            Covers::PlanLimit(resource, level) => {
                let marker = resource.marker(notifications);
                (*marker < *level).then(|| {
                    *marker = *level;
                    candidate.covers.clone()
                })
            }
            Covers::TermsVersion(_) => None,
        };
        if claimed.is_none() {
            locked.release().await?;
            return Ok(None);
        }
        locked
            .save(
                AuthenticatedEntity::System,
                UpdateReason::OrganizationNotificationRecorded,
            )
            .await?;

        let owner_email = snapshot
            .owner
            .and_then(|owner| snapshot.user(&owner))
            .map(|owner| owner.base.email.clone());
        for issue in &reported {
            self.organization_service
                .event_bus()
                .publish(Event::new(
                    OrgScope {
                        organization_id: candidate.organization_id,
                    },
                    issue.operation(&account, owner_email.clone()),
                    AuthenticatedEntity::System,
                ))
                .await;
        }
        Ok(claimed)
    }

    /// Build the email `claimed` records, from the snapshot.
    fn render<'a>(
        &'a self,
        snapshot: &'a OrgSnapshot,
        candidate: &Candidate,
        claimed: &Covers,
        charge: Option<ComingCharge>,
    ) -> Result<Rendered<'a>> {
        let plan = snapshot.org.base.plan;
        Ok(match (candidate.email, claimed, charge) {
            (
                ScheduledEmail::UrgentIssueAlert
                | ScheduledEmail::IssueAlert
                | ScheduledEmail::IssueDigest,
                Covers::Issues { alert, digest },
                _,
            ) => Rendered::Issues {
                issues: snapshot
                    .issues
                    .iter()
                    .map(|entry| RenderedIssue {
                        line: issue_line(entry, &snapshot.sites),
                        issue: &entry.item,
                        in_alert: alert.contains(&entry.key),
                    })
                    .collect(),
                digest: *digest,
            },
            (ScheduledEmail::TermsUpdate, Covers::TermsVersion(version), _) => Rendered::Terms(
                self.terms
                    .get(*version)
                    .ok_or_else(|| anyhow::anyhow!("No terms update effective {version}"))?,
            ),
            (ScheduledEmail::AirGapKeyExpiring, Covers::PaidThrough(paid_through), renewal) => {
                Rendered::AirGap {
                    plan,
                    key_expires: format_timestamp(*paid_through),
                    renewal,
                }
            }
            (ScheduledEmail::AnnualRenewalReminder, Covers::RenewalDate(_), Some(charge)) => {
                Rendered::Renewal(AnnualRenewalReminder { charge })
            }
            (ScheduledEmail::TrialConverting, Covers::TrialEnd(_), Some(charge)) => {
                Rendered::TrialConverting(TrialConverting {
                    charge,
                    can_extend: !snapshot.org.base.trial_extended_used,
                    license: plan.license_plan().map(|_| {
                        if snapshot.org.base.license_key_type == Some(LicenseKeyType::Offline) {
                            ConvertingLicense::AirGapped
                        } else if snapshot.org.runs_a_licensed_server() {
                            ConvertingLicense::Online
                        } else {
                            ConvertingLicense::NoServerYet
                        }
                    }),
                })
            }
            (
                ScheduledEmail::PlanLimitReached | ScheduledEmail::PlanLimitApproaching,
                Covers::PlanLimit(resource, level),
                _,
            ) => {
                let limit = snapshot
                    .limits
                    .iter()
                    .find(|limit| limit.resource == *resource)
                    .ok_or_else(|| anyhow::anyhow!("No count for {}", resource.as_str()))?;
                Rendered::Limit {
                    reached: *level == LimitNotificationLevel::Reached,
                    resource: *resource,
                    count: limit.count,
                    limit: limit.limit.unwrap_or_default(),
                    plan,
                    has_overage: limit.has_overage,
                }
            }
            (ScheduledEmail::SetupDigest, Covers::SetupDigest, _) => Rendered::Setup {
                steps: &snapshot.setup_steps,
                steps_left: snapshot.setup_steps_left,
                license_server: snapshot.license_server,
            },
            (email, covers, _) => anyhow::bail!("{email:?} can't record {covers:?}"),
        })
    }
}
