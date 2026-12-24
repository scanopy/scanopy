//! What a pass reads: a few counts for every organization at once, then the state of each
//! organization that can have an email due.

use super::*;

/// A count a plan limits, read for the plan-limit emails.
pub(super) struct LimitCount {
    pub(super) resource: LimitResource,
    pub(super) count: u64,
    pub(super) limit: Option<u64>,
    pub(super) has_overage: bool,
}

/// What every organization's plan limits, each count by organization id. Read once per pass.
pub(super) struct PlanUsage {
    hosts: HashMap<Uuid, u64>,
    sites: HashMap<Uuid, u64>,
    seats: HashMap<Uuid, u64>,
}

/// What a pass reads of one org that can have an email due.
pub(super) struct OrgSnapshot {
    pub(super) org: Organization,
    pub(super) users: Vec<User>,
    /// The first owner.
    pub(super) owner: Option<Uuid>,
    /// Empty when no Issue email can be due, as are the fields read from the Issues.
    pub(super) issues: Vec<IssueEntry>,
    pub(super) listed: BTreeMap<IssueKey, IssuePriority>,
    /// Each listed Issue's date, which sets a Deadline Issue's alert window.
    pub(super) deadlines: BTreeMap<IssueKey, DateTime<Utc>>,
    pub(super) sites: Vec<IssueSite>,
    /// The user who installed each daemon an Issue names, when still in the org.
    pub(super) installers: HashMap<Uuid, Uuid>,
    /// `None` when the Setup digest isn't due.
    pub(super) setup: Option<SetupSnapshot>,
    /// Empty for an org locked to its license on Scanopy Cloud, whose limits govern its own
    /// server.
    pub(super) limits: Vec<LimitCount>,
    /// What the emails read from the org's row and `limits` are due to tell the owner.
    pub(super) owner_notices: Vec<(ScheduledEmail, Covers)>,
}

/// What the Setup digest says of one org.
pub(super) struct SetupSnapshot {
    /// The steps the digest lists ([`setup_steps`]).
    pub(super) steps: Vec<SetupLine>,
    /// The Open steps on the list, which the digest's subject counts.
    pub(super) steps_left: usize,
    /// A license-plan org on Scanopy Cloud, whose one step is its server.
    pub(super) license_server: bool,
}

impl OrgSnapshot {
    pub(super) fn user(&self, id: &Uuid) -> Option<&User> {
        self.users.iter().find(|user| user.id == *id)
    }

    /// The owner, then the installer of each daemon `entries` names.
    pub(super) fn issue_recipients<'a>(
        &self,
        entries: impl Iterator<Item = &'a IssueEntry>,
    ) -> Vec<Uuid> {
        recipients(
            self.owner,
            entries
                .filter_map(|entry| entry.item.daemon_id())
                .filter_map(|daemon_id| self.installers.get(&daemon_id).copied()),
        )
    }
}

impl EmailDispatchService {
    /// Every organization's plan usage, in three queries however many there are.
    pub(super) async fn plan_usage(&self) -> Result<PlanUsage> {
        let sites = self
            .site_service
            .get_all(StorableFilter::<Site>::new_for_server_wide_job())
            .await?;
        let hosts_by_site: HashMap<Uuid, u64> = self
            .host_service
            .count_by_id(
                StorableFilter::<Host>::new_for_server_wide_job().live(),
                "hosts.site_id",
            )
            .await?
            .into_iter()
            .collect();
        let seats = self
            .user_service
            .count_by_id(
                StorableFilter::<User>::new_for_server_wide_job(),
                "users.organization_id",
            )
            .await?;
        let mut usage = PlanUsage {
            hosts: HashMap::new(),
            sites: HashMap::new(),
            seats: seats.into_iter().collect(),
        };
        for site in sites {
            let organization_id = site.base.organization_id;
            *usage.sites.entry(organization_id).or_default() += 1;
            *usage.hosts.entry(organization_id).or_default() +=
                hosts_by_site.get(&site.id).copied().unwrap_or_default();
        }
        Ok(usage)
    }

    /// `org`'s counts against its plan's limits. Empty for an org locked to its license.
    pub(super) fn limit_counts(&self, org: &Organization, usage: &PlanUsage) -> Vec<LimitCount> {
        let plan = org.base.plan;
        if self_hosted_plan_locked(self.deployment_type, plan) {
            return Vec::new();
        }
        let config = plan.config();
        LimitResource::iter()
            .map(|resource| {
                let (counts, limit, overage) = match resource {
                    LimitResource::Hosts => (&usage.hosts, plan.host_limit(), config.host_cents),
                    LimitResource::Sites => (&usage.sites, plan.site_limit(), config.site_cents),
                    LimitResource::Seats => (&usage.seats, plan.seat_limit(), config.seat_cents),
                };
                LimitCount {
                    resource,
                    count: counts.get(&org.id).copied().unwrap_or_default(),
                    limit,
                    has_overage: overage.is_some(),
                }
            })
            .collect()
    }

    /// What the emails that can be due for `org` at `now` need. `None`, with nothing read, when
    /// its row and `limits` show that none can be.
    pub(super) async fn snapshot(
        &self,
        org: Organization,
        limits: Vec<LimitCount>,
        now: DateTime<Utc>,
    ) -> Result<Option<OrgSnapshot>> {
        let notifications = &org.base.notifications;
        // The hourly sweep records the open Issues just before the pass, so an org it recorded
        // none for has no Issue to send.
        let reads_issues = may_be_stuck(notifications, now)
            || (!notifications.issues_open.is_empty()
                && digest_due(notifications.issue_digest_sent_at, now));
        let reads_setup = setup_digest_due(org.created_at, notifications.setup_digest_sent_at, now);
        let owner_notices = self.owner_notices(&org, &limits, now);
        let reads_users = reads_issues
            || reads_setup
            || !self.terms_updates(now).is_empty()
            || !owner_notices.is_empty();
        if !reads_users {
            return Ok(None);
        }

        let users = self
            .user_service
            .get_all(StorableFilter::<User>::new_from_org_id(&org.id))
            .await?;
        let owner = users
            .iter()
            .filter(|user| user.base.permissions == UserOrgPermissions::Owner)
            .min_by_key(|user| user.created_at)
            .map(|user| user.id);

        let (issues, sites) = if reads_issues {
            let ctx = self.issue_service.gather(&org, None).await?;
            (IssueService::list(&ctx), ctx.sites)
        } else {
            (Vec::new(), Vec::new())
        };
        let setup = if reads_setup {
            Some(self.setup_snapshot(&org).await?)
        } else {
            None
        };

        Ok(Some(OrgSnapshot {
            listed: listed(&issues),
            deadlines: deadlines(&issues),
            installers: self.installers(&issues, &users).await?,
            sites,
            org,
            users,
            owner,
            issues,
            setup,
            limits,
            owner_notices,
        }))
    }

    /// The user in `users` who installed each daemon `issues` name.
    async fn installers(
        &self,
        issues: &[IssueEntry],
        users: &[User],
    ) -> Result<HashMap<Uuid, Uuid>> {
        let daemon_ids: Vec<Uuid> = issues
            .iter()
            .filter_map(|entry| entry.item.daemon_id())
            .collect();
        if daemon_ids.is_empty() {
            return Ok(HashMap::new());
        }
        Ok(self
            .daemon_service
            .get_all(StorableFilter::<Daemon>::new_from_entity_ids(&daemon_ids))
            .await?
            .into_iter()
            .map(|daemon| (daemon.id, daemon.base.user_id))
            .filter(|(_, installer)| users.iter().any(|user| user.id == *installer))
            .collect())
    }

    async fn setup_snapshot(&self, org: &Organization) -> Result<SetupSnapshot> {
        // The sweep's view: the owner can act on every step, and a sweep passes every write check.
        let ctx = self.setup_service.gather(org, None).await?;
        let entries = SetupService::list(&ctx);
        Ok(SetupSnapshot {
            steps: setup_steps(&entries, |item_type| ctx.list_rank(item_type))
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
                .collect(),
            steps_left: entries
                .iter()
                .filter(|entry| entry.state == SetupItemState::Open)
                .count(),
            license_server: ctx.license_server.is_some(),
        })
    }
}
