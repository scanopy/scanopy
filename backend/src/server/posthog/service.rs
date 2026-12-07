use crate::server::metrics::dependency::{Dependency, observe};
use crate::server::{
    auth::middleware::auth::ActorProperties,
    shared::{
        events::{
            Attribution, Event, EventProperties, EventScope, Operation, ScopeOrganization,
            traits::{SubscriberFailure, SubscriberFailureReporter},
        },
        services::traits::CrudService,
    },
    sites::service::SiteService,
};
use backon::{ExponentialBuilder, Retryable};
use posthog_rs::ClientOptions;
use serde::Serialize;
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

pub struct PosthogService {
    client: posthog_rs::Client,
    site_service: Arc<SiteService>,
}

impl PosthogService {
    pub async fn new(api_key: String, api_host: String, site_service: Arc<SiteService>) -> Self {
        let options = ClientOptions::from((api_key.as_str(), api_host.as_str()));
        let client = posthog_rs::client(options).await;
        Self {
            client,
            site_service,
        }
    }

    /// Send a bus event under its own name and properties. Returns the distinct id it went to
    /// with the send's result, or `None` when it names neither a user nor an organization.
    pub async fn capture_event<Op: Operation>(
        &self,
        event: &Event<Op>,
    ) -> Option<(String, anyhow::Result<()>)> {
        let properties = self.event_properties(event).await;
        self.capture_as(&event.name(), event.attribution(), &properties)
            .await
    }

    /// [`Event::properties`], with a site-scoped event's organization looked up.
    pub async fn event_properties<'a, Op: Operation>(
        &self,
        event: &'a Event<Op>,
    ) -> EventProperties<impl Serialize + Send + 'a> {
        let site_organization_id = match event.scope.organization() {
            Some(ScopeOrganization::Site(site_id)) => self.get_org_id_from_site(&site_id).await,
            _ => None,
        };
        event.properties(site_organization_id)
    }

    /// Send `properties` as `name`, to the person `attribution` picks.
    pub async fn capture_as<M: Serialize>(
        &self,
        name: &str,
        attribution: Attribution,
        properties: &EventProperties<M>,
    ) -> Option<(String, anyhow::Result<()>)> {
        let Some(distinct_id) = distinct_id(attribution, &properties.actor) else {
            tracing::debug!(event = name, "Skipping PostHog event — cannot attribute");
            return None;
        };
        let result = self.capture(name, &distinct_id, properties).await;
        Some((distinct_id, result))
    }

    /// Deliver `event` without a location, retrying twice. Counted once, with the final outcome.
    async fn send(&self, event: posthog_rs::Event) -> Result<(), posthog_rs::Error> {
        let event = without_location(event)?;
        let attempts = (|| async { self.client.capture(event.clone()).await }).retry(
            ExponentialBuilder::default()
                .with_min_delay(Duration::from_millis(100))
                .with_max_delay(Duration::from_millis(500))
                .with_max_times(2),
        );
        observe(Dependency::Posthog, attempts).await
    }

    /// Send an event, retrying twice. Returns the last error once the retries run out.
    async fn capture<M: Serialize>(
        &self,
        name: &str,
        distinct_id: &str,
        properties: &EventProperties<M>,
    ) -> anyhow::Result<()> {
        let event = to_posthog_event(name, distinct_id, properties)
            .map_err(|e| anyhow::anyhow!("PostHog capture {name}: {e}"))?;

        self.send(event)
            .await
            .map_err(|e| anyhow::anyhow!("PostHog capture {name}: {e}"))
    }

    /// Send a $identify event to set person properties in PostHog.
    pub async fn identify(
        &self,
        distinct_id: &str,
        properties: &impl Serialize,
    ) -> anyhow::Result<()> {
        let event = identify_event(distinct_id, properties)
            .map_err(|e| anyhow::anyhow!("PostHog $identify: {e}"))?;

        self.send(event)
            .await
            .map_err(|e| anyhow::anyhow!("PostHog $identify: {e}"))
    }

    /// Send a $groupidentify event to set group properties in PostHog.
    pub async fn group_identify(
        &self,
        group_type: &str,
        group_key: &str,
        properties: &impl Serialize,
    ) -> anyhow::Result<()> {
        let context = || format!("PostHog $groupidentify {group_type}:{group_key}");
        let event = group_identify_event(group_type, group_key, properties)
            .map_err(|e| anyhow::anyhow!("{}: {e}", context()))?;

        self.send(event)
            .await
            .map_err(|e| anyhow::anyhow!("{}: {e}", context()))
    }

    pub async fn get_org_id_from_site(&self, site_id: &Uuid) -> Option<Uuid> {
        if let Ok(Some(site)) = self.site_service.get_by_id(site_id).await {
            Some(site.base.organization_id)
        } else {
            None
        }
    }
}

/// Subscriber failures go to PostHog error tracking as `$exception` events, grouped under the
/// first organization the events name. Only set on Scanopy Cloud (`ServiceFactory`).
#[async_trait::async_trait]
impl SubscriberFailureReporter for PosthogService {
    async fn report(&self, failure: SubscriberFailure) {
        let organization_id = match failure.organizations.first() {
            Some(ScopeOrganization::Org(id)) => Some(*id),
            Some(ScopeOrganization::Site(site_id)) => self.get_org_id_from_site(site_id).await,
            None => None,
        };
        let result = match subscriber_failure_event(&failure, organization_id) {
            Ok(event) => self.send(event).await.map_err(anyhow::Error::from),
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            tracing::warn!(
                subscriber = failure.subscriber,
                error = format!("{e:#}"),
                "PostHog $exception for a subscriber failure not sent"
            );
        }
    }
}

/// `event` with no IP and no GeoIP lookup. Without an explicit `$ip`, PostHog records the
/// server's own address and derives `$geoip_*` event and person properties from it, which place
/// every user at the datacenter. posthog-rs 0.4's `ClientOptionsBuilder::disable_geoip` can't be
/// used: `build()` skips the endpoint setup that reads `host`, so events would go to the default
/// host.
pub(crate) fn without_location(
    mut event: posthog_rs::Event,
) -> Result<posthog_rs::Event, posthog_rs::Error> {
    event.insert_prop("$ip", serde_json::Value::Null)?;
    event.insert_prop("$geoip_disable", true)?;
    Ok(event)
}

/// A `$identify` setting `properties` on the person `distinct_id`.
pub(crate) fn identify_event(
    distinct_id: &str,
    properties: &impl Serialize,
) -> Result<posthog_rs::Event, posthog_rs::Error> {
    let mut event = posthog_rs::Event::new("$identify", distinct_id);
    event.insert_prop("$set", properties)?;
    Ok(event)
}

/// A `$groupidentify` setting `properties` on the group `group_type:group_key`.
pub(crate) fn group_identify_event(
    group_type: &str,
    group_key: &str,
    properties: &impl Serialize,
) -> Result<posthog_rs::Event, posthog_rs::Error> {
    let distinct_id = format!("group:{group_key}");
    let mut event = posthog_rs::Event::new("$groupidentify", &distinct_id);
    event.insert_prop("$group_type", group_type)?;
    event.insert_prop("$group_key", group_key)?;
    event.insert_prop("$group_set", properties)?;
    Ok(event)
}

/// A subscriber failure as a PostHog `$exception`. Issues group by subscriber and reason, so
/// each org hitting the same failure adds an occurrence rather than a new issue.
pub(crate) fn subscriber_failure_event(
    failure: &SubscriberFailure,
    organization_id: Option<Uuid>,
) -> anyhow::Result<posthog_rs::Event> {
    let outcome: &'static str = failure.outcome.into();
    let reason: &'static str = failure.reason.into();
    let (subscriber, event_type) = failure
        .subscriber
        .split_once(':')
        .unwrap_or((failure.subscriber, "unknown"));

    let mut event = match organization_id {
        Some(id) => {
            let mut event = posthog_rs::Event::new("$exception".to_string(), format!("org:{id}"));
            event.add_group("organization", &id.to_string());
            event
        }
        None => posthog_rs::Event::new_anon("$exception"),
    };
    let organization_ids: Vec<String> = failure
        .organizations
        .iter()
        .map(|org| match org {
            ScopeOrganization::Org(id) => id.to_string(),
            ScopeOrganization::Site(id) => format!("site:{id}"),
        })
        .collect();
    event.insert_prop(
        "$exception_list",
        serde_json::json!([{
            "type": failure.subscriber,
            "value": failure.error,
            "mechanism": { "handled": true, "synthetic": true },
        }]),
    )?;
    event.insert_prop(
        "$exception_fingerprint",
        format!("{}:{reason}", failure.subscriber),
    )?;
    event.insert_prop("subscriber", subscriber)?;
    event.insert_prop("event_type", event_type)?;
    event.insert_prop("operations", &failure.operations)?;
    event.insert_prop("outcome", outcome)?;
    event.insert_prop("reason", reason)?;
    event.insert_prop("attempts", failure.attempts)?;
    event.insert_prop("organization_ids", organization_ids)?;
    event.insert_prop("server_version", env!("CARGO_PKG_VERSION"))?;
    Ok(event)
}

/// The PostHog person an event lands on: a named user, else the actor, else the organization.
pub(crate) fn distinct_id(attribution: Attribution, actor: &ActorProperties) -> Option<String> {
    let organization = actor.organization_id.map(|id| format!("org:{id}"));
    match attribution {
        Attribution::User(user_id) => Some(user_id.to_string()),
        Attribution::Organization => organization,
        Attribution::Actor => actor.user_id.map(|id| id.to_string()).or(organization),
    }
}

/// The client-boundary conversion: properties serialize once, each top-level key becomes a
/// PostHog property, and the event joins its organization's group.
pub(crate) fn to_posthog_event<M: Serialize>(
    name: &str,
    distinct_id: &str,
    properties: &EventProperties<M>,
) -> anyhow::Result<posthog_rs::Event> {
    let mut event = posthog_rs::Event::new(name, distinct_id);
    let serde_json::Value::Object(props) = serde_json::to_value(properties)? else {
        anyhow::bail!("event properties did not serialize to an object");
    };
    for (key, value) in props {
        event.insert_prop(key, value)?;
    }
    if let Some(organization_id) = properties.actor.organization_id {
        event.add_group("organization", &organization_id.to_string());
    }
    Ok(event)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::shared::events::{
        dispatch::{SubscriberErrorOutcome, SubscriberErrorReason},
        operations::tests::samples,
    };
    use serde_json::{Value, json};

    /// Every kind of event the server sends reaches PostHog with no IP and GeoIP off, so none
    /// places its user at the datacenter.
    #[test]
    fn every_sent_event_carries_no_location() {
        let organization_id = Uuid::new_v4();
        let sample = samples(organization_id)
            .into_iter()
            .next()
            .expect("a sample event");
        let failure = SubscriberFailure {
            subscriber: "posthog_subscriber:auth",
            outcome: SubscriberErrorOutcome::Exhausted,
            reason: SubscriberErrorReason::Other,
            attempts: 3,
            organizations: vec![ScopeOrganization::Org(organization_id)],
            operations: vec!["login".into()],
            error: "boom".to_string(),
        };
        let person = json!({ "email": "someone@example.com" });

        let events = [
            to_posthog_event(&sample.name, "someone", &sample.properties).expect("capture"),
            identify_event("someone", &person).expect("$identify"),
            group_identify_event("organization", &organization_id.to_string(), &person)
                .expect("$groupidentify"),
            subscriber_failure_event(&failure, Some(organization_id)).expect("org $exception"),
            subscriber_failure_event(&failure, None).expect("anonymous $exception"),
        ];

        for event in events {
            let sent: Value =
                serde_json::to_value(without_location(event).expect("scrubs")).expect("serializes");
            let name = &sent["event"];
            let properties = sent["properties"].as_object().expect("properties object");
            assert_eq!(
                properties.get("$ip"),
                Some(&Value::Null),
                "{name} sends an IP"
            );
            assert_eq!(
                properties.get("$geoip_disable"),
                Some(&json!(true)),
                "{name} allows GeoIP"
            );
        }
    }
}
