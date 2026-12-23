//! Scanopy Cloud's record of each licensed server: its check-ins, its slot on the key, and the
//! rows the setup form creates before a server first checks in.

use std::net::IpAddr;
use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use semver::Version;
use uuid::Uuid;

use crate::installer::report::{InstallOutcome, InstallReport, InstallTarget};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::license::install_artifacts::ServerInstallSettings;
use crate::server::license::online::InstanceUsage;
use crate::server::license::types::LicenseKeyType;
use crate::server::live_updates::types::LiveServerUpdate;
use crate::server::servers::r#impl::base::{Server, ServerBase};
use crate::server::servers::r#impl::setup_change::AgreedServerSetup;
use crate::server::servers::r#impl::slots::{InstanceLimits, is_refused, usage};
use crate::server::shared::events::bus::EventBus;
use crate::server::shared::events::traits::{Event, OrgScope};
use crate::server::shared::events::types::{AnalyticsOperation, UpdateReason};
use crate::server::shared::services::traits::{CrudService, EventBusService};
use crate::server::shared::storage::filter::StorableFilter;
use crate::server::shared::storage::generic::GenericPostgresStorage;
use crate::server::shared::storage::lock::{DEFAULT_LOCK_TIMEOUT, LockKey};
use crate::server::shared::storage::traits::{Storable, Storage};
use crate::server::tags::entity_tags::EntityTagService;

#[cfg(test)]
mod tests;

/// How long an installing server that never checked in is kept.
pub const INSTALLING_RETENTION: chrono::Duration = chrono::Duration::days(30);

/// One entitlement check-in, as the cloud saw it.
#[derive(Debug, Clone)]
pub struct CheckIn {
    pub organization_id: Uuid,
    pub instance_id: Option<Uuid>,
    pub server_version: Option<Version>,
    pub ip: Option<IpAddr>,
    /// `None` from servers older than `SCANOPY_NON_PRODUCTION`; they count
    /// as production.
    pub non_production: Option<bool>,
    pub at: DateTime<Utc>,
    /// When the entitlement this check-in is answered with runs out, unless it is refused.
    pub entitlement_expires_at: Option<DateTime<Utc>>,
    /// The id the install named, when the server's database already held another.
    pub install_instance_id: Option<Uuid>,
}

/// What a recorded check-in found: the organization's instance counts, and
/// whether the instance that checked in is refused for being past its
/// class's limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedCheckIn {
    pub usage: InstanceUsage,
    pub refused: bool,
}

pub struct ServerService {
    storage: Arc<GenericPostgresStorage<Server>>,
    event_bus: Arc<EventBus>,
    // Changed rows, for the live-update stream.
    live_update_tx: tokio::sync::broadcast::Sender<LiveServerUpdate>,
}

impl EventBusService<Server> for ServerService {
    fn event_bus(&self) -> &Arc<EventBus> {
        &self.event_bus
    }

    fn get_site_id(&self, _entity: &Server) -> Option<Uuid> {
        None
    }

    fn get_organization_id(&self, entity: &Server) -> Option<Uuid> {
        Some(entity.base.organization_id)
    }
}

#[async_trait]
impl CrudService<Server> for ServerService {
    fn storage(&self) -> &Arc<GenericPostgresStorage<Server>> {
        &self.storage
    }

    fn entity_tag_service(&self) -> Option<&Arc<EntityTagService>> {
        None
    }

    /// An edit from the app, such as marking an air-gapped server running, reaches open Servers
    /// tabs.
    async fn update(
        &self,
        entity: &mut Server,
        authentication: AuthenticatedEntity,
        reason: UpdateReason,
    ) -> Result<Server> {
        let updated = self.update_base(entity, authentication, reason).await?;
        self.announce(&updated);
        Ok(updated)
    }
}

impl ServerService {
    pub fn new(storage: Arc<GenericPostgresStorage<Server>>, event_bus: Arc<EventBus>) -> Self {
        Self {
            storage,
            event_bus,
            live_update_tx: tokio::sync::broadcast::channel(100).0,
        }
    }

    /// Subscribe to changed server rows.
    pub fn subscribe_live_server_updates(
        &self,
    ) -> tokio::sync::broadcast::Receiver<LiveServerUpdate> {
        self.live_update_tx.subscribe()
    }

    fn announce(&self, server: &Server) {
        // No subscriber is not an error: nobody has the app open.
        let _ = self.live_update_tx.send(LiveServerUpdate {
            id: server.id,
            organization_id: server.base.organization_id,
        });
    }

    /// Record a check-in against the instance it came from, creating the row
    /// on its first check-in, and return the organization's instance counts
    /// against `limits` and whether this instance holds a slot in its class.
    /// Check-ins with no instance id share one row, and the first check-in
    /// that sends an id takes that row over, so upgrading an old server keeps
    /// its slot.
    pub async fn record_check_in(
        &self,
        check_in: CheckIn,
        limits: InstanceLimits,
    ) -> Result<RecordedCheckIn> {
        let guard = self
            .storage
            .session_lock(
                LockKey::LicenseInstances {
                    organization_id: check_in.organization_id,
                },
                DEFAULT_LOCK_TIMEOUT,
            )
            .await?;
        let result = self.record_check_in_locked(check_in, limits).await;
        guard.release().await?;
        result
    }

    async fn record_check_in_locked(
        &self,
        check_in: CheckIn,
        limits: InstanceLimits,
    ) -> Result<RecordedCheckIn> {
        let mut instances = self.list(check_in.organization_id).await?;
        let server_version = check_in.server_version.map(|v| v.to_string());
        let non_production = check_in.non_production;

        // Offline-key servers never check in, so a check-in only ever matches an online one. A row the
        // setup form created holds the id Scanopy Cloud minted for the install, so the first check-in
        // finds it here and turns it into a checked-in server.
        let online = |i: &Server| i.base.key_type == LicenseKeyType::Online;
        let matching = instances
            .iter()
            .position(|i| online(i) && i.base.instance_id == check_in.instance_id)
            .or_else(|| {
                check_in.instance_id.and_then(|_| {
                    instances
                        .iter()
                        .position(|i| online(i) && i.base.instance_id.is_none())
                })
            });
        let index = match matching {
            Some(index) => {
                let instance = &mut instances[index];
                // Back after a silence, or moved to the other class: join the
                // end of the queue rather than reclaim a slot held meanwhile.
                if !instance.is_active_at(check_in.at)
                    || instance.is_non_production() != non_production.unwrap_or(false)
                {
                    instance.base.active_since = Some(check_in.at);
                }
                instance.base.first_seen_at = instance.base.first_seen_at.or(Some(check_in.at));
                instance.base.non_production = non_production;
                instance.base.instance_id = check_in.instance_id;
                instance.base.last_seen_at = Some(check_in.at);
                instance.base.last_seen_ip = check_in.ip.or(instance.base.last_seen_ip);
                instance.base.server_version =
                    server_version.or(instance.base.server_version.take());
                instance.base.entitlement_expires_at = check_in.entitlement_expires_at;
                self.storage.update(instance).await?;
                index
            }
            None => {
                let created = self
                    .storage
                    .create(&Server::new(ServerBase {
                        organization_id: check_in.organization_id,
                        key_type: LicenseKeyType::Online,
                        instance_id: check_in.instance_id,
                        server_version,
                        last_seen_ip: check_in.ip,
                        non_production,
                        first_seen_at: Some(check_in.at),
                        last_seen_at: Some(check_in.at),
                        active_since: Some(check_in.at),
                        entitlement_expires_at: check_in.entitlement_expires_at,
                        ..Default::default()
                    }))
                    .await?;
                instances.push(created);
                instances.len() - 1
            }
        };

        // A reinstall onto a database a server ran on before keeps that database's id. The row the
        // setup created for the install folds into this one: its report and settings move over, and
        // the row goes, so the organization keeps one row per server.
        let index = match check_in
            .install_instance_id
            .filter(|id| Some(*id) != check_in.instance_id)
            .and_then(|id| {
                instances.iter().position(|i| {
                    online(i) && !i.has_checked_in() && i.base.instance_id == Some(id)
                })
            }) {
            Some(installing) => {
                let removed = instances.remove(installing);
                let index = if installing < index { index - 1 } else { index };
                let server = &mut instances[index];
                server.base.install_report =
                    removed.base.install_report.or(server.base.install_report);
                server.base.install_settings = removed
                    .base
                    .install_settings
                    .clone()
                    .or(server.base.install_settings.take());
                server.base.name = server.base.name.take().or(removed.base.name.clone());
                self.storage.update(server).await?;
                self.storage.delete(&removed.id).await?;
                self.announce(&removed);
                index
            }
            None => index,
        };

        // A refused server gets no entitlement, and drops the one it held.
        let refused = is_refused(&instances, &instances[index], limits, check_in.at);
        if refused && instances[index].base.entitlement_expires_at.is_some() {
            instances[index].base.entitlement_expires_at = None;
            self.storage.update(&mut instances[index]).await?;
        }
        self.announce(&instances[index]);

        Ok(RecordedCheckIn {
            usage: usage(&instances, limits, check_in.at),
            refused,
        })
    }

    /// Save the setup form's settings on the row the install will use, and return it. An online
    /// install takes its class's installing row, which carries the instance id Scanopy Cloud minted
    /// for the server to adopt. An air-gapped install takes its class's unconfirmed row. Either is
    /// created when none waits, so saving again updates one row instead of adding another. With
    /// `agreed`, a waiting row the user did not agree to take over is refused.
    pub async fn save_setup(
        &self,
        organization_id: Uuid,
        settings: ServerInstallSettings,
        name: Option<String>,
        agreed: Option<&AgreedServerSetup>,
        authentication: AuthenticatedEntity,
    ) -> Result<Server> {
        let guard = self
            .storage
            .session_lock(
                LockKey::LicenseInstances { organization_id },
                DEFAULT_LOCK_TIMEOUT,
            )
            .await?;
        let result = self
            .save_setup_locked(organization_id, settings, name, agreed, authentication)
            .await;
        guard.release().await?;
        result
    }

    async fn save_setup_locked(
        &self,
        organization_id: Uuid,
        settings: ServerInstallSettings,
        name: Option<String>,
        agreed: Option<&AgreedServerSetup>,
        authentication: AuthenticatedEntity,
    ) -> Result<Server> {
        let key_type = if settings.air_gapped {
            LicenseKeyType::Offline
        } else {
            LicenseKeyType::Online
        };
        let non_production = settings.non_production;
        let waiting = self
            .list(organization_id)
            .await?
            .into_iter()
            .find(|server| server.awaits_install(key_type, non_production));
        // Another setup can have saved its server since this one was checked.
        if let (Some(agreed), Some(server)) = (agreed, &waiting)
            && !agreed.takes_over(server)
        {
            return Err(AgreedServerSetup::refusal().into());
        }
        match waiting {
            Some(mut server) => {
                server.base.install_settings = Some(settings);
                if name.is_some() {
                    server.base.name = name;
                }
                self.update(&mut server, authentication, UpdateReason::EntityRequested)
                    .await
            }
            None => {
                let created = self
                    .create(
                        Server::new(ServerBase {
                            organization_id,
                            key_type,
                            name,
                            instance_id: (key_type == LicenseKeyType::Online).then(Uuid::new_v4),
                            non_production: Some(non_production),
                            install_settings: Some(settings),
                            ..Default::default()
                        }),
                        authentication,
                    )
                    .await?;
                self.announce(&created);
                Ok(created)
            }
        }
    }

    /// Record the user's word that the organization's air-gapped server `server_id` runs `version`:
    /// after its setup or an upgrade. An air-gapped server never contacts Scanopy, so this is the
    /// only source of its status and version. `None` when the organization has no air-gapped server
    /// with that id, so a foreign id reads the same as a missing one.
    pub async fn confirm_running(
        &self,
        organization_id: Uuid,
        server_id: Uuid,
        version: &Version,
        authentication: AuthenticatedEntity,
    ) -> Result<Option<Server>> {
        let Some(mut server) = self.get_by_id(&server_id).await?.filter(|s| {
            s.base.organization_id == organization_id && s.base.key_type == LicenseKeyType::Offline
        }) else {
            return Ok(None);
        };
        let version = version.to_string();
        if server.base.confirmed_running
            && server.base.server_version.as_deref() == Some(version.as_str())
        {
            return Ok(Some(server));
        }
        server.base.confirmed_running = true;
        server.base.server_version = Some(version);
        self.update(&mut server, authentication, UpdateReason::EntityRequested)
            .await
            .map(Some)
    }

    /// Every instance that has checked in with the organization's key, most
    /// recent first.
    pub async fn list(&self, organization_id: Uuid) -> Result<Vec<Server>> {
        let mut instances = self
            .storage
            .get_all(StorableFilter::new_from_org_id(&organization_id))
            .await?;
        instances.sort_by_key(|i| std::cmp::Reverse(i.base.last_seen_at));
        Ok(instances)
    }

    /// The installing server the setup form saved for the organization's key type and
    /// `non_production` class, whose settings (and, online, instance id) the installer fetches.
    /// `None` until a setup is saved.
    pub async fn installing(
        &self,
        organization_id: Uuid,
        key_type: LicenseKeyType,
        non_production: bool,
    ) -> Result<Option<Server>> {
        Ok(self
            .list(organization_id)
            .await?
            .into_iter()
            .find(|server| server.awaits_install(key_type, non_production)))
    }

    /// The setup an installer for `key_type` and its class downloads with: the `installed` server's
    /// own, when its host sends its instance id, else the class's installing server's, else,
    /// air-gapped, the confirmed server's, whose upgrade downloads with the setup it was installed
    /// with. Without the id, a checked-in server's setup never comes back: a new host would adopt
    /// that server's id.
    pub async fn setup_for_download(
        &self,
        organization_id: Uuid,
        key_type: LicenseKeyType,
        non_production: bool,
        installed: Option<Uuid>,
    ) -> Result<Option<Server>> {
        let servers = self.list(organization_id).await?;
        let in_class = |server: &&Server| {
            server.base.key_type == key_type && server.is_non_production() == non_production
        };
        let with_setup = || {
            servers
                .iter()
                .filter(in_class)
                .filter(|server| server.base.install_settings.is_some())
        };
        Ok(with_setup()
            .find(|server| installed.is_some() && server.base.instance_id == installed)
            .or_else(|| {
                servers
                    .iter()
                    .find(|server| server.awaits_install(key_type, non_production))
            })
            .or_else(|| {
                with_setup()
                    .next()
                    .filter(|_| key_type == LicenseKeyType::Offline)
            })
            .cloned())
    }

    /// Store the latest report from a server's installer, or from its first start, on the
    /// organization's server with that instance id. `organization_id` comes from the license key.
    /// `None` when the organization has no such server.
    pub async fn record_install_report(
        &self,
        organization_id: Uuid,
        instance_id: Uuid,
        report: InstallReport,
        authentication: AuthenticatedEntity,
    ) -> Result<Option<Server>> {
        let Some(server) = self
            .list(organization_id)
            .await?
            .into_iter()
            .find(|s| s.base.instance_id == Some(instance_id))
        else {
            return Ok(None);
        };
        self.record_install_report_on(server, report, authentication)
            .await
            .map(Some)
    }

    /// Store the latest report from a server's installer on `server`, which the caller found in the
    /// key's organization. An air-gapped server never checks in, so it has no instance id to find
    /// it by.
    pub async fn record_install_report_on(
        &self,
        mut server: Server,
        report: InstallReport,
        authentication: AuthenticatedEntity,
    ) -> Result<Server> {
        let organization_id = server.base.organization_id;
        if server
            .base
            .install_report
            .is_some_and(|current| !current.replaced_by(&report))
        {
            return Ok(server);
        }
        server.base.install_report = Some(report);
        let server = self
            .update(
                &mut server,
                authentication.clone(),
                UpdateReason::ServerInstallReported,
            )
            .await?;
        // A heartbeat is not a step of the install, so it publishes nothing.
        if report.outcome == InstallOutcome::Running {
            return Ok(server);
        }
        self.event_bus
            .publish(Event::new(
                OrgScope { organization_id },
                AnalyticsOperation::InstallReported {
                    target: InstallTarget::Server,
                    stage: report.stage,
                    failure: report.failure(),
                },
                authentication,
            ))
            .await;
        Ok(server)
    }

    /// Delete the installing servers the setup form created [`INSTALLING_RETENTION`] or more
    /// before `now` that never checked in: an install nobody finished or retried. Air-gapped
    /// servers never check in, so they stay. Returns how many went.
    pub async fn expire_installing(&self, now: DateTime<Utc>) -> Result<usize> {
        self.storage
            .delete_by_filter(
                StorableFilter::<Server>::new()
                    .text_column_in("key_type", &["online".to_string()])
                    .column_is_null("first_seen_at", true)
                    .created_before(now - INSTALLING_RETENTION),
            )
            .await
    }

    /// Delete every instance recorded for the organization's key. Returns how many went.
    pub async fn delete_all(&self, organization_id: Uuid) -> Result<usize> {
        self.storage
            .delete_by_filter(StorableFilter::new_from_org_id(&organization_id))
            .await
    }

    /// Delete one of the organization's instances, freeing its slot. Returns
    /// `false` when the organization has no instance with that id. A server
    /// that is still running is recorded again at its next check-in.
    pub async fn delete(&self, organization_id: Uuid, id: Uuid) -> Result<bool> {
        let deleted = self
            .storage
            .delete_by_filter(StorableFilter::new_from_org_id(&organization_id).entity_id(&id))
            .await?;
        Ok(deleted > 0)
    }
}
