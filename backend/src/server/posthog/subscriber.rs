//! PostHog subscriber for billing, setup, analytics, auth, entity, and
//! discovery events.
//!
//! Captures product analytics. Every event goes out through
//! [`PosthogService::capture_event`] in the shape the event layer defines
//! ([`Event::properties`]): who acted, the server version, and the event's own
//! fields under `metadata`, grouped under its organization. These handlers
//! choose which events to send and update person and group properties (plan,
//! use case) where an event settles them.
//!
//! Each handler sends its whole debounced batch and reports failed sends as `NonRetryable`: a
//! re-run would capture the events that already went through a second time.

use crate::{
    daemon::discovery::types::{
        base::{DiscoveryPhase, DiscoveryPhaseDiscriminants},
        warnings::DiscoveryWarningCode,
    },
    server::{
        auth::r#impl::base::FirstTouch,
        billing::recommendation::PlanRecommendations,
        issues::types::IssueOperation,
        license::operation::LicenseOperation,
        organizations::r#impl::{base::UseCase, intent::SignupIntent},
        posthog::service::PosthogService,
        setup::types::SetupOperation,
        shared::telemetry::{Disclosed, Redacted},
        shared::{
            events::{
                registry::SubscriberRegistration,
                traits::{EntityEventFilter, Event, EventFilter, NonRetryable, Subscriber},
                types::{
                    AnalyticsOperation, AuthOperation, AuthOperationDiscriminants,
                    BillingOperation, EntityOperation, EntityOperationDiscriminants,
                },
            },
            types::metadata::HasId,
        },
    },
};
use anyhow::Error;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::BTreeMap;
use uuid::Uuid;

/// Demo org ID — filtered from noisy analytics events to avoid skewing metrics.
const DEMO_ORG_ID: Uuid = uuid::uuid!("0380451f-a50b-41cd-ae76-6ce47214d8ff");

/// Person properties an event sets when it settles the org's plan.
#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct PersonProperties<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    plan_type: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    organization_id: Option<Uuid>,
    #[serde(flatten)]
    signup: SignupProperties<'a>,
}

/// Organization group properties an event sets when it settles the org's plan.
#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct OrgGroupProperties<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    plan_type: Option<&'static str>,
    /// The organization's name, as its owner typed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<Redacted<&'a str>>,
    #[serde(flatten)]
    signup: SignupProperties<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    created_at: Option<DateTime<Utc>>,
    #[serde(flatten)]
    first_touch: Option<FirstTouchProperties<'a>>,
}

/// The signup's answers and the plans they call for, set on the person and the org group when
/// the org is created. Every field is left out when absent, so other events don't clear them.
#[derive(Serialize, Default, crate::server::shared::telemetry::TelemetrySafe)]
struct SignupProperties<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    use_case: Option<&'a UseCase>,
    #[serde(skip_serializing_if = "Option::is_none")]
    intents: Option<&'a [SignupIntent]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Typed by the user.
    intent_other: Option<Redacted<&'a str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[telemetry(reason = "a plan id from `PlanRecommendations`, set in code")]
    recommended_cloud_plan: Option<Disclosed<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[telemetry(reason = "a plan id from `PlanRecommendations`, set in code")]
    recommended_self_hosted_plan: Option<Disclosed<String>>,
}

/// Where a signup first came from, as `first_touch_*` properties. Set on `org_created` at the top
/// level, in the person's `$set_once` and on the org group, so a breakdown needs no join.
#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct FirstTouchProperties<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[telemetry(reason = "from `FirstTouch`, whose `sanitized` drops emails and IP addresses")]
    first_touch_source: Option<Disclosed<&'a str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[telemetry(reason = "from `FirstTouch`, whose `sanitized` drops emails and IP addresses")]
    first_touch_medium: Option<Disclosed<&'a str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[telemetry(reason = "from `FirstTouch`, whose `sanitized` drops emails and IP addresses")]
    first_touch_campaign: Option<Disclosed<&'a str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[telemetry(reason = "from `FirstTouch`, whose `sanitized` drops emails and IP addresses")]
    first_touch_content: Option<Disclosed<&'a str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[telemetry(reason = "from `FirstTouch`, whose `sanitized` drops emails and IP addresses")]
    first_touch_referrer: Option<Disclosed<&'a str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[telemetry(reason = "from `FirstTouch`, whose `sanitized` drops emails and IP addresses")]
    first_touch_landing_path: Option<Disclosed<&'a str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    first_touch_at: Option<DateTime<Utc>>,
}

impl<'a> From<&'a FirstTouch> for FirstTouchProperties<'a> {
    fn from(touch: &'a FirstTouch) -> Self {
        let value = |v: &'a Option<Disclosed<String>>| v.as_deref().map(|s| Disclosed(s.as_str()));
        Self {
            first_touch_source: value(&touch.source),
            first_touch_medium: value(&touch.medium),
            first_touch_campaign: value(&touch.campaign),
            first_touch_content: value(&touch.content),
            first_touch_referrer: value(&touch.referrer),
            first_touch_landing_path: value(&touch.landing_path),
            first_touch_at: touch.first_seen_at,
        }
    }
}

/// The top-level properties `org_created` adds beside the ones every event carries: the first
/// touch, and the same values set once on the creating person.
#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct OrgCreatedFirstTouch<'a> {
    #[serde(flatten)]
    first_touch: FirstTouchProperties<'a>,
    #[serde(rename = "$set_once")]
    set_once: FirstTouchProperties<'a>,
}

/// The top-level properties an auth event adds: the first touch, on an `OrgCreated` that has one.
#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct AuthEventExtra<'a> {
    #[serde(flatten)]
    first_touch: Option<OrgCreatedFirstTouch<'a>>,
}

/// [`OrgCreatedFirstTouch`] for an `OrgCreated` that carries a first touch.
fn org_created_first_touch(operation: &AuthOperation) -> Option<OrgCreatedFirstTouch<'_>> {
    let AuthOperation::OrgCreated {
        first_touch: Some(touch),
        ..
    } = operation
    else {
        return None;
    };
    Some(OrgCreatedFirstTouch {
        first_touch: touch.into(),
        set_once: touch.into(),
    })
}

/// The person and organization group properties `OrgCreated` sets. `None` for any other
/// operation.
fn org_created_properties<'a>(
    operation: &'a AuthOperation,
    organization_id: Uuid,
    created_at: DateTime<Utc>,
) -> Option<(PersonProperties<'a>, OrgGroupProperties<'a>)> {
    let AuthOperation::OrgCreated {
        org_name,
        plan,
        use_case,
        intents,
        intent_other,
        first_touch,
        ..
    } = operation
    else {
        return None;
    };
    let recommendations = PlanRecommendations::for_intents(intents.as_deref());
    let signup = || SignupProperties {
        use_case: Some(use_case),
        intents: intents.as_deref(),
        intent_other: intent_other.as_deref().map(Redacted),
        recommended_cloud_plan: recommendations
            .cloud
            .as_ref()
            .map(|r| Disclosed(r.plan.clone())),
        recommended_self_hosted_plan: recommendations
            .self_hosted
            .as_ref()
            .map(|r| Disclosed(r.plan.clone())),
    };
    let plan_type = plan.as_ref().map(|plan| plan.id());
    Some((
        PersonProperties {
            plan_type,
            organization_id: Some(organization_id),
            signup: signup(),
        },
        OrgGroupProperties {
            plan_type,
            name: Some(Redacted(org_name)),
            signup: signup(),
            created_at: Some(created_at),
            first_touch: first_touch.as_ref().map(Into::into),
        },
    ))
}

/// A warning bucket's metadata plus how many warnings it collapsed.
#[derive(Serialize, crate::server::shared::telemetry::TelemetrySafe)]
struct WithOccurrences<M> {
    #[serde(flatten)]
    inner: M,
    occurrences: usize,
}

impl PosthogService {
    /// Capture each event, collecting failed sends.
    async fn capture_all<Op: crate::server::shared::events::Operation>(
        &self,
        events: &[Event<Op>],
    ) -> Vec<Error> {
        let mut failures = Vec::new();
        for event in events {
            if let Some((_, result)) = self.capture_event(event).await {
                failures.extend(result.err());
            }
        }
        failures
    }
}

impl PosthogService {
    /// Set `plan_type` on the person an event went to and on its organization's group. Returns
    /// the sends that failed.
    async fn identify_plan_type(
        &self,
        distinct_id: &str,
        organization_id: Uuid,
        plan_type: &'static str,
    ) -> Vec<Error> {
        let person = PersonProperties {
            plan_type: Some(plan_type),
            organization_id: None,
            signup: SignupProperties::default(),
        };
        let group = OrgGroupProperties {
            plan_type: Some(plan_type),
            name: None,
            signup: SignupProperties::default(),
            created_at: None,
            first_touch: None,
        };
        let person_sent = self.identify(distinct_id, &person).await;
        let group_sent = self
            .group_identify("organization", organization_id, &group)
            .await;
        [person_sent.err(), group_sent.err()]
            .into_iter()
            .flatten()
            .collect()
    }
}

fn failures_to_result(failures: Vec<Error>) -> Result<(), Error> {
    NonRetryable::from_failures(failures).map_or(Ok(()), |e| Err(e.into()))
}

fn entity_filter() -> EntityEventFilter {
    use crate::server::shared::entities::EntityDiscriminants;
    let create_or_delete = Some(vec![
        EntityOperationDiscriminants::Created,
        EntityOperationDiscriminants::Deleted,
    ]);
    EntityEventFilter::by_entity(std::collections::HashMap::from([
        // Deleted only: creation is already `org_created` (auth). Deleting an org deletes
        // its Stripe customer and the cancellation webhook then finds no org, so without this a
        // trial org that deletes itself leaves no outcome event.
        (
            EntityDiscriminants::Organization,
            Some(vec![EntityOperationDiscriminants::Deleted]),
        ),
        (EntityDiscriminants::Site, create_or_delete.clone()),
        (EntityDiscriminants::Host, create_or_delete.clone()),
        (EntityDiscriminants::Subnet, create_or_delete.clone()),
        (EntityDiscriminants::Discovery, create_or_delete.clone()),
        (EntityDiscriminants::Dependency, create_or_delete.clone()),
        (EntityDiscriminants::Tag, create_or_delete.clone()),
        (EntityDiscriminants::Share, create_or_delete.clone()),
        (EntityDiscriminants::Vlan, create_or_delete.clone()),
        (EntityDiscriminants::UserApiKey, create_or_delete.clone()),
        (EntityDiscriminants::DaemonApiKey, create_or_delete.clone()),
        (EntityDiscriminants::Daemon, create_or_delete.clone()),
        (EntityDiscriminants::Credential, create_or_delete.clone()),
        (EntityDiscriminants::Invite, create_or_delete.clone()),
        (EntityDiscriminants::User, create_or_delete),
    ]))
}

#[async_trait]
impl Subscriber<EntityOperation> for PosthogService {
    fn filter(&self) -> EntityEventFilter {
        entity_filter()
    }

    async fn handle(&self, events: Vec<Event<EntityOperation>>) -> Result<(), Error> {
        failures_to_result(self.capture_all(&events).await)
    }

    fn debounce_window_ms(&self) -> u64 {
        5000
    }
}
inventory::submit!(SubscriberRegistration::new::<PosthogService, EntityOperation>());

#[async_trait]
impl Subscriber<AuthOperation> for PosthogService {
    fn filter(&self) -> EventFilter<AuthOperation> {
        EventFilter::ops(vec![
            AuthOperationDiscriminants::LoginSuccess,
            AuthOperationDiscriminants::OrgCreated,
        ])
    }

    /// A new org names its PostHog group and sets the creator's org, plan and use case.
    async fn handle(&self, events: Vec<Event<AuthOperation>>) -> Result<(), Error> {
        let mut failures = Vec::new();
        for event in events {
            let extra = AuthEventExtra {
                first_touch: org_created_first_touch(&event.operation),
            };
            let Some((distinct_id, result)) = self.capture_event_with(&event, &extra).await else {
                continue;
            };
            failures.extend(result.err());

            if let Some(org_id) = event.scope.organization_id
                && let Some((person, group)) =
                    org_created_properties(&event.operation, org_id, event.timestamp)
            {
                failures.extend(self.identify(&distinct_id, &person).await.err());
                failures.extend(
                    self.group_identify("organization", org_id, &group)
                        .await
                        .err(),
                );
            }
        }
        failures_to_result(failures)
    }

    fn debounce_window_ms(&self) -> u64 {
        5000
    }
}
inventory::submit!(SubscriberRegistration::new::<PosthogService, AuthOperation>());

#[async_trait]
impl Subscriber<BillingOperation> for PosthogService {
    fn filter(&self) -> EventFilter<BillingOperation> {
        // Forward every billing event. The name, `metadata` and plan all come
        // generically from the operation, so there is no per-variant work to
        // maintain. Matching all (rather than an allowlist of discriminants)
        // means a newly added `BillingOperation` variant can never be silently
        // dropped from analytics — the gap an explicit list invites.
        EventFilter::all()
    }

    async fn handle(&self, events: Vec<Event<BillingOperation>>) -> Result<(), Error> {
        let mut failures = Vec::new();
        for event in events {
            if event.operation.is_zero_dollar_notice() {
                tracing::debug!(
                    operation = %event.operation,
                    organization_id = %event.scope.organization_id,
                    "Skipping PostHog billing event for a customer paying nothing"
                );
                continue;
            }

            let Some((distinct_id, result)) = self.capture_event(&event).await else {
                continue;
            };
            failures.extend(result.err());

            // Update person and group properties from the plan the org lands
            // on. Events that carry no plan (payment method, invoice, discount
            // events and the like) leave `plan_type` as it is rather than
            // nulling it.
            let Some(plan_type) = event.operation.resulting_plan_id() else {
                continue;
            };
            failures.extend(
                self.identify_plan_type(&distinct_id, event.scope.organization_id, plan_type)
                    .await,
            );
        }
        failures_to_result(failures)
    }

    fn debounce_window_ms(&self) -> u64 {
        5000
    }
}
inventory::submit!(SubscriberRegistration::new::<
    PosthogService,
    BillingOperation,
>());

#[async_trait]
impl Subscriber<LicenseOperation> for PosthogService {
    /// Every license event. Same reasoning as the billing filter: an allowlist lets a new variant
    /// go missing from analytics.
    fn filter(&self) -> EventFilter<LicenseOperation> {
        EventFilter::all()
    }

    async fn handle(&self, events: Vec<Event<LicenseOperation>>) -> Result<(), Error> {
        let mut failures = Vec::new();
        for event in events {
            let Some((distinct_id, result)) = self.capture_event(&event).await else {
                continue;
            };
            failures.extend(result.err());

            // A first key or an activation carries the plan the org is on, which sets
            // `plan_type` as a billing event's plan does. The rest leave it as it is.
            let Some(plan_type) = event.operation.resulting_plan_id() else {
                continue;
            };
            failures.extend(
                self.identify_plan_type(&distinct_id, event.scope.organization_id, plan_type)
                    .await,
            );
        }
        failures_to_result(failures)
    }

    fn debounce_window_ms(&self) -> u64 {
        5000
    }
}
inventory::submit!(SubscriberRegistration::new::<
    PosthogService,
    LicenseOperation,
>());

#[async_trait]
impl Subscriber<SetupOperation> for PosthogService {
    /// Every setup event, grouped on its organization like every other event. Same reasoning as
    /// the billing filter: an allowlist lets a new variant go missing from analytics.
    fn filter(&self) -> EventFilter<SetupOperation> {
        EventFilter::all()
    }

    async fn handle(&self, events: Vec<Event<SetupOperation>>) -> Result<(), Error> {
        failures_to_result(self.capture_all(&events).await)
    }

    fn debounce_window_ms(&self) -> u64 {
        5000
    }
}
inventory::submit!(SubscriberRegistration::new::<PosthogService, SetupOperation>());

#[async_trait]
impl Subscriber<IssueOperation> for PosthogService {
    /// Every Issue event, grouped on its organization like every other event. Same reasoning as
    /// the billing filter: an allowlist lets a new variant go missing from analytics.
    fn filter(&self) -> EventFilter<IssueOperation> {
        EventFilter::all()
    }

    async fn handle(&self, events: Vec<Event<IssueOperation>>) -> Result<(), Error> {
        failures_to_result(self.capture_all(&events).await)
    }

    fn debounce_window_ms(&self) -> u64 {
        5000
    }
}
inventory::submit!(SubscriberRegistration::new::<PosthogService, IssueOperation>());

#[async_trait]
impl Subscriber<AnalyticsOperation> for PosthogService {
    fn filter(&self) -> EventFilter<AnalyticsOperation> {
        // Forward every analytics event: the person comes from the
        // operation's `attribution`, an exhaustive match, and the payload is
        // serialized generically into `metadata`, so a new variant needs no
        // change here. Same reasoning as the billing filter.
        EventFilter::all()
    }

    async fn handle(&self, mut events: Vec<Event<AnalyticsOperation>>) -> Result<(), Error> {
        // Skip the demo org's share views and emails to avoid skewing metrics
        events.retain(|e| e.scope.organization_id != DEMO_ORG_ID);
        failures_to_result(self.capture_all(&events).await)
    }

    fn debounce_window_ms(&self) -> u64 {
        5000
    }
}
inventory::submit!(SubscriberRegistration::new::<
    PosthogService,
    AnalyticsOperation,
>());

#[async_trait]
impl Subscriber<DiscoveryPhase> for PosthogService {
    fn filter(&self) -> EventFilter<DiscoveryPhase> {
        EventFilter::ops(vec![
            DiscoveryPhaseDiscriminants::Pending,
            DiscoveryPhaseDiscriminants::Complete,
            DiscoveryPhaseDiscriminants::Failed,
            DiscoveryPhaseDiscriminants::Cancelled,
        ])
    }

    async fn handle(&self, events: Vec<Event<DiscoveryPhase>>) -> Result<(), Error> {
        failures_to_result(self.capture_all(&events).await)
    }

    fn debounce_window_ms(&self) -> u64 {
        5000
    }
}
inventory::submit!(SubscriberRegistration::new::<PosthogService, DiscoveryPhase>());

#[async_trait]
impl Subscriber<DiscoveryWarningCode> for PosthogService {
    /// Every code, `Unknown` included. An allowlist is what lets a newly added code go silently
    /// missing from analytics — the argument the billing subscriber above makes, and it holds
    /// harder here, where the codes are the whole point.
    fn filter(&self) -> EventFilter<DiscoveryWarningCode> {
        EventFilter::all()
    }

    /// One event per `(session, code, integration)`, not per occurrence.
    ///
    /// Warnings are recorded one per affected device, so a single scan can raise hundreds. Product
    /// analytics is asking what fraction of scans hit a given failure mode, not how many devices
    /// each hit — Grafana already counts devices — so the batch is collapsed and the device count
    /// rides along as `metadata.occurrences`. A session's warnings are all published in one loop,
    /// so they arrive inside one debounce window.
    ///
    /// The bucket is sent as its first event: every event in it has the same session, code and
    /// integration, and the warning's own metadata carries nothing that varies by device.
    async fn handle(&self, events: Vec<Event<DiscoveryWarningCode>>) -> Result<(), Error> {
        // Keyed rather than sent per event so the org lookup runs once per bucket instead of
        // once per warning — a DB round-trip times several hundred is not a cost worth paying
        // for a number that would be identical every time.
        let mut grouped: BTreeMap<(Uuid, DiscoveryWarningCode, Option<String>), Grouped> =
            BTreeMap::new();
        for event in events {
            let integration = event.scope.integration.map(|i| i.to_string());
            grouped
                .entry((event.scope.session_id, event.operation, integration))
                .or_insert_with(|| Grouped {
                    occurrences: 0,
                    first: event,
                })
                .occurrences += 1;
        }

        let mut failures = Vec::new();
        for group in grouped.into_values() {
            let properties = self
                .event_properties(&group.first)
                .await
                .map_metadata(|inner| WithOccurrences {
                    inner,
                    occurrences: group.occurrences,
                });
            if let Some((_, result)) = self
                .capture_as(&group.first.name(), group.first.attribution(), &properties)
                .await
            {
                failures.extend(result.err());
            }
        }
        failures_to_result(failures)
    }

    fn debounce_window_ms(&self) -> u64 {
        5000
    }
}
inventory::submit!(SubscriberRegistration::new::<
    PosthogService,
    DiscoveryWarningCode,
>());

/// One `(session, code, integration)` bucket: its first event and how many it collapsed.
struct Grouped {
    occurrences: usize,
    first: Event<DiscoveryWarningCode>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{
        auth::middleware::auth::AuthenticatedEntity,
        license::types::LicenseKeyType,
        posthog::service::{distinct_id, to_posthog_event},
        shared::events::{
            operations::tests::{Sample, samples},
            traits::OrgScope,
        },
    };
    use serde_json::{Value, json};

    /// What PostHog receives: properties, plus the `$groups` posthog-rs adds from `add_group`.
    fn wire(
        name: &str,
        properties: &crate::server::shared::events::EventProperties<
            crate::server::shared::telemetry::TelemetryJson,
        >,
    ) -> Value {
        serde_json::to_value(to_posthog_event(name, "someone", properties).expect("builds"))
            .expect("serializes")
    }

    /// Every operation type, sent the one way, joins its organization's group and carries its
    /// own fields under `metadata`.
    #[test]
    fn every_event_is_grouped_on_its_organization_with_metadata() {
        let organization_id = Uuid::new_v4();
        for sample in samples(organization_id) {
            let sent = wire(&sample.name, &sample.properties);
            assert_eq!(
                sent["groups"]["organization"],
                json!(organization_id.to_string()),
                "{} is not grouped on its organization",
                sample.name
            );
            assert!(
                sent["properties"]["metadata"].is_object(),
                "{} has no metadata object",
                sample.name
            );
            assert!(
                distinct_id(sample.attribution, &sample.properties.actor).is_some(),
                "{} lands on no PostHog person",
                sample.name
            );
        }
    }

    /// Each step of an org's trial and onboarding, sent by the actor that sends it in production,
    /// with whether the event carries a plan.
    fn onboarding_steps(organization_id: Uuid) -> Vec<(Sample, bool)> {
        use crate::{
            daemon::discovery::types::base::DiscoveryPhase,
            server::{
                billing::plans::{get_commercial_self_hosted_plan, get_enterprise_plan},
                discovery::r#impl::types::DiscoveryType,
                setup::types::SetupItemDiscriminants,
                shared::{
                    events::{
                        operations::tests::sample,
                        traits::{AuthScope, DiscoveryScope},
                        types::AuthMethod,
                    },
                    types::examples,
                },
            },
        };

        let mut user = examples::user();
        user.base.organization_id = organization_id;
        let owner: AuthenticatedEntity = user.clone().into();
        fn on<Op: crate::server::shared::events::Operation<Scope = OrgScope>>(
            organization_id: Uuid,
            authentication: &AuthenticatedEntity,
            op: Op,
        ) -> Event<Op> {
            Event::new(OrgScope { organization_id }, op, authentication.clone())
        }
        let system = AuthenticatedEntity::System;
        let trial_end = crate::server::shared::clock::now();

        vec![
            (
                sample(
                    Event::new(
                        AuthScope {
                            user_id: Some(user.id),
                            organization_id: Some(organization_id),
                            ip_address: "192.0.2.2".parse().expect("address"),
                            user_agent: None,
                        },
                        AuthOperation::OrgCreated {
                            org_name: "Acme".to_string().into(),
                            plan: Some(get_commercial_self_hosted_plan()),
                            use_case: UseCase::InternalIt,
                            intents: Some(vec![SignupIntent::CurrentDiagram]),
                            intent_other: None.into(),
                            site: None,
                            first_touch: None,
                        },
                        owner.clone(),
                    ),
                    organization_id,
                ),
                true,
            ),
            (
                sample(
                    on(
                        organization_id,
                        &owner,
                        BillingOperation::TrialStarted {
                            plan: get_enterprise_plan(),
                            trial_end,
                            trial_days: 14,
                        },
                    ),
                    organization_id,
                ),
                true,
            ),
            (
                sample(
                    on(
                        organization_id,
                        &owner,
                        BillingOperation::CheckoutCompleted {
                            plan: get_enterprise_plan(),
                            included_sites: None,
                            included_seats: None,
                            mrr_amount_cents: 4900,
                            is_trialing: true,
                            next_renewal_at: None,
                        },
                    ),
                    organization_id,
                ),
                true,
            ),
            (
                sample(
                    on(
                        organization_id,
                        &owner,
                        LicenseOperation::LicenseKeyIssued {
                            plan: Some(get_commercial_self_hosted_plan()),
                            key_type: LicenseKeyType::Offline,
                            issue: crate::server::license::operation::LicenseKeyIssue::First,
                            started_trial: false,
                            key_version: 1,
                        },
                    ),
                    organization_id,
                ),
                true,
            ),
            (
                sample(
                    on(
                        organization_id,
                        &system,
                        LicenseOperation::LicenseActivated {
                            plan: Some(get_commercial_self_hosted_plan()),
                            server_version: None,
                        },
                    ),
                    organization_id,
                ),
                true,
            ),
            (
                sample(
                    on(
                        organization_id,
                        &system,
                        SetupOperation::Completed {
                            item_type: SetupItemDiscriminants::InstallDaemon,
                            completion: crate::server::setup::types::SetupCompletion::Done,
                            subject_id: Some(Uuid::new_v4()),
                            answers: None,
                        },
                    ),
                    organization_id,
                ),
                false,
            ),
            (
                sample(
                    on(
                        organization_id,
                        &system,
                        SetupOperation::Completed {
                            item_type: SetupItemDiscriminants::RunFirstScan,
                            completion: crate::server::setup::types::SetupCompletion::Done,
                            subject_id: Some(Uuid::new_v4()),
                            answers: None,
                        },
                    ),
                    organization_id,
                ),
                false,
            ),
            (
                sample(
                    Event::new(
                        DiscoveryScope {
                            site_id: Uuid::new_v4(),
                            session_id: Uuid::new_v4(),
                            daemon_id: Uuid::new_v4(),
                            discovery_type: DiscoveryType::default(),
                            error_reason: Default::default(),
                            reason: None,
                            last_update_at: None,
                            previous_phase: None,
                        },
                        DiscoveryPhase::Complete,
                        AuthenticatedEntity::System,
                    ),
                    organization_id,
                ),
                false,
            ),
            (
                sample(
                    Event::new(
                        AuthScope {
                            user_id: Some(user.id),
                            organization_id: Some(organization_id),
                            ip_address: "192.0.2.2".parse().expect("address"),
                            user_agent: None,
                        },
                        AuthOperation::LoginSuccess {
                            method: AuthMethod::Password,
                            via_register_flow: false,
                        },
                        AuthenticatedEntity::Anonymous,
                    ),
                    organization_id,
                ),
                false,
            ),
        ]
    }

    /// One query keyed on the org reads every onboarding step: each carries `organization_id` and
    /// the `organization` group, the plan's id at `metadata.plan.type` where it has a plan, and
    /// the email where a user acted.
    #[test]
    fn every_onboarding_step_carries_the_core_fields() {
        let organization_id = Uuid::new_v4();
        for (sample, has_plan) in onboarding_steps(organization_id) {
            let sent = wire(&sample.name, &sample.properties);
            let properties = &sent["properties"];
            assert_eq!(
                properties["organization_id"],
                json!(organization_id.to_string()),
                "{}",
                sample.name
            );
            assert_eq!(
                sent["groups"]["organization"],
                json!(organization_id.to_string()),
                "{}",
                sample.name
            );
            assert_eq!(
                properties["metadata"]["plan"]["type"].is_string(),
                has_plan,
                "{} plan id",
                sample.name
            );
            assert_eq!(
                properties["email"].is_string(),
                properties["auth_type"] == json!("user"),
                "{} email",
                sample.name
            );
        }
    }

    /// The person and group `plan_type` a license event sets is the id the event itself sends,
    /// so one value filters both.
    #[test]
    fn plan_type_is_the_plan_id_the_event_sends() {
        use crate::server::billing::plans::get_commercial_self_hosted_plan;

        let operation = LicenseOperation::LicenseKeyIssued {
            plan: Some(get_commercial_self_hosted_plan()),
            key_type: LicenseKeyType::Online,
            issue: crate::server::license::operation::LicenseKeyIssue::First,
            started_trial: false,
            key_version: 1,
        };
        let metadata = serde_json::to_value(&operation).expect("serializes");
        assert_eq!(
            operation.resulting_plan_id().map(|id| json!(id)),
            Some(metadata["plan"]["type"].clone())
        );
    }

    /// The owner who opens server setup is who a first key issue lands on, with their email.
    #[test]
    fn a_license_key_issue_lands_on_the_owner_who_asked() {
        use crate::server::shared::types::examples;

        let organization_id = Uuid::new_v4();
        let mut user = examples::user();
        user.base.organization_id = organization_id;
        let event = Event::new(
            OrgScope { organization_id },
            LicenseOperation::LicenseKeyIssued {
                plan: None,
                key_type: LicenseKeyType::Online,
                issue: crate::server::license::operation::LicenseKeyIssue::First,
                started_trial: false,
                key_version: 1,
            },
            user.clone().into(),
        );

        let properties = event.properties(None);
        assert_eq!(
            distinct_id(event.attribution(), &properties.actor),
            Some(user.id.to_string())
        );
        assert_eq!(properties.actor.email, Some(user.base.email));
    }

    #[test]
    fn an_event_with_no_organization_joins_no_group() {
        let organization_id = Uuid::new_v4();
        let mut sample = samples(organization_id).remove(0);
        sample.properties.actor.organization_id = None;
        let sent = wire(&sample.name, &sample.properties);
        assert_eq!(sent["groups"], json!({}));
    }

    #[test]
    fn org_deletion_reaches_posthog_but_org_creation_does_not() {
        use crate::server::shared::events::traits::{EntityScope, SubscriberFilter};
        use crate::server::shared::types::examples;

        // The scope `OrganizationService` builds: an org is scoped to its own id.
        let org = examples::organization();
        let event = |op| {
            let scope = EntityScope::from_ids(org.id, org.clone().into(), None, Some(org.id))
                .expect("org-scoped");
            Event::new(scope, op, AuthenticatedEntity::System)
        };

        assert!(entity_filter().matches(&event(EntityOperation::Deleted {
            reason: crate::server::shared::events::types::DeletionReason::EntityRequested,
        })));
        // Creation is `org_created` from onboarding; forwarding it too would double-count.
        assert!(!entity_filter().matches(&event(EntityOperation::Created)));
    }

    /// An `email_sent` event names its email the way billing events name their details: under
    /// `metadata`, where the campaign identifies which email went out.
    #[test]
    fn an_email_send_carries_its_campaign_in_metadata() {
        let organization_id = Uuid::new_v4();
        let event = Event::new(
            OrgScope { organization_id },
            AnalyticsOperation::EmailSent {
                utm_campaign: "trial_ending".to_string().into(),
                utm_medium: "billing".to_string().into(),
                user_id: Uuid::new_v4(),
            },
            AuthenticatedEntity::System,
        );

        let properties = serde_json::to_value(event.properties(None)).expect("serializes");
        assert_eq!(
            properties["metadata"]["utm_campaign"],
            json!("trial_ending")
        );
        assert_eq!(properties["metadata"]["utm_medium"], json!("billing"));
    }

    /// A send and the click it produces have to land on the same PostHog
    /// person; share views have no viewer and stay on the org.
    #[test]
    fn an_email_send_belongs_to_its_recipient_and_a_share_view_to_the_org() {
        let organization_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();
        let event = |op| {
            Event::new(
                OrgScope { organization_id },
                op,
                AuthenticatedEntity::System,
            )
        };
        let person = |event: &Event<AnalyticsOperation>| {
            distinct_id(event.attribution(), &event.properties(None).actor)
        };

        let sent = event(AnalyticsOperation::EmailSent {
            utm_campaign: "self_hosted_welcome".to_string().into(),
            utm_medium: "billing".to_string().into(),
            user_id,
        });
        let viewed = event(AnalyticsOperation::TopologyShareViewed {
            share_id: Uuid::new_v4(),
            has_password: false,
        });

        assert_eq!(person(&sent), Some(user_id.to_string()));
        assert_eq!(person(&viewed), Some(format!("org:{organization_id}")));
    }

    fn org_created(use_case: UseCase, intents: Option<Vec<SignupIntent>>) -> AuthOperation {
        AuthOperation::OrgCreated {
            org_name: "Acme".to_string().into(),
            plan: None,
            use_case,
            intents,
            intent_other: None.into(),
            site: None,
            first_touch: None,
        }
    }

    /// The person and the org group get the same signup answers and recommended plans, so a
    /// cohort built on either reads the same values.
    #[test]
    fn org_created_sets_the_signup_answers_on_person_and_group() {
        let intents = vec![SignupIntent::CurrentDiagram, SignupIntent::AuditEvidence];
        let operation = org_created(UseCase::InternalIt, Some(intents.clone()));
        let (person, group) = org_created_properties(
            &operation,
            Uuid::new_v4(),
            crate::server::shared::clock::now(),
        )
        .expect("set");
        let recommended = PlanRecommendations::for_intents(Some(&intents));

        for properties in [json!(person), json!(group)] {
            assert_eq!(properties["use_case"], json!("internal_it"));
            assert_eq!(
                properties["intents"],
                json!(["current_diagram", "audit_evidence"])
            );
            assert!(properties.get("intent_other").is_none());
            assert_eq!(
                properties["recommended_cloud_plan"],
                json!(recommended.cloud.as_ref().expect("recommended").plan)
            );
            assert_eq!(
                properties["recommended_self_hosted_plan"],
                json!(recommended.self_hosted.as_ref().expect("recommended").plan)
            );
        }
    }

    /// An org never asked for intents sets no intent or recommendation property, so it can be
    /// told apart from one that skipped (an empty list).
    #[test]
    fn an_org_never_asked_sets_no_intents() {
        let operation = org_created(UseCase::Homelab, None);
        let (person, group) = org_created_properties(
            &operation,
            Uuid::new_v4(),
            crate::server::shared::clock::now(),
        )
        .expect("set");
        for properties in [json!(person), json!(group)] {
            for key in ["intents", "recommended_cloud_plan"] {
                assert!(properties.get(key).is_none(), "{key}");
            }
        }

        let skipped = org_created(UseCase::Homelab, Some(vec![]));
        let (person, _) = org_created_properties(
            &skipped,
            Uuid::new_v4(),
            crate::server::shared::clock::now(),
        )
        .expect("set");
        assert_eq!(json!(person)["intents"], json!([]));
    }

    fn first_touch() -> FirstTouch {
        FirstTouch {
            source: Some(Disclosed("reddit".to_string())),
            medium: None,
            campaign: Some(Disclosed("launch".to_string())),
            content: Some(Disclosed("ask jane@example.com".to_string())),
            referrer: Some(Disclosed("www.reddit.com".to_string())),
            landing_path: Some(Disclosed("/pricing".to_string())),
            first_seen_at: Some(crate::server::shared::clock::now()),
        }
    }

    /// `org_created` carries the first touch at the top level and in the person's `$set_once`, and the
    /// org group gets the same values. An email typed into a tag never reaches PostHog.
    #[test]
    fn org_created_carries_the_first_touch_on_event_person_and_group() {
        let mut operation = org_created(UseCase::InternalIt, None);
        if let AuthOperation::OrgCreated {
            first_touch: slot, ..
        } = &mut operation
        {
            *slot = first_touch().sanitized();
        }
        let extra = crate::server::shared::telemetry::to_telemetry_value(
            &org_created_first_touch(&operation).expect("has a first touch"),
        )
        .expect("serializes");
        let (_, group) = org_created_properties(
            &operation,
            Uuid::new_v4(),
            crate::server::shared::clock::now(),
        )
        .expect("set");
        let group =
            crate::server::shared::telemetry::to_telemetry_value(&group).expect("serializes");

        for properties in [&extra, &extra["$set_once"], &group] {
            assert_eq!(properties["first_touch_source"], json!("reddit"));
            assert_eq!(properties["first_touch_campaign"], json!("launch"));
            assert_eq!(properties["first_touch_referrer"], json!("www.reddit.com"));
            assert_eq!(properties["first_touch_landing_path"], json!("/pricing"));
            assert!(properties["first_touch_at"].is_string());
            assert!(properties.get("first_touch_medium").is_none());
            assert!(!properties.to_string().contains("jane@example.com"));
        }
    }

    /// A signup with no first touch adds no `first_touch_*` property anywhere.
    #[test]
    fn org_created_without_a_first_touch_sets_none() {
        let operation = org_created(UseCase::InternalIt, None);
        assert!(org_created_first_touch(&operation).is_none());
        let (person, group) = org_created_properties(
            &operation,
            Uuid::new_v4(),
            crate::server::shared::clock::now(),
        )
        .expect("set");
        for properties in [json!(person), json!(group)] {
            assert!(!properties.to_string().contains("first_touch"));
        }
    }
}
