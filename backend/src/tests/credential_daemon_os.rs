//! A credential that reads a file or socket on the daemon names the daemon's OS, or the API
//! answers that the request is wrong. Through the real router and a real key.

use reqwest::Method;
use secrecy::SecretString;
use serde_json::{Value, json};
use uuid::Uuid;

use super::api_key_site_access::{send, serve};
use super::default_credentials::org_credentials;
use super::request_body_ids::key_with;
use super::self_hosted_licensing::cloud_test_state;
use super::tenant_isolation::{stored_credential, tenant};
use crate::server::credentials::r#impl::base::{Credential, CredentialBase};
use crate::server::credentials::r#impl::types::{CredentialType, OsFamily, SecretValue};
use crate::server::users::r#impl::permissions::UserOrgPermissions;

const CREDENTIALS: &str = "/api/v1/credentials";

fn body(organization_id: Uuid, community: SecretValue, daemon_os: Option<OsFamily>) -> Value {
    serde_json::to_value(Credential::new(CredentialBase {
        organization_id,
        name: "switches".to_string(),
        credential_type: CredentialType::SnmpCommunity { community },
        daemon_os,
        ..Default::default()
    }))
    .unwrap()
}

fn in_a_file() -> SecretValue {
    SecretValue::FilePath {
        path: "/etc/scanopy/community".into(),
    }
}

#[tokio::test]
async fn a_credential_read_on_the_daemon_needs_its_os() {
    let (state, _container) = cloud_test_state().await;
    let tenant = tenant(&state, "a@example.com").await;
    let key = key_with(&state, &tenant, UserOrgPermissions::Admin).await;
    let addr = serve(&state).await;
    let org = tenant.org.id;
    let existing = stored_credential(&state, org).await;
    let before = org_credentials(&state.services, org).await;

    let without_os = body(org, in_a_file(), None);
    let bulk = json!([without_os]);
    for (method, path, request) in [
        (Method::POST, CREDENTIALS.to_string(), &without_os),
        (
            Method::PUT,
            format!("{CREDENTIALS}/{}", existing.id),
            &without_os,
        ),
        (Method::POST, format!("{CREDENTIALS}/bulk"), &bulk),
    ] {
        let (status, answer) = send(addr, method.clone(), &path, &key, Some(request)).await;
        assert_eq!(status, 400, "{method} {path}: {answer}");
        let message = answer["error"].as_str().unwrap();
        assert!(message.starts_with("Choose the Daemon OS"), "{message}");
    }
    assert_eq!(
        org_credentials(&state.services, org).await,
        before,
        "nothing was saved"
    );

    let inline = SecretValue::Inline {
        value: SecretString::from("community".to_string()),
    };
    for request in [
        body(org, in_a_file(), Some(OsFamily::Unix)),
        body(org, inline, None),
    ] {
        let (status, answer) = send(addr, Method::POST, CREDENTIALS, &key, Some(&request)).await;
        assert_eq!(status, 200, "{answer}");
    }
    assert_eq!(
        org_credentials(&state.services, org).await.len(),
        before.len() + 2
    );
}
