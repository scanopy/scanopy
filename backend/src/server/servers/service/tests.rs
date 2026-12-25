use chrono::{DateTime, Utc};
use semver::Version;
use uuid::Uuid;

use super::*;
use crate::server::shared::storage::factory::StorageFactory;
use crate::tests::{organization, test_storage};

fn service(storage: &StorageFactory) -> ServerService {
    ServerService::new(storage.servers.clone(), Arc::new(EventBus::new()))
}

async fn org_id(storage: &StorageFactory) -> Uuid {
    storage
        .organizations
        .create(&organization())
        .await
        .unwrap()
        .id
}

/// The paid self-hosted tiers' limits.
const LIMITS: InstanceLimits = InstanceLimits {
    production: Some(1),
    non_production: Some(2),
};

fn check_in(organization_id: Uuid, instance_id: Option<Uuid>, at: DateTime<Utc>) -> CheckIn {
    CheckIn {
        organization_id,
        instance_id,
        server_version: Some(Version::new(0, 17, 30)),
        ip: Some("203.0.113.7".parse().unwrap()),
        non_production: Some(false),
        at,
        entitlement_expires_at: Some(at + chrono::Duration::days(30)),
        install_instance_id: None,
    }
}

fn non_production(organization_id: Uuid, instance_id: Option<Uuid>, at: DateTime<Utc>) -> CheckIn {
    CheckIn {
        non_production: Some(true),
        ..check_in(organization_id, instance_id, at)
    }
}

#[tokio::test]
async fn one_instance_is_within_a_limit_of_one() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let recorded = service(&storage)
        .record_check_in(
            check_in(
                org,
                Some(Uuid::new_v4()),
                crate::server::shared::clock::now(),
            ),
            LIMITS,
        )
        .await
        .unwrap();
    assert_eq!(
        recorded.usage,
        InstanceUsage {
            active: 1,
            limit: Some(1),
            non_production_active: 0,
            non_production_limit: Some(2),
        }
    );
    assert!(!recorded.refused);
}

/// Non-production servers fill their own slots beside the production
/// server, and the one past that limit is refused while the production
/// server keeps its slot.
#[tokio::test]
async fn non_production_servers_take_separate_slots() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let start = crate::server::shared::clock::now();
    let production = Some(Uuid::new_v4());
    service
        .record_check_in(check_in(org, production, start), LIMITS)
        .await
        .unwrap();

    for minutes in 1..3 {
        let at = start + chrono::Duration::minutes(minutes);
        let recorded = service
            .record_check_in(non_production(org, Some(Uuid::new_v4()), at), LIMITS)
            .await
            .unwrap();
        assert!(!recorded.refused);
    }

    let at = start + chrono::Duration::minutes(3);
    let third = service
        .record_check_in(non_production(org, Some(Uuid::new_v4()), at), LIMITS)
        .await
        .unwrap();
    assert!(third.refused);
    assert_eq!(third.usage.non_production_active, 3);
    assert!(third.usage.is_over());

    let kept = service
        .record_check_in(check_in(org, production, at), LIMITS)
        .await
        .unwrap();
    assert!(!kept.refused);
}

/// A slot holder that goes silent loses its slot to the next server, and
/// coming back doesn't take it back.
#[tokio::test]
async fn a_server_back_from_silence_does_not_displace_the_holder() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let now = crate::server::shared::clock::now();
    let returning = Some(Uuid::new_v4());
    let replacement = Some(Uuid::new_v4());
    service
        .record_check_in(
            check_in(org, returning, now - chrono::Duration::days(8)),
            LIMITS,
        )
        .await
        .unwrap();
    let holder = service
        .record_check_in(
            check_in(org, replacement, now - chrono::Duration::days(1)),
            LIMITS,
        )
        .await
        .unwrap();
    assert!(!holder.refused);

    let back = service
        .record_check_in(check_in(org, returning, now), LIMITS)
        .await
        .unwrap();
    assert!(back.refused);
    let holder = service
        .record_check_in(check_in(org, replacement, now), LIMITS)
        .await
        .unwrap();
    assert!(!holder.refused);
}

/// A non-production server switched to production joins the back of the
/// production queue instead of displacing the production server.
#[tokio::test]
async fn a_server_that_changes_class_joins_the_back_of_its_new_class() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let start = crate::server::shared::clock::now();
    let staging = Some(Uuid::new_v4());
    let production = Some(Uuid::new_v4());
    service
        .record_check_in(non_production(org, staging, start), LIMITS)
        .await
        .unwrap();
    service
        .record_check_in(
            check_in(org, production, start + chrono::Duration::minutes(1)),
            LIMITS,
        )
        .await
        .unwrap();

    let promoted = service
        .record_check_in(
            check_in(org, staging, start + chrono::Duration::minutes(2)),
            LIMITS,
        )
        .await
        .unwrap();
    assert!(promoted.refused);
    let kept = service
        .record_check_in(
            check_in(org, production, start + chrono::Duration::minutes(2)),
            LIMITS,
        )
        .await
        .unwrap();
    assert!(!kept.refused);
}

/// The server that arrives past the limit is refused, however often the
/// two check in after that; the first keeps its slot.
#[tokio::test]
async fn a_second_instance_is_refused_and_the_first_keeps_its_slot() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let first = Some(Uuid::new_v4());
    let second = Some(Uuid::new_v4());
    let start = crate::server::shared::clock::now();
    service
        .record_check_in(check_in(org, first, start), LIMITS)
        .await
        .unwrap();

    for minutes in 1..3 {
        let at = start + chrono::Duration::minutes(minutes);
        let refused = service
            .record_check_in(check_in(org, second, at), LIMITS)
            .await
            .unwrap();
        assert!(refused.usage.is_over());
        assert!(refused.refused);

        let kept = service
            .record_check_in(check_in(org, first, at), LIMITS)
            .await
            .unwrap();
        assert!(!kept.refused);
    }
}

#[tokio::test]
async fn no_cap_gives_every_instance_a_slot() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    for _ in 0..3 {
        let recorded = service
            .record_check_in(
                check_in(
                    org,
                    Some(Uuid::new_v4()),
                    crate::server::shared::clock::now(),
                ),
                InstanceLimits::default(),
            )
            .await
            .unwrap();
        assert!(!recorded.refused);
        assert!(!recorded.usage.is_over());
    }
}

/// The one old server on a key upgrades and keeps its slot. A second old
/// server still running beside it is then past the limit, and counted,
/// but not refused until it upgrades too.
#[tokio::test]
async fn an_upgraded_server_takes_over_the_old_servers_slot() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let start = crate::server::shared::clock::now();
    service
        .record_check_in(check_in(org, None, start), LIMITS)
        .await
        .unwrap();

    let upgraded = Some(Uuid::new_v4());
    let recorded = service
        .record_check_in(
            check_in(org, upgraded, start + chrono::Duration::minutes(1)),
            LIMITS,
        )
        .await
        .unwrap();
    assert!(!recorded.refused);
    let instances = service.list(org).await.unwrap();
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0].base.instance_id, upgraded);

    let still_old = service
        .record_check_in(
            CheckIn {
                non_production: None,
                ..check_in(org, None, start + chrono::Duration::minutes(2))
            },
            LIMITS,
        )
        .await
        .unwrap();
    assert!(still_old.usage.is_over());
    assert!(!still_old.refused);
}

/// A server that declares its class past the limit is refused; one too
/// old to declare is counted against the limit but keeps working.
#[tokio::test]
async fn only_a_server_that_declares_its_class_is_refused() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let start = crate::server::shared::clock::now();
    service
        .record_check_in(check_in(org, Some(Uuid::new_v4()), start), LIMITS)
        .await
        .unwrap();

    let at = start + chrono::Duration::minutes(1);
    let undeclared = service
        .record_check_in(
            CheckIn {
                non_production: None,
                ..check_in(org, Some(Uuid::new_v4()), at)
            },
            LIMITS,
        )
        .await
        .unwrap();
    assert!(undeclared.usage.is_over());
    assert!(!undeclared.refused);

    let declared = service
        .record_check_in(check_in(org, Some(Uuid::new_v4()), at), LIMITS)
        .await
        .unwrap();
    assert!(declared.refused);
}

/// A check-in answered with an entitlement records when it runs out; a refused one gets none,
/// so its row holds no date.
#[tokio::test]
async fn only_an_answered_check_in_records_its_entitlement_expiry() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let start = crate::server::shared::clock::now();
    let holder = Some(Uuid::new_v4());
    let refused = Some(Uuid::new_v4());
    service
        .record_check_in(check_in(org, holder, start), LIMITS)
        .await
        .unwrap();
    let at = start + chrono::Duration::minutes(1);
    assert!(
        service
            .record_check_in(check_in(org, refused, at), LIMITS)
            .await
            .unwrap()
            .refused
    );

    let instances = service.list(org).await.unwrap();
    let expiry = |id| {
        instances
            .iter()
            .find(|i| i.base.instance_id == id)
            .unwrap()
            .base
            .entitlement_expires_at
    };
    assert_eq!(
        expiry(holder).map(|t| t.timestamp()),
        Some((start + chrono::Duration::days(30)).timestamp())
    );
    assert_eq!(expiry(refused), None);
}

/// A restart, and a rolling deploy with old and new containers checking in
/// side by side on different versions, are one instance.
#[tokio::test]
async fn check_ins_from_one_database_count_once_across_versions() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let instance_id = Some(Uuid::new_v4());

    let concurrent = (0..4).map(|minor| {
        let mut c = check_in(org, instance_id, crate::server::shared::clock::now());
        c.server_version = Some(Version::new(0, 17, 30 + minor));
        service.record_check_in(c, LIMITS)
    });
    for recorded in futures::future::join_all(concurrent).await {
        assert!(!recorded.unwrap().usage.is_over());
    }

    let recorded = service
        .record_check_in(
            check_in(org, instance_id, crate::server::shared::clock::now()),
            LIMITS,
        )
        .await
        .unwrap();
    assert_eq!(recorded.usage.active, 1);
    assert_eq!(service.list(org).await.unwrap().len(), 1);
}

#[tokio::test]
async fn servers_without_an_instance_id_share_one_slot() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    for _ in 0..3 {
        let mut old = check_in(org, None, crate::server::shared::clock::now());
        old.server_version = None;
        service.record_check_in(old, LIMITS).await.unwrap();
    }
    let instances = service.list(org).await.unwrap();
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0].base.instance_id, None);
}

#[tokio::test]
async fn deleting_an_instance_frees_its_slot() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let retired = Some(Uuid::new_v4());
    let current = Some(Uuid::new_v4());
    service
        .record_check_in(
            check_in(org, retired, crate::server::shared::clock::now()),
            LIMITS,
        )
        .await
        .unwrap();
    service
        .record_check_in(
            check_in(org, current, crate::server::shared::clock::now()),
            LIMITS,
        )
        .await
        .unwrap();

    let row = service
        .list(org)
        .await
        .unwrap()
        .into_iter()
        .find(|i| i.base.instance_id == retired)
        .unwrap();
    assert!(service.delete(org, row.id).await.unwrap());

    let recorded = service
        .record_check_in(
            check_in(org, current, crate::server::shared::clock::now()),
            LIMITS,
        )
        .await
        .unwrap();
    assert!(!recorded.refused);
}

#[tokio::test]
async fn an_instance_silent_past_the_threshold_frees_its_slot() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let now = crate::server::shared::clock::now();
    service
        .record_check_in(
            check_in(org, Some(Uuid::new_v4()), now - chrono::Duration::days(8)),
            LIMITS,
        )
        .await
        .unwrap();
    let recorded = service
        .record_check_in(check_in(org, Some(Uuid::new_v4()), now), LIMITS)
        .await
        .unwrap();
    assert_eq!(recorded.usage.active, 1);
    assert!(!recorded.refused);
}

#[tokio::test]
async fn an_organization_cannot_delete_another_organizations_instance() {
    let (storage, _container) = test_storage().await;
    let owner = org_id(&storage).await;
    let other = org_id(&storage).await;
    let service = service(&storage);
    service
        .record_check_in(
            check_in(
                owner,
                Some(Uuid::new_v4()),
                crate::server::shared::clock::now(),
            ),
            LIMITS,
        )
        .await
        .unwrap();
    let row = service.list(owner).await.unwrap().remove(0);

    assert!(!service.delete(other, row.id).await.unwrap());
    assert_eq!(service.list(owner).await.unwrap().len(), 1);
}

fn online_setup() -> ServerInstallSettings {
    ServerInstallSettings {
        public_url: Some("https://scanopy.example".to_string()),
        ..Default::default()
    }
}

/// The installer finds the setup saved for its class, and the first check-in with the minted id
/// turns that same row into a checked-in server.
#[tokio::test]
async fn an_install_checks_in_on_the_row_its_setup_saved() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let saved = service
        .save_setup(org, online_setup(), None, None, AuthenticatedEntity::System)
        .await
        .unwrap();
    assert!(
        service
            .installing(org, LicenseKeyType::Online, true)
            .await
            .unwrap()
            .is_none()
    );
    let installing = service
        .installing(org, LicenseKeyType::Online, false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(installing.id, saved.id);

    service
        .record_check_in(
            check_in(
                org,
                installing.base.instance_id,
                crate::server::shared::clock::now(),
            ),
            LIMITS,
        )
        .await
        .unwrap();
    let servers = service.list(org).await.unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].id, saved.id);
    assert!(servers[0].has_checked_in());
    assert!(
        service
            .installing(org, LicenseKeyType::Online, false)
            .await
            .unwrap()
            .is_none()
    );
}

/// The air-gapped download reads the air-gapped setup with its key, and an online key doesn't see
/// it. Marking the server running ends the wait.
#[tokio::test]
async fn an_air_gapped_setup_is_read_with_an_air_gapped_key_until_marked_running() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let saved = service
        .save_setup(
            org,
            ServerInstallSettings {
                air_gapped: true,
                ..online_setup()
            },
            None,
            None,
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();

    assert!(
        service
            .installing(org, LicenseKeyType::Online, false)
            .await
            .unwrap()
            .is_none()
    );
    let mut installing = service
        .installing(org, LicenseKeyType::Offline, false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(installing.id, saved.id);
    assert!(installing.base.install_settings.is_some());

    installing.base.confirmed_running = true;
    service
        .update(
            &mut installing,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    assert!(
        service
            .installing(org, LicenseKeyType::Offline, false)
            .await
            .unwrap()
            .is_none()
    );
}

/// The Servers tab's key type filter offers the values field values count, and sends them back as
/// `key_types`: each counted value parses as a filter value that finds its servers.
#[tokio::test]
async fn every_counted_key_type_filters_back_to_its_servers() {
    use crate::server::servers::handlers::{ServerFilterQuery, ServerOrderField};
    use crate::server::shared::handlers::ordering::OrderField;
    use crate::server::shared::handlers::query::FilterQueryExtractor;
    use crate::server::shared::storage::filter::StorableFilter;
    use crate::server::shared::storage::traits::Storage;

    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    for air_gapped in [false, true] {
        service
            .save_setup(
                org,
                ServerInstallSettings {
                    air_gapped,
                    ..online_setup()
                },
                None,
                None,
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();
    }

    let counted = storage
        .servers
        .count_by_group(
            StorableFilter::<Server>::new_from_org_id(&org),
            ServerOrderField::KeyType.to_sql(),
        )
        .await
        .unwrap();
    assert_eq!(counted.len(), 2);
    for (value, count) in counted {
        let value = value.unwrap();
        let key_type: LicenseKeyType = serde_json::from_value(serde_json::json!(value)).unwrap();
        let query = ServerFilterQuery {
            key_types: Some(vec![key_type]),
            ..Default::default()
        };
        let found = storage
            .servers
            .get_all(query.apply_to_filter(
                StorableFilter::<Server>::new_from_org_id(&org),
                &[],
                org,
            ))
            .await
            .unwrap();
        assert_eq!(found.len() as u64, count);
        assert!(found.iter().all(|s| s.base.key_type == key_type));
    }
}

/// A reinstall onto a database that already has an id checks in with that id, and the row the
/// setup created folds into the server that checked in, carrying its report and settings.
#[tokio::test]
async fn a_reinstall_folds_its_installing_row_into_the_existing_server() {
    use crate::installer::report::{InstallFailure, InstallReport};

    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let database_id = Uuid::new_v4();
    let now = crate::server::shared::clock::now();
    service
        .record_check_in(check_in(org, Some(database_id), now), LIMITS)
        .await
        .unwrap();
    let existing = service.list(org).await.unwrap().remove(0);

    let saved = service
        .save_setup(org, online_setup(), None, None, AuthenticatedEntity::System)
        .await
        .unwrap();
    let minted = saved.base.instance_id.unwrap();
    let report = InstallReport::failed(InstallFailure::PortInUse);
    service
        .record_install_report(org, minted, report, AuthenticatedEntity::System)
        .await
        .unwrap()
        .unwrap();

    service
        .record_check_in(
            CheckIn {
                install_instance_id: Some(minted),
                ..check_in(org, Some(database_id), now + chrono::Duration::minutes(5))
            },
            LIMITS,
        )
        .await
        .unwrap();
    let servers = service.list(org).await.unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].id, existing.id);
    assert_eq!(servers[0].base.install_report, Some(report));
    assert_eq!(servers[0].base.install_settings, Some(online_setup()));
}

/// A report naming an instance id another organization's setup minted lands nowhere.
#[tokio::test]
async fn an_install_report_only_reaches_the_keys_own_organization() {
    use crate::installer::report::{InstallFailure, InstallReport};

    let (storage, _container) = test_storage().await;
    let owner = org_id(&storage).await;
    let other = org_id(&storage).await;
    let service = service(&storage);
    let saved = service
        .save_setup(
            owner,
            online_setup(),
            None,
            None,
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    let minted = saved.base.instance_id.unwrap();
    let report = InstallReport::failed(InstallFailure::PortInUse);

    assert!(
        service
            .record_install_report(other, minted, report, AuthenticatedEntity::System)
            .await
            .unwrap()
            .is_none()
    );
    let row = service.get_by_id(&saved.id).await.unwrap().unwrap();
    assert_eq!(row.base.install_report, None);
}

/// The setup names the server it creates. Saving the setup again, as each change on the install
/// step does, keeps that name unless the form sends another.
#[tokio::test]
async fn the_setup_names_its_server_and_a_resave_keeps_the_name() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let named = service
        .save_setup(
            org,
            online_setup(),
            Some("Acme server".to_string()),
            None,
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    assert_eq!(named.base.name.as_deref(), Some("Acme server"));
    let resaved = service
        .save_setup(org, online_setup(), None, None, AuthenticatedEntity::System)
        .await
        .unwrap();
    assert_eq!(resaved.id, named.id);
    assert_eq!(resaved.base.name.as_deref(), Some("Acme server"));
}

/// Confirming an air-gapped server runs the new release records it as the server's version, which
/// moves the server from Outdated to Confirmed. Another organization's server and a missing id both
/// find nothing, so the endpoint answers them alike.
#[tokio::test]
async fn confirming_an_air_gapped_upgrade_clears_outdated() {
    use crate::server::servers::r#impl::health::ServerHealth;
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let other = org_id(&storage).await;
    let service = service(&storage);
    let setup = ServerInstallSettings {
        air_gapped: true,
        ..online_setup()
    };
    let server = service
        .save_setup(org, setup, None, None, AuthenticatedEntity::System)
        .await
        .unwrap();
    let latest = Version::new(0, 2, 0);
    let health = |server: &Server| {
        ServerHealth::of(
            server,
            std::slice::from_ref(server),
            LIMITS,
            Some(&latest),
            crate::server::shared::clock::now(),
        )
    };

    let installed = service
        .confirm_running(
            org,
            server.id,
            &Version::new(0, 1, 0),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(health(&installed), ServerHealth::Outdated);
    let upgraded = service
        .confirm_running(org, server.id, &latest, AuthenticatedEntity::System)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(health(&upgraded), ServerHealth::Confirmed);

    for (organization, id) in [(other, server.id), (org, Uuid::new_v4())] {
        assert!(
            service
                .confirm_running(organization, id, &latest, AuthenticatedEntity::System)
                .await
                .unwrap()
                .is_none()
        );
    }
}

/// An air-gapped server's upgrade downloads with the setup it was installed with, after its setup
/// was confirmed.
#[tokio::test]
async fn an_air_gapped_upgrade_downloads_with_the_confirmed_setup() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let setup = ServerInstallSettings {
        air_gapped: true,
        ..online_setup()
    };
    let server = service
        .save_setup(org, setup, None, None, AuthenticatedEntity::System)
        .await
        .unwrap();
    service
        .confirm_running(
            org,
            server.id,
            &Version::new(0, 1, 0),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    assert!(
        service
            .installing(org, LicenseKeyType::Offline, false)
            .await
            .unwrap()
            .is_none()
    );
    let found = service
        .setup_for_download(org, LicenseKeyType::Offline, false, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.id, server.id);
}

/// Once an online server checked in, its setup goes only to an install that names that server. A new
/// host, and another organization naming the id, get none.
#[tokio::test]
async fn a_checked_in_servers_setup_goes_only_to_its_own_host() {
    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let other_org = org_id(&storage).await;
    let service = service(&storage);
    let saved = service
        .save_setup(org, online_setup(), None, None, AuthenticatedEntity::System)
        .await
        .unwrap();
    let instance_id = saved.base.instance_id;
    service
        .record_check_in(
            check_in(org, instance_id, crate::server::shared::clock::now()),
            LIMITS,
        )
        .await
        .unwrap();

    let setup_for = async |org, installed| {
        service
            .setup_for_download(org, LicenseKeyType::Online, false, installed)
            .await
            .unwrap()
            .map(|server| server.id)
    };
    assert_eq!(setup_for(org, instance_id).await, Some(saved.id));
    assert_eq!(setup_for(org, None).await, None);
    assert_eq!(setup_for(org, Some(Uuid::new_v4())).await, None);
    assert_eq!(setup_for(other_org, instance_id).await, None);

    // With another server's setup waiting, a new host gets that one, and this server's host still
    // gets its own.
    let waiting = service
        .save_setup(org, online_setup(), None, None, AuthenticatedEntity::System)
        .await
        .unwrap();
    assert_ne!(waiting.id, saved.id);
    assert_eq!(setup_for(org, None).await, Some(waiting.id));
    assert_eq!(setup_for(org, instance_id).await, Some(saved.id));
}

/// An air-gapped server never checks in, so its row has no instance id. The download's report
/// still lands on it, found as the key's installing server.
#[tokio::test]
async fn an_air_gapped_download_report_lands_on_its_installing_server() {
    use crate::installer::report::{InstallFailure, InstallReport};

    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let setup = ServerInstallSettings {
        air_gapped: true,
        ..online_setup()
    };
    let saved = service
        .save_setup(org, setup, None, None, AuthenticatedEntity::System)
        .await
        .unwrap();
    assert_eq!(saved.base.instance_id, None);

    let installing = service
        .installing(org, LicenseKeyType::Offline, false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(installing.id, saved.id);
    let report = InstallReport::failed(InstallFailure::DockerMissing);
    service
        .record_install_report_on(installing, report, AuthenticatedEntity::System)
        .await
        .unwrap();
    let row = service.get_by_id(&saved.id).await.unwrap().unwrap();
    assert_eq!(row.base.install_report, Some(report));
}

/// Two setups at once each find no server waiting. The second is refused, so the first server
/// keeps its settings, and an agreement to take it over covers it only as the user saw it.
#[tokio::test]
async fn a_setup_takes_over_only_the_waiting_server_its_user_agreed_to() {
    use crate::server::servers::r#impl::setup_change::{
        AgreedServerSetup, ServerSetupPreviewRequest, taking_over,
    };

    let (storage, _container) = test_storage().await;
    let org = org_id(&storage).await;
    let service = service(&storage);
    let agreed = |change: Option<String>| AgreedServerSetup {
        setup: ServerSetupPreviewRequest {
            key_type: LicenseKeyType::Online,
            non_production: false,
            plan: None,
        },
        change,
    };
    let save = async |url: &str, agreed: AgreedServerSetup| {
        let settings = ServerInstallSettings {
            public_url: Some(url.to_string()),
            ..online_setup()
        };
        service
            .save_setup(
                org,
                settings,
                None,
                Some(&agreed),
                AuthenticatedEntity::System,
            )
            .await
    };

    let first = save("http://10.0.0.1:60072", agreed(None)).await.unwrap();
    assert!(save("http://10.0.0.2:60072", agreed(None)).await.is_err());
    let waiting = service.get_by_id(&first.id).await.unwrap().unwrap();
    assert_eq!(waiting.base.install_settings, first.base.install_settings);

    let take_over = agreed(Some(taking_over(&waiting)));
    let taken = save("http://10.0.0.3:60072", take_over.clone())
        .await
        .unwrap();
    assert_eq!(taken.id, first.id);
    assert!(save("http://10.0.0.4:60072", take_over).await.is_err());
}

/// A CLI that sends no version asks the way v0.20.6 does. It gets every setup except an air-gapped
/// one for Linux, whose download holds files for one architecture.
#[tokio::test]
async fn an_older_cli_gets_every_setup_except_air_gapped_linux() {
    use crate::server::license::install_artifacts::{InstallMethod, ServerOs};
    use crate::server::license::licensed_server::LicensedInstall;
    use crate::server::servers::handlers::{ServerInstallQuery, get_server_install};
    use crate::server::shared::storage::traits::Storage;
    use crate::tests::test_state;
    use axum::extract::{Query, State};

    let (storage, state, _container) = test_state().await;
    let state = std::sync::Arc::new(state);
    let old = "/api/v1/servers/install?non_production=false";
    let current = "/api/v1/servers/install?non_production=false&cli_version=0.21.0";
    for (os, method, air_gapped, old_cli_gets_it) in [
        (ServerOs::Linux, InstallMethod::Binary, false, true),
        (ServerOs::Linux, InstallMethod::Compose, false, true),
        (ServerOs::Windows, InstallMethod::Binary, false, true),
        (ServerOs::Windows, InstallMethod::Binary, true, true),
        (ServerOs::Linux, InstallMethod::Binary, true, false),
        (ServerOs::Linux, InstallMethod::Compose, true, false),
    ] {
        let organization = organization();
        storage.organizations.create(&organization).await.unwrap();
        let settings = ServerInstallSettings {
            os,
            method: Some(method),
            air_gapped,
            ..Default::default()
        };
        state
            .services
            .server_service
            .save_setup(
                organization.id,
                settings,
                None,
                None,
                AuthenticatedEntity::System,
            )
            .await
            .unwrap();
        for (uri, gets_it) in [(old, old_cli_gets_it), (current, true)] {
            let query = Query::<ServerInstallQuery>::try_from_uri(&uri.parse().unwrap()).unwrap();
            let licensed = LicensedInstall {
                organization: organization.clone(),
                key_type: match air_gapped {
                    true => LicenseKeyType::Offline,
                    false => LicenseKeyType::Online,
                },
            };
            let answer = get_server_install(State(state.clone()), licensed, query).await;
            let case = format!("{os:?} {method:?} air_gapped={air_gapped} {uri}");
            match answer {
                Ok(_) => assert!(gets_it, "{case}"),
                Err(error) => {
                    assert!(!gets_it, "{case}: {error:?}");
                    assert_eq!(error.status, axum::http::StatusCode::NOT_FOUND, "{case}");
                }
            }
        }
    }
}
