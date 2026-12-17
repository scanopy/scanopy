//! Terms acceptance records against a real database: each path that collects acceptance writes
//! one record with the version, time, user, organization, client IP address and method; a
//! self-hosted server writes none; a record outlives its user and is deleted 6 years later.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use axum::middleware::{self, Next};
use axum::routing::post;
use chrono::{Duration, SubsecRound};
use email_address::EmailAddress;
use tower_sessions::{Session, SessionManagerLayer};
use tower_sessions_memory_store::MemoryStore;
use uuid::Uuid;

use super::self_hosted_licensing::{cloud_test_state, create_org, test_state_from};
use crate::server::auth::handlers::session::accept_terms;
use crate::server::auth::r#impl::api::RegisterRequest;
use crate::server::auth::r#impl::base::{
    LoginRegisterParams, PendingSetup, ProvisionOrg, ProvisionUserParams,
};
use crate::server::auth::middleware::auth::AuthenticatedEntity;
use crate::server::auth::terms_gate::terms_version_in_force;
use crate::server::billing::plans::get_free_plan;
use crate::server::config::{AppState, DeploymentType, ServerConfig};
use crate::server::organizations::r#impl::base::UseCase;
use crate::server::shared::events::types::DeletionReason;
use crate::server::shared::services::traits::CrudService;
use crate::server::terms_acceptances::r#impl::base::{
    TermsAcceptance, TermsAcceptanceBase, TermsAcceptanceMethod,
};
use crate::server::terms_acceptances::service::TERMS_ACCEPTANCE_RETENTION;
use crate::server::users::r#impl::base::User;
use crate::server::users::r#impl::permissions::UserOrgPermissions;

const SIGN_UP_IP: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4));

fn new_org() -> ProvisionOrg {
    ProvisionOrg::New(PendingSetup {
        org_name: "Acme".to_string(),
        site: None,
        use_case: UseCase::InternalIt,
        answers: Default::default(),
        first_touch: None,
    })
}

/// Sign up with a password, ticking the terms checkbox.
async fn password_sign_up(
    state: &AppState,
    email: &str,
    provision_org: ProvisionOrg,
    deployment_type: DeploymentType,
) -> User {
    state
        .services
        .auth_service
        .register(
            RegisterRequest {
                email: EmailAddress::new_unchecked(email),
                password: "Correct-Horse-Battery-9".to_string(),
                terms_accepted: true,
                website: None,
            },
            LoginRegisterParams {
                provision_org,
                permissions: Some(UserOrgPermissions::Member),
                ip: SIGN_UP_IP,
                user_agent: None,
                site_assignments: vec![],
                invited_as: None,
            },
            deployment_type,
        )
        .await
        .unwrap()
}

/// Sign up through an identity provider, as the OIDC callback does once the provider answers.
async fn oidc_sign_up(state: &AppState, email: &str, provision_org: ProvisionOrg) -> User {
    state
        .services
        .auth_service
        .provision_user(ProvisionUserParams {
            email: EmailAddress::new_unchecked(email),
            password_hash: None,
            oidc_subject: Some(Uuid::new_v4().to_string()),
            oidc_provider: Some("google".to_string()),
            provision_org,
            permissions: Some(UserOrgPermissions::Member),
            site_assignments: Vec::new(),
            terms_accepted: true,
            email_verified: true,
            deployment_type: DeploymentType::Cloud,
            ip_address: SIGN_UP_IP,
            user_agent: None,
        })
        .await
        .unwrap()
}

async fn records(state: &AppState, user: &User) -> Vec<TermsAcceptance> {
    state
        .services
        .user_service
        .terms_acceptances(&user.base.email)
        .await
        .unwrap()
}

/// `user`'s one record, checked against the user row it was written with.
async fn only_record(state: &AppState, user: &User) -> TermsAcceptance {
    let mut rows = records(state, user).await;
    assert_eq!(rows.len(), 1, "{rows:#?}");
    let record = rows.remove(0);
    assert_eq!(record.base.user_id, Some(user.id));
    assert_eq!(record.base.organization_id, Some(user.base.organization_id));
    assert_eq!(record.base.email, user.base.email);
    assert_eq!(record.base.user_deleted_at, None);
    assert_eq!(Some(record.created_at), user.base.terms_accepted_at);
    assert_eq!(
        record.base.terms_version,
        terms_version_in_force(record.created_at.date_naive())
    );
    record
}

#[tokio::test]
async fn each_cloud_sign_up_path_writes_one_record_with_its_method() {
    let (state, _container) = cloud_test_state().await;
    let invited_to = create_org(&state, get_free_plan(), None).await;
    let invite = || ProvisionOrg::Existing(invited_to.id);

    let cases = [
        (
            password_sign_up(&state, "a@example.com", new_org(), DeploymentType::Cloud).await,
            TermsAcceptanceMethod::PasswordSignUp,
            "Acme",
        ),
        (
            password_sign_up(&state, "b@example.com", invite(), DeploymentType::Cloud).await,
            TermsAcceptanceMethod::PasswordInviteSignUp,
            invited_to.base.name.as_str(),
        ),
        (
            oidc_sign_up(&state, "c@example.com", new_org()).await,
            TermsAcceptanceMethod::OidcSignUp {
                provider: "google".to_string(),
            },
            "Acme",
        ),
        (
            oidc_sign_up(&state, "d@example.com", invite()).await,
            TermsAcceptanceMethod::OidcInviteSignUp {
                provider: "google".to_string(),
            },
            invited_to.base.name.as_str(),
        ),
    ];

    for (user, method, organization_name) in cases {
        let record = only_record(&state, &user).await;
        assert_eq!(record.base.method, method);
        assert_eq!(record.base.organization_name, organization_name);
        assert_eq!(record.base.ip_address, SIGN_UP_IP);
    }
}

/// Serve `/accept-terms` with `user_id` signed in, reading the client address as the server
/// does from `config`.
async fn serve_accept_terms(state: &Arc<AppState>, user_id: Uuid) -> SocketAddr {
    let ip_source = state.config.client_ip_source().unwrap();
    let app = Router::new()
        .route("/accept-terms", post(accept_terms))
        .layer(middleware::from_fn(
            move |session: Session, request: Request<Body>, next: Next| async move {
                session.insert("user_id", user_id).await.unwrap();
                next.run(request).await
            },
        ))
        .layer(SessionManagerLayer::new(MemoryStore::default()))
        .layer(ip_source.into_extension())
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    addr
}

async fn post_accept_terms(addr: SocketAddr, forwarded_for: &str) -> u16 {
    crate::server::shared::outbound::local_client()
        .build()
        .unwrap()
        .post(format!("http://{addr}/accept-terms"))
        .header("X-Forwarded-For", forwarded_for)
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn reacceptance_appends_a_record_from_the_forwarded_address_and_keeps_the_first() {
    let (state, _container) = test_state_from(ServerConfig {
        stripe_secret: Some("sk_test_unused".to_string()),
        client_ip_source: Some("RightmostXForwardedFor".to_string()),
        ..ServerConfig::default()
    })
    .await;
    let user = password_sign_up(&state, "a@example.com", new_org(), DeploymentType::Cloud).await;
    let sign_up = only_record(&state, &user).await;

    let addr = serve_accept_terms(&state, user.id).await;
    assert_eq!(post_accept_terms(addr, "10.0.0.1, 203.0.113.7").await, 200);

    let rows = records(&state, &user).await;
    assert_eq!(rows.len(), 2, "{rows:#?}");
    assert_eq!(rows[0], sign_up);
    let reaccepted = &rows[1];
    assert_eq!(reaccepted.base.method, TermsAcceptanceMethod::Reacceptance);
    assert_eq!(
        reaccepted.base.ip_address,
        IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7))
    );
    assert_eq!(reaccepted.base.user_id, Some(user.id));
    assert_eq!(
        reaccepted.base.organization_id,
        Some(user.base.organization_id)
    );
    assert_eq!(
        reaccepted.base.organization_name,
        sign_up.base.organization_name
    );

    let reloaded = state
        .services
        .user_service
        .get_by_id(&user.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reloaded.base.terms_accepted_at, Some(reaccepted.created_at));
}

#[tokio::test]
async fn a_self_hosted_server_records_no_acceptance() {
    let (state, _container) = test_state_from(ServerConfig::default()).await;
    let deployment_type = crate::server::config::get_deployment_type(&state.config);
    assert!(!deployment_type.requires_terms_acceptance());

    // The checkbox value a client sends is ignored.
    let user = password_sign_up(&state, "a@example.com", new_org(), deployment_type).await;
    assert_eq!(user.base.terms_accepted_at, None);
    assert!(records(&state, &user).await.is_empty());

    let addr = serve_accept_terms(&state, user.id).await;
    assert_eq!(post_accept_terms(addr, "203.0.113.7").await, 400);
    assert!(records(&state, &user).await.is_empty());
}

#[tokio::test]
async fn a_record_outlives_its_user_and_organization() {
    let (state, _container) = cloud_test_state().await;
    let invited_to = create_org(&state, get_free_plan(), None).await;
    let member = password_sign_up(
        &state,
        "member@example.com",
        ProvisionOrg::Existing(invited_to.id),
        DeploymentType::Cloud,
    )
    .await;
    let owner = password_sign_up(
        &state,
        "owner@example.com",
        new_org(),
        DeploymentType::Cloud,
    )
    .await;
    let member_record = only_record(&state, &member).await;
    let owner_record = only_record(&state, &owner).await;

    // A user removed on their own: the user id goes, the organization stays.
    state
        .services
        .user_service
        .delete(
            &member.id,
            AuthenticatedEntity::System,
            DeletionReason::EntityRequested,
        )
        .await
        .unwrap();
    // An organization deleted: its users go with it.
    state
        .services
        .organization_service
        .delete(
            &owner.base.organization_id,
            AuthenticatedEntity::System,
            DeletionReason::EntityRequested,
        )
        .await
        .unwrap();

    let [kept_member] = records(&state, &member).await.try_into().unwrap();
    assert_eq!(kept_member.base.user_id, None);
    assert_eq!(kept_member.base.organization_id, Some(invited_to.id));
    let [kept_owner] = records(&state, &owner).await.try_into().unwrap();
    assert_eq!(kept_owner.base.user_id, None);
    assert_eq!(kept_owner.base.organization_id, None);

    // Everything else the record holds is unchanged.
    for (kept, original) in [(kept_member, member_record), (kept_owner, owner_record)] {
        let cleared = TermsAcceptance {
            base: TermsAcceptanceBase {
                user_id: None,
                organization_id: kept.base.organization_id,
                ..original.base
            },
            ..original
        };
        assert_eq!(kept, cleared);
    }
}

#[tokio::test]
async fn retention_deletes_a_record_six_years_after_its_user_and_never_a_live_users() {
    let (state, _container) = cloud_test_state().await;
    let retention = &state.services.terms_acceptance_service;
    let live = password_sign_up(&state, "live@example.com", new_org(), DeploymentType::Cloud).await;
    let gone = password_sign_up(&state, "gone@example.com", new_org(), DeploymentType::Cloud).await;
    state
        .services
        .user_service
        .delete(
            &gone.id,
            AuthenticatedEntity::System,
            DeletionReason::EntityRequested,
        )
        .await
        .unwrap();

    // The first pass after the deletion stamps it; a later pass keeps the first stamp.
    // Microseconds, as Postgres stores it, so the stamp reads back equal.
    let deleted_at = crate::server::shared::clock::now().trunc_subsecs(6);
    retention.run_retention(deleted_at).await.unwrap();
    retention
        .run_retention(deleted_at + Duration::days(1))
        .await
        .unwrap();
    let [stamped] = records(&state, &gone).await.try_into().unwrap();
    assert_eq!(stamped.base.user_deleted_at, Some(deleted_at));

    let purge_at = deleted_at + TERMS_ACCEPTANCE_RETENTION;
    retention
        .run_retention(purge_at - Duration::days(1))
        .await
        .unwrap();
    assert_eq!(records(&state, &gone).await.len(), 1);

    retention
        .run_retention(purge_at + Duration::days(1))
        .await
        .unwrap();
    assert!(records(&state, &gone).await.is_empty());

    // A live user's record stays however old it is.
    retention
        .run_retention(deleted_at + Duration::days(365 * 50))
        .await
        .unwrap();
    assert_eq!(records(&state, &live).await.len(), 1);
}
