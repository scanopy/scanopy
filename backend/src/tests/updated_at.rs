//! Every update moves `updated_at` to the time of the write: an organization's billing changes,
//! an entity saved through `CrudService`, and a host saved by a person, who gets the new value
//! back so their next save doesn't conflict with itself.

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use super::{organization, site, test_services};
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    billing::types::base::{BillingPlan, PlanStatus},
    hosts::r#impl::{
        api::UpdateHostRequest,
        base::{Host, HostBase},
        name::{HostName, HostNameSources},
    },
    organizations::r#impl::base::Organization,
    shared::{
        events::{
            traits::{Event, OrgScope},
            types::{BillingOperation, TrialExtensionSource, UpdateReason},
        },
        services::{factory::ServiceFactory, traits::CrudService},
        storage::traits::Entity,
        types::entities::{EntitySource, InferredVia},
    },
    sites::r#impl::Site,
};

/// An hour ago, at the microsecond precision Postgres stores.
fn an_hour_ago() -> DateTime<Utc> {
    crate::server::shared::clock::now() - Duration::hours(1)
}

/// `entity` with both timestamps an hour old, so a write now is plainly later.
fn an_hour_old<T: Entity>(mut entity: T) -> T {
    let then = an_hour_ago();
    entity.set_created_at(then);
    entity.set_updated_at(then);
    entity
}

fn pro_plan() -> BillingPlan {
    crate::server::billing::plans::get_purchasable_plans()
        .into_iter()
        .find(|plan| matches!(plan, BillingPlan::Pro(_)))
        .unwrap()
}

async fn trialing_org(services: &ServiceFactory) -> Organization {
    let mut org = organization();
    org.base.plan = pro_plan();
    org.base.plan_status = Some(PlanStatus::Trialing);
    org.base.trial_end_date = Some(crate::server::shared::clock::now() + Duration::days(3));
    services
        .organization_service
        .create(an_hour_old(org), AuthenticatedEntity::System)
        .await
        .unwrap()
}

async fn site_an_hour_old(services: &ServiceFactory, organization_id: Uuid) -> Site {
    services
        .site_service
        .create(
            an_hour_old(site(&organization_id)),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap()
}

async fn stored_org(services: &ServiceFactory, id: Uuid) -> Organization {
    services
        .organization_service
        .get_by_id(&id)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn a_billing_change_moves_the_organizations_updated_at() {
    let (_storage, services, _container) = test_services().await;
    let org = trialing_org(&services).await;
    let before_extend = crate::server::shared::clock::now();

    let new_trial_end = crate::server::shared::clock::now() + Duration::days(11);
    services
        .organization_service
        .apply_billing(
            org.id,
            vec![Event::new(
                OrgScope {
                    organization_id: org.id,
                },
                BillingOperation::TrialExtended {
                    plan: pro_plan(),
                    days_added: 8,
                    new_trial_end,
                    source: TrialExtensionSource::Staff,
                    has_payment_method: false,
                    cancellation_scheduled: false,
                },
                AuthenticatedEntity::System,
            )],
        )
        .await
        .unwrap();
    let extended = stored_org(&services, org.id).await;
    assert_eq!(extended.base.trial_end_date, Some(new_trial_end));
    assert!(extended.updated_at >= before_extend, "trial end moved");

    let before_cancel = crate::server::shared::clock::now();
    services
        .organization_service
        .apply_billing(
            org.id,
            vec![Event::new(
                OrgScope {
                    organization_id: org.id,
                },
                BillingOperation::SubscriptionCancelled {
                    plan: pro_plan(),
                    reason_code: None,
                    stripe_feedback: None,
                    stripe_reason: None,
                    internal_reason: None.into(),
                    comment: None.into(),
                    period_end: crate::server::shared::clock::now(),
                    was_trialing: true,
                    mrr_amount_cents: 0,
                    tenure_days: 14,
                    license_key_type: None,
                    defaulted: false,
                },
                AuthenticatedEntity::System,
            )],
        )
        .await
        .unwrap();
    let cancelled = stored_org(&services, org.id).await;
    assert_ne!(cancelled.base.plan_status, Some(PlanStatus::Trialing));
    assert!(cancelled.updated_at >= before_cancel, "plan status changed");
    assert_eq!(cancelled.created_at, org.created_at);
}

#[tokio::test]
async fn a_quiet_organization_save_moves_updated_at() {
    let (_storage, services, _container) = test_services().await;
    let org = trialing_org(&services).await;
    let before = crate::server::shared::clock::now();

    let mut locked = services
        .organization_service
        .lock_for_update(org.id)
        .await
        .unwrap()
        .unwrap();
    locked.org.base.has_payment_method = true;
    let saved = locked.save_quietly().await.unwrap();

    assert!(saved.updated_at >= before);
    assert_eq!(
        stored_org(&services, org.id).await.updated_at,
        saved.updated_at
    );
}

#[tokio::test]
async fn crud_updates_move_updated_at_and_return_the_stored_value() {
    let (_storage, services, _container) = test_services().await;
    let org = trialing_org(&services).await;
    let a = site_an_hour_old(&services, org.id).await;
    let b = site_an_hour_old(&services, org.id).await;
    let before = crate::server::shared::clock::now();

    let mut renamed = a.clone();
    renamed.base.name = "Renamed".to_string();
    let updated = services
        .site_service
        .update(
            &mut renamed,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    assert!(updated.updated_at >= before);
    assert_eq!(renamed.updated_at, updated.updated_at);

    let mut both = vec![updated.clone(), b.clone()];
    for (i, s) in both.iter_mut().enumerate() {
        s.base.name = format!("Edited {i}");
    }
    let before_many = crate::server::shared::clock::now();
    let written = services
        .site_service
        .update_many_base(
            &both,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();

    for row in &written {
        let stored: Site = services
            .site_service
            .get_by_id(&row.id)
            .await
            .unwrap()
            .unwrap();
        assert!(stored.updated_at >= before_many);
        assert_eq!(stored.updated_at, row.updated_at);
        assert!(stored.created_at < before);
    }
}

pub(super) fn update_request(host: &Host, expected_updated_at: DateTime<Utc>) -> UpdateHostRequest {
    UpdateHostRequest {
        id: host.id,
        name: HostName::unnamed().value().as_str().to_string(),
        hostname: None,
        description: Some("Edited".to_string()),
        virtualization_metadata: None,
        virtualization_service_id: None,
        virtualization_interface_id: None,
        tags: vec![],
        expected_updated_at: Some(expected_updated_at),
        manufacturer: None,
        model: None,
        serial_number: None,
        asset_tag: None,
        sys_location: None,
        sys_contact: None,
        management_url: None,
        os: None,
        device_type: None,
        ip_addresses: None,
        ports: None,
        services: None,
        interfaces: None,
        interface_neighbours: None,
        credential_assignments: None,
    }
}

async fn host_on_new_site(services: &ServiceFactory, source: EntitySource) -> Host {
    let org = trialing_org(services).await;
    let site = site_an_hour_old(services, org.id).await;
    let host = Host::new(HostBase {
        site_id: site.id,
        source,
        ..Default::default()
    });
    services
        .host_service
        .create(an_hour_old(host), AuthenticatedEntity::System)
        .await
        .unwrap()
}

/// The value a save returns is the one its next save must send, and the value it replaced is
/// refused.
#[tokio::test]
async fn a_host_save_returns_the_updated_at_its_next_save_sends() {
    let (_storage, services, _container) = test_services().await;
    let host = host_on_new_site(&services, EntitySource::Manual).await;

    let first = services
        .host_service
        .update_from_request(
            update_request(&host, host.updated_at),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    assert!(first.updated_at > host.updated_at);

    let second = services
        .host_service
        .update_from_request(
            update_request(&host, first.updated_at),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
    assert!(second.updated_at >= first.updated_at);

    let stale = services
        .host_service
        .update_from_request(
            update_request(&host, host.updated_at),
            AuthenticatedEntity::System,
        )
        .await;
    assert!(stale.is_err(), "a save from before the first one conflicts");
}

#[tokio::test]
async fn a_host_saves_without_conflict_after_it_is_confirmed() {
    let (_storage, services, _container) = test_services().await;
    let host = host_on_new_site(
        &services,
        EntitySource::Inferred {
            via: InferredVia::Neighbour,
        },
    )
    .await;

    let confirmed = services
        .host_service
        .confirm_host(host.id, AuthenticatedEntity::System)
        .await
        .unwrap();
    assert!(confirmed.updated_at > host.updated_at);

    services
        .host_service
        .update_from_request(
            update_request(&host, confirmed.updated_at),
            AuthenticatedEntity::System,
        )
        .await
        .unwrap();
}
