//! `OrganizationService::record_setup`: the caller that adds an item type is the one that
//! publishes its event, however many requests reach it together. And `POST /organizations/setup`,
//! which records the steps a user dismisses.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{FromRequestParts, State};
use axum::http::{Request, StatusCode};
use email_address::EmailAddress;
use uuid::Uuid;

use super::{access_on, daemon, organization, site, test_services, test_state, user};
use crate::server::{
    auth::middleware::{
        auth::AuthenticatedEntity,
        permissions::{And, Authorized, Can, IsUser, SetupList, Write},
    },
    billing::plans::get_enterprise_plan,
    config::AppState,
    organizations::handlers::{RecordSetupRequest, record_setup_item},
    setup::{
        service::SetupService,
        types::{SetupCompletion, SetupItemDiscriminants, SetupItemState, SetupOperation},
    },
    shared::{
        events::bus::BusChannel, services::traits::CrudService, storage::traits::Storage,
        types::api::ApiJson,
    },
    users::r#impl::permissions::UserOrgPermissions,
};

#[tokio::test]
async fn concurrent_records_of_one_item_add_it_once() {
    let (storage, services, _container) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();

    let organizations = &services.organization_service;
    let completed = || SetupOperation::Completed {
        item_type: SetupItemDiscriminants::Tags,
        completion: SetupCompletion::Done,
        subject_id: None,
        answers: None,
    };
    let (a, b) = tokio::join!(
        organizations.record_setup(org.id, completed(), AuthenticatedEntity::System),
        organizations.record_setup(org.id, completed(), AuthenticatedEntity::System),
    );
    let added = [a.unwrap(), b.unwrap()];
    assert_eq!(added.iter().filter(|added| **added).count(), 1);

    let stored = organizations.get_by_id(&org.id).await.unwrap().unwrap();
    assert_eq!(*stored.base.setup, vec![SetupItemDiscriminants::Tags]);
}

/// `POST /organizations/setup` for `item` dismissed, sent by a user holding `role` in
/// `organization_id`.
async fn dismiss(
    state: &Arc<AppState>,
    organization_id: Uuid,
    role: UserOrgPermissions,
    item: SetupItemDiscriminants,
) -> Result<(), StatusCode> {
    post_setup(state, organization_id, role, &[], item, true).await
}

/// `POST /organizations/setup` for `item`, sent by a user holding `role` in `organization_id`
/// with access to `site_ids`.
async fn post_setup(
    state: &Arc<AppState>,
    organization_id: Uuid,
    role: UserOrgPermissions,
    site_ids: &[Uuid],
    item: SetupItemDiscriminants,
    dismissed: bool,
) -> Result<(), StatusCode> {
    let entity = AuthenticatedEntity::User {
        user_id: Uuid::new_v4(),
        organization_id,
        permissions: role,
        access: access_on(role, site_ids),
        email: EmailAddress::new_unchecked("someone@example.test"),
        email_verified: true,
        terms_accepted_at: None,
    };
    let mut request = Request::new(Body::empty());
    request.extensions_mut().insert(entity);
    let (mut parts, _) = request.into_parts();
    // A role without Setup write is refused here, before the handler runs.
    let auth =
        Authorized::<And<IsUser, Can<SetupList, Write>>>::from_request_parts(&mut parts, state)
            .await
            .map_err(|e| e.0.status)?;
    record_setup_item(
        auth,
        State(state.clone()),
        ApiJson(RecordSetupRequest { item, dismissed }),
    )
    .await
    .map(|_| ())
    .map_err(|e| e.status)
}

/// The endpoint records a dismissable step and refuses a first step. A caller dismisses only a
/// step on their own list, so a step gated on a resource needs write access to it. A dismissed
/// step reads as done in the list the sweep reads.
#[tokio::test]
async fn only_dismissable_steps_are_recorded_and_read_as_done() {
    use SetupItemDiscriminants as T;
    use UserOrgPermissions::{Admin, Member, Viewer};
    let (storage, state, _container) = test_state().await;
    let state = Arc::new(state);
    let mut org = organization();
    org.base.plan = get_enterprise_plan();
    storage.organizations.create(&org).await.unwrap();

    assert_eq!(
        dismiss(&state, org.id, Member, T::InstallDaemon).await,
        Err(StatusCode::BAD_REQUEST)
    );
    // Tags needs Tag write, which a Member has and a Viewer doesn't.
    assert_eq!(
        dismiss(&state, org.id, Viewer, T::Tags).await,
        Err(StatusCode::FORBIDDEN)
    );
    assert_eq!(dismiss(&state, org.id, Member, T::Tags).await, Ok(()));
    // InviteTeam needs Member write, which an Admin has and a Member doesn't.
    assert_eq!(
        dismiss(&state, org.id, Member, T::InviteTeam).await,
        Err(StatusCode::FORBIDDEN)
    );
    assert_eq!(dismiss(&state, org.id, Admin, T::InviteTeam).await, Ok(()));
    // ExploreViews and ApiKeys have no resource gate, so Setup write alone decides: a Viewer
    // has none, a Member has it.
    assert_eq!(
        dismiss(&state, org.id, Viewer, T::ExploreViews).await,
        Err(StatusCode::FORBIDDEN)
    );
    assert_eq!(
        dismiss(&state, org.id, Member, T::ExploreViews).await,
        Ok(())
    );
    assert_eq!(dismiss(&state, org.id, Member, T::ApiKeys).await, Ok(()));

    let org = state
        .services
        .organization_service
        .get_by_id(&org.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        *org.base.setup,
        vec![T::Tags, T::InviteTeam, T::ExploreViews, T::ApiKeys]
    );

    let ctx = state
        .services
        .setup_service
        .gather(&org, None)
        .await
        .unwrap();
    let state_of = |item_type: T| {
        SetupService::list(&ctx)
            .into_iter()
            .find(|entry| T::from(&entry.item) == item_type)
            .map(|entry| entry.state)
    };
    assert_eq!(state_of(T::ExploreViews), Some(SetupItemState::Done));
    assert_eq!(state_of(T::InstallDaemon), Some(SetupItemState::Open));
}

/// A step dismissed through `POST /organizations/setup` reports `Dismissed`, and the dependency
/// tutorial finished through it reports `Done`.
#[tokio::test]
async fn setup_completed_says_whether_a_step_was_done_or_dismissed() {
    use SetupItemDiscriminants as T;
    let (storage, state, _container) = test_state().await;
    let state = Arc::new(state);
    let mut org = organization();
    org.base.plan = get_enterprise_plan();
    storage.organizations.create(&org).await.unwrap();
    // The tutorial is listed to a caller who can draw dependencies, which takes a site.
    let site = site(&org.id);
    storage.sites.create(&site).await.unwrap();
    let mut events =
        BusChannel::<SetupOperation>::channel(&*state.services.event_bus).subscribe_channel();

    let member = UserOrgPermissions::Member;
    assert_eq!(
        post_setup(&state, org.id, member, &[site.id], T::Tags, false).await,
        Ok(())
    );
    assert_eq!(
        post_setup(
            &state,
            org.id,
            member,
            &[site.id],
            T::DependencyTutorial,
            false
        )
        .await,
        Ok(())
    );

    let mut completions = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let SetupOperation::Completed {
            item_type,
            completion,
            ..
        } = event.operation
        {
            completions.push((item_type, completion));
        }
    }
    assert_eq!(
        completions,
        [
            (T::Tags, SetupCompletion::Dismissed),
            (T::DependencyTutorial, SetupCompletion::Done)
        ]
    );
}

/// A step type this build can't read, which a newer build recorded, survives this build recording
/// another step, so the newer build doesn't record and report it again.
#[tokio::test]
async fn a_step_a_newer_build_recorded_is_kept() {
    let (storage, services, _container) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let mut row = org.clone();
    row.base.setup = SetupItemDiscriminants::parse_recorded(vec![
        serde_json::json!("FromANewerBuild"),
        serde_json::json!("Tags"),
    ]);
    storage.organizations.update(&mut row).await.unwrap();

    let organizations = &services.organization_service;
    let record = |item_type| SetupOperation::Completed {
        item_type,
        completion: SetupCompletion::Done,
        subject_id: None,
        answers: None,
    };
    assert!(
        !organizations
            .record_setup(
                org.id,
                record(SetupItemDiscriminants::Tags),
                AuthenticatedEntity::System
            )
            .await
            .unwrap()
    );
    assert!(
        organizations
            .record_setup(
                org.id,
                record(SetupItemDiscriminants::ApiKeys),
                AuthenticatedEntity::System
            )
            .await
            .unwrap()
    );

    let stored = organizations.get_by_id(&org.id).await.unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(stored.base.setup.clone()).unwrap(),
        serde_json::json!(["Tags", "ApiKeys", "FromANewerBuild"])
    );
    // The API carries only the steps this build reads.
    assert_eq!(
        serde_json::to_value(&stored.base).unwrap()["setup"],
        serde_json::json!(["Tags", "ApiKeys"])
    );
}

/// A daemon created for the org but never started (the integrated daemon a signup seeds is
/// provisioned this way) doesn't count as connected, and its first check-in does.
#[tokio::test]
async fn a_daemon_that_never_connected_is_not_connected() {
    let (storage, services, _container) = test_services().await;
    let org = organization();
    storage.organizations.create(&org).await.unwrap();
    let site = site(&org.id);
    storage.sites.create(&site).await.unwrap();
    let daemons = &services.daemon_service;

    assert!(!daemons.org_has_connected_daemon(org.id).await.unwrap());

    let owner = storage.users.create(&user(&org.id)).await.unwrap();
    let mut provisioned = daemon(&site.id, &Uuid::new_v4());
    provisioned.base.last_seen = None;
    provisioned.base.user_id = owner.id;
    let mut provisioned = storage.daemons.create(&provisioned).await.unwrap();
    assert!(!daemons.org_has_connected_daemon(org.id).await.unwrap());

    provisioned.base.last_seen = Some(crate::server::shared::clock::now());
    storage.daemons.update(&mut provisioned).await.unwrap();
    assert!(daemons.org_has_connected_daemon(org.id).await.unwrap());

    // Another org's connected daemon doesn't count.
    let other = organization();
    storage.organizations.create(&other).await.unwrap();
    assert!(!daemons.org_has_connected_daemon(other.id).await.unwrap());
}
