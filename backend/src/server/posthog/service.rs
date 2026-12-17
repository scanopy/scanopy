use crate::server::metrics::dependency::{Dependency, observe};
use crate::server::{
    auth::middleware::auth::ActorProperties,
    shared::{
        events::{
            Attribution, Event, EventProperties, EventScope, Operation, ScopeOrganization,
            traits::{SubscriberFailure, SubscriberFailureReporter},
        },
        services::traits::CrudService,
        telemetry::{Disclosed, Redacted, TelemetrySafe, to_telemetry_value},
    },
    sites::service::SiteService,
};
use backon::{ExponentialBuilder, Retryable};
use serde::Serialize;
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

pub struct PosthogService {
    delivery: Delivery,
    site_service: Arc<SiteService>,
}

impl PosthogService {
    pub async fn new(api_key: String, site_service: Arc<SiteService>) -> Self {
        let client = crate::server::shared::outbound::posthog_client(&api_key).await;
        Self {
            delivery: Delivery::Send(client),
            site_service,
        }
    }

    /// `posthog_test_mode`: every event is logged as it would be sent, and none is sent.
    pub fn test_mode(site_service: Arc<SiteService>) -> Self {
        Self {
            delivery: Delivery::Log,
            site_service,
        }
    }

    /// Send a bus event under its own name and properties. Returns the distinct id it went to
    /// with the send's result, or `None` when it names neither a user nor an organization.
    pub async fn capture_event<Op: Operation>(
        &self,
        event: &Event<Op>,
    ) -> Option<(String, anyhow::Result<()>)> {
        self.capture_event_with(event, &NoExtra {}).await
    }

    /// [`Self::capture_event`] with `extra` as further top-level properties, beside the ones
    /// every event carries. For a value consumers read at the top level rather than under
    /// `metadata`, or a `$set_once` for the person.
    pub async fn capture_event_with<Op: Operation>(
        &self,
        event: &Event<Op>,
        extra: &impl TelemetrySafe,
    ) -> Option<(String, anyhow::Result<()>)> {
        let properties = self.event_properties(event).await;
        self.capture_as_with(&event.name(), event.attribution(), &properties, extra)
            .await
    }

    /// [`Event::properties`], with a site-scoped event's organization looked up.
    pub async fn event_properties<'a, Op: Operation>(
        &self,
        event: &'a Event<Op>,
    ) -> EventProperties<impl TelemetrySafe + Send + 'a> {
        let site_organization_id = match event.scope.organization() {
            Some(ScopeOrganization::Site(site_id)) => self.get_org_id_from_site(&site_id).await,
            _ => None,
        };
        event.properties(site_organization_id)
    }

    /// Send `properties` as `name`, to the person `attribution` picks.
    pub async fn capture_as<M: TelemetrySafe>(
        &self,
        name: &str,
        attribution: Attribution,
        properties: &EventProperties<M>,
    ) -> Option<(String, anyhow::Result<()>)> {
        self.capture_as_with(name, attribution, properties, &NoExtra {})
            .await
    }

    /// [`Self::capture_as`] with `extra` as further top-level properties.
    async fn capture_as_with<M: TelemetrySafe>(
        &self,
        name: &str,
        attribution: Attribution,
        properties: &EventProperties<M>,
        extra: &impl TelemetrySafe,
    ) -> Option<(String, anyhow::Result<()>)> {
        let Some(distinct_id) = distinct_id(attribution, &properties.actor) else {
            tracing::debug!(event = name, "Skipping PostHog event — cannot attribute");
            return None;
        };
        let result = self.capture(name, &distinct_id, properties, extra).await;
        Some((distinct_id, result))
    }

    /// Deliver `event` without a location, retrying twice. Counted once, with the final outcome.
    /// In test mode, log it instead.
    async fn send(&self, event: posthog_rs::Event) -> Result<(), posthog_rs::Error> {
        let event = without_location(event)?;
        let client = match &self.delivery {
            Delivery::Send(client) => client,
            Delivery::Log => {
                tracing::info!(event =%test_mode_line(&event), "PostHog event not sent");
                return Ok(());
            }
        };
        let attempts = (|| async { client.capture(event.clone()).await }).retry(
            ExponentialBuilder::default()
                .with_min_delay(Duration::from_millis(100))
                .with_max_delay(Duration::from_millis(500))
                .with_max_times(2),
        );
        observe(Dependency::Posthog, attempts).await
    }

    /// Send an event, retrying twice. Returns the last error once the retries run out.
    async fn capture<M: TelemetrySafe>(
        &self,
        name: &str,
        distinct_id: &str,
        properties: &EventProperties<M>,
        extra: &impl TelemetrySafe,
    ) -> anyhow::Result<()> {
        let event = to_posthog_event(name, distinct_id, properties)
            .and_then(|mut event| insert_properties(&mut event, extra).map(|()| event))
            .map_err(|e| anyhow::anyhow!("PostHog capture {name}: {e}"))?;

        self.send(event)
            .await
            .map_err(|e| anyhow::anyhow!("PostHog capture {name}: {e}"))
    }

    /// Send a $identify event to set person properties in PostHog.
    pub async fn identify(
        &self,
        distinct_id: &str,
        properties: &impl TelemetrySafe,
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
        group_type: &'static str,
        group_key: Uuid,
        properties: &impl TelemetrySafe,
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
/// No top-level properties beyond the ones every event carries.
#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct NoExtra {}

/// Where events go.
enum Delivery {
    Send(posthog_rs::Client),
    /// `posthog_test_mode`: to the log.
    Log,
}

/// The event as JSON, exactly as it would be sent.
fn test_mode_line(event: &posthog_rs::Event) -> String {
    serde_json::to_string(event).unwrap_or_else(|e| format!("unserializable event: {e}"))
}

pub(crate) fn without_location(
    mut event: posthog_rs::Event,
) -> Result<posthog_rs::Event, posthog_rs::Error> {
    event.insert_prop("$ip", serde_json::Value::Null)?;
    event.insert_prop("$geoip_disable", true)?;
    Ok(event)
}

/// Every property an event carries enters here: `properties` become the event's top-level
/// properties in their telemetry form ([`to_telemetry_value`]), so redacted and withheld fields
/// never reach PostHog as they are stored.
fn insert_properties(
    event: &mut posthog_rs::Event,
    properties: &(impl TelemetrySafe + ?Sized),
) -> anyhow::Result<()> {
    let serde_json::Value::Object(props) = to_telemetry_value(properties)? else {
        anyhow::bail!("event properties did not serialize to an object");
    };
    for (key, value) in props {
        event.insert_prop(key, value)?;
    }
    Ok(())
}

/// `$identify`'s properties: the person's new values under `$set`.
#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct IdentifyProperties<'a, P: TelemetrySafe> {
    #[serde(rename = "$set")]
    set: &'a P,
}

/// A `$identify` setting `properties` on the person `distinct_id`.
pub(crate) fn identify_event(
    distinct_id: &str,
    properties: &impl TelemetrySafe,
) -> anyhow::Result<posthog_rs::Event> {
    let mut event = posthog_rs::Event::new("$identify", distinct_id);
    insert_properties(&mut event, &IdentifyProperties { set: properties })?;
    Ok(event)
}

/// `$groupidentify`'s properties: which group, and its new values under `$group_set`.
#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct GroupIdentifyProperties<'a, P: TelemetrySafe> {
    #[serde(rename = "$group_type")]
    group_type: &'static str,
    #[serde(rename = "$group_key")]
    group_key: Uuid,
    #[serde(rename = "$group_set")]
    group_set: &'a P,
}

/// A `$groupidentify` setting `properties` on the group `group_type:group_key`.
pub(crate) fn group_identify_event(
    group_type: &'static str,
    group_key: Uuid,
    properties: &impl TelemetrySafe,
) -> anyhow::Result<posthog_rs::Event> {
    let distinct_id = format!("group:{group_key}");
    let mut event = posthog_rs::Event::new("$groupidentify", &distinct_id);
    insert_properties(
        &mut event,
        &GroupIdentifyProperties {
            group_type,
            group_key,
            group_set: properties,
        },
    )?;
    Ok(event)
}

/// One entry of `$exception_list`.
#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct ExceptionEntry {
    #[serde(rename = "type")]
    exception_type: &'static str,
    /// The error chain or panic message. Its text comes from anywhere in the server, so network
    /// and credential data in it is redacted.
    value: Redacted<String>,
    mechanism: ExceptionMechanism,
}

#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct ExceptionMechanism {
    handled: bool,
    synthetic: bool,
}

/// A subscriber failure's `$exception` properties.
#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct ExceptionProperties<'a> {
    #[serde(rename = "$exception_list")]
    exception_list: Vec<ExceptionEntry>,
    #[serde(rename = "$exception_fingerprint")]
    exception_fingerprint: Redacted<String>,
    subscriber: &'static str,
    event_type: &'static str,
    #[telemetry(reason = "event names, built in code by `Operation::event_name`")]
    operations: Disclosed<&'a [std::borrow::Cow<'static, str>]>,
    outcome: &'static str,
    reason: &'static str,
    attempts: usize,
    #[telemetry(
        reason = "organization ids, or `site:<id>` when only the site was known: UUIDs only"
    )]
    organization_ids: Vec<Disclosed<String>>,
    server_version: &'static str,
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
    let organization_ids = failure
        .organizations
        .iter()
        .map(|org| match org {
            ScopeOrganization::Org(id) => Disclosed(id.to_string()),
            ScopeOrganization::Site(id) => Disclosed(format!("site:{id}")),
        })
        .collect();
    insert_properties(
        &mut event,
        &ExceptionProperties {
            exception_list: vec![ExceptionEntry {
                exception_type: failure.subscriber,
                value: Redacted(failure.error.clone()),
                mechanism: ExceptionMechanism {
                    handled: true,
                    synthetic: true,
                },
            }],
            exception_fingerprint: Redacted(format!("{}:{reason}", failure.subscriber)),
            subscriber,
            event_type,
            operations: Disclosed(&failure.operations),
            outcome,
            reason,
            attempts: failure.attempts,
            organization_ids,
            server_version: env!("CARGO_PKG_VERSION"),
        },
    )?;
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

/// A bus event as a PostHog event: each top-level property of `properties` becomes a PostHog
/// property, and the event joins its organization's group.
pub(crate) fn to_posthog_event<M: TelemetrySafe>(
    name: &str,
    distinct_id: &str,
    properties: &EventProperties<M>,
) -> anyhow::Result<posthog_rs::Event> {
    let mut event = posthog_rs::Event::new(name, distinct_id);
    insert_properties(&mut event, properties)?;
    if let Some(organization_id) = properties.actor.organization_id {
        event.add_group("organization", &organization_id.to_string());
    }
    Ok(event)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::shared::{
        events::{
            dispatch::{SubscriberErrorOutcome, SubscriberErrorReason},
            operations::tests::samples,
            traits::DiscoveryScope,
        },
        telemetry::{TelemetrySafe as DeriveTelemetrySafe, Withheld},
    };
    use serde_json::{Value, json};

    /// A person or group property set with a free-text slot.
    #[derive(Serialize, DeriveTelemetrySafe)]
    struct Traits {
        email: &'static str,
        note: Redacted<String>,
        secret: Withheld<Option<String>>,
    }

    fn failure(organization_id: Uuid, error: &str) -> SubscriberFailure {
        SubscriberFailure {
            subscriber: "posthog_subscriber:auth",
            outcome: SubscriberErrorOutcome::Exhausted,
            reason: SubscriberErrorReason::Other,
            attempts: 3,
            organizations: vec![ScopeOrganization::Org(organization_id)],
            operations: vec!["login".into()],
            error: error.to_string(),
        }
    }

    /// Every kind of event the server sends reaches PostHog with no IP and GeoIP off, so none
    /// places its user at the datacenter.
    #[test]
    fn every_sent_event_carries_no_location() {
        let organization_id = Uuid::new_v4();
        let sample = samples(organization_id)
            .into_iter()
            .next()
            .expect("a sample event");
        let failure = failure(organization_id, "boom");
        let person = Traits {
            email: "someone@example.com",
            note: Redacted(String::new()),
            secret: Withheld(None),
        };

        let events = [
            to_posthog_event(&sample.name, "someone", &sample.properties).expect("capture"),
            identify_event("someone", &person).expect("$identify"),
            group_identify_event("organization", organization_id, &person).expect("$groupidentify"),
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

    /// One value of each category that must not reach PostHog.
    const POISON: [&str; 9] = [
        "192.168.10.24",
        "10.20.0.0/16",
        "fe80::1ff:fe23:4567:890a",
        "00:1a:2b:3c:4d:5e",
        "core-sw1.corp.example",
        "hunter2",
        "public-rw",
        "eyJhbGciOiJIUzI1NiJ9",
        "admin:s3cret",
    ];

    /// Text carrying every category, as a device error or a library error would.
    fn poisoned_text() -> String {
        format!(
            "snmp to {} ({}, [{}]:161, {}) on {} failed: password={} community: '{}' \
             Authorization: Bearer {}.payload via https://{}@10.0.0.1/api",
            POISON[0],
            POISON[1],
            POISON[2],
            POISON[3],
            POISON[4],
            POISON[5],
            POISON[6],
            POISON[7],
            POISON[8],
        )
    }

    /// Checks the JSON that is sent, which is also the line test mode logs.
    fn assert_clean(event: posthog_rs::Event) {
        let sent = test_mode_line(&event);
        for value in POISON {
            assert!(!sent.contains(value), "{value} reached PostHog: {sent}");
        }
    }

    /// The four builders every PostHog event goes through send none of the categories, with
    /// every free-text slot they carry filled with all of them.
    #[test]
    fn every_builder_strips_network_and_credential_data() {
        let organization_id = Uuid::new_v4();
        let traits = Traits {
            email: "someone@example.com",
            note: Redacted(poisoned_text()),
            secret: Withheld(Some(poisoned_text())),
        };
        assert_clean(identify_event("someone", &traits).expect("$identify"));
        assert_clean(
            group_identify_event("organization", organization_id, &traits).expect("$groupidentify"),
        );
        assert_clean(
            subscriber_failure_event(&failure(organization_id, &poisoned_text()), None)
                .expect("$exception"),
        );

        let scope = DiscoveryScope {
            site_id: Uuid::new_v4(),
            session_id: Uuid::new_v4(),
            daemon_id: Uuid::new_v4(),
            discovery_type: crate::server::discovery::r#impl::types::DiscoveryType::SelfReport {
                host_id: Uuid::new_v4(),
            },
            error_reason: Withheld(Some(poisoned_text())),
            reason: None,
            last_update_at: None,
            previous_phase: None,
        };
        let event = Event::new(
            scope,
            crate::daemon::discovery::types::base::DiscoveryPhase::Failed,
            crate::server::auth::middleware::auth::AuthenticatedEntity::System,
        );
        let properties = event.properties(Some(organization_id));
        let sent = to_posthog_event(&event.name(), "someone", &properties).expect("capture");
        let json = serde_json::to_value(&sent).expect("serializes");
        assert_eq!(json["properties"]["metadata"]["has_error_reason"], true);
        assert_clean(sent);
    }

    /// The `$exception` keeps the error's text, with the categories replaced.
    #[test]
    fn exception_keeps_the_redacted_message() {
        let event = subscriber_failure_event(
            &failure(Uuid::new_v4(), "connect to 192.168.10.24:5432 refused"),
            None,
        )
        .expect("$exception");
        let sent = serde_json::to_value(event).expect("serializes");
        assert_eq!(
            sent["properties"]["$exception_list"][0]["value"],
            "connect to <ip> refused"
        );
    }
}
