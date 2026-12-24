//! Payment methods, subscription status, plan changes, and invoice-payment failure handling.
use super::checkout::{latest_charge, open_payment, read_with_payment, unfinished_payment};
use super::pending_changes::{is_owed, replaced_invoices};
use super::*;
use crate::server::billing::types::api::CardBillingDetails;
use crate::server::billing::types::base::{FailedPayment, ts_to_chrono};
use crate::server::organizations::service::LockedOrganization;
use crate::server::shared::types::api::ValidationError;
use stripe_billing::Invoice;
use stripe_billing::invoice::PayInvoice;
use stripe_shared::InvoiceStatus;
use strum::IntoDiscriminant;

impl BillingService {
    /// Create a SetupIntent for the org's Stripe customer, returning its
    /// `client_secret` for the frontend Payment Element. Ensures the customer
    /// exists first (created at card-collection time, per the signup flow).
    /// `usage = off_session` so the saved card can later be charged when a
    /// trial converts or a paid subscription renews. Redirect-based payment
    /// methods are disabled so `confirmSetup({ redirect: 'if_required' })`
    /// never needs a return URL.
    pub async fn create_setup_intent(
        &self,
        organization_id: Uuid,
        authentication: AuthenticatedEntity,
    ) -> Result<String, Error> {
        let customer_id = self
            .get_or_create_customer(organization_id, authentication)
            .await?;

        let setup_intent = setup_intent_request(
            &customer_id,
            organization_id,
            self.payment_method_configuration_id(),
        )
        .send(&self.stripe)
        .await
        .map_err(|e| anyhow!(e.to_string()))?;

        tracing::info!(
            organization_id = %organization_id,
            setup_intent_id = %setup_intent.id,
            "SetupIntent created for in-app card collection"
        );

        setup_intent
            .client_secret
            .ok_or_else(|| anyhow!("SetupIntent did not return a client_secret"))
    }

    /// Finalize a client-confirmed SetupIntent: verify it succeeded for this
    /// org's customer and set the collected card as the customer's default
    /// invoice payment method. A past-due subscription's open invoices are retried on it
    /// straight away. Does NOT emit `PaymentMethodAdded` — that event
    /// (which drives the `has_payment_method` mirror, the email, and analytics)
    /// is owned solely by the `payment_method.attached` webhook, so it fires
    /// exactly once. Callers that need an immediate, race-free "card on file?"
    /// answer (the plan-choice routing) read Stripe via
    /// `customer_has_payment_method` rather than the event-sourced mirror.
    pub async fn finalize_payment_method(
        &self,
        organization_id: Uuid,
        setup_intent_id: String,
        billing_details: CardBillingDetails,
        authentication: AuthenticatedEntity,
    ) -> Result<(), Error> {
        let setup_intent = RetrieveSetupIntent::new(setup_intent_id.clone())
            .send(&self.stripe)
            .await
            .map_err(|e| anyhow!(e.to_string()))?;

        if setup_intent.status != SetupIntentStatus::Succeeded {
            return Err(anyhow!(
                "SetupIntent {} is not in a succeeded state (status: {:?})",
                setup_intent_id,
                setup_intent.status
            ));
        }

        let payment_method_id = setup_intent
            .payment_method
            .as_ref()
            .map(|pm| pm.id().to_string())
            .ok_or_else(|| anyhow!("SetupIntent {} has no payment method", setup_intent_id))?;

        // Tenant isolation: the SetupIntent must belong to this org's customer.
        let customer_id = self
            .get_or_create_customer(organization_id, authentication)
            .await?;
        let setup_intent_customer = setup_intent.customer.as_ref().map(|c| c.id().to_string());
        if setup_intent_customer.as_deref() != Some(customer_id.as_str()) {
            return Err(anyhow!(
                "SetupIntent {} does not belong to organization {}",
                setup_intent_id,
                organization_id
            ));
        }

        // The billing name, address and tax ID collected beside the card. Stripe rejects a tax
        // ID it can't parse, and the card isn't made the default then, so the buyer corrects it
        // and submits again.
        self.apply_card_billing_details(&customer_id, &billing_details)
            .await?;

        // Set as default payment method for future invoices (matches the
        // webhook path in webhooks.rs::handle_payment_method_attached).
        let mut invoice_settings = UpdateCustomerInvoiceSettings::new();
        invoice_settings.default_payment_method = Some(payment_method_id);
        UpdateCustomer::new(customer_id)
            .invoice_settings(invoice_settings)
            .send(&self.stripe)
            .await?;

        let organization = self.get_organization(organization_id).await?;
        if let Ok(sub) = self.find_current_subscription(&organization).await {
            if sub.collection_method == stripe_shared::SubscriptionCollectionMethod::SendInvoice {
                // Saving a card is how an org billed by invoice switches back to card
                // payments: the next invoice charges it.
                UpdateSubscription::new(&sub.id)
                    .collection_method(
                        stripe_shared::SubscriptionCollectionMethod::ChargeAutomatically,
                    )
                    .send(&self.stripe)
                    .await?;
                tracing::info!(
                    organization_id = %organization_id,
                    subscription_id = %sub.id,
                    "Subscription switched from invoice billing to card"
                );
            } else if sub.status == SubscriptionStatus::PastDue {
                self.retry_open_invoices(organization_id, &sub).await?;
            }
        }

        // No PaymentMethodAdded emission here — the `payment_method.attached`
        // webhook is the sole emitter (one event → one mirror flip, one email,
        // one analytics capture). Synchronous "card on file?" callers read
        // Stripe via `customer_has_payment_method`.
        Ok(())
    }

    /// Retry a past-due subscription's open invoices now, on the default payment method just
    /// saved, instead of waiting for Stripe's next scheduled retry. Each is Stripe's own payment
    /// attempt: it counts against the invoice, and `invoice.paid` or `invoice.payment_failed`
    /// moves the org's status as a scheduled retry would. A decline leaves the card saved and
    /// the org past due, so it is logged rather than returned. The invoice of a plan change that
    /// waits for its payment is left out: it replaces the overdue one, and both would be paid.
    async fn retry_open_invoices(
        &self,
        organization_id: Uuid,
        subscription: &Subscription,
    ) -> Result<(), Error> {
        for invoice in self.owed_invoices(subscription).await? {
            let Some(invoice_id) = invoice.id else {
                continue;
            };
            match PayInvoice::new(invoice_id.clone()).send(&self.stripe).await {
                Ok(_) => tracing::info!(
                    organization_id = %organization_id,
                    invoice_id = %invoice_id,
                    "Past-due invoice paid with the new payment method"
                ),
                Err(e) => tracing::warn!(
                    organization_id = %organization_id,
                    invoice_id = %invoice_id,
                    error = %e,
                    "Past-due invoice retry declined"
                ),
            }
        }
        Ok(())
    }

    /// Whether an org still has an active paid Stripe subscription that will
    /// keep billing them. Used to block destructive actions (e.g. org delete)
    /// that would leave Stripe charging an unreachable customer.
    ///
    /// Returns `false` for:
    /// - Free and other non-Stripe plans (no Stripe subscription)
    /// - Pending-cancellation, paused, or cancelled status
    /// - Orgs with no subscription history at all
    pub async fn has_active_paid_subscription(&self, organization_id: Uuid) -> Result<bool, Error> {
        let Some(org) = self
            .organization_service
            .get_by_id(&organization_id)
            .await?
        else {
            return Ok(false);
        };
        let plan = org.base.plan;
        if plan.is_free() || !plan.is_stripe_managed() {
            return Ok(false);
        }
        Ok(matches!(
            org.base.plan_status,
            Some(PlanStatus::Active) | Some(PlanStatus::Trialing) | Some(PlanStatus::PastDue)
        ))
    }

    /// Authoritative check (via Stripe, not the `has_payment_method` mirror) of
    /// whether the org's Stripe customer has at least one payment method on
    /// file. The mirror is event-sourced and lags the in-app SetupIntent flow
    /// by an event-bus tick, so the plan-choice routing in `choose_plan` reads
    /// Stripe directly here; otherwise a user who just added a card would be
    /// asked for one again.
    /// Returns `false` when the org has no Stripe customer yet. Tenant-isolated:
    /// the customer id comes from the org row, never request input.
    pub async fn customer_has_payment_method(&self, organization_id: Uuid) -> Result<bool, Error> {
        let Some(org) = self
            .organization_service
            .get_by_id(&organization_id)
            .await?
        else {
            return Ok(false);
        };
        let Some(customer_id) = org.base.stripe_customer_id.clone() else {
            return Ok(false);
        };
        let payment_methods = ListPaymentMethodsCustomer::new(CustomerId::from(customer_id))
            .send(&self.stripe)
            .await?;
        Ok(!payment_methods.data.is_empty())
    }

    /// Preview what would change when switching to a different plan
    pub async fn preview_plan_change(
        &self,
        organization_id: Uuid,
        target_plan: BillingPlan,
    ) -> Result<ChangePlanPreview, Error> {
        let org_filter = StorableFilter::<Site>::new_from_org_id(&organization_id);
        let sites = self.site_service.get_all(org_filter.clone()).await?;
        let site_ids: Vec<Uuid> = sites.iter().map(|n| n.id).collect();

        // count_for_sites/count_for_org narrow to live rows, so snapshot
        // closed-copies don't inflate the billable host/seat counts against
        // plan limits.
        let host_count = self.host_service.count_for_sites(&site_ids).await?;
        let seat_count = self.user_service.count_for_org(&organization_id).await?;

        let target_config = target_plan.config();

        let excess_hosts = target_config
            .included_hosts
            .map(|limit| host_count.saturating_sub(limit))
            .unwrap_or(0);

        let excess_sites = target_config
            .included_sites
            .map(|limit| (sites.len() as u64).saturating_sub(limit))
            .unwrap_or(0);

        let excess_seats = target_config
            .included_seats
            .map(|limit| seat_count.saturating_sub(limit))
            .unwrap_or(0);

        Ok(ChangePlanPreview {
            excess_hosts,
            excess_sites,
            excess_seats,
        })
    }

    /// Change the organization's billing plan
    ///
    /// Updates the Stripe subscription to the target plan's price.
    /// The webhook handles setting the plan in our database.
    ///
    /// A change paid by card applies once its payment goes through. Until then the org keeps its
    /// plan and this returns the error a first purchase does. Stripe drops a change that stays
    /// unpaid for about a day. It holds no change back for a US bank debit, so that one applies at
    /// once.
    ///
    /// While a renewal paid by card is overdue, the new plan starts a fresh term at full price and
    /// replaces that renewal, see [`Self::settle_replaced_renewals`]. By bank debit it is refused.
    pub async fn change_plan(
        &self,
        organization_id: Uuid,
        target_plan: BillingPlan,
        _authentication: AuthenticatedEntity,
    ) -> Result<String, Error> {
        let organization = self
            .organization_service
            .get_by_id(&organization_id)
            .await?
            .ok_or_else(|| anyhow!("Organization not found"))?;

        // Every cloud trial needs a card on file, including one reached by
        // switching plan mid-trial (a license trial, which needs none, moving
        // to a cloud plan keeps the trial running).
        if organization.is_in_trial(crate::server::shared::clock::now())
            && target_plan.trial_needs_payment_method()
            && !self.customer_has_payment_method(organization_id).await?
        {
            return Err(ValidationError::new(
                "Add a payment method to start a trial of this plan.",
            )
            .into());
        }

        // An air-gapped key already minted runs to its own expiry whatever the
        // cloud says, so dropping a tier under it would sell Standard while
        // Plus caps keep working. The key cannot be surrendered early either:
        // `switch_license_key_type` refuses to leave an air-gapped key before
        // the date the key carries. So the tier waits for the same date, read
        // from the one rule the handlers' lock reads.
        if let Some(until) = organization.air_gapped_plan_change_blocked_until(target_plan)
            && is_tier_downgrade(Some(organization.base.plan), target_plan)
        {
            let until = until.format("%B %-d, %Y").to_string();
            return Err(ValidationError::new(format!(
                "Your air-gapped license key runs until {until}. You can move to a lower plan \
                 after that date. To avoid renewing at the current plan, cancel before then."
            ))
            .into());
        }

        let base_price = self
            .get_price_from_lookup_key(target_plan.stripe_base_price_lookup_key())
            .await?
            .ok_or_else(|| anyhow!("Could not find price for target plan"))?;

        let ChangeSent {
            subscription: updated,
            bills_by_invoice,
            is_trialing,
            switch_end,
        } = self
            .one_purchase_at_a_time(organization_id, {
                let organization = organization.clone();
                let price = base_price.id.to_string();
                move |billing| async move {
                    billing
                        .send_plan_change(&organization, target_plan, price)
                        .await
                }
            })
            .await?;

        if updated.pending_update.is_some() {
            return Err(unfinished_payment(&self.latest_invoice(&updated).await?));
        }

        // Sent invoices otherwise sit in Stripe's hour-long draft window;
        // the buyer needs the document now, whether it is the replacement
        // for the voided one or the prorated difference.
        if bills_by_invoice {
            self.finalize_latest_invoice(updated.id.as_str()).await?;
        }

        // The plan has changed by now, so a quote that could not follow it is reported, not
        // returned as a failed change. Accepting the old quote is still refused.
        let quote_note = match self
            .carry_quote_to_plan(&organization, target_plan, &base_price)
            .await
        {
            Ok(note) => note,
            Err(error) => {
                tracing::warn!(
                    organization_id = %organization_id,
                    error = %error,
                    "Could not carry the open quote to the new plan"
                );
                None
            }
        };

        let changed = if let Some(end) = switch_end {
            format!(
                "Plan changed to {}. Your trial now runs to {}.",
                target_plan.name(),
                end.format("%B %-d, %Y")
            )
        } else if is_trialing {
            format!(
                "Plan changed to {}. Your trial continues.",
                target_plan.name()
            )
        } else {
            format!("Plan changed to {}.", target_plan.name())
        };
        Ok(match quote_note {
            Some(note) => format!("{changed} {note}"),
            None => changed,
        })
    }

    /// Asks Stripe to move the org's subscription to `target_plan`. Runs under the org's lock, so a
    /// second change finds what the first one did, and no add-on count is sent in between.
    async fn send_plan_change(
        &self,
        organization: &Organization,
        target_plan: BillingPlan,
        base_price: String,
    ) -> Result<ChangeSent, Error> {
        let organization_id = organization.id;
        // `find_current_subscription` is the one definition of "the org's live
        // subscription", and it includes past due. A narrower filter here meant
        // an invoice buyer whose invoice went unpaid passed every eligibility
        // gate and then failed on this lookup alone.
        let sub = &self
            .find_current_subscription(organization)
            .await
            .map_err(|_| anyhow!("No active subscription found to modify"))?;
        let bills_by_invoice =
            sub.collection_method == stripe_shared::SubscriptionCollectionMethod::SendInvoice;
        let is_trialing = sub.status == SubscriptionStatus::Trialing;
        let is_charged_now = !bills_by_invoice && !is_trialing;
        // A sent invoice is voided below, before the change.
        let (by_bank_debit, overdue_renewals) = if is_charged_now {
            tokio::try_join!(self.pays_by_bank_debit(sub), self.overdue_renewals(sub))?
        } else {
            (false, vec![])
        };
        let waits_for_payment = is_charged_now && !by_bank_debit;
        if by_bank_debit && let Some(renewal) = overdue_renewals.first() {
            return Err(open_payment(renewal));
        }

        // Find the base price item to replace
        let base_item =
            base_plan_item(sub).ok_or_else(|| anyhow!("No subscription items found"))?;

        // Everything that asks Stripe first, so a failed lookup leaves nothing half done.
        let mut items = vec![UpdateSubscriptionItems {
            id: Some(base_item.id.to_string()),
            price: Some(base_price),
            quantity: Some(1),
            ..Default::default()
        }];
        // Add-ons are priced per plan and billing period, so they move with the base price.
        // Stripe accepts a monthly add-on on a yearly plan and keeps charging it. A plan with
        // no add-on prices (the self-hosted tiers, Starter) drops every other item.
        let target_config = target_plan.config();
        if target_config.seat_cents.is_none() && target_config.site_cents.is_none() {
            items.extend(
                sub.items
                    .data
                    .iter()
                    .filter(|item| item.id != base_item.id)
                    .inspect(|item| {
                        // Every price of ours has a lookup key.
                        if item.price.lookup_key.is_none() {
                            tracing::error!(
                                %organization_id,
                                item_id = %item.id,
                                price_id = %item.price.id,
                                unit_amount = ?item.price.unit_amount,
                                quantity = ?item.quantity,
                                "Removing an item at a negotiated price with a plan change"
                            );
                        }
                    })
                    .map(|item| UpdateSubscriptionItems {
                        id: Some(item.id.to_string()),
                        deleted: Some(true),
                        ..Default::default()
                    }),
            );
        } else {
            let (site_count, seat_count) = self.site_and_seat_counts(organization_id).await?;
            items.extend(
                self.addon_items(sub, target_plan, site_count, seat_count)
                    .await?,
            );
        }

        // Stripe's proration credits unused time whether or not its invoice was ever paid.
        let is_term_unpaid = bills_by_invoice && self.drop_unpaid_term(organization, sub).await?;
        if bills_by_invoice {
            self.void_open_license_invoices(organization).await?;
        }

        // The air-gapped key keeps the license term on the customer's server, so the move
        // credits none of it and the cloud plan bills from now on a fresh term. Once the
        // subscription is on a cloud plan, a repeat of the move or a later change has no license
        // term to leave behind.
        let subscribed_plan =
            StripeSubscriptionMetadata::plan_or(&sub.metadata, organization.base.plan);
        let keeps_air_gapped_term = subscribed_plan.license_plan().is_some()
            && organization.keeps_air_gapped_term_on_move(target_plan);

        // Nothing was paid for the old term, or the air-gapped key keeps it, so the new plan
        // starts a fresh one rather than inheriting its stub. A trial has no term yet, and Stripe
        // refuses to restart the billing cycle before the trial ends.
        let starts_fresh_term = !is_trialing
            && (is_term_unpaid || keeps_air_gapped_term || !overdue_renewals.is_empty());

        let credits_old_plan = !is_trialing && !starts_fresh_term;
        let proration = if credits_old_plan {
            UpdateSubscriptionProrationBehavior::AlwaysInvoice
        } else {
            UpdateSubscriptionProrationBehavior::None
        };

        let mut metadata = StripeSubscriptionMetadata::identity(organization_id, target_plan);
        // Those an earlier change replaced stay named until `invoice.paid` has voided them.
        let mut replaced = replaced_invoices(&sub.metadata);
        replaced.extend(
            overdue_renewals
                .iter()
                .filter_map(|renewal| renewal.id.as_ref().map(|id| id.to_string())),
        );
        // Sent empty too, so it takes the place of an older list.
        metadata.scanopy_replaced_invoices = Some(replaced);
        metadata.scanopy_credited_old_plan = Some(credits_old_plan);
        let mut update = UpdateSubscription::new(&sub.id);

        // A switch mid-trial never shortens the trial, and runs it to the
        // target plan's full length when that is later. The metadata
        // tells the webhook the new end is this switch, not an extension.
        let switch_end = trial_switch_end(sub, target_plan);
        if let Some(end) = switch_end {
            metadata.scanopy_trial_switch_end = Some(end.timestamp());
            update = update.trial_end(UpdateSubscriptionTrialEnd::Timestamp(end.timestamp()));
        }

        if starts_fresh_term {
            update = update.billing_cycle_anchor(UpdateSubscriptionBillingCycleAnchor::Now);
        }
        // Stripe holds the items and the metadata back together, so the webhook moves the plan
        // when the payment lands.
        if waits_for_payment {
            update =
                update.payment_behavior(UpdateSubscriptionPaymentBehavior::PendingIfIncomplete);
        }
        let updated = update
            .items(items)
            .metadata(metadata.to_stripe())
            .proration_behavior(proration)
            // Clear any pending cancellation. We standardize on `cancel_at`
            // everywhere we SET or READ scheduled-cancellation state, but
            // async-stripe-billing's UpdateSubscription has no way to send
            // `cancel_at: null` (Option::is_none is skip-serialized), so the
            // documented canonical clear `cancel_at_period_end(false)` is
            // the only SDK-supported path. Stripe interprets it as "clear
            // all scheduled cancellation state" regardless of how cancel_at
            // was originally set.
            .cancel_at_period_end(false)
            .send(&self.stripe)
            .await?;

        Ok(ChangeSent {
            subscription: updated,
            bills_by_invoice,
            is_trialing,
            switch_end,
        })
    }

    /// Checks that server setup can move the organization to `target` on its own, and returns the
    /// end its running trial has after the move. `None` when no trial is running.
    ///
    /// Setup states a move's effects before the user agrees. It makes only the moves it can state
    /// in full: during a trial, or from a plain card subscription. Every other subscription is
    /// changed in Settings > Billing.
    pub async fn setup_move(
        &self,
        organization: &Organization,
        target: BillingPlan,
    ) -> Result<Option<DateTime<Utc>>, Error> {
        let has_quote_or_discount = match &organization.base.stripe_customer_id {
            Some(id) => {
                let id = CustomerId::from(id.clone());
                self.open_quote(&id).await?.is_some()
                    || self
                        .customer(&id)
                        .await?
                        .is_some_and(|customer| customer.discount.is_some())
            }
            None => false,
        };
        let sub = self.current_subscription(organization).await?;
        let is_plain = sub.as_ref().is_none_or(|sub| {
            matches!(
                sub.status,
                SubscriptionStatus::Active | SubscriptionStatus::Trialing
            ) && sub.collection_method
                == stripe_shared::SubscriptionCollectionMethod::ChargeAutomatically
                && sub.cancel_at.is_none()
                && sub.pause_collection.is_none()
                && sub.discounts.is_empty()
                // A price without a lookup key was negotiated, and the change removes it.
                && sub
                    .items
                    .data
                    .iter()
                    .all(|item| item.price.lookup_key.is_some())
                && !is_tier_downgrade(Some(organization.base.plan), target)
        });
        if has_quote_or_discount || organization.base.bills_by_invoice || !is_plain {
            return Err(ValidationError::new(format!(
                "Server setup can't change this organization's plan. It has an open quote, invoice billing, an overdue payment, a scheduled cancellation, a pause, a discount or a negotiated price, or {} is a lower plan. The user changes the plan in Settings > Billing in Scanopy first.",
                target.name()
            ))
            .into());
        }
        Ok(sub
            .filter(|sub| sub.status == SubscriptionStatus::Trialing)
            .and_then(|sub| trial_switch_end(&sub, target).or(sub.trial_end.map(ts_to_chrono))))
    }

    pub(crate) async fn get_org_from_invoice(
        &self,
        invoice: &stripe_billing::Invoice,
    ) -> Result<Option<Organization>, Error> {
        let Some(customer) = invoice.customer.as_ref() else {
            return Ok(None);
        };
        let customer_id = customer.id().to_string();
        let filter = StorableFilter::<Organization>::new_with_stripe_customer_id(&customer_id);
        self.organization_service
            .get_unique(filter)
            .await?
            .at_most_one()
    }

    /// The organization that owes `invoice`, held under its lock, with the invoice as Stripe has it
    /// now. `None` when `event`, a failed payment on it, changes nothing about the organization.
    async fn lock_debtor(
        &self,
        invoice: Invoice,
        event: &'static str,
    ) -> Result<Option<Debt<'_>>, Error> {
        let Some(organization) = self.get_org_from_invoice(&invoice).await? else {
            tracing::debug!(event, "No organization has this customer, ignoring");
            return Ok(None);
        };
        let ignored = |reason: &'static str| {
            tracing::info!(organization_id = %organization.id, event, reason, "Payment event ignored");
        };
        let Some(locked) = self
            .organization_service
            .lock_for_update(organization.id)
            .await?
        else {
            return Ok(None);
        };

        let org = &locked.org;
        let reason = if org.base.plan.is_free() {
            // Legacy $0 subscriptions may still generate invoices.
            Some("the plan is Free")
        } else if org.is_lapsed() {
            // It is buying a plan again. Past due would let it back in unpaid.
            Some("the plan has ended")
        } else if !org.can_pay() {
            // The trial auto-cancel flow. An org billed by invoice has no card by design, so
            // `has_payment_method` alone would silence it here.
            Some("no way to pay")
        } else {
            None
        };
        if let Some(reason) = reason {
            ignored(reason);
            return Ok(None);
        }

        // The event can arrive after the payment was retried or the invoice voided, and a purchase
        // holds this lock while it voids one.
        let Some(id) = invoice.id else {
            return Ok(None);
        };
        let invoice = read_with_payment(id.clone())
            .customize()
            .timeout(std::time::Duration::from_secs(10))
            .send(&self.stripe)
            .await?;
        if invoice.status != Some(InvoiceStatus::Open) {
            ignored("the invoice is no longer open");
            return Ok(None);
        }
        // The org keeps the plan it paid for, so it owes nothing.
        if let Some(sub) = self.current_subscription(org).await?
            && !is_owed(&invoice, &sub)
        {
            ignored("the invoice is for a waiting plan change, or a paid change replaced it");
            return Ok(None);
        }
        Ok(Some(Debt {
            locked,
            invoice_id: id.to_string(),
            invoice,
        }))
    }

    pub(crate) async fn handle_invoice_payment_failed(
        &self,
        invoice: Invoice,
    ) -> Result<(), Error> {
        let Some(Debt {
            mut locked,
            invoice_id,
            invoice,
        }) = self.lock_debtor(invoice, "invoice.payment_failed").await?
        else {
            return Ok(());
        };
        // Stripe sends an event again when our answer was lost or slow.
        let attempt = FailedPayment {
            invoice_id: invoice_id.clone(),
            attempt_count: invoice.attempt_count,
            charge_id: latest_charge(&invoice),
        };
        let reported = &mut locked.org.base.notifications.failed_payment_reported;
        if reported.as_ref() == Some(&attempt) {
            tracing::info!(
                organization_id = %locked.org.id,
                %invoice_id,
                "Payment event ignored, this attempt is already reported"
            );
            return Ok(());
        }
        *reported = Some(attempt);
        let failed = Event::new(
            OrgScope {
                organization_id: locked.org.id,
            },
            BillingOperation::PaymentFailed {
                invoice_id: invoice_id.into(),
                amount_cents: invoice.amount_due,
                plan: locked.org.base.plan,
                attempt_count: invoice.attempt_count as u32,
            },
            AuthenticatedEntity::System,
        );
        self.organization_service
            .commit_changed_billing(locked, vec![failed])
            .await
    }

    pub(crate) async fn handle_invoice_payment_action_required(
        &self,
        invoice: Invoice,
    ) -> Result<(), Error> {
        let Some(Debt {
            locked,
            invoice_id,
            invoice,
        }) = self
            .lock_debtor(invoice, "invoice.payment_action_required")
            .await?
        else {
            return Ok(());
        };
        let action_required = Event::new(
            OrgScope {
                organization_id: locked.org.id,
            },
            BillingOperation::PaymentActionRequired {
                invoice_id: invoice_id.into(),
                hosted_invoice_url: invoice.hosted_invoice_url.clone().into(),
            },
            AuthenticatedEntity::System,
        );
        self.organization_service
            .commit_billing(locked, vec![action_required])
            .await
    }

    /// Find the active / trialing / paused subscription for an org. Used by
    /// pause/resume/extend-trial/cancel — all operate on the org's current
    /// Stripe subscription regardless of state.
    pub(crate) async fn find_current_subscription(
        &self,
        organization: &Organization,
    ) -> Result<Subscription, Error> {
        if organization.base.stripe_customer_id.is_none() {
            return Err(anyhow!("No Stripe customer ID"));
        }
        self.current_subscription(organization)
            .await?
            .ok_or_else(|| anyhow!("No active subscription found"))
    }

    /// As [`Self::find_current_subscription`], but an org without one is
    /// `Ok(None)`, so a failure to ask Stripe is not mistaken for an answer.
    pub(crate) async fn current_subscription(
        &self,
        organization: &Organization,
    ) -> Result<Option<Subscription>, Error> {
        let Some(customer_id) = organization.base.stripe_customer_id.clone() else {
            return Ok(None);
        };

        let subs = ListSubscription::new()
            .customer(CustomerId::from(customer_id))
            .send(&self.stripe)
            .await?;

        // One made by hand in Stripe names no org, and a plan change must not take it over.
        Ok(subs.data.into_iter().find(|s| {
            StripeSubscriptionMetadata::from_stripe(&s.metadata).organization_id
                == Some(organization.id)
                && matches!(
                    s.status,
                    SubscriptionStatus::Active
                        | SubscriptionStatus::Trialing
                        | SubscriptionStatus::Paused
                        | SubscriptionStatus::PastDue
                )
        }))
    }
}

/// An invoice whose payment failed or waits, and the org that owes it.
struct Debt<'a> {
    locked: LockedOrganization<'a>,
    invoice_id: String,
    /// Read with its payments.
    invoice: Invoice,
}

/// A plan change as Stripe took it.
struct ChangeSent {
    /// Still on the old plan while the change waits for its payment.
    subscription: Subscription,
    bills_by_invoice: bool,
    is_trialing: bool,
    /// Where the trial now ends, when the change moved it.
    switch_end: Option<DateTime<Utc>>,
}

/// The SetupIntent behind the in-app payment form. With a
/// `payment_method_configuration` the form offers that configuration's
/// methods; without one Stripe uses the account's default configuration.
fn setup_intent_request(
    customer_id: &CustomerId,
    organization_id: Uuid,
    payment_method_configuration: Option<&str>,
) -> CreateSetupIntent {
    let mut automatic_payment_methods = CreateSetupIntentAutomaticPaymentMethods::new(true);
    automatic_payment_methods.allow_redirects =
        Some(CreateSetupIntentAutomaticPaymentMethodsAllowRedirects::Never);

    let request = CreateSetupIntent::new()
        .customer(customer_id.to_string())
        .automatic_payment_methods(automatic_payment_methods)
        .usage(CreateSetupIntentUsage::OffSession)
        .metadata(StripeOrgMetadata::new(organization_id).to_stripe());

    match payment_method_configuration {
        Some(id) => request.payment_method_configuration(id),
        None => request,
    }
}

/// Whether `target` sits below the org's current plan on its own ladder.
///
/// `PartialOrd for BillingPlanDiscriminants` keeps the self-hosted ladder
/// (Community → Standard → Plus) separate from the cloud one and returns
/// `None` across them, so a cloud switch is never a downgrade here.
/// The trial end after switching plan mid-trial to one with a
/// `target_trial_days`-day trial: the target's full length from the trial
/// start, when that is later than the current end. `None` otherwise, because
/// a switch never shortens a trial.
fn switched_trial_end(
    trial_start: DateTime<Utc>,
    current_end: DateTime<Utc>,
    target_trial_days: u32,
) -> Option<DateTime<Utc>> {
    let target_end = trial_start + chrono::Duration::days(target_trial_days.into());
    (target_end > current_end).then_some(target_end)
}

/// The later end a move to `target` gives `sub`'s running trial. `None` when the trial keeps its
/// end, or there is none.
fn trial_switch_end(sub: &Subscription, target: BillingPlan) -> Option<DateTime<Utc>> {
    match (&sub.status, sub.trial_start, sub.trial_end) {
        (SubscriptionStatus::Trialing, Some(start), Some(end)) => switched_trial_end(
            ts_to_chrono(start),
            ts_to_chrono(end),
            target.current_trial_days(),
        ),
        _ => None,
    }
}

fn is_tier_downgrade(current: Option<BillingPlan>, target: BillingPlan) -> bool {
    current.is_some_and(|current| target.discriminant() < current.discriminant())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::billing::plans::{
        get_community_plan, get_free_plan, get_purchasable_plans, get_self_hosted_plus_plan,
        get_self_hosted_standard_plan,
    };

    #[test]
    fn a_lower_self_hosted_tier_is_a_downgrade() {
        assert!(is_tier_downgrade(
            Some(get_self_hosted_plus_plan()),
            get_self_hosted_standard_plan()
        ));
        assert!(is_tier_downgrade(
            Some(get_self_hosted_standard_plan()),
            get_community_plan()
        ));
    }

    #[test]
    fn upgrades_same_tier_and_other_ladders_are_not() {
        assert!(!is_tier_downgrade(
            Some(get_self_hosted_standard_plan()),
            get_self_hosted_plus_plan()
        ));
        assert!(!is_tier_downgrade(
            Some(get_self_hosted_plus_plan()),
            get_self_hosted_plus_plan()
        ));
        // Cloud and self-hosted are incomparable, so moving between them is a
        // switch rather than a downgrade.
        assert!(!is_tier_downgrade(
            Some(get_self_hosted_plus_plan()),
            get_free_plan()
        ));
        assert!(!is_tier_downgrade(None, get_self_hosted_standard_plan()));
    }

    /// Cloud on day 10 switching to self-hosted runs to day 30; self-hosted
    /// on day 20 switching to cloud keeps its day-30 end.
    #[test]
    fn a_mid_trial_switch_lengthens_the_trial_and_never_shortens_it() {
        let start = DateTime::<Utc>::from_timestamp(1_800_000_000, 0).unwrap();
        let day = |n: i64| start + chrono::Duration::days(n);
        let cloud_days = get_purchasable_plans()
            .into_iter()
            .find(|plan| matches!(plan, BillingPlan::Pro(_)))
            .unwrap()
            .current_trial_days();
        let self_hosted_days = get_self_hosted_standard_plan().current_trial_days();
        let cloud_end = day(cloud_days.into());
        let self_hosted_end = day(self_hosted_days.into());

        assert_eq!(
            switched_trial_end(start, cloud_end, self_hosted_days),
            Some(self_hosted_end)
        );
        assert_eq!(switched_trial_end(start, self_hosted_end, cloud_days), None);
        // A cloud trial extended past the self-hosted length keeps its end.
        assert_eq!(
            switched_trial_end(
                start,
                self_hosted_end + chrono::Duration::days(7),
                self_hosted_days
            ),
            None
        );
    }

    fn setup_intent_form(payment_method_configuration: Option<&str>) -> Vec<(String, String)> {
        let body = setup_intent_request(
            &CustomerId::from("cus_123".to_string()),
            Uuid::nil(),
            payment_method_configuration,
        )
        .build()
        .body
        .unwrap();
        url::form_urlencoded::parse(body.as_bytes())
            .into_owned()
            .collect()
    }

    #[test]
    fn setup_intent_carries_the_configuration_when_one_is_set() {
        let with = setup_intent_form(Some("pmc_123"));
        let without = setup_intent_form(None);

        assert!(with.contains(&("payment_method_configuration".into(), "pmc_123".into())));
        let rest: Vec<_> = with
            .into_iter()
            .filter(|(key, _)| key != "payment_method_configuration")
            .collect();
        assert_eq!(rest, without);
    }
}
