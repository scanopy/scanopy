//! Self-hosted plans bought through the cloud: the entitlement endpoint, the
//! billing middleware's lock on main-app routes, and the writers of
//! `license_paid_through`.

use crate::server::shared::events::types::UpdateReason;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::routing::{get, post};
use axum::{Json, Router};
use axum_client_ip::ClientIp;
use chrono::{DateTime, Duration, Utc};
use email_address::EmailAddress;
use uuid::Uuid;

use super::{TestDb, organization, setup_migrated_test_db, user};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::auth::middleware::billing::require_billing_for_users;
use crate::server::billing::plans::{
    get_enterprise_plan, get_free_plan, get_self_hosted_plus_plan, get_self_hosted_standard_plan,
};
use crate::server::billing::types::base::{
    BillingInvoice, BillingInvoiceLineItem, BillingPlan, BillingReason, InvoiceCollection,
    PlanStatus,
};
use crate::server::config::{AppState, ServerConfig};
use crate::server::license::handlers::{
    create_license_key, get_current_license_key, get_entitlement, rotate_license_key,
};
use crate::server::license::key::LicenseKey;
use crate::server::license::mint::tests::{test_decoding_key, test_issuer};
use crate::server::license::mint::{MintError, PAID_THROUGH_BUFFER_DAYS, key_stops_at};
use crate::server::license::online::{
    ENTITLEMENT_PATH, EntitlementRequest, EntitlementResponse, InstanceUsage,
};
use crate::server::license::operation::{LicenseKeyIssue, LicenseOperation};
use crate::server::license::types::{LicenseKeyType, LicenseStatus};
use crate::server::organizations::r#impl::base::Organization;
use crate::server::organizations::service::SwitchKeyTypeError;
use crate::server::shared::events::traits::{Event, OrgScope, Subscriber};
use crate::server::shared::events::types::BillingOperation;
use crate::server::shared::services::traits::CrudService;
use crate::server::shared::types::api::ApiJson;
use crate::server::shared::types::error_codes::ErrorCode;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

/// App state on a fresh database, billing enforced, signing with the test key.
async fn test_state() -> (Arc<AppState>, TestDb) {
    test_state_with_email_dir(None).await
}

/// As [`test_state`], but with emails written to `email_log_dir` when one is
/// given, so a test can read what a subscriber actually rendered.
pub(super) async fn test_state_with_email_dir(
    email_log_dir: Option<PathBuf>,
) -> (Arc<AppState>, TestDb) {
    test_state_from(ServerConfig {
        enforce_plan_limits_for_testing: true,
        email_log_dir,
        ..ServerConfig::default()
    })
    .await
}

/// App state for Scanopy Cloud on a fresh database. A Stripe secret alone makes
/// the deployment cloud; with no webhook secret no billing service is built, so
/// nothing reaches Stripe.
pub(super) async fn cloud_test_state() -> (Arc<AppState>, TestDb) {
    test_state_from(ServerConfig {
        stripe_secret: Some("sk_test_unused".to_string()),
        ..ServerConfig::default()
    })
    .await
}

/// App state on a fresh database from `config`, signing with the test key.
pub(super) async fn test_state_from(config: ServerConfig) -> (Arc<AppState>, TestDb) {
    let (pool, database_url, container) = setup_migrated_test_db().await;
    pool.close().await;
    let config = ServerConfig {
        database_url,
        ..config
    };
    let mut state = Arc::try_unwrap(AppState::new(config).await.unwrap())
        .ok()
        .expect("state is not shared yet");
    state.license_issuer = Some(Arc::new(test_issuer()));
    (Arc::new(state), container)
}

pub(super) async fn create_org(
    state: &AppState,
    plan: BillingPlan,
    paid_through: Option<DateTime<Utc>>,
) -> Organization {
    let mut org = organization();
    org.base.plan = plan;
    org.base.plan_status = Some(PlanStatus::Trialing);
    org.base.license_paid_through = paid_through;
    state
        .services
        .organization_service
        .create(org, AuthenticatedEntity::System)
        .await
        .unwrap()
}

async fn set_plan(state: &AppState, organization_id: Uuid, plan: BillingPlan) {
    let service = &state.services.organization_service;
    let mut org = service.get_by_id(&organization_id).await.unwrap().unwrap();
    org.base.plan = plan;
    service
        .update(
            &mut org,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
}

pub(super) async fn reload(state: &AppState, organization_id: Uuid) -> Organization {
    state
        .services
        .organization_service
        .get_by_id(&organization_id)
        .await
        .unwrap()
        .unwrap()
}

/// Postgres stores microseconds; keep test timestamps on whole seconds so
/// they round-trip exactly.
pub(super) fn whole_seconds_from_now(days: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(
        (crate::server::shared::clock::now() + Duration::days(days)).timestamp(),
        0,
    )
    .unwrap()
}

pub(super) async fn request_entitlement(
    state: &Arc<AppState>,
    key: String,
) -> Result<String, StatusCode> {
    check_in(state, key, None, None)
        .await
        .map(|response| response.entitlement)
}

async fn check_in(
    state: &Arc<AppState>,
    key: String,
    instance_id: Option<Uuid>,
    non_production: Option<bool>,
) -> Result<EntitlementResponse, StatusCode> {
    get_entitlement(
        State(state.clone()),
        ClientIp("203.0.113.7".parse().unwrap()),
        HeaderMap::new(),
        ApiJson(EntitlementRequest {
            key,
            instance_id,
            non_production,
            install_instance_id: None,
        }),
    )
    .await
    .map(|Json(response)| response.into_data().unwrap())
    .map_err(|error| error.status)
}

#[test]
fn entitlement_route_is_served_at_the_shared_contract_path() {
    let openapi = crate::server::shared::handlers::factory::collect_all_openapi_routes();
    assert!(openapi.paths.paths.contains_key(ENTITLEMENT_PATH));
}

#[tokio::test]
async fn online_keys_are_stable_until_rotated() {
    let (state, _container) = test_state().await;
    let issuer = state.license_issuer.clone().unwrap();
    let service = &state.services.organization_service;
    let org = create_org(&state, get_self_hosted_standard_plan(), None).await;

    // What two clicks of Copy do: one issued-at stamp, one key string.
    let first_stamp = service.license_key_issued_at(org.id).await.unwrap();
    let second_stamp = service.license_key_issued_at(org.id).await.unwrap();
    assert_eq!(first_stamp, second_stamp);
    let key = issuer
        .mint_online_key(&reload(&state, org.id).await, first_stamp)
        .unwrap();
    assert_eq!(
        issuer
            .mint_online_key(&reload(&state, org.id).await, second_stamp)
            .unwrap(),
        key
    );

    // Rotating bumps the key version, so the next copy is a different key.
    // The stamp is whole seconds, so it can still read the same within one.
    service
        .rotate_license_key(org.id, AuthenticatedEntity::System)
        .await
        .unwrap();
    let rotated_stamp = service.license_key_issued_at(org.id).await.unwrap();
    assert!(rotated_stamp >= first_stamp);
    assert_ne!(
        issuer
            .mint_online_key(&reload(&state, org.id).await, rotated_stamp)
            .unwrap(),
        key
    );
}

/// A second production server on the key is refused its entitlement while the
/// first keeps getting its own, told the key is over its limit; the org is
/// marked so the overrun is reported once. A non-production server takes its
/// own slot, and a server too old to say which it is is counted but admitted.
#[tokio::test]
async fn a_second_production_server_is_refused_and_a_non_production_one_admitted() {
    let (state, _container) = test_state().await;
    let issuer = state.license_issuer.clone().unwrap();
    let service = &state.services.organization_service;
    let org = create_org(
        &state,
        get_self_hosted_standard_plan(),
        Some(whole_seconds_from_now(30)),
    )
    .await;
    let stamp = service.license_key_issued_at(org.id).await.unwrap();
    let key = issuer
        .mint_online_key(&reload(&state, org.id).await, stamp)
        .unwrap();
    let first = Some(Uuid::new_v4());
    let second = Some(Uuid::new_v4());

    let admitted = check_in(&state, key.clone(), first, Some(false))
        .await
        .unwrap();
    assert_eq!(
        admitted.instances,
        Some(InstanceUsage {
            active: 1,
            limit: Some(1),
            non_production_active: 0,
            non_production_limit: Some(2),
        })
    );

    let checked_in_at = reload(&state, org.id).await.base.license_checkin_at;
    assert!(checked_in_at.is_some());

    assert_eq!(
        check_in(&state, key.clone(), second, Some(false))
            .await
            .unwrap_err(),
        StatusCode::FORBIDDEN
    );
    let after_refusal = reload(&state, org.id).await;
    assert!(after_refusal.base.notifications.license_over_instance_limit);
    // The refused server didn't check in: the org's check-in time is the
    // admitted server's.
    assert_eq!(after_refusal.base.license_checkin_at, checked_in_at);

    let still_admitted = check_in(&state, key.clone(), first, Some(false))
        .await
        .unwrap();
    assert!(!still_admitted.entitlement.is_empty());
    assert_eq!(still_admitted.instances.unwrap().active, 2);

    let staging = check_in(&state, key.clone(), Some(Uuid::new_v4()), Some(true))
        .await
        .unwrap();
    assert!(!staging.entitlement.is_empty());
    assert_eq!(staging.instances.unwrap().non_production_active, 1);

    let old_build = check_in(&state, key, Some(Uuid::new_v4()), None)
        .await
        .unwrap();
    assert!(!old_build.entitlement.is_empty());
    assert_eq!(old_build.instances.unwrap().active, 3);
}

#[tokio::test]
async fn air_gapped_orgs_cannot_return_to_an_online_key_until_the_period_ends() {
    let (state, _container) = test_state().await;
    let service = &state.services.organization_service;
    let org = create_org(
        &state,
        get_self_hosted_plus_plan(),
        Some(whole_seconds_from_now(365)),
    )
    .await;

    service
        .switch_license_key_type(
            org.id,
            LicenseKeyType::Offline,
            AuthenticatedEntity::System,
            |_| Ok(()),
        )
        .await
        .unwrap();

    // The key already installed runs to its embedded expiry, so going back now
    // would leave two live keys.
    assert!(matches!(
        service
            .switch_license_key_type(
                org.id,
                LicenseKeyType::Online,
                AuthenticatedEntity::System,
                |_| Ok(())
            )
            .await,
        Err(SwitchKeyTypeError::AirGappedStillCurrent { .. })
    ));
    assert_eq!(
        reload(&state, org.id).await.base.license_key_type,
        Some(LicenseKeyType::Offline)
    );

    // Once the period is up, the switch is allowed.
    let mut expired = reload(&state, org.id).await;
    expired.base.license_paid_through = Some(whole_seconds_from_now(-1));
    service
        .update(
            &mut expired,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    service
        .switch_license_key_type(
            org.id,
            LicenseKeyType::Online,
            AuthenticatedEntity::System,
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert_eq!(
        reload(&state, org.id).await.base.license_key_type,
        Some(LicenseKeyType::Online)
    );
}

#[tokio::test]
async fn entitlement_endpoint_accepts_current_keys_and_rejects_the_rest() {
    let (state, _container) = test_state().await;
    let issuer = state.license_issuer.clone().unwrap();
    let service = &state.services.organization_service;
    let paid_through = whole_seconds_from_now(30);
    let org = create_org(&state, get_self_hosted_standard_plan(), Some(paid_through)).await;
    let key = issuer
        .mint_online_key(&org, crate::server::shared::clock::now())
        .unwrap();

    // 200: an entitlement for the org's plan and paid-through date, and the
    // check-in is recorded.
    let entitlement = request_entitlement(&state, key.clone()).await.unwrap();
    let LicenseStatus::Valid(claims) =
        LicenseKey::new(entitlement).validate_with(&test_decoding_key())
    else {
        panic!("entitlement should validate");
    };
    assert_eq!(claims.org_id, Some(org.id.to_string()));
    assert_eq!(
        claims.intended_exp,
        (paid_through + Duration::days(PAID_THROUGH_BUFFER_DAYS)).timestamp()
    );
    assert!(
        reload(&state, org.id)
            .await
            .base
            .license_checkin_at
            .is_some()
    );

    // 400: not a key at all, and an offline-format token presented as an
    // online key.
    assert_eq!(
        request_entitlement(&state, "not-a-key".to_string()).await,
        Err(StatusCode::BAD_REQUEST)
    );
    let offline_format = issuer
        .mint_entitlement(&org, crate::server::shared::clock::now())
        .unwrap();
    assert_eq!(
        request_entitlement(&state, offline_format).await,
        Err(StatusCode::BAD_REQUEST)
    );

    // 403: the key was rotated. The new key works.
    service
        .rotate_license_key(org.id, AuthenticatedEntity::System)
        .await
        .unwrap();
    assert_eq!(
        request_entitlement(&state, key).await,
        Err(StatusCode::FORBIDDEN)
    );
    let current_key = issuer
        .mint_online_key(
            &reload(&state, org.id).await,
            crate::server::shared::clock::now(),
        )
        .unwrap();
    assert!(
        request_entitlement(&state, current_key.clone())
            .await
            .is_ok()
    );

    // 403: the org moved to a cloud plan.
    set_plan(&state, org.id, get_enterprise_plan()).await;
    assert_eq!(
        request_entitlement(&state, current_key).await,
        Err(StatusCode::FORBIDDEN)
    );
}

/// A server still running the key of an org that moved to a cloud plan is
/// refused with a code, and the refused check-in leaves no record: no check-in
/// time, no instance row.
#[tokio::test]
async fn a_cloud_plan_check_in_is_refused_and_not_recorded() {
    let (state, _container) = test_state().await;
    let issuer = state.license_issuer.clone().unwrap();
    let org = create_org(
        &state,
        get_self_hosted_standard_plan(),
        Some(whole_seconds_from_now(30)),
    )
    .await;
    let key = issuer
        .mint_online_key(&org, crate::server::shared::clock::now())
        .unwrap();
    set_plan(&state, org.id, get_free_plan()).await;

    let error = get_entitlement(
        State(state.clone()),
        ClientIp("203.0.113.7".parse().unwrap()),
        HeaderMap::new(),
        ApiJson(EntitlementRequest {
            key,
            instance_id: Some(Uuid::new_v4()),
            non_production: None,
            install_instance_id: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(error.status, StatusCode::FORBIDDEN);
    assert!(matches!(
        error.error_code,
        Some(ErrorCode::LicensePlanHasNoKey)
    ));

    assert_eq!(reload(&state, org.id).await.base.license_checkin_at, None);
    assert!(
        state
            .services
            .server_service
            .list(org.id)
            .await
            .unwrap()
            .is_empty()
    );
}

async fn get_status(addr: SocketAddr, path: &str) -> (u16, String) {
    let response = crate::server::shared::outbound::local_client()
        .build()
        .unwrap()
        .get(format!("http://{addr}{path}"))
        .send()
        .await
        .unwrap();
    (response.status().as_u16(), response.text().await.unwrap())
}

async fn send_status(addr: SocketAddr, method: reqwest::Method, path: &str) -> (u16, String) {
    let response = crate::server::shared::outbound::local_client()
        .build()
        .unwrap()
        .request(method, format!("http://{addr}{path}"))
        .send()
        .await
        .unwrap();
    (response.status().as_u16(), response.text().await.unwrap())
}

async fn set_plan_status(state: &AppState, organization_id: Uuid, status: Option<PlanStatus>) {
    let service = &state.services.organization_service;
    let mut org = service.get_by_id(&organization_id).await.unwrap().unwrap();
    org.base.plan_status = status;
    service
        .update(
            &mut org,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
}

fn pro_plan() -> BillingPlan {
    crate::server::billing::plans::get_purchasable_plans()
        .into_iter()
        .find(|plan| matches!(plan, BillingPlan::Pro(_)))
        .unwrap()
}

/// A cloud org whose subscription ends lands on Free with no status, records
/// the plan it came from, and is not lapsed; the subscription mirrors are
/// cleared.
#[tokio::test]
async fn a_cloud_org_lands_on_free_when_the_subscription_ends() {
    let (state, _container) = test_state().await;
    let service = &state.services.organization_service;
    let org = create_org(&state, pro_plan(), None).await;
    let mut row = service.get_by_id(&org.id).await.unwrap().unwrap();
    row.base.next_renewal_at = Some(whole_seconds_from_now(1));
    row.base.discount_save_offer_percent_off = Some(20);
    row.base.discount_save_offer_active_until = Some(whole_seconds_from_now(30));
    service
        .update(
            &mut row,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();

    service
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

    let ended = reload(&state, org.id).await;
    assert!(ended.base.plan.is_free());
    assert_eq!(ended.base.plan_status, None);
    assert!(!ended.is_lapsed());
    assert_eq!(ended.base.last_downgrade_from_plan, Some(pro_plan()));
    assert!(ended.base.last_downgrade_at.is_some());
    assert!(ended.base.next_renewal_at.is_none());
    assert!(ended.base.discount_save_offer_percent_off.is_none());
    assert!(ended.base.discount_save_offer_active_until.is_none());
}

#[tokio::test]
async fn billing_middleware_locks_main_app_routes_for_self_hosted_plans() {
    let (state, _container) = test_state().await;
    let org = create_org(&state, get_self_hosted_standard_plan(), None).await;
    let owner = AuthenticatedEntity::User {
        user_id: Uuid::new_v4(),
        organization_id: org.id,
        permissions: UserOrgPermissions::Owner,
        access: crate::tests::access_on(UserOrgPermissions::Owner, &[]),
        email: EmailAddress::new_unchecked("owner@example.com"),
        email_verified: true,
        terms_accepted_at: None,
    };

    // A main-app route and a Settings route behind the billing middleware,
    // with the owner already authenticated (the extractor reads the cached
    // entity from request extensions).
    let app = Router::new()
        .route("/api/v1/hosts", get(|| async { "ok" }))
        .route("/api/v1/organizations/current", get(|| async { "ok" }))
        .route("/api/v1/issues", get(|| async { "ok" }))
        .route("/api/v1/issues/summary", get(|| async { "ok" }))
        .route("/api/v1/issues/export/csv", get(|| async { "ok" }))
        .route(
            "/api/v1/organizations/referral-source",
            post(|| async { "ok" }),
        )
        .route("/api/v1/organizations/profile", post(|| async { "ok" }))
        .route("/api/v1/organizations/setup", post(|| async { "ok" }))
        .route("/api/v1/users", get(|| async { "ok" }))
        .route(
            "/api/v1/invites",
            get(|| async { "ok" }).post(|| async { "ok" }),
        )
        .route("/api/v1/sites", get(|| async { "ok" }))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_billing_for_users,
        ))
        .layer(middleware::from_fn(
            move |mut request: Request<Body>, next: Next| {
                let owner = owner.clone();
                async move {
                    request.extensions_mut().insert(owner);
                    next.run(request).await
                }
            },
        ))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let (status, body) = get_status(addr, "/api/v1/hosts").await;
    assert_eq!(status, 403);
    assert!(body.contains("billing_self_hosted_plan_locked"));
    // Its members and invites are open, so a team can share the key. It has no sites.
    assert_eq!(get_status(addr, "/api/v1/users").await.0, 200);
    assert_eq!(get_status(addr, "/api/v1/invites").await.0, 200);
    assert_eq!(
        send_status(addr, reqwest::Method::POST, "/api/v1/invites")
            .await
            .0,
        200
    );
    assert_eq!(get_status(addr, "/api/v1/sites").await.0, 403);
    assert_eq!(
        get_status(addr, "/api/v1/organizations/current").await.0,
        200
    );
    // Its account's Issues and their export are open to it, and so are the Setup questions'
    // answers and dismissals; other writes to the org are not.
    assert_eq!(get_status(addr, "/api/v1/issues").await.0, 200);
    assert_eq!(get_status(addr, "/api/v1/issues/summary").await.0, 200);
    assert_eq!(get_status(addr, "/api/v1/issues/export/csv").await.0, 200);
    for path in [
        "/api/v1/organizations/referral-source",
        "/api/v1/organizations/profile",
        "/api/v1/organizations/setup",
    ] {
        assert_eq!(send_status(addr, reqwest::Method::POST, path).await.0, 200);
    }

    // Switching to a cloud plan unlocks the main app; switching back locks it.
    set_plan(&state, org.id, get_enterprise_plan()).await;
    assert_eq!(get_status(addr, "/api/v1/hosts").await.0, 200);
    set_plan(&state, org.id, get_self_hosted_standard_plan()).await;
    assert_eq!(get_status(addr, "/api/v1/hosts").await.0, 403);
}

/// A cloud org on Free uses the app and can read the diagram, but the topology
/// stream and its snapshots wait for a plan that includes them.
#[tokio::test]
async fn billing_middleware_keeps_free_out_of_the_topology_view() {
    let (state, _container) = test_state().await;
    let org = create_org(&state, get_free_plan(), None).await;
    set_plan_status(&state, org.id, None).await;
    let owner = AuthenticatedEntity::User {
        user_id: Uuid::new_v4(),
        organization_id: org.id,
        permissions: UserOrgPermissions::Owner,
        access: crate::tests::access_on(UserOrgPermissions::Owner, &[]),
        email: EmailAddress::new_unchecked("owner@example.com"),
        email_verified: true,
        terms_accepted_at: None,
    };

    let app = Router::new()
        .route(
            "/api/v1/hosts",
            get(|| async { "ok" }).post(|| async { "ok" }),
        )
        .route("/api/v1/topologies/data", get(|| async { "ok" }))
        .route("/api/v1/topologies/export/csv", get(|| async { "ok" }))
        .route("/api/v1/snapshots", get(|| async { "ok" }))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_billing_for_users,
        ))
        .layer(middleware::from_fn(
            move |mut request: Request<Body>, next: Next| {
                let owner = owner.clone();
                async move {
                    request.extensions_mut().insert(owner);
                    next.run(request).await
                }
            },
        ))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    assert_eq!(get_status(addr, "/api/v1/hosts").await.0, 200);
    assert_eq!(
        send_status(addr, reqwest::Method::POST, "/api/v1/hosts")
            .await
            .0,
        200
    );
    // The diagram the app draws behind its plan prompt.
    assert_eq!(get_status(addr, "/api/v1/topologies/data").await.0, 200);
    for path in ["/api/v1/topologies/export/csv", "/api/v1/snapshots"] {
        let (status, body) = get_status(addr, path).await;
        assert_eq!(status, 402, "{path}");
        assert!(body.contains("billing_feature_not_available"), "{body}");
    }

    // A plan with the topology view opens the rest.
    set_plan(&state, org.id, pro_plan()).await;
    set_plan_status(&state, org.id, Some(PlanStatus::Trialing)).await;
    assert_eq!(
        get_status(addr, "/api/v1/topologies/export/csv").await.0,
        200
    );
}

#[tokio::test]
async fn switching_key_type_retires_the_previous_key() {
    let (state, _container) = test_state().await;
    let issuer = state.license_issuer.clone().unwrap();
    let service = &state.services.organization_service;
    let org = create_org(
        &state,
        get_self_hosted_plus_plan(),
        Some(whole_seconds_from_now(365)),
    )
    .await;

    let issued_at = service.license_key_issued_at(org.id).await.unwrap();
    let online_key = issuer
        .mint_online_key(&reload(&state, org.id).await, issued_at)
        .unwrap();
    assert!(
        request_entitlement(&state, online_key.clone())
            .await
            .is_ok()
    );

    // Switching to air-gapped retires the online key.
    service
        .switch_license_key_type(
            org.id,
            LicenseKeyType::Offline,
            AuthenticatedEntity::System,
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert_eq!(
        reload(&state, org.id).await.base.license_key_type,
        Some(LicenseKeyType::Offline)
    );
    assert_eq!(
        request_entitlement(&state, online_key).await,
        Err(StatusCode::FORBIDDEN)
    );

    // Asking for the type already issued is a re-read, not another switch.
    let version = reload(&state, org.id).await.base.license_key_version;
    service
        .switch_license_key_type(
            org.id,
            LicenseKeyType::Offline,
            AuthenticatedEntity::System,
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert_eq!(
        reload(&state, org.id).await.base.license_key_version,
        version
    );
}

#[tokio::test]
async fn a_refused_key_type_leaves_the_organization_where_it_was() {
    let (state, _container) = test_state().await;
    let service = &state.services.organization_service;
    let org = create_org(
        &state,
        get_self_hosted_plus_plan(),
        Some(whole_seconds_from_now(365)),
    )
    .await;
    let before = reload(&state, org.id).await;

    // The switch retires the key the org is running and the version bump
    // cannot be undone, so a refusal has to abandon the switch rather than
    // persist a type the org cannot be issued. Otherwise every later read
    // mints that stored type and fails.
    let refused = service
        .switch_license_key_type(
            org.id,
            LicenseKeyType::Offline,
            AuthenticatedEntity::System,
            |_| Err(MintError::OfflineRequiresPayment),
        )
        .await;
    assert!(matches!(refused, Err(SwitchKeyTypeError::Mint(_))));

    let after = reload(&state, org.id).await;
    assert_eq!(after.base.license_key_type, before.base.license_key_type);
    assert_eq!(
        after.base.license_key_version,
        before.base.license_key_version
    );
}

#[tokio::test]
async fn license_paid_through_follows_self_hosted_trials_and_invoices() {
    let (state, _container) = test_state().await;
    let service = &state.services.organization_service;
    let self_hosted = create_org(&state, get_self_hosted_standard_plan(), None).await;
    let cloud = create_org(&state, get_enterprise_plan(), None).await;
    let trial_end = whole_seconds_from_now(30);

    let trial_started = |organization_id: Uuid, plan: BillingPlan| {
        Event::new(
            OrgScope { organization_id },
            BillingOperation::TrialStarted {
                plan,
                trial_end,
                trial_days: 14,
            },
            AuthenticatedEntity::System,
        )
    };
    service
        .apply_billing(
            self_hosted.id,
            vec![trial_started(
                self_hosted.id,
                get_self_hosted_standard_plan(),
            )],
        )
        .await
        .unwrap();
    service
        .apply_billing(
            cloud.id,
            vec![trial_started(cloud.id, get_enterprise_plan())],
        )
        .await
        .unwrap();
    assert_eq!(
        reload(&state, self_hosted.id)
            .await
            .base
            .license_paid_through,
        Some(trial_end)
    );
    assert_eq!(
        reload(&state, cloud.id).await.base.license_paid_through,
        None
    );

    // The first annual invoice after the trial moves it to the period end.
    let period_end = whole_seconds_from_now(395);
    let invoice = BillingInvoice {
        paid_at: None,
        paid_outside_stripe: false,
        stripe_invoice_id: "in_test".to_string().into(),
        amount_paid_cents: 400_000,
        currency: "usd".to_string().into(),
        created_at: trial_end,
        period_start: trial_end,
        period_end: trial_end,
        billing_reason: BillingReason::SubscriptionCycle,
        line_items: vec![BillingInvoiceLineItem {
            description: None.into(),
            amount_cents: 400_000,
            period_start: trial_end,
            period_end,
            product: Some(get_self_hosted_standard_plan().stripe_product_id()).into(),
        }],
        invoice_pdf: None.into(),
        hosted_invoice_url: None.into(),
        collection: InvoiceCollection::ChargeAutomatically,
        po_number: None.into(),
        amount_due_cents: 400_000,
        total_cents: 400_000,
        due_date: None,
    };
    service
        .apply_billing(
            self_hosted.id,
            vec![Event::new(
                OrgScope {
                    organization_id: self_hosted.id,
                },
                BillingOperation::PaymentSucceeded {
                    invoice,
                    previous_license_paid_through: None,
                },
                AuthenticatedEntity::System,
            )],
        )
        .await
        .unwrap();
    assert_eq!(
        reload(&state, self_hosted.id)
            .await
            .base
            .license_paid_through,
        Some(period_end)
    );
}

#[tokio::test]
async fn a_stranded_air_gapped_organization_heals_on_read() {
    let (state, _container) = test_state().await;
    let service = &state.services.organization_service;
    // Trialing with no card, so an air-gapped key is refused with
    // `OfflineRequiresPayment` — the state a declined charge leaves behind.
    let org = create_org(
        &state,
        get_self_hosted_plus_plan(),
        Some(whole_seconds_from_now(365)),
    )
    .await;
    let mut stranded = reload(&state, org.id).await;
    stranded.base.license_key_type = Some(LicenseKeyType::Offline);
    service
        .update(
            &mut stranded,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();

    let owner = AuthenticatedEntity::User {
        user_id: Uuid::new_v4(),
        organization_id: org.id,
        permissions: UserOrgPermissions::Owner,
        access: crate::tests::access_on(UserOrgPermissions::Owner, &[]),
        email: EmailAddress::new_unchecked("owner@example.com"),
        email_verified: true,
        terms_accepted_at: None,
    };
    // The extractor takes the entity cached in request extensions, so the
    // route can be served without a session.
    let app = Router::new()
        .route("/keys/current", get(get_current_license_key))
        .layer(middleware::from_fn(
            move |mut request: Request<Body>, next: Next| {
                let owner = owner.clone();
                async move {
                    request.extensions_mut().insert(owner);
                    next.run(request).await
                }
            },
        ))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    // Minting the stored type would 403 forever, and the switch back is
    // refused while paid-through is ahead. The read repairs the row instead.
    let (status, body) = get_status(addr, "/keys/current").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("Online"), "{body}");
    assert_eq!(
        reload(&state, org.id).await.base.license_key_type,
        Some(LicenseKeyType::Online)
    );
}

#[tokio::test]
async fn the_airgap_renewal_email_dates_the_key_already_installed() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
    let service = &state.services.organization_service;

    // An air-gapped org part-way through a licence period, with an owner for
    // the email to reach.
    let paid_through_before = whole_seconds_from_now(5);
    let org = create_org(
        &state,
        get_self_hosted_plus_plan(),
        Some(paid_through_before),
    )
    .await;
    let mut air_gapped = reload(&state, org.id).await;
    air_gapped.base.license_key_type = Some(LicenseKeyType::Offline);
    service
        .update(
            &mut air_gapped,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();

    let mut owner = user(&org.id);
    owner.base.email = EmailAddress::new_unchecked("owner@example.test");
    owner.base.permissions = UserOrgPermissions::Owner;
    owner.base.email_verified = true;
    state
        .services
        .user_service
        .create(owner, AuthenticatedEntity::System)
        .await
        .unwrap();

    // The renewal moves paid-through a year out. The key on their server
    // predates it, so the email has to name the old date plus the buffer and
    // grace, never the renewed one.
    let renewed_through = whole_seconds_from_now(370);
    let invoice = BillingInvoice {
        paid_at: None,
        paid_outside_stripe: false,
        stripe_invoice_id: "in_renewal".to_string().into(),
        amount_paid_cents: 400_000,
        currency: "usd".to_string().into(),
        created_at: paid_through_before,
        period_start: paid_through_before,
        period_end: renewed_through,
        billing_reason: BillingReason::SubscriptionCycle,
        line_items: vec![BillingInvoiceLineItem {
            description: None.into(),
            amount_cents: 400_000,
            period_start: paid_through_before,
            period_end: renewed_through,
            product: Some(get_self_hosted_plus_plan().stripe_product_id()).into(),
        }],
        invoice_pdf: None.into(),
        hosted_invoice_url: None.into(),
        collection: InvoiceCollection::ChargeAutomatically,
        po_number: None.into(),
        amount_due_cents: 400_000,
        total_cents: 400_000,
        due_date: None,
    };

    // Driven straight at the email subscriber. The date rides on the event
    // precisely so it does not depend on the org row, which is deliberately
    // left at its old value here.
    let email_service = state.services.email_service.clone().unwrap();
    email_service
        .handle(vec![Event::new(
            OrgScope {
                organization_id: org.id,
            },
            BillingOperation::PaymentSucceeded {
                invoice,
                previous_license_paid_through: Some(paid_through_before),
            },
            AuthenticatedEntity::System,
        )])
        .await
        .unwrap();

    let sent = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        // The logging transport writes each email's inline logos beside it as PNGs.
        .filter(|path| path.extension().is_some_and(|ext| ext == "html"))
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect::<Vec<_>>()
        .join("\n");

    // The email names both dates, the renewed period and the installed key's
    // end, so presence alone proves nothing: assert the sentence that carries
    // the installed key's date.
    let installed_key_expiry = key_stops_at(paid_through_before)
        .format("%B %-d, %Y")
        .to_string();
    assert!(
        sent.contains(&format!(
            "still ends on <strong>{installed_key_expiry}</strong>"
        )),
        "the installed key should be dated from the previous paid-through ({installed_key_expiry}): {sent}"
    );
    let renewed = renewed_through.format("%B %-d, %Y").to_string();
    assert!(
        !sent.contains(&format!("still ends on <strong>{renewed}</strong>")),
        "the installed key's expiry must not come from the renewed period ({renewed}): {sent}"
    );
}

/// The one-shot fill writes an org whose invoice was open before the column
/// existed, and leaves a date the billing mirror has since recorded.
#[tokio::test]
async fn filling_the_unpaid_start_writes_only_an_empty_column() {
    let (state, _container) = test_state().await;
    let service = &state.services.organization_service;
    let org = create_org(&state, get_self_hosted_plus_plan(), None).await;
    let first = whole_seconds_from_now(-5);

    assert!(
        service
            .fill_license_unpaid_from(org.id, first)
            .await
            .unwrap()
    );
    assert_eq!(
        reload(&state, org.id).await.base.license_unpaid_from,
        Some(first)
    );

    assert!(
        !service
            .fill_license_unpaid_from(org.id, whole_seconds_from_now(-60))
            .await
            .unwrap()
    );
    assert_eq!(
        reload(&state, org.id).await.base.license_unpaid_from,
        Some(first)
    );
}

#[tokio::test]
async fn sent_invoices_license_until_due_and_give_back_on_void() {
    let (state, _container) = test_state().await;
    let service = &state.services.organization_service;
    let trial_end = whole_seconds_from_now(3);
    let org = create_org(&state, get_self_hosted_standard_plan(), Some(trial_end)).await;
    let due = whole_seconds_from_now(33);

    let sent = |period_start: DateTime<Utc>, due_date: DateTime<Utc>| BillingInvoice {
        paid_at: None,
        paid_outside_stripe: false,
        stripe_invoice_id: "in_sent".to_string().into(),
        amount_paid_cents: 0,
        currency: "usd".to_string().into(),
        created_at: period_start,
        period_start,
        period_end: period_start,
        billing_reason: BillingReason::SubscriptionCycle,
        line_items: vec![BillingInvoiceLineItem {
            description: None.into(),
            amount_cents: 400_000,
            period_start,
            period_end: period_start + Duration::days(365),
            product: Some(get_self_hosted_standard_plan().stripe_product_id()).into(),
        }],
        invoice_pdf: None.into(),
        hosted_invoice_url: None.into(),
        collection: InvoiceCollection::SendInvoice,
        po_number: None.into(),
        amount_due_cents: 400_000,
        total_cents: 400_000,
        due_date: Some(due_date),
    };
    let publish = |operation: BillingOperation| {
        service.apply_billing(
            org.id,
            vec![Event::new(
                OrgScope {
                    organization_id: org.id,
                },
                operation,
                AuthenticatedEntity::System,
            )],
        )
    };

    // Issued: licensed past the due date, and the org counts as able to pay.
    let issued = sent(trial_end, due);
    let provisional = issued.provisional_paid_through().unwrap();
    publish(BillingOperation::InvoiceIssued {
        invoice: issued.clone(),
    })
    .await
    .unwrap();
    let reloaded = reload(&state, org.id).await;
    assert_eq!(reloaded.base.license_paid_through, Some(provisional));
    // Paying against a PO is a way to pay, so nothing asks for a card.
    assert!(reloaded.base.bills_by_invoice);
    assert!(!reloaded.base.has_payment_method);
    assert!(reloaded.can_pay());
    // An air-gapped key minted while the invoice isn't overdue runs to the
    // provisional date, so the plan-change lock reads that date. Once the
    // subscription is past due, a key minted then stops where the unpaid
    // period starts, and the expiry warning and lock read that date.
    assert_eq!(reloaded.base.license_unpaid_from, Some(trial_end));
    let mut air_gapped = reloaded.clone();
    air_gapped.base.license_key_type = Some(LicenseKeyType::Offline);
    let now = crate::server::shared::clock::now();
    assert_eq!(air_gapped.air_gapped_key_current_until(), Some(provisional));
    air_gapped.base.plan_status = Some(crate::server::billing::types::base::PlanStatus::PastDue);
    assert_eq!(air_gapped.airgap_key_expiring(now), Some(trial_end));
    assert_eq!(air_gapped.air_gapped_key_current_until(), Some(trial_end));

    // An invoice due earlier never shortens the period already granted.
    publish(BillingOperation::InvoiceIssued {
        invoice: sent(trial_end, whole_seconds_from_now(5)),
    })
    .await
    .unwrap();
    assert_eq!(
        reload(&state, org.id).await.base.license_paid_through,
        Some(provisional)
    );

    // Voided: back to where the unpaid period started.
    publish(BillingOperation::InvoiceVoided {
        invoice: issued.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        reload(&state, org.id).await.base.license_paid_through,
        Some(trial_end)
    );
    assert_eq!(reload(&state, org.id).await.base.license_unpaid_from, None);

    // Paid: the term end replaces the provisional date, and a late void of the
    // same invoice leaves the paid term alone.
    publish(BillingOperation::InvoiceIssued {
        invoice: issued.clone(),
    })
    .await
    .unwrap();
    publish(BillingOperation::PaymentSucceeded {
        invoice: issued.clone(),
        previous_license_paid_through: None,
    })
    .await
    .unwrap();
    let term_end = issued.license_paid_through();
    assert_eq!(
        reload(&state, org.id).await.base.license_paid_through,
        term_end
    );
    assert_eq!(reload(&state, org.id).await.base.license_unpaid_from, None);
    publish(BillingOperation::InvoiceVoided { invoice: issued })
        .await
        .unwrap();
    assert_eq!(
        reload(&state, org.id).await.base.license_paid_through,
        term_end
    );

    // The subscription that billed by invoice is gone, so the org is back to
    // having no way to pay and the card prompts return.
    publish(BillingOperation::SubscriptionCancelled {
        plan: get_self_hosted_standard_plan(),
        reason_code: None,
        stripe_feedback: None,
        stripe_reason: None,
        internal_reason: None.into(),
        comment: None.into(),
        period_end: crate::server::shared::clock::now(),
        was_trialing: false,
        mrr_amount_cents: 0,
        tenure_days: 30,
        license_key_type: None,
        defaulted: false,
    })
    .await
    .unwrap();
    let cancelled = reload(&state, org.id).await;
    assert!(!cancelled.base.bills_by_invoice);
    assert!(!cancelled.can_pay());
    // The org lapses on its plan rather than moving to Free, and the period
    // it was licensed for is left alone so the key runs out on schedule.
    assert_eq!(cancelled.base.plan, get_self_hosted_standard_plan());
    assert_eq!(cancelled.base.plan_status, Some(PlanStatus::Cancelled));
    assert!(cancelled.is_lapsed());
    assert_eq!(cancelled.base.license_paid_through, term_end);
}

/// The air-gapped expiry email: who the dispatch pass warns, and that it says so once per
/// license period. Stripe's `invoice.upcoming` never fires for invoice-billed
/// subscriptions, so this email is the only warning these customers get.
#[tokio::test]
async fn the_airgap_expiry_email_warns_once_per_license_period() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _container) = test_state_with_email_dir(Some(dir.path().to_path_buf())).await;
    let service = &state.services.organization_service;
    let dispatch = state.services.email_dispatch_service.clone();
    let pass = || dispatch.run_pass(crate::server::shared::clock::now());

    let air_gapped = |org: &Organization| {
        let service = service.clone();
        let id = org.id;
        async move {
            let mut org = service.get_by_id(&id).await.unwrap().unwrap();
            org.base.license_key_type = Some(LicenseKeyType::Offline);
            service
                .update(
                    &mut org,
                    AuthenticatedEntity::System,
                    UpdateReason::EntityRequested,
                )
                .await
                .unwrap();
        }
    };
    let add_owner = |org_id: Uuid, email: &str| {
        let user_service = state.services.user_service.clone();
        let mut owner = user(&org_id);
        owner.base.email = EmailAddress::new_unchecked(email);
        owner.base.permissions = UserOrgPermissions::Owner;
        owner.base.email_verified = true;
        async move {
            user_service
                .create(owner, AuthenticatedEntity::System)
                .await
                .unwrap();
        }
    };

    // Inside the window, air-gapped: warned.
    let expiring_soon = whole_seconds_from_now(7);
    let warned = create_org(&state, get_self_hosted_plus_plan(), Some(expiring_soon)).await;
    air_gapped(&warned).await;
    add_owner(warned.id, "airgap@example.test").await;

    // Inside the window but on an online key: its server collects the renewal
    // by itself, so there is nothing to tell it.
    let online = create_org(&state, get_self_hosted_plus_plan(), Some(expiring_soon)).await;
    add_owner(online.id, "online@example.test").await;

    // Air-gapped but a long way from expiry: not yet.
    let later = create_org(
        &state,
        get_self_hosted_plus_plan(),
        Some(whole_seconds_from_now(90)),
    )
    .await;
    air_gapped(&later).await;
    add_owner(later.id, "later@example.test").await;

    let sent = |dir: &std::path::Path| {
        // The logged email's inline icon tiles sit beside it as `.png` files.
        std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_none_or(|ext| ext != "png"))
            .map(|path| std::fs::read_to_string(path).unwrap())
            .collect::<Vec<_>>()
            .join("\n")
    };

    pass().await.unwrap();
    let first_pass = sent(dir.path());
    assert!(
        first_pass.contains(&key_stops_at(expiring_soon).format("%B %-d, %Y").to_string()),
        "the air-gapped org inside the window should be warned: {first_pass}"
    );
    assert_eq!(
        reload(&state, warned.id)
            .await
            .base
            .notifications
            .airgap_expiry_notified_through,
        Some(expiring_soon)
    );
    assert!(
        reload(&state, online.id)
            .await
            .base
            .notifications
            .airgap_expiry_notified_through
            .is_none(),
        "an online-key org has nothing to copy by hand"
    );
    assert!(
        reload(&state, later.id)
            .await
            .base
            .notifications
            .airgap_expiry_notified_through
            .is_none(),
        "an org months from expiry is warned nearer the time"
    );

    // A second pass the same day says nothing further.
    let warnings =
        |dir: &std::path::Path| sent(dir).matches("utm_campaign=airgap_expiring").count();
    let before_second = warnings(dir.path());
    pass().await.unwrap();
    assert_eq!(
        warnings(dir.path()),
        before_second,
        "the ratchet should stop a second warning for the same period"
    );

    // A renewal moves paid-through, which re-arms the warning for the new one.
    let renewed_through = whole_seconds_from_now(10);
    let mut renewed = reload(&state, warned.id).await;
    renewed.base.license_paid_through = Some(renewed_through);
    service
        .update(
            &mut renewed,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    pass().await.unwrap();
    assert_eq!(
        reload(&state, warned.id)
            .await
            .base
            .notifications
            .airgap_expiry_notified_through,
        Some(renewed_through)
    );
}

/// The annual renewal reminder: who a dispatch pass reminds, and that it goes out once per
/// renewal and again for the next one.
#[tokio::test]
async fn the_annual_renewal_reminder_goes_out_once_per_renewal() {
    let dir = tempfile::tempdir().unwrap();
    // Scanopy Cloud sends it: a Stripe secret makes the deployment cloud.
    let (state, _container) = test_state_from(ServerConfig {
        stripe_secret: Some("sk_test_unused".to_string()),
        email_log_dir: Some(dir.path().to_path_buf()),
        ..ServerConfig::default()
    })
    .await;
    let service = &state.services.organization_service;
    let dispatch = state.services.email_dispatch_service.clone();
    let pass = || dispatch.run_pass(crate::server::shared::clock::now());

    async fn renewing(
        state: &AppState,
        plan: BillingPlan,
        status: PlanStatus,
        renews_at: DateTime<Utc>,
        email: &str,
    ) -> Organization {
        let service = &state.services.organization_service;
        let org = create_org(state, plan, None).await;
        let mut org = service.get_by_id(&org.id).await.unwrap().unwrap();
        org.base.plan_status = Some(status);
        org.base.next_renewal_at = Some(renews_at);
        service
            .update(
                &mut org,
                AuthenticatedEntity::System,
                UpdateReason::EntityRequested,
            )
            .await
            .unwrap();
        let mut owner = user(&org.id);
        owner.base.email = EmailAddress::new_unchecked(email);
        owner.base.permissions = UserOrgPermissions::Owner;
        owner.base.email_verified = true;
        state
            .services
            .user_service
            .create(owner, AuthenticatedEntity::System)
            .await
            .unwrap();
        org
    }
    let reminded = |id: Uuid| {
        let state = &state;
        async move {
            reload(state, id)
                .await
                .base
                .notifications
                .renewal_reminder_sent_for
        }
    };
    let reminders = |dir: &std::path::Path| {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_none_or(|ext| ext != "png"))
            .map(|path| std::fs::read_to_string(path).unwrap())
            .filter(|body| body.contains("utm_campaign=annual_renewal_reminder"))
            .count()
    };

    let soon = whole_seconds_from_now(20);
    let annual = renewing(
        &state,
        get_self_hosted_standard_plan(),
        PlanStatus::Active,
        soon,
        "annual@example.test",
    )
    .await;
    let cancelling = renewing(
        &state,
        get_self_hosted_standard_plan(),
        PlanStatus::PendingCancellation,
        soon,
        "cancelling@example.test",
    )
    .await;
    let far_off = renewing(
        &state,
        get_self_hosted_standard_plan(),
        PlanStatus::Active,
        whole_seconds_from_now(90),
        "later@example.test",
    )
    .await;

    pass().await.unwrap();
    assert_eq!(reminded(annual.id).await, Some(soon));
    assert_eq!(reminded(cancelling.id).await, None, "set to cancel");
    assert_eq!(reminded(far_off.id).await, None, "reminded nearer the time");
    assert_eq!(reminders(dir.path()), 1);

    // The marker is in the database, so a later pass (or a restarted server) sends nothing more.
    pass().await.unwrap();
    assert_eq!(reminders(dir.path()), 1, "once per renewal");

    // Next year's renewal date re-arms the reminder.
    let next_year = whole_seconds_from_now(25);
    let mut renewed = reload(&state, annual.id).await;
    renewed.base.next_renewal_at = Some(next_year);
    service
        .update(
            &mut renewed,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();
    pass().await.unwrap();
    assert_eq!(reminded(annual.id).await, Some(next_year));
    assert_eq!(reminders(dir.path()), 2);
}

/// The key events the recorder saw, in order: `Some(issue)` for a `license_key_issued`, `None`
/// for a `license_key_rotated`.
fn key_events(
    recorded: &std::sync::Mutex<Vec<LicenseOperation>>,
) -> Vec<(LicenseKeyType, Option<LicenseKeyIssue>)> {
    recorded
        .lock()
        .unwrap()
        .iter()
        .filter_map(|operation| match operation {
            LicenseOperation::LicenseKeyIssued {
                key_type, issue, ..
            } => Some((*key_type, Some(*issue))),
            LicenseOperation::LicenseKeyRotated { key_type, .. } => Some((*key_type, None)),
            _ => None,
        })
        .collect()
}

/// Collects the license key events published on the bus.
struct IssueRecorder {
    issued: Arc<std::sync::Mutex<Vec<LicenseOperation>>>,
}

#[async_trait::async_trait]
impl Subscriber<LicenseOperation> for IssueRecorder {
    fn filter(&self) -> crate::server::shared::events::traits::EventFilter<LicenseOperation> {
        crate::server::shared::events::traits::EventFilter::all()
    }
    async fn handle(&self, events: Vec<Event<LicenseOperation>>) -> anyhow::Result<()> {
        self.issued
            .lock()
            .unwrap()
            .extend(events.into_iter().map(|event| event.operation));
        Ok(())
    }
}

/// A Plus trial with no key yet, the key routes served as its owner, and the key issues
/// published from here on.
async fn keyless_plus_trial() -> (
    Arc<AppState>,
    TestDb,
    Uuid,
    String,
    Arc<std::sync::Mutex<Vec<LicenseOperation>>>,
) {
    let (state, container) = test_state().await;
    let trial_end = whole_seconds_from_now(30);
    let org = create_org(&state, get_self_hosted_plus_plan(), Some(trial_end)).await;
    let mut trialing = reload(&state, org.id).await;
    trialing.base.trial_end_date = Some(trial_end);
    state
        .services
        .organization_service
        .update(
            &mut trialing,
            AuthenticatedEntity::System,
            UpdateReason::EntityRequested,
        )
        .await
        .unwrap();

    let issued = Arc::new(std::sync::Mutex::new(Vec::new()));
    state
        .services
        .event_bus
        .register(
            Arc::new(IssueRecorder {
                issued: issued.clone(),
            }),
            "issue_recorder:billing_operation",
        )
        .await;

    let owner = AuthenticatedEntity::User {
        user_id: Uuid::new_v4(),
        organization_id: org.id,
        permissions: UserOrgPermissions::Owner,
        access: crate::tests::access_on(UserOrgPermissions::Owner, &[]),
        email: EmailAddress::new_unchecked("owner@example.com"),
        email_verified: true,
        terms_accepted_at: None,
    };
    let app = Router::new()
        .route("/keys", post(create_license_key))
        .route("/keys/current", get(get_current_license_key))
        .route("/keys/rotate", post(rotate_license_key))
        .layer(middleware::from_fn(
            move |mut request: Request<Body>, next: Next| {
                let owner = owner.clone();
                async move {
                    request.extensions_mut().insert(owner);
                    next.run(request).await
                }
            },
        ))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (state, container, org.id, format!("http://{addr}"), issued)
}

async fn request_key(base: &str, key_type: LicenseKeyType) -> (u16, String) {
    let response = crate::server::shared::outbound::local_client()
        .build()
        .unwrap()
        .post(format!("{base}/keys"))
        .json(&serde_json::json!({ "key_type": key_type }))
        .send()
        .await
        .unwrap();
    (response.status().as_u16(), response.text().await.unwrap())
}

async fn read_key(base: &str) -> (u16, String) {
    let response = crate::server::shared::outbound::local_client()
        .build()
        .unwrap()
        .get(format!("{base}/keys/current"))
        .send()
        .await
        .unwrap();
    (response.status().as_u16(), response.text().await.unwrap())
}

async fn rotate_key(base: &str) -> (u16, String) {
    let response = crate::server::shared::outbound::local_client()
        .build()
        .unwrap()
        .post(format!("{base}/keys/rotate"))
        .send()
        .await
        .unwrap();
    (response.status().as_u16(), response.text().await.unwrap())
}

/// The setup wizard reads the current key as the trial starts, then asks for an air-gapped
/// one. The read must not issue the org an online key it never chose. Asking again, as a
/// second pass through the wizard does, hands out the same key and says so.
#[tokio::test]
async fn reading_the_key_before_choosing_air_gapped_issues_no_online_key() {
    let (state, _container, org_id, base, recorded) = keyless_plus_trial().await;

    let (status, body) = read_key(&base).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        reload(&state, org_id).await.base.license_key_issued_at,
        None,
        "reading the key issued one"
    );

    let (status, body) = request_key(&base, LicenseKeyType::Offline).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = read_key(&base).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = request_key(&base, LicenseKeyType::Offline).await;
    assert_eq!(status, 200, "{body}");
    state.services.event_bus.flush().await;

    assert_eq!(
        key_events(&recorded),
        vec![
            (LicenseKeyType::Offline, Some(LicenseKeyIssue::First)),
            (LicenseKeyType::Offline, Some(LicenseKeyIssue::Repeated)),
        ]
    );
}

/// Every key request is announced, with what it did to the org's key; reads announce nothing.
#[tokio::test]
async fn every_key_request_is_announced_and_reads_are_not() {
    let (state, _container, _org_id, base, recorded) = keyless_plus_trial().await;

    for _ in 0..2 {
        let (status, body) = request_key(&base, LicenseKeyType::Online).await;
        assert_eq!(status, 200, "{body}");
        let (status, body) = read_key(&base).await;
        assert_eq!(status, 200, "{body}");
    }
    state.services.event_bus.flush().await;

    assert_eq!(
        key_events(&recorded),
        vec![
            (LicenseKeyType::Online, Some(LicenseKeyIssue::First)),
            (LicenseKeyType::Online, Some(LicenseKeyIssue::Repeated)),
        ]
    );
}

/// Moving to the other key type is announced as a switch, and a rotation as a rotation, not as
/// an issue.
#[tokio::test]
async fn a_switch_and_a_rotation_are_announced_as_such() {
    let (state, _container, _org_id, base, recorded) = keyless_plus_trial().await;

    let (status, body) = request_key(&base, LicenseKeyType::Online).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = request_key(&base, LicenseKeyType::Offline).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = rotate_key(&base).await;
    assert_eq!(status, 200, "{body}");
    state.services.event_bus.flush().await;

    assert_eq!(
        key_events(&recorded),
        vec![
            (LicenseKeyType::Online, Some(LicenseKeyIssue::First)),
            (LicenseKeyType::Offline, Some(LicenseKeyIssue::Switched)),
            (LicenseKeyType::Offline, None),
        ]
    );
}
