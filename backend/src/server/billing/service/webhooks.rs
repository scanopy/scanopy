//! Stripe webhook ingestion and subscription/payment-method event handlers.
use super::*;
use crate::server::billing::service::checkout::is_running_paid_plan;
use crate::server::billing::service::invoicing::write_off_unpaid_license_invoices;
use crate::server::billing::service::webhook_envelope::{StripeEnvelope, authenticate};
use crate::server::shared::events::types::TrialExtensionSource;
use chrono::DateTime;
use stripe::StripeError;
use stripe_billing::Invoice;
use stripe_billing::invoice::RetrieveInvoice;
use stripe_shared::{InvoiceStatus, SubscriptionCollectionMethod};

impl BillingService {
    /// Handle a webhook delivery.
    ///
    /// The delivery is a notification: its object is fetched from Stripe in
    /// our own API version rather than read from the payload, which is in the
    /// endpoint's (see `webhook_envelope`). The fetch also means each handler
    /// sees the object as it is now, so a delivery arriving late or out of
    /// order cannot apply an older state over a newer one.
    pub async fn handle_webhook(&self, payload: &str, signature: &str) -> Result<(), Error> {
        authenticate(
            payload,
            signature,
            &self.webhook_secret,
            crate::server::shared::clock::now().timestamp(),
        )?;
        let event = StripeEnvelope::parse(payload)?;

        tracing::debug!(
            event_type = ?event.type_,
            event_id = %event.id,
            event_api_version = ?event.api_version,
            sdk_api_version = %stripe_shared::version::VERSION,
            "Received Stripe webhook"
        );

        match event.type_ {
            EventType::CustomerSubscriptionCreated | EventType::CustomerSubscriptionUpdated => {
                if let Some(sub) = self.fetch_subscription(&event).await? {
                    self.handle_subscription_update(
                        sub,
                        event.carries_cancellation_feedback,
                        event.created,
                    )
                    .await?;
                }
            }
            EventType::CustomerSubscriptionTrialWillEnd => {
                if let Some(sub) = self.fetch_subscription(&event).await? {
                    self.handle_trial_will_end(sub, event.created).await?;
                }
            }
            EventType::CustomerSubscriptionPaused | EventType::CustomerSubscriptionDeleted => {
                if let Some(sub) = self.fetch_subscription(&event).await? {
                    self.handle_subscription_deleted(sub).await?;
                }
            }
            // CheckoutSessionCompleted intentionally unhandled. Stripe fires it
            // alongside payment_method.attached for every Checkout-collected
            // card; both used to flow through here and resulted in two
            // PaymentMethodAdded events (and two "Payment method added" emails)
            // per single user action. payment_method.attached is the canonical
            // signal and is handled below.
            EventType::PaymentMethodAttached => {
                if let Some(customer) = event.customer.clone() {
                    self.handle_payment_method_attached(customer, event.object_id()?.to_string())
                        .await?;
                }
            }
            EventType::PaymentMethodDetached => {
                // The PaymentMethod.customer field is null after detachment;
                // the event's previous attributes name the former customer.
                if let Some(customer_id) = event.previous_customer {
                    self.handle_payment_method_detached(customer_id).await?;
                }
            }
            EventType::InvoicePaymentFailed => {
                if let Some(invoice) = self.fetch_invoice(&event).await? {
                    self.handle_invoice_payment_failed(invoice).await?;
                }
            }
            EventType::InvoicePaymentActionRequired => {
                if let Some(invoice) = self.fetch_invoice(&event).await? {
                    self.handle_invoice_payment_action_required(invoice).await?;
                }
            }
            EventType::InvoicePaid => {
                if let Some(invoice) = self.fetch_invoice(&event).await? {
                    self.handle_invoice_paid(invoice).await?;
                }
            }
            EventType::InvoiceCreated => {
                if let Some(invoice) = self.fetch_invoice(&event).await? {
                    self.handle_invoice_created(invoice).await?;
                }
            }
            EventType::InvoiceFinalizationFailed => {
                if let Some(invoice) = self.fetch_invoice(&event).await? {
                    self.handle_invoice_finalization_failed(invoice).await?;
                }
            }
            // `invoice.overdue` intentionally unhandled. Stripe only sends it
            // when a Billing Automation is configured to, and an account with
            // Automations cannot use test clocks on an existing customer, so
            // configuring one costs more than it gives. A sent invoice going
            // unpaid is read from the subscription instead, below.
            EventType::InvoiceFinalized => {
                if let Some(invoice) = self.fetch_invoice(&event).await? {
                    self.handle_invoice_finalized(invoice).await?;
                }
            }
            EventType::InvoiceVoided | EventType::InvoiceMarkedUncollectible => {
                // A written-off invoice can be paid afterwards. If it has been
                // by now, taking back its licence period would undo the
                // payment that `invoice.paid` reports.
                if let Some(invoice) = self.fetch_invoice(&event).await?
                    && matches!(
                        invoice.status,
                        Some(InvoiceStatus::Void | InvoiceStatus::Uncollectible)
                    )
                {
                    self.handle_invoice_voided(invoice).await?;
                }
            }
            _ => {
                tracing::debug!(
                    event_type = ?event.type_,
                    "Unhandled webhook event type"
                );
            }
        }

        Ok(())
    }

    /// The event's subscription as Stripe holds it now. Stripe keeps cancelled
    /// subscriptions, so `None` is a rare case.
    async fn fetch_subscription(
        &self,
        event: &StripeEnvelope,
    ) -> Result<Option<Subscription>, Error> {
        let fetched = RetrieveSubscription::new(event.object_id()?)
            .send(&self.stripe)
            .await;
        still_exists(event, fetched)
    }

    /// The event's invoice as Stripe holds it now. Only a deleted draft is
    /// gone. Read with its payments, which tell a charge from an invoice marked paid by hand.
    async fn fetch_invoice(&self, event: &StripeEnvelope) -> Result<Option<Invoice>, Error> {
        let fetched = RetrieveInvoice::new(event.object_id()?)
            .expand(["payments".to_string()])
            .send(&self.stripe)
            .await;
        still_exists(event, fetched)
    }

    /// Cancels a subscription that a newer one replaced. What was paid for the rest of its period
    /// stays with us until a person refunds it, so one that may have been paid for is logged as an
    /// error. Its latest invoice can be a small add-on, and a bank debit can still be on its way, so
    /// a plan charged automatically is logged whatever that invoice says.
    async fn cancel_replaced(
        &self,
        organization_id: Uuid,
        sub: &Subscription,
    ) -> Result<(), Error> {
        let is_paid_plan =
            sub.status == SubscriptionStatus::Active && is_running_paid_plan(sub, organization_id);
        // Read first: once the subscription is canceled, a redelivered event has nothing to log.
        let latest = match sub.latest_invoice.as_ref().and_then(|i| i.id().clone()) {
            Some(id) if is_paid_plan => RetrieveInvoice::new(id)
                .customize()
                .timeout(std::time::Duration::from_secs(10))
                .send(&self.stripe)
                .await
                .ok(),
            _ => None,
        };
        CancelSubscription::new(&sub.id).send(&self.stripe).await?;

        let charged_automatically =
            sub.collection_method == SubscriptionCollectionMethod::ChargeAutomatically;
        let was_paid = latest.as_ref().is_some_and(|i| i.amount_paid > 0);
        if is_paid_plan && (charged_automatically || was_paid) {
            tracing::error!(
                %organization_id,
                subscription_id = %sub.id,
                stripe_customer_id = %sub.customer.id(),
                invoice_id = ?latest.as_ref().and_then(|i| i.id.as_ref()),
                invoice_status = ?latest.as_ref().and_then(|i| i.status.as_ref()),
                invoice_paid_cents = ?latest.as_ref().map(|i| i.amount_paid),
                "Canceled a paid plan that a newer one replaced. Check its payments for a refund"
            );
        } else {
            tracing::info!(
                %organization_id,
                subscription_id = %sub.id,
                "Canceled a subscription that a newer one replaced"
            );
        }
        Ok(())
    }

    /// `feedback_in_event` is whether this event, rather than the
    /// subscription as fetched, carried the customer's cancellation feedback.
    /// See `StripeEnvelope::carries_cancellation_feedback`. `event_created` is
    /// the event's unix timestamp, which redeliveries repeat.
    pub(crate) async fn handle_subscription_update(
        &self,
        sub: Subscription,
        feedback_in_event: bool,
        event_created: i64,
    ) -> Result<(), Error> {
        tracing::debug!(
            subscription_id = %sub.id,
            subscription_status = ?sub.status,
            metadata = ?sub.metadata,
            "Processing subscription update"
        );

        // A subscription whose first payment never went through hasn't started, so it changes
        // nothing: not the org's plan, and not the subscription a later attempt bought. An update
        // follows once it is paid.
        if matches!(
            sub.status,
            SubscriptionStatus::Incomplete | SubscriptionStatus::IncompleteExpired
        ) {
            return Ok(());
        }

        let identity = StripeSubscriptionMetadata::from_stripe(&sub.metadata);
        let org_id = identity
            .organization_id
            .ok_or_else(|| anyhow!("No organization_id in subscription metadata"))?;
        let plan = identity
            .plan
            .ok_or_else(|| anyhow!("No plan in subscription metadata"))?;

        // Held until the transitions below are written. Stripe sends some
        // updates in quick pairs (see the Portal cancel below), and the second
        // must read the row the first one wrote, or both see the same prior
        // state and both announce the transition.
        let Some(locked) = self.organization_service.lock_for_update(org_id).await? else {
            // Organization was deleted - acknowledge webhook to stop retries
            tracing::warn!(
                stripe_customer_id = %sub.customer.id(),
                "Received subscription update for deleted organization, ignoring"
            );
            return Ok(());
        };
        let organization = locked.org.clone();

        // An accepted quote or a switch to invoice billing creates a subscription beside an earlier
        // one. The newest running subscription is the one the org is on: the others are canceled,
        // whichever update arrives first, and say nothing about the org. Subscriptions made by hand
        // in Stripe name no org or plan and are left alone.
        if let Some(customer_id) = &organization.base.stripe_customer_id {
            let all_subs = ListSubscription::new()
                .customer(CustomerId::from(customer_id.clone()))
                .send(&self.stripe)
                .await?;
            // Stripe times creation to the second, so the id settles a tie.
            let age = |s: &Subscription| (s.created, s.id.to_string());
            let replaced = all_subs
                .data
                .iter()
                .any(|s| is_running_paid_plan(s, org_id) && age(s) > age(&sub));
            if replaced {
                // As Stripe lists it now: the newer one's update may have canceled it already.
                if let Some(sub) = all_subs
                    .data
                    .iter()
                    .find(|s| s.id == sub.id && is_running(&s.status))
                {
                    self.cancel_replaced(org_id, sub).await?;
                }
                return self
                    .organization_service
                    .commit_billing(locked, Vec::new())
                    .await;
            }
            if is_running(&sub.status) {
                for old_sub in all_subs.data.iter().filter(|s| {
                    let identity = StripeSubscriptionMetadata::from_stripe(&s.metadata);
                    s.id != sub.id
                        && is_running(&s.status)
                        && identity.organization_id == Some(org_id)
                        && identity.plan.is_some()
                }) {
                    self.cancel_replaced(org_id, old_sub).await?;
                }
            }
        }

        let owners = self
            .user_service
            .get_organization_owners(&organization.id)
            .await?;

        // Every event this update raises, applied to the org row in this order
        // and published once it is written.
        let mut events: Vec<Event<BillingOperation>> = Vec::new();

        // Snapshot pre-webhook state from the org row so we can detect
        // transitions (None plan, was-trialing, etc.) before applying
        // webhook updates.
        let prior_plan = organization.base.plan;
        let prior_status = organization.base.plan_status;
        let prior_was_free = prior_plan.is_free();
        let prior_was_trialing = prior_status == Some(PlanStatus::Trialing);

        // Typed view of `sub.metadata`. Phase 5 Scanopy-only context
        // (cancel reason, save-offer state, etc.) rides here from the
        // endpoint and is read back in the detection arms below.
        let meta = StripeSubscriptionMetadata::from_stripe(&sub.metadata);

        // TrialExtended arm — the trial end moved past the one on the org row,
        // by the self-serve extend or in the Stripe dashboard. Applying the
        // event writes the new end, so a redelivery or a later unrelated
        // update finds nothing to announce. Ahead of the cancellation branch,
        // which returns early: staff can extend a trial with a cancellation
        // scheduled.
        if let Some((days_added, new_trial_end, source)) = trial_extension(
            &organization,
            &sub.status,
            sub.trial_end
                .and_then(|t| chrono::DateTime::<Utc>::from_timestamp(t, 0)),
            &meta,
        ) && let Some(owner) = owners.first()
        {
            events.push(Event::new(
                OrgScope {
                    organization_id: org_id,
                },
                BillingOperation::TrialExtended {
                    plan,
                    days_added,
                    new_trial_end,
                    source,
                    has_payment_method: organization.can_pay()
                        || sub.collection_method == SubscriptionCollectionMethod::SendInvoice,
                    cancellation_scheduled: sub.cancel_at.is_some(),
                },
                owner.clone().into(),
            ));
        }

        // Pending cancellation — user keeps current plan until period ends.
        // `sub.cancel_at` is the universal signal for "scheduled
        // cancellation": Stripe sets it on every scheduled-cancel path
        // (Portal cancel, our cancel_subscription endpoint via
        // .cancel_at(MaxPeriodEnd), dashboard "cancel at end of period").
        // `cancel_at_period_end` is asymmetric — only set when WE pass it
        // explicitly via the API — so we don't gate on it.
        //
        // Stripe Portal-with-reason fires TWO update webhooks ~hundreds of ms
        // apart: the first carries only Stripe's internal `reason`; the second
        // carries the user-provided `feedback` + `comment`. We model these as
        // two distinct events:
        //   - `CancellationInitiated`: the cancel-scheduled signal (always
        //     fires on the false→true plan_status transition).
        //   - `CancellationFeedbackProvided`: the user-input signal (fires
        //     when cancellation_details carries feedback or comment).
        // Modeling them separately avoids the dedup-via-flag dance and matches
        // Stripe's actual two-webhook reality.
        if let Some(period_end_ts) = sub.cancel_at {
            let (stripe_feedback, comment, stripe_reason) =
                extract_cancellation_details(sub.cancellation_details.as_ref());
            let has_user_feedback =
                feedback_in_event && (stripe_feedback.is_some() || comment.is_some());

            if prior_status != Some(PlanStatus::PendingCancellation) {
                // First cancel-scheduled webhook — emit CancellationInitiated.
                if let Some(owner) = owners.first() {
                    let authentication: AuthenticatedEntity = owner.clone().into();
                    let planned_period_end =
                        chrono::DateTime::<Utc>::from_timestamp(period_end_ts, 0)
                            .unwrap_or_else(crate::server::shared::clock::now);
                    events.push(Event::new(
                        OrgScope {
                            organization_id: organization.id,
                        },
                        BillingOperation::CancellationInitiated {
                            plan: Some(organization.base.plan),
                            reason_code: meta.scanopy_cancel_reason,
                            stripe_feedback: stripe_feedback.clone(),
                            stripe_reason: stripe_reason.clone(),
                            comment: comment.clone().into(),
                            save_offer_shown: meta
                                .scanopy_cancel_save_offer_shown
                                .clone()
                                .unwrap_or_default(),
                            save_offer_redeemed: meta.scanopy_cancel_save_offer_redeemed,
                            planned_period_end,
                            subscription_id: sub.id.to_string(),
                        },
                        authentication.clone(),
                    ));
                    // In-app modal may set feedback in the same Stripe call,
                    // so the first webhook can already carry user input.
                    // Portal-with-reason's first webhook never does.
                    if has_user_feedback {
                        events.push(Event::new(
                            OrgScope {
                                organization_id: organization.id,
                            },
                            BillingOperation::CancellationFeedbackProvided {
                                stripe_feedback,
                                stripe_reason,
                                comment: comment.into(),
                            },
                            authentication,
                        ));
                    }
                }
            } else if has_user_feedback {
                // Follow-up webhook with user input — emit only the feedback
                // event. The cancellation itself was already announced.
                if let Some(owner) = owners.first() {
                    let authentication: AuthenticatedEntity = owner.clone().into();
                    events.push(Event::new(
                        OrgScope {
                            organization_id: organization.id,
                        },
                        BillingOperation::CancellationFeedbackProvided {
                            stripe_feedback,
                            stripe_reason,
                            comment: comment.into(),
                        },
                        authentication,
                    ));
                }
            }
            // Otherwise: already initiated, no user feedback on this webhook
            // — nothing to emit.
            return self
                .organization_service
                .commit_billing(locked, events)
                .await;
        }

        // Publish billing lifecycle events for email automation
        if let Some(owner) = owners.first() {
            let authentication: AuthenticatedEntity = owner.clone().into();
            let is_trialing = sub.status == SubscriptionStatus::Trialing;

            // Checkout completed: first subscription creation, upgrade from
            // Free, or a lapsed org choosing a paid plan again. The last case
            // needs this arm even when the plan name is unchanged, because
            // nothing else implies Active for it.
            //
            // The status check is what makes this mean "a live subscription
            // exists now" rather than "a webhook arrived". Without it, any
            // update for a lapsed org moves it to Active, including its
            // subscription going past due, which would undo the refusal in
            // `report_invoice_overdue` to let a lapsed org back in.
            if resubscribed(prior_status, prior_was_free, &plan, sub.status.clone()) {
                let plan_config = plan.config();
                events.push(Event::new(
                    OrgScope {
                        organization_id: organization.id,
                    },
                    BillingOperation::CheckoutCompleted {
                        plan,
                        included_sites: plan_config.included_sites,
                        included_seats: plan_config.included_seats,
                        mrr_amount_cents: mrr_from_subscription(&sub),
                        is_trialing,
                        next_renewal_at: next_renewal_from_subscription(&sub),
                    },
                    authentication.clone(),
                ));

                // Trial started (if subscription is in trialing state).
                // Applied after `CheckoutCompleted`, so the org ends Trialing.
                if is_trialing {
                    let trial_days = plan.current_trial_days();
                    let trial_end_dt = sub
                        .trial_end
                        .and_then(|t| chrono::DateTime::<Utc>::from_timestamp(t, 0))
                        .unwrap_or_else(crate::server::shared::clock::now);
                    events.push(Event::new(
                        OrgScope {
                            organization_id: organization.id,
                        },
                        BillingOperation::TrialStarted {
                            plan,
                            trial_end: trial_end_dt,
                            trial_days,
                        },
                        authentication.clone(),
                    ));
                }
            }

            // Trial ended (transition from trialing to active)
            if prior_was_trialing && sub.status == SubscriptionStatus::Active {
                events.push(Event::new(
                    OrgScope {
                        organization_id: organization.id,
                    },
                    BillingOperation::TrialEnded {
                        plan,
                        next_renewal_at: next_renewal_from_subscription(&sub),
                    },
                    authentication,
                ));
            }
        }

        // Detect plan changes — emit PlanChanged so the ledger reflects the
        // new plan as derived state. Skip if plan hasn't changed.

        // Publish PlanChanged when the plan or its billing period changed (covers upgrades, downgrades,
        // tier switches, monthly to yearly). A new price for the same plan and period is no change.
        // Only emit if the prior state had a real subscription history (not the
        // synthetic Free default returned when no events exist).
        if prior_status.is_some()
            && (prior_plan.name() != plan.name() || prior_plan.config().rate != plan.config().rate)
            && let Some(owner) = owners.first()
        {
            events.push(Event::new(
                OrgScope {
                    organization_id: org_id,
                },
                BillingOperation::PlanChanged {
                    from: prior_plan,
                    to: plan,
                    is_downgrade: plan.is_free(),
                    next_renewal_at: next_renewal_from_subscription(&sub),
                    license_key_type: organization.base.license_key_type,
                },
                owner.clone().into(),
            ));
        }

        // Phase 5 transition arms — each one fires on the false→true edge
        // and is gated by the prior org state so a subsequent unrelated
        // `customer.subscription.updated` event doesn't re-emit. See
        // `StripeSubscriptionMetadata::from_stripe` for the shape of `meta`.

        // Paused arm — endpoint stashed `scanopy_pause_duration_days` and
        // set Stripe's `pause_collection`. Webhook reads both.
        if prior_status != Some(PlanStatus::Paused)
            && let Some(pause_collection) = sub.pause_collection.as_ref()
            && let Some(owner) = owners.first()
        {
            let resumes_at = pause_collection
                .resumes_at
                .and_then(|t| chrono::DateTime::<Utc>::from_timestamp(t, 0))
                .unwrap_or_else(crate::server::shared::clock::now);
            events.push(Event::new(
                OrgScope {
                    organization_id: org_id,
                },
                BillingOperation::Paused {
                    plan,
                    duration_days: meta.scanopy_pause_duration_days.unwrap_or(0),
                    resumes_at,
                    subscription_id: sub.id.to_string(),
                },
                owner.clone().into(),
            ));
        }

        // Resumed arm — pause_collection cleared. `was_early` degrades to
        // `false` from the webhook because nothing here distinguishes the two
        // paths that clear `pause_collection`: we can't tell a user-clicked resume from
        // a scheduled auto-resume. The signal remains useful: "this org
        // resumed."
        //
        // The Stripe sub's `current_period_end` is unchanged by the
        // pause→resume cycle (pause_collection doesn't move the cycle).
        // This arm is the only writer of the prorated pause credit, for both
        // a manual resume and Stripe's scheduled auto-resume. A failed credit
        // returns the error before anything from this update is written or
        // published, so the webhook answers non-2xx and Stripe redelivers: the
        // org is still Paused, so this arm runs again. The balance transaction carries a
        // `pause-credit-{sub_id}-{paused_at}` idempotency key and is timed from
        // the event's `created`, so a redelivery after a credit that landed in
        // Stripe but whose response was lost replays it instead of crediting
        // twice.
        if prior_status == Some(PlanStatus::Paused)
            && sub.pause_collection.is_none()
            && let Some(owner) = owners.first()
        {
            let resumed_at = chrono::DateTime::<Utc>::from_timestamp(event_created, 0)
                .ok_or_else(|| anyhow!("Invalid event timestamp {event_created}"))?;
            let pause_credit_cents = self
                .apply_pause_credit_if_due(&sub, &organization, resumed_at)
                .await
                .map_err(|e| {
                    e.context(format!(
                        "Webhook resume: pause-credit apply failed for subscription {}",
                        sub.id
                    ))
                })?;

            events.push(Event::new(
                OrgScope {
                    organization_id: org_id,
                },
                BillingOperation::Resumed {
                    was_early: false,
                    subscription_id: sub.id.to_string(),
                    pause_credit_cents,
                },
                owner.clone().into(),
            ));
        }

        // Reactivated arm — pending cancellation cleared. Idempotency via
        // `prior_status == pending_cancellation`; applying the event restores
        // `plan_status` via `implied_status`. Carry the live trial state so a sub
        // reactivated mid-trial returns to `trialing`, not `active`.
        if prior_status == Some(PlanStatus::PendingCancellation)
            && sub.cancel_at.is_none()
            && let Some(owner) = owners.first()
        {
            events.push(Event::new(
                OrgScope {
                    organization_id: org_id,
                },
                BillingOperation::Reactivated {
                    trialing: sub.status == SubscriptionStatus::Trialing,
                    next_renewal_at: next_renewal_from_subscription(&sub),
                    subscription_id: sub.id.to_string(),
                },
                owner.clone().into(),
            ));
        }

        self.organization_service
            .commit_billing(locked, events)
            .await?;

        // The rest take the org lock themselves, so they run after it is
        // released above.

        // An unpaid sent invoice is the one way a licence buyer stops paying,
        // and this is the only event that reports it without any dashboard
        // configuration: "if the subscription's collection_method is set to
        // send_invoice, it becomes past_due when its invoice remains unpaid by
        // the due date". No charge is attempted on one, so
        // `invoice.payment_failed` never fires for it either.
        if sent_invoice_went_past_due(
            prior_status,
            sub.status.clone(),
            sub.collection_method.clone(),
        ) && let Some(invoice) = self.open_license_invoice(&organization).await?
        {
            self.report_invoice_overdue(org_id, invoice).await?;
        }

        // Stripe stops collecting on a subscription it marks `unpaid`, which
        // is one of the two endings its dunning settings offer after an
        // invoice sits past due. The other, cancellation, arrives as
        // `customer.subscription.deleted` and lapses the org there. Handling
        // this one the same way means the org lapses whichever ending the
        // account is configured for, rather than only one of them.
        if sub.status == SubscriptionStatus::Unpaid && !organization.is_lapsed() {
            tracing::info!(
                organization_id = %organization.id,
                subscription_id = %sub.id,
                "Stripe marked the subscription unpaid — lapsing the org"
            );
            return self.handle_subscription_deleted(sub).await;
        }

        Ok(())
    }

    /// Handle trial_will_end webhook (3 days before trial expiry).
    ///
    /// `event_created` is Stripe's timestamp for this notice, which is the only
    /// clock the trial's own dates can be compared against: under a test clock
    /// the customer's calendar is not the server's.
    async fn handle_trial_will_end(
        &self,
        sub: Subscription,
        event_created: i64,
    ) -> Result<(), Error> {
        // Skip email if subscription is already marked for cancellation (e.g., user switched to Free)
        if sub.cancel_at.is_some() {
            tracing::info!(
                "Trial ending soon but subscription is pending cancellation, skipping email"
            );
            return Ok(());
        }

        // Stripe sends this three days ahead, *or* the moment a trial is ended
        // early with `trial_end=now`, which is how an invoice buyer converts.
        // Warning that a trial ends in three days, beside the mail saying the
        // subscription just started, describes a countdown that already ran
        // out.
        //
        // `sub` is the subscription as fetched, not as this notice recorded it.
        // The notice's copy is the subscription before the update: on a
        // converting trial its `trial_end` is still the original date, its
        // `collection_method` still `charge_automatically` and its status still
        // `trialing`, so nothing in it separates the two cases. Our own update
        // returned before Stripe queued this, so the fetch has the new values.
        let current = &sub;

        if current.trial_end.is_some_and(|end| end <= event_created) {
            tracing::info!(
                subscription_id = %sub.id,
                trial_end = ?current.trial_end,
                "Trial ended now rather than ending soon, skipping the warning email"
            );
            return Ok(());
        }

        // Recover identification fields via the typed metadata view (the
        // stringly-typed `metadata.get` form is the documented anti-pattern;
        // `StripeSubscriptionMetadata` is the source of truth).
        let meta = StripeSubscriptionMetadata::from_stripe(&sub.metadata);
        let org_id = meta
            .organization_id
            .ok_or_else(|| anyhow!("No organization_id in subscription metadata"))?;
        let plan = meta
            .plan
            .ok_or_else(|| anyhow!("No plan in subscription metadata"))?;

        let Some(organization) = self.organization_service.get_by_id(&org_id).await? else {
            tracing::warn!(
                organization_id = %org_id,
                event = "trial_will_end",
                "Stripe webhook for deleted organization — skipping"
            );
            return Ok(());
        };

        // Publish TrialWillEnd event for email automation
        let owners = self
            .user_service
            .get_organization_owners(&organization.id)
            .await?;

        // A Stripe read, so a failure sends the card wording rather than no warning at all.
        let quote_pending = self
            .has_open_quote(&organization)
            .await
            .inspect_err(|e| {
                tracing::warn!(
                    organization_id = %org_id,
                    error = %e,
                    "Could not read whether the organization has a quote out"
                )
            })
            .unwrap_or(false);

        if let Some(owner) = owners.first() {
            self.event_bus
                .publish(Event::new(
                    OrgScope {
                        organization_id: org_id,
                    },
                    BillingOperation::TrialWillEnd {
                        quote_pending,
                        plan,
                        trial_started_at: current
                            .trial_start
                            .and_then(|t| chrono::DateTime::<Utc>::from_timestamp(t, 0)),
                        can_extend: !organization.base.trial_extended_used,
                        // Either way to pay keeps the subscription alive, so a
                        // buyer paying by invoice is not asked for a card.
                        //
                        // The subscription as Stripe holds it now, not the org
                        // row: switching to invoice billing sets
                        // `collection_method` in the same call that ends the
                        // trial, while `bills_by_invoice` waits on the invoice
                        // finalizing and round-tripping back, two webhooks
                        // later.
                        has_payment_method: organization.can_pay()
                            || current.collection_method
                                == SubscriptionCollectionMethod::SendInvoice,
                    },
                    owner.clone().into(),
                ))
                .await;
        }

        Ok(())
    }

    async fn handle_payment_method_attached(
        &self,
        customer_id: String,
        payment_method_id: String,
    ) -> Result<(), Error> {
        let filter = StorableFilter::<Organization>::new_with_stripe_customer_id(&customer_id);
        let Some(organization) = self
            .organization_service
            .get_unique(filter)
            .await?
            .at_most_one()?
        else {
            tracing::debug!(
                stripe_customer_id = %customer_id,
                "No organization found for payment_method.attached — ignoring"
            );
            return Ok(());
        };

        // Set as default payment method for future invoices so Stripe can
        // charge it when the trial ends or the next billing cycle occurs
        let mut invoice_settings = UpdateCustomerInvoiceSettings::new();
        invoice_settings.default_payment_method = Some(payment_method_id);
        UpdateCustomer::new(CustomerId::from(customer_id))
            .invoice_settings(invoice_settings)
            .send(&self.stripe)
            .await?;

        // Applying PaymentMethodAdded flips `has_payment_method`.
        self.organization_service
            .apply_billing(
                organization.id,
                vec![Event::new(
                    OrgScope {
                        organization_id: organization.id,
                    },
                    BillingOperation::PaymentMethodAdded,
                    AuthenticatedEntity::System,
                )],
            )
            .await?;

        Ok(())
    }

    async fn handle_payment_method_detached(&self, customer_id: String) -> Result<(), Error> {
        let filter = StorableFilter::<Organization>::new_with_stripe_customer_id(&customer_id);
        let Some(organization) = self
            .organization_service
            .get_unique(filter)
            .await?
            .at_most_one()?
        else {
            tracing::debug!(
                stripe_customer_id = %customer_id,
                "No organization found for payment_method.detached — ignoring"
            );
            return Ok(());
        };

        // Check if the customer still has any payment methods remaining
        let remaining = ListPaymentMethodsCustomer::new(CustomerId::from(customer_id.clone()))
            .send(&self.stripe)
            .await?;

        if !remaining.data.is_empty() {
            tracing::info!(
                organization_id = %organization.id,
                remaining_count = remaining.data.len(),
                "Payment method detached but customer still has others — not emitting PaymentMethodRemoved"
            );
            return Ok(());
        }

        self.organization_service
            .apply_billing(
                organization.id,
                vec![Event::new(
                    OrgScope {
                        organization_id: organization.id,
                    },
                    BillingOperation::PaymentMethodRemoved,
                    AuthenticatedEntity::System,
                )],
            )
            .await?;

        Ok(())
    }

    async fn handle_subscription_deleted(&self, sub: Subscription) -> Result<(), Error> {
        let org_id = StripeSubscriptionMetadata::from_stripe(&sub.metadata)
            .organization_id
            .ok_or_else(|| anyhow!("No organization_id in subscription metadata"))?;

        // Guard: this handler is bound to both `customer.subscription.paused`
        // and `customer.subscription.deleted`. A paused sub is not deleted —
        // our /pause endpoint already emitted `BillingOperation::Paused`,
        // so the webhook is a no-op here.
        if sub.pause_collection.is_some() {
            tracing::info!(
                organization_id = %org_id,
                subscription_id = %sub.id,
                "Subscription is paused, not deleted — not a lapse"
            );
            return Ok(());
        }

        // `sub` is fetched when the webhook is handled, not when it was sent.
        // A subscription paused for a missing card and resumed since then is
        // live again, and lapsing the org for it now would be wrong.
        if is_live(&sub.status) {
            tracing::info!(
                organization_id = %org_id,
                subscription_id = %sub.id,
                subscription_status = ?sub.status,
                "Subscription is live again, not a lapse"
            );
            return Ok(());
        }

        // --- Snapshot prior subscription state under the org lock, then write
        // and publish the cancellation event. The lapse (plan kept,
        // plan_status = Cancelled) is the `SubscriptionCancelled` arm of
        // `BillingOperation::apply`. ---

        let Some(locked) = self.organization_service.lock_for_update(org_id).await? else {
            tracing::warn!(
                organization_id = %org_id,
                subscription_id = %sub.id,
                event = "subscription_deleted",
                "Stripe webhook for deleted organization — skipping"
            );
            return Ok(());
        };
        // A legacy $0 Free subscription ending is not a cancellation: the org
        // stays on Free, now with no subscription behind it, and nobody is
        // told. v0.19.2 cancelled these at boot.
        if locked.org.base.plan.is_free() {
            let mut locked = locked;
            locked.org.base.plan_status = None;
            locked.org.base.next_renewal_at = None;
            locked
                .save(
                    AuthenticatedEntity::System,
                    crate::server::shared::events::types::UpdateReason::OrganizationBillingSynced,
                )
                .await?;
            return Ok(());
        }
        let organization = &locked.org;

        let cancelled_plan = organization.base.plan;
        let was_trialing = organization.base.plan_status == Some(PlanStatus::Trialing);
        let customer_id = organization.base.stripe_customer_id.clone();
        // Whether a save-offer discount is currently applied — drives the
        // customer-discount removal below so the downgrade doesn't leave a
        // coupon that re-applies to a future subscription.
        let had_active_discount = organization.base.discount_save_offer_active_until.is_some();
        let (stripe_feedback, cancel_comment, stripe_reason) =
            extract_cancellation_details(sub.cancellation_details.as_ref());
        // `internal_reason` has no producer today (it would carry a free-form
        // reason for a system-initiated cancellation). It used to read the
        // untyped `cancel_reason` metadata key, which nothing in the codebase
        // ever writes — so the read was dead. Leave it `None` until a typed
        // producer exists.
        let internal_reason: Option<String> = None;
        let mrr_amount_cents = mrr_from_subscription(&sub);
        let tenure_days = (crate::server::shared::clock::now() - organization.created_at)
            .num_days()
            .max(0) as u32;
        let license_key_type = organization.base.license_key_type;

        let free_plan = get_free_plan();

        // Inline, so a failure answers the webhook with an error and Stripe
        // redelivers it. Writing and publishing come last, so a redelivery
        // after a failure sends no email twice.
        let cancelled = Self::process_subscription_deleted_side_effects(
            org_id,
            sub.id.to_string(),
            customer_id,
            was_trialing,
            had_active_discount,
            free_plan,
            Some(cancelled_plan),
            stripe_feedback,
            stripe_reason,
            internal_reason,
            cancel_comment,
            sub.ended_at
                .or(sub.canceled_at)
                .or(sub.cancel_at)
                .unwrap_or_else(|| crate::server::shared::clock::now().timestamp()),
            mrr_amount_cents,
            tenure_days,
            license_key_type,
            Arc::clone(&self.user_service),
            self.stripe.clone(),
        )
        .await?;

        self.organization_service
            .commit_billing(locked, cancelled.into_iter().collect())
            .await
    }

    /// Side effects of a subscription deletion: guard 2 (revert if needed),
    /// the Stripe-side cleanup, and the `SubscriptionCancelled` event for the
    /// caller to write and publish (`None` when guard 2 suppresses it). Invite
    /// revocation runs separately via `InviteService::Subscriber<BillingOperation>`
    /// triggered by that event.
    #[allow(clippy::too_many_arguments)]
    async fn process_subscription_deleted_side_effects(
        org_id: Uuid,
        sub_id: String,
        customer_id: Option<String>,
        was_trialing: bool,
        had_active_discount: bool,
        free_plan: BillingPlan,
        cancelled_plan: Option<BillingPlan>,
        stripe_feedback: Option<CancellationDetailsFeedback>,
        stripe_reason: Option<stripe_billing::CancellationDetailsReason>,
        internal_reason: Option<String>,
        cancel_comment: Option<String>,
        period_end_ts: i64,
        mrr_amount_cents: i64,
        tenure_days: u32,
        license_key_type: Option<LicenseKeyType>,
        user_service: Arc<UserService>,
        stripe: RateLimitedStripe,
    ) -> Result<Option<Event<BillingOperation>>, Error> {
        // Guard 2: If org has another active subscription, revert the downgrade
        if let Some(customer_id) = &customer_id {
            let all_subs = ListSubscription::new()
                .customer(CustomerId::from(customer_id.clone()))
                .send(&stripe)
                .await?;
            if all_subs
                .data
                .iter()
                .any(|s| s.id.as_str() != sub_id && is_running_paid_plan(s, org_id))
            {
                // Another active subscription exists, so the cancel was an
                // upgrade-side-effect. Suppress SubscriptionCancelled here;
                // nothing is written for this deletion, so has_payment_method
                // stays at its pre-deletion value (true, given another active
                // sub). No defensive revert needed — `PaymentMethodAdded` /
                // `PaymentMethodRemoved` are the sole writers for this field.
                tracing::info!(
                    organization_id = %org_id,
                    "Org has another active subscription — preserved previous plan derivation"
                );
                return Ok(None);
            }
        }

        // The lapse is now committed (Guard 2 passed). If a
        // save-offer discount was applied, remove it from the Stripe customer
        // so it can't carry over to a future subscription. The org's discount
        // mirror fields are cleared by the `SubscriptionCancelled` arm of
        // `BillingOperation::apply`; `last_discount_at` is preserved there so the user stays
        // ineligible for a second discount. Best-effort: a missing discount is
        // not worth failing the webhook over.
        if had_active_discount
            && let Some(customer_id) = &customer_id
            && let Err(e) = DeleteDiscountCustomer::new(CustomerId::from(customer_id.clone()))
                .send(&stripe)
                .await
        {
            tracing::warn!(
                organization_id = %org_id,
                customer_id = %customer_id,
                error = ?e,
                "Failed to remove customer discount on downgrade (may already be absent)"
            );
        }

        let period_end = chrono::DateTime::<Utc>::from_timestamp(period_end_ts, 0)
            .unwrap_or_else(crate::server::shared::clock::now);

        // Write off whatever this customer was billed for and never paid. The
        // resulting `invoice.marked_uncollectible` webhook takes back the
        // license period the invoice granted, and the written-off invoice is
        // what refuses this customer payment terms until they settle it.
        // `period_end` rather than our own clock: due dates are in Stripe's
        // frame. Best-effort, like the discount removal above — a customer
        // keeping terms they should have lost is not worth failing the
        // webhook and losing the cancellation itself.
        let mut defaulted = false;
        if let Some(customer_id) = &customer_id {
            match write_off_unpaid_license_invoices(
                &stripe,
                &CustomerId::from(customer_id.clone()),
                period_end,
            )
            .await
            {
                Ok(written_off) => defaulted = written_off > 0,
                Err(e) => tracing::warn!(
                    organization_id = %org_id,
                    customer_id = %customer_id,
                    error = ?e,
                    "Failed to write off the unpaid license invoices for a cancelled subscription"
                ),
            }
        }

        // The caller writes and publishes this, which sends the emails.
        // Invites get revoked downstream by
        // `InviteService::Subscriber<BillingOperation>` reacting to it.
        let owners = user_service.get_organization_owners(&org_id).await?;

        Ok(owners.first().map(|owner| {
            Event::new(
                OrgScope {
                    organization_id: org_id,
                },
                BillingOperation::SubscriptionCancelled {
                    plan: cancelled_plan.unwrap_or(free_plan),
                    reason_code: None,
                    stripe_feedback,
                    stripe_reason,
                    internal_reason: internal_reason.into(),
                    comment: cancel_comment.into(),
                    period_end,
                    was_trialing,
                    mrr_amount_cents,
                    tenure_days,
                    license_key_type,
                    defaulted,
                },
                owner.clone().into(),
            )
        }))
    }
}

/// The fetched object, or `None` when Stripe no longer has it. Answering the
/// delivery then stops Stripe retrying an event nothing can act on.
fn still_exists<T>(
    event: &StripeEnvelope,
    fetched: Result<T, StripeError>,
) -> Result<Option<T>, Error> {
    match fetched {
        Ok(object) => Ok(Some(object)),
        Err(StripeError::Stripe(_, 404)) => {
            tracing::info!(
                event_id = %event.id,
                event_type = ?event.type_,
                object_id = ?event.object_id,
                "Stripe no longer has this event's object; nothing to do"
            );
            Ok(None)
        }
        Err(e) => Err(e.into()),
    }
}

/// Whether a subscription in this status gives the org its plan.
pub(super) fn is_running(status: &SubscriptionStatus) -> bool {
    matches!(
        status,
        SubscriptionStatus::Active | SubscriptionStatus::Trialing
    )
}

/// Whether Stripe is still collecting on a subscription in this status.
fn is_live(status: &SubscriptionStatus) -> bool {
    matches!(
        status,
        SubscriptionStatus::Active
            | SubscriptionStatus::Trialing
            | SubscriptionStatus::PastDue
            | SubscriptionStatus::Incomplete
    )
}

/// Whether this subscription update is an organization arriving on a paid
/// plan: its first subscription, an upgrade from Free, or a lapsed org
/// subscribing again. Requires a live subscription, so that an update
/// carrying some other status cannot stand in for one.
///
/// Leaving Free means `plan` is something else. A legacy Free org's $0
/// subscription renews like any other, and each renewal is an update on Free.
fn resubscribed(
    prior_status: Option<PlanStatus>,
    prior_was_free: bool,
    plan: &BillingPlan,
    status: SubscriptionStatus,
) -> bool {
    let arriving = prior_status.is_none()
        || (prior_was_free && !plan.is_free())
        || prior_status == Some(PlanStatus::Cancelled);
    arriving
        && matches!(
            status,
            SubscriptionStatus::Active | SubscriptionStatus::Trialing
        )
}

/// The extension this update carries, as days added, the new trial end and who
/// made it: the subscription is still trialing and its trial end is later than
/// the one on the org row. `None` when the org has no trial end to compare.
///
/// A mid-trial plan change writes the end it moved the trial to as
/// `scanopy_trial_switch_end`, so a new end equal to it is that switch.
///
/// The self-serve extend is the only writer of `scanopy_trial_extended_days`,
/// and Stripe keeps the key on the subscription afterwards. So the key means a
/// user extension only until that extension is recorded; one seen after that
/// is staff moving the date again.
fn trial_extension(
    organization: &Organization,
    status: &SubscriptionStatus,
    trial_end: Option<DateTime<Utc>>,
    meta: &StripeSubscriptionMetadata,
) -> Option<(u32, DateTime<Utc>, TrialExtensionSource)> {
    let was_trialing = matches!(
        organization.base.plan_status,
        Some(PlanStatus::Trialing) | Some(PlanStatus::PendingCancellation)
    );
    if *status != SubscriptionStatus::Trialing || !was_trialing {
        return None;
    }
    let (stored_end, new_end) = (organization.base.trial_end_date?, trial_end?);
    if new_end <= stored_end {
        return None;
    }
    // Whole days, at least one: Stripe takes any timestamp, so a dashboard
    // edit need not be a whole number of days.
    let days_added = (((new_end - stored_end).num_hours() as f64 / 24.0).round() as u32).max(1);
    let source = if meta.scanopy_trial_switch_end == Some(new_end.timestamp()) {
        TrialExtensionSource::PlanSwitch
    } else if meta.scanopy_trial_extended_days.is_some() && !organization.base.trial_extended_used {
        TrialExtensionSource::User
    } else {
        TrialExtensionSource::Staff
    };
    Some((days_added, new_end, source))
}

/// Whether this subscription update is the moment a sent invoice's buyer fell
/// behind: past due now, not before, on a subscription Stripe bills by
/// invoice rather than charging.
fn sent_invoice_went_past_due(
    prior_status: Option<PlanStatus>,
    status: SubscriptionStatus,
    collection_method: SubscriptionCollectionMethod,
) -> bool {
    status == SubscriptionStatus::PastDue
        && prior_status != Some(PlanStatus::PastDue)
        && collection_method == SubscriptionCollectionMethod::SendInvoice
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lapsed org comes back on the subscription existing, not on a webhook
    /// arriving. Both rules read `prior_status == Cancelled`, so without the
    /// status check the same past-due update would move the org to Active
    /// here and be refused as a lapsed org there.
    #[test]
    fn a_lapsed_org_returns_only_on_a_live_subscription() {
        let pro = pro();
        assert!(resubscribed(
            Some(PlanStatus::Cancelled),
            false,
            &pro,
            SubscriptionStatus::Active
        ));
        assert!(resubscribed(
            None,
            false,
            &pro,
            SubscriptionStatus::Trialing
        ));
        // The update that moves a lapsed org's subscription to past due.
        assert!(!resubscribed(
            Some(PlanStatus::Cancelled),
            false,
            &pro,
            SubscriptionStatus::PastDue
        ));
        assert!(!resubscribed(
            Some(PlanStatus::Cancelled),
            false,
            &pro,
            SubscriptionStatus::Canceled
        ));
        // An org already on a paid plan is not arriving on one.
        assert!(!resubscribed(
            Some(PlanStatus::Active),
            false,
            &pro,
            SubscriptionStatus::Active
        ));
    }

    fn pro() -> BillingPlan {
        crate::server::billing::plans::get_purchasable_plans()
            .into_iter()
            .find(|plan| matches!(plan, BillingPlan::Pro(_)))
            .unwrap()
    }

    fn day(n: i64) -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp(1_800_000_000, 0).unwrap() + chrono::Duration::days(n)
    }

    fn trialing_until(end: DateTime<Utc>) -> Organization {
        let mut org = Organization::default();
        org.base.plan = pro();
        org.base.plan_status = Some(PlanStatus::Trialing);
        org.base.trial_end_date = Some(end);
        org
    }

    fn user_extension_metadata() -> StripeSubscriptionMetadata {
        StripeSubscriptionMetadata {
            scanopy_trial_extended_days: Some(7),
            ..Default::default()
        }
    }

    /// Detect the extension the way the webhook does and apply it to `org`,
    /// as `commit_billing` would. `None` when the update carries none.
    fn receive_update(
        org: &mut Organization,
        trial_end: DateTime<Utc>,
        meta: &StripeSubscriptionMetadata,
    ) -> Option<TrialExtensionSource> {
        let (days_added, new_trial_end, source) =
            trial_extension(org, &SubscriptionStatus::Trialing, Some(trial_end), meta)?;
        BillingOperation::TrialExtended {
            plan: org.base.plan,
            days_added,
            new_trial_end,
            source,
            has_payment_method: false,
            cancellation_scheduled: false,
        }
        .apply(org, crate::server::shared::clock::now());
        Some(source)
    }

    #[test]
    fn a_self_serve_extension_is_announced_once_and_uses_up_the_extension() {
        let mut org = trialing_until(day(14));
        let meta = user_extension_metadata();

        assert_eq!(
            trial_extension(&org, &SubscriptionStatus::Trialing, Some(day(21)), &meta),
            Some((7, day(21), TrialExtensionSource::User))
        );
        assert_eq!(
            receive_update(&mut org, day(21), &meta),
            Some(TrialExtensionSource::User)
        );
        assert!(org.base.trial_extended_used);
        assert_eq!(org.base.trial_end_date, Some(day(21)));

        // A redelivery, or any later update while the trial runs: Stripe
        // still returns the same trial end.
        assert_eq!(receive_update(&mut org, day(21), &meta), None);
    }

    #[test]
    fn a_dashboard_extension_leaves_the_self_serve_extension_available() {
        let mut org = trialing_until(day(14));
        let meta = StripeSubscriptionMetadata::default();

        assert_eq!(
            receive_update(&mut org, day(24), &meta),
            Some(TrialExtensionSource::Staff)
        );
        assert!(!org.base.trial_extended_used);
        assert_eq!(org.base.trial_end_date, Some(day(24)));
        assert_eq!(receive_update(&mut org, day(24), &meta), None);

        // The org can still extend once itself afterwards.
        assert_eq!(
            receive_update(&mut org, day(31), &user_extension_metadata()),
            Some(TrialExtensionSource::User)
        );
    }

    /// Stripe keeps `scanopy_trial_extended_days` on the subscription after the
    /// self-serve extension, so a later dashboard extension arrives with it.
    #[test]
    fn a_dashboard_extension_after_a_self_serve_one_is_announced_as_staff() {
        let mut org = trialing_until(day(14));
        let meta = user_extension_metadata();
        receive_update(&mut org, day(21), &meta);

        assert_eq!(
            trial_extension(&org, &SubscriptionStatus::Trialing, Some(day(31)), &meta),
            Some((10, day(31), TrialExtensionSource::Staff))
        );
    }

    /// A switch to a plan with a longer trial moves the end without using up
    /// the self-serve extension, even after the user extension key is on the
    /// subscription.
    #[test]
    fn a_plan_switch_moves_the_end_and_leaves_the_self_serve_extension_available() {
        let mut org = trialing_until(day(14));
        let switch = StripeSubscriptionMetadata {
            scanopy_trial_switch_end: Some(day(30).timestamp()),
            ..Default::default()
        };

        assert_eq!(
            receive_update(&mut org, day(30), &switch),
            Some(TrialExtensionSource::PlanSwitch)
        );
        assert!(!org.base.trial_extended_used);
        assert_eq!(org.base.trial_end_date, Some(day(30)));

        // The self-serve extend afterwards: Stripe keeps the switch key, but
        // the new end no longer matches it.
        let extend = StripeSubscriptionMetadata {
            scanopy_trial_extended_days: Some(7),
            ..switch.clone()
        };
        assert_eq!(
            receive_update(&mut org, day(37), &extend),
            Some(TrialExtensionSource::User)
        );
        assert!(org.base.trial_extended_used);

        // A switch after the self-serve extension carries both keys.
        let mut extended = trialing_until(day(21));
        extended.base.trial_extended_used = true;
        let both = StripeSubscriptionMetadata {
            scanopy_trial_extended_days: Some(7),
            scanopy_trial_switch_end: Some(day(30).timestamp()),
            ..Default::default()
        };
        assert_eq!(
            receive_update(&mut extended, day(30), &both),
            Some(TrialExtensionSource::PlanSwitch)
        );
    }

    #[test]
    fn only_a_later_end_on_a_running_trial_is_an_extension() {
        let meta = StripeSubscriptionMetadata::default();
        let org = trialing_until(day(14));

        // Ended early to convert: trial end moves earlier and the status
        // leaves trialing.
        assert_eq!(
            trial_extension(&org, &SubscriptionStatus::Active, Some(day(10)), &meta),
            None
        );
        assert_eq!(
            trial_extension(&org, &SubscriptionStatus::Trialing, Some(day(10)), &meta),
            None
        );
        // An active subscription put back on a trial is not an extension.
        let mut active = trialing_until(day(14));
        active.base.plan_status = Some(PlanStatus::Active);
        assert_eq!(
            trial_extension(&active, &SubscriptionStatus::Trialing, Some(day(30)), &meta),
            None
        );
        // No stored end to compare: the trial's first update sets it.
        let mut unset = trialing_until(day(14));
        unset.base.trial_end_date = None;
        assert_eq!(
            trial_extension(&unset, &SubscriptionStatus::Trialing, Some(day(30)), &meta),
            None
        );
        // A trial with a cancellation scheduled can still be extended.
        let mut cancelling = trialing_until(day(14));
        cancelling.base.plan_status = Some(PlanStatus::PendingCancellation);
        assert!(
            trial_extension(
                &cancelling,
                &SubscriptionStatus::Trialing,
                Some(day(20)),
                &meta
            )
            .is_some()
        );
    }

    /// Implying `Trialing` would clear a scheduled cancellation, and the next
    /// update would raise `CancellationInitiated` a second time.
    #[test]
    fn extending_a_trial_keeps_its_scheduled_cancellation() {
        let mut org = trialing_until(day(14));
        org.base.plan_status = Some(PlanStatus::PendingCancellation);
        receive_update(&mut org, day(20), &StripeSubscriptionMetadata::default());
        assert_eq!(org.base.plan_status, Some(PlanStatus::PendingCancellation));
    }

    /// A Free org arrives on a plan by leaving Free. Its own renewal is an
    /// update on Free, and raised "Welcome to Scanopy Free" every month.
    #[test]
    fn only_leaving_free_counts_as_arriving_from_it() {
        let free = crate::server::billing::plans::get_free_plan();
        assert!(resubscribed(
            Some(PlanStatus::Active),
            true,
            &pro(),
            SubscriptionStatus::Active
        ));
        assert!(!resubscribed(
            Some(PlanStatus::Active),
            true,
            &free,
            SubscriptionStatus::Active
        ));
    }

    /// Stripe attempts no charge on a sent invoice, so this transition is the
    /// only notice that one went unpaid. A card subscription reaches past due
    /// through the charge-attempt events instead, and must not double up.
    #[test]
    fn only_a_sent_invoice_newly_past_due_is_reported() {
        assert!(sent_invoice_went_past_due(
            Some(PlanStatus::Active),
            SubscriptionStatus::PastDue,
            SubscriptionCollectionMethod::SendInvoice
        ));
        // Already reported: the org is sitting in past due.
        assert!(!sent_invoice_went_past_due(
            Some(PlanStatus::PastDue),
            SubscriptionStatus::PastDue,
            SubscriptionCollectionMethod::SendInvoice
        ));
        // A card subscription: invoice.payment_failed owns this.
        assert!(!sent_invoice_went_past_due(
            Some(PlanStatus::Active),
            SubscriptionStatus::PastDue,
            SubscriptionCollectionMethod::ChargeAutomatically
        ));
        // Any other status change on an invoice-billed subscription.
        assert!(!sent_invoice_went_past_due(
            Some(PlanStatus::Trialing),
            SubscriptionStatus::Active,
            SubscriptionCollectionMethod::SendInvoice
        ));
    }
}
