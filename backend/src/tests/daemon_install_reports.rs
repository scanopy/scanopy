//! A daemon's install reports land on that daemon, reach the live-update stream, and stay off
//! daemons on other sites. A refusal of a daemon's first connection records its coded cause.

use semver::Version;
use uuid::Uuid;

use crate::installer::network::NetworkProblem;
use crate::installer::report::{InstallFailure, InstallOutcome, InstallReport, InstallStage};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::daemons::r#impl::base::Daemon;
use crate::server::live_updates::types::LiveDaemonUpdate;
use crate::server::shared::services::factory::ServiceFactory;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::storage::factory::StorageFactory;
use crate::server::shared::storage::traits::Storage;

use super::{daemon, host, organization, site, test_services, user};

/// A provisioned daemon that has never connected.
async fn provisioned_daemon(storage: &StorageFactory, services: &ServiceFactory) -> Daemon {
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let site_row = services
        .site_service
        .create(site(&org.id), AuthenticatedEntity::System)
        .await
        .unwrap();
    let daemon_host = storage.hosts.create(&host(&site_row.id)).await.unwrap();
    let owner = user(&org.id);
    storage.users.create(&owner).await.unwrap();
    let mut row = daemon(&site_row.id, &daemon_host.id);
    row.base.user_id = owner.id;
    row.base.last_seen = None;
    storage.daemons.create(&row).await.unwrap();
    row
}

async fn reload(services: &ServiceFactory, daemon: &Daemon) -> Daemon {
    services
        .daemon_service
        .get_by_id(&daemon.id)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn a_report_is_stored_on_the_keys_daemon_and_announced() {
    let (storage, services, _db) = test_services().await;
    let stored = provisioned_daemon(&storage, &services).await;
    let mut updates = services.daemon_service.subscribe_live_daemon_updates();

    let report = InstallReport::failed(InstallFailure::Unreachable(NetworkProblem::Dns));
    services
        .daemon_service
        .record_install_report(
            stored.id,
            stored.base.site_id,
            report,
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();

    let after = reload(&services, &stored).await;
    let saved = after.base.install_report.expect("the report is stored");
    assert_eq!(saved.stage, InstallStage::Preflight);
    assert_eq!(
        saved.outcome,
        InstallOutcome::Failed(InstallFailure::Unreachable(NetworkProblem::Dns))
    );
    assert_eq!(
        updates.try_recv().unwrap(),
        LiveDaemonUpdate {
            id: stored.id,
            site_id: stored.base.site_id,
        }
    );
}

#[tokio::test]
async fn a_report_naming_a_daemon_on_another_site_is_not_found() {
    let (storage, services, _db) = test_services().await;
    let stored = provisioned_daemon(&storage, &services).await;

    let result = services
        .daemon_service
        .record_install_report(
            stored.id,
            Uuid::new_v4(),
            InstallReport::reached(InstallStage::Download),
            AuthenticatedEntity::System,
        )
        .await;

    assert!(result.is_err());
    assert_eq!(reload(&services, &stored).await.base.install_report, None);
}

#[tokio::test]
async fn a_too_old_daemon_refused_at_startup_records_the_refusal() {
    let (storage, services, _db) = test_services().await;
    let stored = provisioned_daemon(&storage, &services).await;

    let result = services
        .daemon_service
        .process_startup(
            stored.id,
            Version::new(0, 1, 0),
            None,
            AuthenticatedEntity::System,
        )
        .await;

    assert!(result.is_err());
    let report = reload(&services, &stored)
        .await
        .base
        .install_report
        .expect("the refusal is recorded");
    assert_eq!(
        report.outcome,
        InstallOutcome::Failed(InstallFailure::VersionTooOld)
    );
}

#[tokio::test]
async fn a_refusal_of_a_daemon_that_has_connected_before_is_not_an_install_report() {
    let (storage, services, _db) = test_services().await;
    let mut stored = provisioned_daemon(&storage, &services).await;
    stored.base.last_seen = Some(crate::server::shared::clock::now());
    storage.daemons.update(&mut stored).await.unwrap();

    let _ = services
        .daemon_service
        .process_startup(
            stored.id,
            Version::new(0, 1, 0),
            None,
            AuthenticatedEntity::System,
        )
        .await;

    assert_eq!(reload(&services, &stored).await.base.install_report, None);
}
