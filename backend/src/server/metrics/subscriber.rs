//! Metrics subscriber for every operation type.
//!
//! Increments a Prometheus counter per event. Entity events go to
//! `scanopy_entity_events_total{entity_type, operation}`; non-entity events
//! go to `scanopy_events_total{category, operation}`. Two metrics, two
//! cardinalities — entity dimensions stay separate from event categories.
//!
//! Discovery scan warnings get a third, `scanopy_discovery_warnings_total{code, integration}`,
//! because neither label fits the two above: the question an operator asks of a warning is which
//! failure mode and whose integration, not which entity changed.
//!
//! How sessions end gets `scanopy_discovery_terminal_total{phase, reason}`. The session duration
//! histogram and the active-sessions gauge live with the discovery service, which holds the
//! timestamps and the live session map.

use anyhow::Error;
use async_trait::async_trait;
use strum::IntoDiscriminant;

use crate::{
    daemon::discovery::types::{
        base::{DiscoveryPhase, DiscoveryTerminalReason},
        warnings::DiscoveryWarningCode,
    },
    server::{
        credentials::r#impl::mapping::CredentialQueryPayloadDiscriminants,
        issues::types::IssueOperation,
        license::operation::LicenseOperation,
        metrics::service::MetricsService,
        setup::types::SetupOperation,
        shared::events::{
            registry::SubscriberRegistration,
            traits::{EntityEventFilter, Event, EventFilter, Subscriber},
            types::{AnalyticsOperation, AuthOperation, BillingOperation, EntityOperation},
        },
        shared::types::metadata::HasId,
    },
};

/// Per-entity-type counter (Host/Service/Subnet/etc. × Created/Updated/Deleted/...).
fn record_entity(entity_type: &'static str, operation: &'static str) {
    super::counter(
        "scanopy_entity_events_total",
        &[("entity_type", &entity_type), ("operation", &operation)],
    )
    .increment(1);
}

/// Per-category counter for non-entity events (billing/setup/analytics/...).
/// Kept distinct from entity events so per-host metrics aren't muddled with
/// per-login metrics.
fn record_event(category: &'static str, operation: &'static str) {
    super::counter(
        "scanopy_events_total",
        &[("category", &category), ("operation", &operation)],
    )
    .increment(1);
}

/// A subscriber delivery that hit an error, by how it ended (`traits.rs::handle_with_retry`).
/// `recovered` means a retry applied it; `exhausted` and `not_retried` mean that subscriber's side
/// of the event was never applied (an org field left unwritten, an email unsent). The publisher
/// carries on either way, so a Stripe webhook still gets its 200 and is not redelivered; this
/// counter is the alert.
///
/// `name` is the registry's `<service_snake>:<op_snake>` (`registry.rs`), split into two
/// labels so failures can be summed per service or per event type. Both halves come from type
/// names, so the label set is fixed at compile time. `reason` is what the error was
/// (`SubscriberErrorReason`, five values); for `recovered` it is the last error retried. Which
/// org and which error text go to the log line and, on cloud, PostHog, never to a label.
/// `count` is above 1 only for a `NonRetryable` report covering several failed events.
pub(crate) fn record_subscriber_error(
    name: &'static str,
    outcome: crate::server::shared::events::traits::SubscriberErrorOutcome,
    reason: crate::server::shared::events::traits::SubscriberErrorReason,
    count: u64,
) {
    let (subscriber, event_type) = name.split_once(':').unwrap_or((name, "unknown"));
    let outcome: &'static str = outcome.into();
    let reason: &'static str = reason.into();
    super::counter(
        "scanopy_event_subscriber_errors_total",
        &[
            ("subscriber", &subscriber),
            ("event_type", &event_type),
            ("outcome", &outcome),
            ("reason", &reason),
        ],
    )
    .increment(count);
}

/// Per-code, per-integration counter for discovery scan warnings.
///
/// **One increment per warning, and a warning is one occurrence** — a failure mode affecting twelve
/// devices increments by twelve, because the counter measures how much of the estate is affected
/// and that is what an operator sizing the problem is asking. "How many scans saw this at all" is a
/// different question, answered by the distinct-session count in the analytics events rather than
/// by collapsing this one.
///
/// An unconfirmed host is the exception: every run reports it until a person confirms it, so only
/// the first run on its site to report it counts (`DiscoveryWarningScope::previously_reported`).
/// Otherwise one unanswered host raises the count on every scan and hides a new one.
///
/// Both labels are bounded discriminants: ~42 codes against 8 integrations plus `none`. Nothing an
/// occurrence carries — no address, no host id, no library diagnostic — reaches a label.
fn record_discovery_warning(
    code: DiscoveryWarningCode,
    integration: Option<CredentialQueryPayloadDiscriminants>,
) {
    let code: &'static str = code.into();
    let integration: &'static str = integration.map_or("none", Into::into);
    super::counter(
        "scanopy_discovery_warnings_total",
        &[("code", &code), ("integration", &integration)],
    )
    .increment(1);
}

/// How discovery sessions end, by phase and terminal reason.
///
/// A separate series rather than a `reason` label on `scanopy_events_total`, which would put the
/// label on every category. Both labels are bounded: three terminal phases against eight reasons.
///
/// A session that ends always carries a reason. A terminal-phase event without one is a cancel
/// request for a running session, published before the daemon stops; it is not an ending and is
/// not counted. A queued session cancelled before dispatch publishes no event, so the cancel path
/// records it directly.
pub(crate) fn record_discovery_terminal(phase: DiscoveryPhase, reason: DiscoveryTerminalReason) {
    super::counter(
        "scanopy_discovery_terminal_total",
        &[("phase", &phase.id()), ("reason", &reason.id())],
    )
    .increment(1);
}

#[async_trait]
impl Subscriber<BillingOperation> for MetricsService {
    fn filter(&self) -> EventFilter<BillingOperation> {
        EventFilter::all()
    }
    async fn handle(&self, events: Vec<Event<BillingOperation>>) -> Result<(), Error> {
        for event in events {
            record_event("billing", (&event.operation).into());
        }
        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<
    MetricsService,
    BillingOperation,
>());

#[async_trait]
impl Subscriber<SetupOperation> for MetricsService {
    fn filter(&self) -> EventFilter<SetupOperation> {
        EventFilter::all()
    }
    async fn handle(&self, events: Vec<Event<SetupOperation>>) -> Result<(), Error> {
        for event in events {
            record_event("setup", (&event.operation).into());
        }
        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<MetricsService, SetupOperation>());

#[async_trait]
impl Subscriber<IssueOperation> for MetricsService {
    fn filter(&self) -> EventFilter<IssueOperation> {
        EventFilter::all()
    }
    async fn handle(&self, events: Vec<Event<IssueOperation>>) -> Result<(), Error> {
        for event in events {
            record_event("issue", (&event.operation).into());
        }
        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<MetricsService, IssueOperation>());

#[async_trait]
impl Subscriber<LicenseOperation> for MetricsService {
    fn filter(&self) -> EventFilter<LicenseOperation> {
        EventFilter::all()
    }
    async fn handle(&self, events: Vec<Event<LicenseOperation>>) -> Result<(), Error> {
        for event in events {
            record_event("license", (&event.operation).into());
        }
        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<
    MetricsService,
    LicenseOperation,
>());

#[async_trait]
impl Subscriber<AnalyticsOperation> for MetricsService {
    fn filter(&self) -> EventFilter<AnalyticsOperation> {
        EventFilter::all()
    }
    async fn handle(&self, events: Vec<Event<AnalyticsOperation>>) -> Result<(), Error> {
        for event in events {
            record_event("analytics", (&event.operation).into());
        }
        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<
    MetricsService,
    AnalyticsOperation,
>());

#[async_trait]
impl Subscriber<AuthOperation> for MetricsService {
    fn filter(&self) -> EventFilter<AuthOperation> {
        EventFilter::all()
    }
    async fn handle(&self, events: Vec<Event<AuthOperation>>) -> Result<(), Error> {
        for event in events {
            record_event("auth", (&event.operation).into());
        }
        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<MetricsService, AuthOperation>());

#[async_trait]
impl Subscriber<EntityOperation> for MetricsService {
    fn filter(&self) -> EntityEventFilter {
        EntityEventFilter::all()
    }
    async fn handle(&self, events: Vec<Event<EntityOperation>>) -> Result<(), Error> {
        for event in events {
            let entity_type: &'static str = event.scope.entity_type().discriminant().into();
            record_entity(entity_type, (&event.operation).into());
        }
        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<MetricsService, EntityOperation>());

#[async_trait]
impl Subscriber<DiscoveryPhase> for MetricsService {
    fn filter(&self) -> EventFilter<DiscoveryPhase> {
        EventFilter::all()
    }
    async fn handle(&self, events: Vec<Event<DiscoveryPhase>>) -> Result<(), Error> {
        for event in events {
            // The phase id, not its Display: Display is UI copy, and a copy edit would rename
            // the series.
            record_event("discovery", event.operation.id());
            if event.operation.is_terminal()
                && let Some(reason) = event.scope.reason
            {
                record_discovery_terminal(event.operation, reason);
            }
        }
        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<MetricsService, DiscoveryPhase>());

#[async_trait]
impl Subscriber<DiscoveryWarningCode> for MetricsService {
    /// Every code, including `Unknown`. An allowlist here would mean a new code silently missing
    /// from the metric, and `Unknown` in particular has to be counted: it is what an old daemon's
    /// bare-string warnings land as, and dropping those would leave a hole in the numbers exactly
    /// while a fleet is upgrading.
    fn filter(&self) -> EventFilter<DiscoveryWarningCode> {
        EventFilter::all()
    }

    async fn handle(&self, events: Vec<Event<DiscoveryWarningCode>>) -> Result<(), Error> {
        for event in events.iter().filter(|e| !e.scope.previously_reported) {
            record_discovery_warning(event.operation, event.scope.integration);
        }
        Ok(())
    }
}
inventory::submit!(SubscriberRegistration::new::<
    MetricsService,
    DiscoveryWarningCode,
>());
