//! Sends events to PostHog's capture endpoint over the server's own HTTP client. Replaces
//! posthog-rs 0.4, whose reqwest 0.11 and rustls 0.21 stack carried open TLS advisories, and whose
//! later releases require the aws-lc-rs crypto provider this project doesn't build.

use serde::Serialize;
use serde_json::{Map, Value};
use std::time::Duration;
use uuid::Uuid;

use crate::server::shared::outbound::{self, OutboundConnection};

const HOST: &str = "https://ph.scanopy.net";
const CAPTURE_PATH: &str = "/i/v0/e/";

/// One PostHog event. Serializes as the event alone, without the project key, which is how test
/// mode logs it.
#[derive(Debug, Clone, Serialize)]
pub struct PosthogEvent {
    event: String,
    #[serde(rename = "$distinct_id")]
    distinct_id: String,
    properties: Map<String, Value>,
    groups: Map<String, Value>,
    uuid: Uuid,
}

impl PosthogEvent {
    /// An event on the person `distinct_id`.
    pub fn new(event: impl Into<String>, distinct_id: impl Into<String>) -> Self {
        Self {
            event: event.into(),
            distinct_id: distinct_id.into(),
            properties: Map::new(),
            groups: Map::new(),
            uuid: Uuid::new_v4(),
        }
    }

    /// An event on no person: a fresh distinct id, and no person profile.
    pub fn new_anon(event: impl Into<String>) -> Self {
        let mut event = Self::new(event, Uuid::new_v4().to_string());
        event
            .properties
            .insert("$process_person_profile".into(), Value::Bool(false));
        event
    }

    pub fn insert_prop(
        &mut self,
        key: impl Into<String>,
        value: impl Serialize,
    ) -> serde_json::Result<()> {
        self.properties
            .insert(key.into(), serde_json::to_value(value)?);
        Ok(())
    }

    /// Join the group `group_type:group_key`. A group event always has a person profile.
    pub fn add_group(&mut self, group_type: &str, group_key: &str) {
        self.properties
            .insert("$process_person_profile".into(), Value::Bool(true));
        self.groups
            .insert(group_type.into(), Value::String(group_key.into()));
    }

    /// The capture request body: the event, its groups under `$groups`, and the project key.
    fn payload(&self, api_key: &str) -> Value {
        let mut properties = self.properties.clone();
        properties
            .entry("$lib")
            .or_insert_with(|| Value::String("scanopy-server".into()));
        properties
            .entry("$lib_version")
            .or_insert_with(|| Value::String(env!("CARGO_PKG_VERSION").into()));
        if !self.groups.is_empty() {
            properties.insert("$groups".into(), Value::Object(self.groups.clone()));
        }
        serde_json::json!({
            "api_key": api_key,
            "uuid": self.uuid,
            "event": self.event,
            "$distinct_id": self.distinct_id,
            "properties": properties,
        })
    }
}

/// The client for [`OutboundConnection::ServerAnalytics`].
pub struct PosthogClient {
    http: outbound::Client,
    api_key: String,
    url: String,
}

impl PosthogClient {
    pub fn new(api_key: String) -> reqwest::Result<Self> {
        Self::with_host(api_key, HOST)
    }

    fn with_host(api_key: String, host: &str) -> reqwest::Result<Self> {
        let http = outbound::client(OutboundConnection::ServerAnalytics)
            .with(|builder| builder.timeout(Duration::from_secs(30)))
            .build()?;
        Ok(Self {
            http,
            api_key,
            url: format!("{host}{CAPTURE_PATH}"),
        })
    }

    /// Send `event`. A response outside 2xx is an error carrying its status.
    pub async fn capture(&self, event: &PosthogEvent) -> reqwest::Result<()> {
        self.http
            .post(&self.url)
            .json(&event.payload(&self.api_key))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_payload_carries_the_key_groups_and_library() {
        let mut event = PosthogEvent::new("signed_up", "user-1");
        event.insert_prop("plan", "free").unwrap();
        event.add_group("organization", "org-1");
        let payload = event.payload("phc_test");

        assert_eq!(payload["api_key"], "phc_test");
        assert_eq!(payload["event"], "signed_up");
        assert_eq!(payload["$distinct_id"], "user-1");
        assert_eq!(payload["properties"]["plan"], "free");
        assert_eq!(
            payload["properties"]["$groups"],
            json!({"organization": "org-1"})
        );
        assert_eq!(payload["properties"]["$process_person_profile"], true);
        assert_eq!(payload["properties"]["$lib"], "scanopy-server");
        assert!(payload.get("groups").is_none());
    }

    #[test]
    fn an_anonymous_event_has_no_person_profile() {
        let event = PosthogEvent::new_anon("$exception");
        let payload = event.payload("phc_test");
        assert_eq!(payload["properties"]["$process_person_profile"], false);
        assert!(payload["properties"].get("$groups").is_none());
    }

    #[test]
    fn the_logged_event_leaves_out_the_key() {
        let event = PosthogEvent::new("signed_up", "user-1");
        let logged = serde_json::to_value(&event).unwrap();
        assert!(logged.get("api_key").is_none());
    }

    #[tokio::test]
    async fn a_refused_capture_returns_its_status() {
        use axum::{Router, http::StatusCode, routing::post};
        let app = Router::new().route(CAPTURE_PATH, post(|| async { StatusCode::UNAUTHORIZED }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = PosthogClient::with_host("phc_test".into(), &format!("http://{addr}"));
        let error = client
            .unwrap()
            .capture(&PosthogEvent::new("signed_up", "user-1"))
            .await
            .unwrap_err();
        assert_eq!(error.status(), Some(reqwest::StatusCode::UNAUTHORIZED));
    }
}
