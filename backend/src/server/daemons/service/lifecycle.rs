//! Construction, limit checks, insecure-URL warning, and host-service dependency injection.
use super::*;
use crate::server::shared::relations as R;
use cidr::IpCidr;

impl DaemonService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        daemon_storage: Arc<GenericPostgresStorage<Daemon>>,
        interfaced_subnet_storage: Arc<GenericPostgresStorage<DaemonInterfacedSubnet>>,
        event_bus: Arc<EventBus>,
        entity_tag_service: Arc<EntityTagService>,
        discovery_service: Arc<DiscoveryService>,
        credential_service: Arc<CredentialService>,
        subnet_service: Arc<SubnetService>,
        vlan_service: Arc<VlanService>,
        site_service: Arc<SiteService>,
        organization_service: Arc<OrganizationService>,
        user_service: Arc<UserService>,
        daemon_api_key_service: Arc<DaemonApiKeyService>,
        daemon_urls: crate::server::daemons::ssrf::DaemonUrlPolicy,
        trusted_ca: Option<&TrustedCaBundle>,
        has_email_service: bool,
    ) -> Self {
        Self {
            daemon_storage,
            interfaced_subnet_storage,
            client: TrustedCaBundle::apply(
                trusted_ca,
                crate::server::daemons::ssrf::daemon_client_builder(
                    crate::server::shared::outbound::local_client()
                        .timeout(Duration::from_secs(10)),
                    daemon_urls,
                ),
            )
            .build()
            .expect("Failed to create HTTP client"),
            event_bus,
            entity_tag_service,
            discovery_service,
            credential_service,
            subnet_service,
            vlan_service,
            site_service,
            organization_service,
            user_service,
            daemon_api_key_service,
            host_service: std::sync::OnceLock::new(),
            poll_semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_POLLS)),
            deployment_type: daemon_urls.deployment_type,
            daemon_urls,
            has_email_service,
            classified_interfaces: Default::default(),
            install_watch: Default::default(),
            live_update_tx: tokio::sync::broadcast::channel(100).0,
        }
    }

    /// Subscribe to daemon check-ins that changed a version or health.
    pub fn subscribe_live_daemon_updates(
        &self,
    ) -> tokio::sync::broadcast::Receiver<crate::server::live_updates::types::LiveDaemonUpdate>
    {
        self.live_update_tx.subscribe()
    }

    /// Subnet ids this daemon has interfaces on, from the
    /// `daemon_interfaced_subnets` junction. Errors degrade to an empty list — a
    /// junction read failure shouldn't fail a whole daemon fetch.
    pub async fn get_interfaced_subnet_ids(&self, daemon_id: &Uuid) -> Vec<Uuid> {
        self.interfaced_subnet_ids(daemon_id)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!(error = ?e, "Failed to load interfaced subnet ids");
                Vec::new()
            })
    }

    /// [`Self::get_interfaced_subnet_ids`], failing on a read error instead of degrading to
    /// empty. Scan targeting uses it: an empty answer would drop the daemon's own networks from
    /// a scan.
    pub async fn interfaced_subnet_ids(&self, daemon_id: &Uuid) -> Result<Vec<Uuid>> {
        let filter =
            StorableFilter::<DaemonInterfacedSubnet>::new_from_uuid_column("daemon_id", daemon_id);
        Ok(self
            .interfaced_subnet_storage
            .get_all_ordered(filter, "subnet_id ASC")
            .await?
            .into_iter()
            .map(|r| r.subnet_id)
            .collect())
    }

    /// The daemon's interfaced subnets on `site_id` that a network scan sweeps: no loopback,
    /// container bridge or `0.0.0.0/0`, each with its CIDR. A scan with routed targets is
    /// dispatched with these and the routed ones, less any of these a routed target sits inside
    /// (see [`resolve_scan_targets`]). Fails rather than degrading, for the reason
    /// [`Self::interfaced_subnet_ids`] gives.
    ///
    /// [`resolve_scan_targets`]: crate::server::discovery::service::resolve_scan_targets
    pub async fn scan_interfaced_subnet_ids(
        &self,
        daemon_id: &Uuid,
        site_id: Uuid,
    ) -> Result<Vec<(Uuid, IpCidr)>> {
        let interfaced = self.interfaced_subnet_ids(daemon_id).await?;
        if interfaced.is_empty() {
            return Ok(Vec::new());
        }
        let filter = StorableFilter::<Subnet>::new_from_site_ids(&[site_id])
            .entity_ids(&interfaced)
            .live();
        Ok(self
            .subnet_service
            .get_all(filter)
            .await?
            .into_iter()
            .filter(|s| s.base.subnet_type.value().0.is_network_scan_eligible())
            .filter(|s| !s.is_organizational_subnet())
            .map(|s| (s.id, *s.base.cidr))
            .collect())
    }

    /// Batch variant of [`Self::get_interfaced_subnet_ids`] for list endpoints
    /// (avoids N+1).
    pub async fn get_interfaced_subnet_ids_batch(
        &self,
        daemon_ids: &[Uuid],
    ) -> std::collections::HashMap<Uuid, Vec<Uuid>> {
        if daemon_ids.is_empty() {
            return std::collections::HashMap::new();
        }
        let filter = StorableFilter::<DaemonInterfacedSubnet>::new_from_uuids_column(
            "daemon_id",
            daemon_ids,
        );
        self.interfaced_subnet_storage
            .get_all_ordered(filter, "daemon_id ASC")
            .await
            .map(|records| {
                let mut map: std::collections::HashMap<Uuid, Vec<Uuid>> =
                    std::collections::HashMap::new();
                for record in records {
                    map.entry(record.daemon_id)
                        .or_default()
                        .push(record.subnet_id);
                }
                map
            })
            .unwrap_or_else(|e| {
                tracing::warn!(error = ?e, "Failed to batch-load interfaced subnet ids");
                std::collections::HashMap::new()
            })
    }

    /// For each of `subnet_ids` that some daemon has an interface on, one such daemon: the
    /// lowest id, so the answer is stable when several share a network. Unlike the lookups above
    /// this one fails rather than degrading to empty, because its callers refuse a range edit on
    /// what it returns and an empty answer would let that edit through.
    pub async fn interfacing_daemon_by_subnet(
        &self,
        subnet_ids: &[Uuid],
    ) -> Result<std::collections::HashMap<Uuid, Uuid>, anyhow::Error> {
        if subnet_ids.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        let filter = StorableFilter::<DaemonInterfacedSubnet>::new_from_uuids_column(
            "subnet_id",
            subnet_ids,
        );
        let records = self
            .interfaced_subnet_storage
            .get_all_ordered(filter, "daemon_id ASC")
            .await?;
        let mut map = std::collections::HashMap::new();
        for record in records {
            map.entry(record.subnet_id).or_insert(record.daemon_id);
        }
        Ok(map)
    }

    /// Replace this daemon's set of interfaced subnets in the
    /// `daemon_interfaced_subnets` junction. Every subnet id must already exist.
    pub async fn set_interfaced_subnet_ids(
        &self,
        daemon_id: &Uuid,
        subnet_ids: &[Uuid],
    ) -> Result<(), ApiError> {
        // Every status report carries the set, and it rarely changes: read it and write only a
        // different one. A failed read falls through to the write.
        let wanted: std::collections::BTreeSet<Uuid> = subnet_ids.iter().copied().collect();
        let filter =
            StorableFilter::<DaemonInterfacedSubnet>::new_from_uuid_column("daemon_id", daemon_id);
        if let Ok(stored) = self
            .interfaced_subnet_storage
            .get_all_ordered(filter, "subnet_id ASC")
            .await
            && stored.len() == wanted.len()
            && stored.iter().all(|row| wanted.contains(&row.subnet_id))
        {
            return Ok(());
        }
        let rows: Vec<DaemonInterfacedSubnet> = wanted
            .iter()
            .map(|subnet_id| DaemonInterfacedSubnet {
                daemon_id: *daemon_id,
                subnet_id: *subnet_id,
            })
            .collect();
        self.interfaced_subnet_storage
            .replace_for(&R::INTERFACED_SUBNET_DAEMON.at(*daemon_id), &rows)
            .await
            .map(|_| ())
            .map_err(|e| {
                ApiError::internal_error(&format!("Failed to save interfaced subnets: {e}"))
            })
    }

    /// Which limit, if any, stops this org adding another daemon. Free comes first, because
    /// verifying an email would not lift it. See [`Self::daemon_limits`].
    pub async fn daemon_limit_reached(
        &self,
        org_id: Uuid,
    ) -> Result<Option<DaemonLimit>, ApiError> {
        let limits = self.daemon_limits(org_id).await?;
        Ok(if limits.plan_required {
            Some(DaemonLimit::PlanRequired)
        } else if limits.email_verification_required {
            Some(DaemonLimit::EmailVerification)
        } else {
            None
        })
    }

    /// Every limit that stops this org adding another daemon. An org gets one daemon while it
    /// is on Free, and one while no owner has verified their email. The first daemon is always
    /// allowed so users can experience core product value. The email limit is never reached on
    /// a server with no email transport, where no owner could receive a verification link.
    ///
    /// Both are reported, not only the first, so a Free org with no verified owner learns
    /// about verification before it upgrades rather than after.
    /// Whether `org_id` is on the demo plan, which `DaemonHealth::of` reads.
    pub async fn org_is_demo(&self, org_id: &Uuid) -> Result<bool, anyhow::Error> {
        Ok(self
            .organization_service
            .get_by_id(org_id)
            .await?
            .is_some_and(|org| org.base.plan.is_demo()))
    }

    /// Whether the org owning `site_id` is on the demo plan. For callers holding daemon rows but
    /// no org, such as the paginated list.
    pub async fn site_is_demo(&self, site_id: &Uuid) -> Result<bool, anyhow::Error> {
        match self.site_service.get_by_id(site_id).await? {
            Some(site) => self.org_is_demo(&site.base.organization_id).await,
            None => Ok(false),
        }
    }

    pub async fn daemon_limits(&self, org_id: Uuid) -> Result<DaemonLimits, ApiError> {
        if !self.org_has_daemon(org_id).await {
            return Ok(DaemonLimits::default());
        }

        let plan_required = self
            .organization_service
            .get_by_id(&org_id)
            .await
            .map_err(|e| ApiError::internal_error(&e.to_string()))?
            .is_some_and(|org| org.base.plan.is_free());

        let email_verification_required = self.has_email_service
            && !self
                .user_service
                .get_organization_owners(&org_id)
                .await
                .map_err(|e| ApiError::internal_error(&e.to_string()))?
                .iter()
                .any(|u| u.base.email_verified);

        Ok(DaemonLimits {
            plan_required,
            email_verification_required,
        })
    }

    /// What the create wizard reads before its first step: every limit on a new daemon and,
    /// while one applies, the daemons on `site_ids` that never connected or stopped checking in.
    /// Deleting one of those is often the step the user needs, rather than an upgrade or a verification.
    pub async fn provision_eligibility(
        &self,
        org_id: Uuid,
        site_ids: &[Uuid],
    ) -> Result<ProvisionEligibility, ApiError> {
        let limits = self.daemon_limits(org_id).await?;
        let inactive_daemons = if limits.refused() && !site_ids.is_empty() {
            self.get_all(StorableFilter::<Daemon>::new_from_site_ids(site_ids))
                .await
                .map_err(|e| ApiError::internal_error(&e.to_string()))?
                .into_iter()
                .filter_map(|d| {
                    DaemonHealth::inactive(&d.base).map(|health| InactiveDaemon {
                        id: d.id,
                        health,
                        name: d.base.name,
                        site_id: d.base.site_id,
                        created_at: d.created_at,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok(ProvisionEligibility {
            email_verification_required: limits.email_verification_required,
            plan_required: limits.plan_required,
            inactive_daemons,
        })
    }

    async fn org_has_daemon(&self, org_id: Uuid) -> bool {
        // Get sites for this org, then count daemons on those sites
        let sites = self
            .site_service
            .get_all(StorableFilter::<Site>::new_from_org_id(&org_id))
            .await
            .unwrap_or_default();

        let site_ids: Vec<Uuid> = sites.iter().map(|n| n.id).collect();
        if site_ids.is_empty() {
            return false;
        }

        !self
            .get_all(StorableFilter::<Daemon>::new_from_site_ids(&site_ids))
            .await
            .unwrap_or_default()
            .is_empty()
    }

    /// Whether any of the org's daemons has ever connected (`last_seen` set). A seeded integrated
    /// daemon that never checked in doesn't count.
    pub async fn org_has_connected_daemon(&self, org_id: Uuid) -> Result<bool, anyhow::Error> {
        let site_ids: Vec<Uuid> = self
            .site_service
            .get_all(StorableFilter::<Site>::new_from_org_id(&org_id))
            .await?
            .iter()
            .map(|site| site.id)
            .collect();
        if site_ids.is_empty() {
            return Ok(false);
        }
        self.exists(
            StorableFilter::<Daemon>::new_from_site_ids(&site_ids)
                .column_is_null("last_seen", false),
        )
        .await
    }

    /// Refuse a new daemon while [`Self::daemon_limit_reached`].
    pub async fn check_daemon_limit(&self, org_id: Uuid) -> Result<(), ApiError> {
        use crate::server::shared::types::error_codes::ErrorCode;
        let code = match self.daemon_limit_reached(org_id).await? {
            None => return Ok(()),
            Some(DaemonLimit::PlanRequired) => ErrorCode::DaemonPlanRequired,
            Some(DaemonLimit::EmailVerification) => ErrorCode::AuthEmailVerificationRequired,
        };
        Err(ApiError::coded(axum::http::StatusCode::FORBIDDEN, code))
    }

    /// Logs a warning if a daemon URL uses HTTP (credentials sent in plaintext).
    /// Does not block — users may have legitimate reasons (VPN, private network).
    pub(crate) fn warn_if_insecure_daemon_url(url: &str) {
        if let Ok(parsed) = url::Url::parse(url)
            && parsed.scheme() != "https"
            && let Some(host) = parsed.host_str()
            && host != "localhost"
            && host != "127.0.0.1"
            && host != "::1"
        {
            tracing::warn!(
                daemon_url = url,
                "Daemon URL uses HTTP — credentials will be sent unencrypted. \
                 Ensure the connection is secured through other means (e.g., VPN, private site)"
            );
        }
    }

    // ========================================================================
    // Dependency injection (for breaking circular dependency with HostService)
    // ========================================================================

    /// Set the host service dependency after construction.
    /// This breaks the circular dependency: HostService needs DaemonService,
    /// and DaemonService needs HostService.
    pub fn set_host_service(&self, service: Arc<HostService>) -> Result<(), Arc<HostService>> {
        self.host_service.set(service)
    }

    /// Takes the daemon off standby, so it picks up the work just queued for it. Grants the same
    /// grace window as the restart reactivation path, so the nightly inactivity check doesn't
    /// put it back on standby before that work completes. A no-op for an active daemon.
    pub async fn wake_from_standby(&self, daemon: &mut Daemon) -> Result<(), anyhow::Error> {
        if !daemon.base.standby {
            return Ok(());
        }
        daemon.base.standby = false;
        daemon.base.standby_cleared_at = Some(crate::server::shared::clock::now());
        self.update(
            daemon,
            AuthenticatedEntity::System,
            UpdateReason::DaemonStandbyChanged,
        )
        .await?;
        Ok(())
    }

    /// Marks an unreachable ServerPoll daemon reachable again, so the poll loop tries it on its
    /// next pass. A daemon that has never connected is being installed, so it is also polled on
    /// the short install interval for a while, and its install report and first contact arrive
    /// within seconds. The caller has checked that the daemon polls in ServerPoll mode.
    pub async fn retry_connection(
        &self,
        daemon: &mut Daemon,
        authentication: AuthenticatedEntity,
    ) -> Result<(), anyhow::Error> {
        if daemon.base.last_seen.is_none() {
            self.install_watch.write().await.insert(
                daemon.id,
                tokio::time::Instant::now() + INSTALL_WATCH_WINDOW,
            );
        }
        if !daemon.base.is_unreachable {
            return Ok(());
        }
        daemon.base.is_unreachable = false;
        self.update(daemon, authentication, UpdateReason::DaemonRetryRequested)
            .await?;
        Ok(())
    }
}
