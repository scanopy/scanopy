//! Why a user or MCP key is refused, in the answer and in the event: a lookup that failed is the
//! server's problem and never an invalid key. Through the real router and real keys.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use chrono::TimeDelta;
use reqwest::Method;
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

use super::api_key_site_access::{send, serve, set_user_access, user_key_of};
use super::mcp_keys::{call, change_key, retype};
use super::self_hosted_licensing::cloud_test_state;
use super::tenant_isolation::{Tenant, tenant};
use crate::server::config::AppState;
use crate::server::shared::api_key_common::{ApiKeyType, MCP_PATH, generate_api_key_for_storage};
use crate::server::shared::clock::now;
use crate::server::shared::events::bus::BusChannel;
use crate::server::shared::events::traits::Event;
use crate::server::shared::events::types::{ApiKeyAuthFailureReason, AuthOperation};
use crate::server::shared::types::api::ApiError;
use crate::server::user_api_keys::r#impl::base::{UserApiKey, UserApiKeyBase};
use crate::server::users::r#impl::permissions::UserOrgPermissions;

const TAGS: &str = "/api/v1/tags";

type Refusal = (ApiKeyType, ApiKeyAuthFailureReason);

async fn owned_tenant(state: &Arc<AppState>) -> Tenant {
    let tenant = tenant(state, "a@example.com").await;
    set_user_access(state, tenant.owner.id, UserOrgPermissions::Owner, &[]).await;
    tenant
}

/// A key of `key_type` for the tenant's owner, which works unless `change` breaks it.
async fn key_of(
    state: &AppState,
    tenant: &Tenant,
    key_type: ApiKeyType,
    change: impl FnOnce(&mut UserApiKeyBase),
) -> String {
    let (id, _) = user_key_of(
        state,
        tenant.owner.id,
        tenant.org.id,
        UserOrgPermissions::Viewer,
        Some(vec![tenant.site.id]),
    )
    .await;
    let (plaintext, _) = generate_api_key_for_storage(key_type);
    retype(state, id, key_type, &plaintext).await;
    change_key(state, id, change).await;
    plaintext
}

/// A request to the address that keys of `key_type` open.
async fn request(addr: SocketAddr, key_type: ApiKeyType, key: &str) -> (u16, Value) {
    match key_type {
        ApiKeyType::Mcp => send(addr, Method::POST, MCP_PATH, key, Some(&json!({}))).await,
        ApiKeyType::User | ApiKeyType::Daemon => send(addr, Method::GET, TAGS, key, None).await,
    }
}

/// The next refusal published, or `None` when a second passes without one. Events are published in
/// the background, so an answer can arrive before its event.
async fn next_refusal(events: &mut Receiver<Event<AuthOperation>>) -> Option<Refusal> {
    let refusal = async {
        loop {
            if let AuthOperation::ApiKeyAuthFailed {
                key_type, reason, ..
            } = events.recv().await.unwrap().operation
            {
                return (key_type, reason);
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(1), refusal)
        .await
        .ok()
}

#[tokio::test]
async fn a_failed_lookup_is_not_an_invalid_key() {
    let (state, db) = cloud_test_state().await;
    let tenant = owned_tenant(&state).await;
    let user_key = key_of(&state, &tenant, ApiKeyType::User, |_| {}).await;
    let mcp_key = key_of(&state, &tenant, ApiKeyType::Mcp, |_| {}).await;
    let disabled = key_of(&state, &tenant, ApiKeyType::User, |key| {
        key.is_enabled = false
    })
    .await;
    let addr = serve(&state).await;
    let mut events =
        BusChannel::<AuthOperation>::channel(&*state.services.event_bus).subscribe_channel();
    let pool = sqlx::PgPool::connect(&db.url()).await.unwrap();

    // The lookup reads the key, then its sites, then its tags.
    for table in ["user_api_keys", "site_assignments", "entity_tags"] {
        let take_away = format!("ALTER TABLE {table} RENAME TO taken_away");
        sqlx::query(&take_away).execute(&pool).await.unwrap();
        for (key_type, key) in [(ApiKeyType::User, &user_key), (ApiKeyType::Mcp, &mcp_key)] {
            let (status, answer) = request(addr, key_type, key).await;
            assert_eq!(status, 500, "{key_type:?} without {table}: {answer}");
            assert_eq!(answer["error"], "API key lookup failed", "without {table}");
        }

        let put_back = format!("ALTER TABLE taken_away RENAME TO {table}");
        sqlx::query(&put_back).execute(&pool).await.unwrap();
        let (status, answer) = request(addr, ApiKeyType::User, &user_key).await;
        assert_eq!(status, 200, "{table} is back: {answer}");
        let query = json!({ "record_type": "Host" });
        let (ok, text) = call(addr, &mcp_key, "scanopy_query", query).await;
        assert!(ok, "{table} is back: {text}");
    }

    // One refusal that does publish, so silence can't pass for a channel nobody writes to.
    request(addr, ApiKeyType::User, &disabled).await;
    assert_eq!(
        next_refusal(&mut events).await,
        Some((ApiKeyType::User, ApiKeyAuthFailureReason::Disabled))
    );
    assert_eq!(next_refusal(&mut events).await, None);
}

#[tokio::test]
async fn a_refused_key_says_why() {
    let (state, _container) = cloud_test_state().await;
    let tenant = owned_tenant(&state).await;
    let addr = serve(&state).await;
    let mut events =
        BusChannel::<AuthOperation>::channel(&*state.services.event_bus).subscribe_channel();

    for (key_type, other_type) in [
        (ApiKeyType::User, ApiKeyType::Mcp),
        (ApiKeyType::Mcp, ApiKeyType::User),
    ] {
        let (unknown, _) = generate_api_key_for_storage(key_type);
        let mismatched = key_of(&state, &tenant, key_type, |key| key.key_type = other_type).await;
        let disabled = key_of(&state, &tenant, key_type, |key| key.is_enabled = false).await;
        let yesterday = now() - TimeDelta::days(1);
        let expired = key_of(&state, &tenant, key_type, |key| {
            key.expires_at = Some(yesterday)
        })
        .await;

        for (key, error, reason) in [
            (
                unknown,
                ApiError::not_authenticated(),
                ApiKeyAuthFailureReason::InvalidKey,
            ),
            (
                mismatched,
                ApiError::not_authenticated(),
                ApiKeyAuthFailureReason::InvalidKey,
            ),
            (
                disabled,
                ApiError::entity_disabled::<UserApiKey>(),
                ApiKeyAuthFailureReason::Disabled,
            ),
            (
                expired,
                ApiError::entity_expired::<UserApiKey>(),
                ApiKeyAuthFailureReason::Expired,
            ),
        ] {
            let (status, answer) = request(addr, key_type, &key).await;
            assert_eq!(
                (status, answer["code"].as_str()),
                (
                    error.status.as_u16(),
                    error.error_code.as_ref().map(|c| c.code())
                ),
                "{key_type:?} {reason:?}: {answer}"
            );
            assert_eq!(next_refusal(&mut events).await, Some((key_type, reason)));
        }
    }
    assert_eq!(next_refusal(&mut events).await, None);
}
