//! Plan choice, trial creation, paid subscriptions, addon pricing, and customer teardown.
use super::*;
use crate::server::billing::service::pending_changes::{is_for_pending_change, is_for_plan_change};
use crate::server::billing::service::webhooks::is_running;
use crate::server::shared::storage::lock::DEFAULT_LOCK_TIMEOUT;
use crate::server::shared::types::api::ValidationError;
use crate::server::users::r#impl::base::User;
use axum::http::StatusCode;
use stripe_billing::Invoice;
use stripe_billing::invoice::{RetrieveInvoice, VoidInvoiceInvoice};
use stripe_shared::PaymentIntentStatus;

impl BillingService {
    /// Put the org on `plan` from the plan picker, in the app, for cloud and license plans
    /// alike. The one routing rule:
    ///
    /// - A subscription mid-trial (a scheduled cancellation included) changes plan in place and
    ///   keeps the trial.
    /// - An org with a trial available ([`Organization::trial_available`]) starts one. A cloud
    ///   trial needs a payment method on file; a license trial does not.
    /// - Otherwise the org needs a way to pay: a card, or invoice billing. Without one this
    ///   refuses, and the picker collects a card in the payment dialog first.
    /// - A live subscription changes plan in place; with none (Free, or lapsed) a new paid
    ///   subscription starts.
    ///
    /// No route creates a second live subscription or hands the buyer to a Stripe-hosted page.
    pub async fn choose_plan(
        &self,
        organization_id: Uuid,
        plan: BillingPlan,
        authentication: AuthenticatedEntity,
    ) -> Result<String, Error> {
        let organization = self.get_organization(organization_id).await?;
        let live = organization.has_live_subscription();

        if live && organization.is_in_trial(crate::server::shared::clock::now()) {
            return self
                .change_plan(organization_id, plan, authentication)
                .await;
        }

        if organization.trial_available() && plan.current_trial_days() > 0 {
            return self
                .create_trial_subscription(organization_id, plan, authentication)
                .await;
        }

        // Asked of Stripe rather than the `has_payment_method` mirror, which lags a card the
        // payment dialog has just saved. A subscription billed by invoice needs no card.
        let can_pay = organization.base.bills_by_invoice
            || self.customer_has_payment_method(organization_id).await?;
        if !can_pay {
            return Err(ValidationError::new("Add a payment method to choose this plan.").into());
        }

        // The org can say past due after Stripe has ended the subscription, and then there is nothing
        // to change.
        if live && self.current_subscription(&organization).await?.is_some() {
            self.change_plan(organization_id, plan, authentication)
                .await
        } else {
            self.create_paid_subscription(organization_id, plan, authentication)
                .await
        }
    }

    /// Fails while Stripe waits for money on the organization's subscription. A card change waits for
    /// its payment, but one paid by bank debit or invoice moves the plan first.
    pub async fn require_paid(&self, organization_id: Uuid) -> Result<(), Error> {
        let organization = self.get_organization(organization_id).await?;
        match self.current_subscription(&organization).await? {
            Some(sub)
                if !matches!(
                    sub.status,
                    SubscriptionStatus::Active | SubscriptionStatus::Trialing
                ) =>
            {
                Err(unfinished_payment(&self.latest_invoice(&sub).await?))
            }
            _ => Ok(()),
        }
    }

    /// Start a trial of `plan` from the plan picker. A plan whose trial needs a payment method
    /// ([`BillingPlan::trial_needs_payment_method`]) refuses without one on file.
    ///
    /// A failure on our side or Stripe's says only that the trial didn't start. The log has the
    /// rest. It carries no error code, because the app shows no message for the trial's code.
    async fn create_trial_subscription(
        &self,
        organization_id: Uuid,
        plan: BillingPlan,
        authentication: AuthenticatedEntity,
    ) -> Result<String, Error> {
        let started = async {
            // Asked of Stripe rather than the `has_payment_method` mirror, which lags a card the
            // payment dialog has just saved.
            if plan.trial_needs_payment_method()
                && !self.customer_has_payment_method(organization_id).await?
            {
                return Err(ValidationError::new(
                    "Add a payment method to start a trial of this plan.",
                )
                .into());
            }
            let subscription = self
                .start_trial(organization_id, plan, authentication.clone(), false)
                .await?;
            // One found in Stripe can be on another plan than the one picked.
            if StripeSubscriptionMetadata::plan_or(&subscription.metadata, plan) != plan {
                return self
                    .change_plan(organization_id, plan, authentication)
                    .await;
            }
            Ok(if subscription.status == SubscriptionStatus::Trialing {
                format!("Your {} trial has started!", plan.name())
            } else {
                format!("You're on the {} plan.", plan.name())
            })
        };
        started.await.map_err(|e: Error| {
            let error = ApiError::from(e);
            if error.status == StatusCode::INTERNAL_SERVER_ERROR && error.error_code.is_none() {
                tracing::error!(
                    organization_id = %organization_id,
                    error = %error.message,
                    "Could not start the trial from the plan picker"
                );
                return ApiError::internal_error(&ApiError::trial_start_failed().message).into();
            }
            error.into()
        })
    }

    /// Start a license buyer's trial before they are handed a license key, so the key passes
    /// its first check-in: the entitlement needs the paid-through date the trial sets. Called
    /// by every route that issues a key, so server setup and the API follow
    /// one rule.
    ///
    /// Does nothing when the org is not on a license plan or already has a subscription
    /// status. An org with no status and no trial available
    /// ([`Organization::trial_available`], the plan picker's rule) must choose a plan
    /// ([`ApiError::subscription_required`]). A Stripe or mirror failure is
    /// [`ApiError::trial_start_failed`], and no key is issued. A repeat is safe: a landed
    /// trial sets the status, and a concurrent first call finds the first one's trial in Stripe.
    pub async fn ensure_license_trial(
        &self,
        organization: &Organization,
        authentication: AuthenticatedEntity,
    ) -> Result<(), ApiError> {
        let plan = organization.base.plan;
        if plan.license_plan().is_none() || organization.base.plan_status.is_some() {
            return Ok(());
        }
        if !organization.trial_available() {
            return Err(ApiError::subscription_required());
        }
        self.start_trial(organization.id, plan, authentication, true)
            .await
            .map(|_| ())
            .map_err(|e| {
                tracing::warn!(
                    organization_id = %organization.id,
                    error = %e,
                    "Could not start the license trial; no key issued"
                );
                ApiError::trial_start_failed()
            })
    }

    /// Starts the org's one trial, or records the subscription Stripe already has for it. Like
    /// [`Self::create_paid_subscription`], it looks and creates under the org's lock, without an
    /// idempotency key.
    ///
    /// A subscription it finds can be on another plan than `plan`. It stays there: a license key
    /// request picks no plan, and the plan picker moves it.
    async fn start_trial(
        &self,
        organization_id: Uuid,
        plan: BillingPlan,
        authentication: AuthenticatedEntity,
        auto_started: bool,
    ) -> Result<Subscription, Error> {
        let customer_id = self
            .get_or_create_customer(organization_id, authentication.clone())
            .await?;

        let base_price = self
            .get_price_from_lookup_key(plan.stripe_base_price_lookup_key())
            .await?
            .ok_or_else(|| anyhow!("Could not find base price for selected plan"))?;

        let subscription = self
            .one_purchase_at_a_time(organization_id, move |billing| async move {
                if let Some(running) = billing
                    .running_paid_plan(organization_id, &customer_id)
                    .await?
                {
                    return Ok(running);
                }
                // One trial per org, and none after a paid subscription. `trial_end_date` is set
                // when a trial starts and never cleared.
                if !billing
                    .get_organization(organization_id)
                    .await?
                    .trial_available()
                {
                    return Err(anyhow!(
                        "Organization {} has no trial available",
                        organization_id
                    ));
                }
                let made = CreateSubscription::new()
                    .customer(customer_id)
                    .items(vec![CreateSubscriptionItems {
                        price: Some(base_price.id.to_string()),
                        quantity: Some(1),
                        ..Default::default()
                    }])
                    .trial_period_days(plan.current_trial_days())
                    .trial_settings(CreateSubscriptionTrialSettings::new(
                        CreateSubscriptionTrialSettingsEndBehavior::new(
                            CreateSubscriptionTrialSettingsEndBehaviorMissingPaymentMethod::Cancel,
                        ),
                    ))
                    .metadata(
                        StripeSubscriptionMetadata::identity(organization_id, plan).to_stripe(),
                    )
                    .send(&billing.stripe)
                    .await?;
                // Published here, so a browser that drops the request doesn't lose it.
                billing
                    .event_bus
                    .publish(Event::new(
                        OrgScope { organization_id },
                        BillingOperation::CheckoutStarted {
                            plan,
                            has_trial: true,
                            auto_started,
                            stripe_id: made.id.to_string(),
                            subscription_status: Some(made.status.clone()),
                        },
                        authentication,
                    ))
                    .await;
                Ok(made)
            })
            .await?;

        self.record_subscription(subscription.clone()).await?;
        Ok(subscription)
    }

    /// Subscribe to a paid plan with the card already on file, no trial and no
    /// Stripe-hosted page. This is what a returning customer gets after the
    /// in-app dialog collects their card, so buying a plan stays in the app for
    /// cloud and self-hosted alike.
    ///
    /// Stripe charges the customer's default payment method for the first
    /// invoice. A declined card, or one that needs 3D Secure, leaves the
    /// subscription incomplete with that invoice open, and this returns an
    /// error. The next attempt voids a declined invoice and buys again. While
    /// the customer can still approve the payment, it buys nothing and names
    /// the page where they finish it. One purchase never leaves two invoices
    /// to pay.
    ///
    /// A repeat is safe. It finds the subscription in Stripe and records it
    /// instead of buying another. Purchases for one org take turns under the
    /// org's lock, so that holds for two that start together. They carry no
    /// idempotency key: Stripe repeats a stored error under one for a day.
    pub async fn create_paid_subscription(
        &self,
        organization_id: Uuid,
        plan: BillingPlan,
        authentication: AuthenticatedEntity,
    ) -> Result<String, Error> {
        let auth_for_event = authentication.clone();

        let customer_id = self
            .get_or_create_customer(organization_id, authentication.clone())
            .await?;

        let base_price = self
            .get_price_from_lookup_key(plan.stripe_base_price_lookup_key())
            .await?
            .ok_or_else(|| anyhow!("Could not find base price for selected plan"))?;

        let purchase = self
            .one_purchase_at_a_time(organization_id, move |billing| async move {
                let earlier = billing.unended_subscriptions(&customer_id).await?;
                if let Some(bought) = earlier
                    .iter()
                    .find(|sub| is_running_paid_plan(sub, organization_id))
                {
                    return Ok(Purchase::Found(bought.clone()));
                }
                for unpaid in earlier
                    .iter()
                    .filter(|sub| is_unpaid_purchase(sub, organization_id))
                {
                    let invoice = billing.latest_invoice(unpaid).await?;
                    if !was_declined(&invoice) {
                        return Err(unfinished_payment(&invoice));
                    }
                    billing.void_unpaid_invoice(invoice).await?;
                }
                let made = CreateSubscription::new()
                    .customer(customer_id.clone())
                    .items(vec![CreateSubscriptionItems {
                        price: Some(base_price.id.to_string()),
                        quantity: Some(1),
                        ..Default::default()
                    }])
                    .metadata(
                        StripeSubscriptionMetadata::identity(organization_id, plan).to_stripe(),
                    )
                    .send(&billing.stripe)
                    .await?;
                Ok(Purchase::Made(made))
            })
            .await?;
        let subscription = match purchase {
            Purchase::Made(subscription) => subscription,
            Purchase::Found(bought) => {
                let bought_plan = StripeSubscriptionMetadata::from_stripe(&bought.metadata).plan;
                self.record_subscription(bought).await?;
                if bought_plan != Some(plan) {
                    return self
                        .change_plan(organization_id, plan, authentication)
                        .await;
                }
                return Ok(format!("You're on the {} plan.", plan.name()));
            }
        };

        self.event_bus
            .publish(Event::new(
                OrgScope { organization_id },
                BillingOperation::CheckoutStarted {
                    plan,
                    has_trial: false,
                    auto_started: false,
                    stripe_id: subscription.id.to_string(),
                    subscription_status: Some(subscription.status.clone()),
                },
                auth_for_event,
            ))
            .await;

        if subscription.status == SubscriptionStatus::Incomplete {
            return Err(unfinished_payment(
                &self.latest_invoice(&subscription).await?,
            ));
        }
        self.record_subscription(subscription).await?;

        Ok(format!("You're on the {} plan.", plan.name()))
    }

    /// Runs `work`, which looks for the org's subscription or customer in Stripe and creates one,
    /// under the org's lock. It stops before others give up waiting for the lock. Stripe may still
    /// finish what it was asked, and an attempt after that finds the result in the list. One that
    /// comes before Stripe has finished creates a second: the subscription webhook then ends the older
    /// trial, and a second customer stays in Stripe unused. `work` must not write the org: that takes
    /// the same lock.
    ///
    /// It runs in its own task, so a browser that drops the request doesn't release the lock while
    /// Stripe is creating something.
    pub(super) async fn one_purchase_at_a_time<T, W>(
        &self,
        organization_id: Uuid,
        work: impl FnOnce(BillingService) -> W + Send + 'static,
    ) -> Result<T, Error>
    where
        T: Send + 'static,
        W: Future<Output = Result<T, Error>> + Send,
    {
        let billing = self.clone();
        tokio::spawn(async move {
            let organizations = billing.organization_service.clone();
            let lock = organizations.lock_organization(organization_id).await?;
            let result = tokio::time::timeout(PURCHASE_TIMEOUT, work(billing))
                .await
                .unwrap_or_else(|_| Err(anyhow!("Stripe took too long to answer")));
            lock.release().await?;
            result
        })
        .await?
    }

    /// The customer's subscriptions that haven't ended, newest first. Stripe names its list
    /// endpoints as the ones to read right after a write, unlike its search.
    pub(super) async fn unended_subscriptions(
        &self,
        customer_id: &CustomerId,
    ) -> Result<Vec<Subscription>, Error> {
        Ok(ListSubscription::new()
            .customer(customer_id.clone())
            .limit(100)
            .send(&self.stripe)
            .await?
            .data)
    }

    /// The subscription that already puts the org on a paid plan, a trial included, if Stripe has one.
    pub(super) async fn running_paid_plan(
        &self,
        organization_id: Uuid,
        customer_id: &CustomerId,
    ) -> Result<Option<Subscription>, Error> {
        let mut all = self.unended_subscriptions(customer_id).await?.into_iter();
        Ok(all.find(|sub| is_running_paid_plan(sub, organization_id)))
    }

    /// Ends the purchases of an org whose first payment waits for the customer, who now pays another
    /// way. Approving one later would pay for the plan twice. Refuses while a payment is going
    /// through.
    pub(super) async fn drop_unpaid_purchases(
        &self,
        organization_id: Uuid,
        customer_id: &CustomerId,
    ) -> Result<(), Error> {
        for unpaid in self
            .unended_subscriptions(customer_id)
            .await?
            .iter()
            .filter(|sub| is_unpaid_purchase(sub, organization_id))
        {
            let invoice = self.latest_invoice(unpaid).await?;
            if !waits_for_customer(&invoice) {
                return Err(unfinished_payment(&invoice));
            }
            self.void_unpaid_invoice(invoice).await?;
        }
        Ok(())
    }

    /// Stripe refuses to void a paid invoice, so a payment that went through since the invoice was
    /// read stops the caller instead of being lost.
    pub(super) async fn void_unpaid_invoice(&self, invoice: Invoice) -> Result<(), Error> {
        if let Some(id) = invoice.id {
            VoidInvoiceInvoice::new(id).send(&self.stripe).await?;
        }
        Ok(())
    }

    /// The newest invoice of a subscription, with its payment.
    pub(super) async fn latest_invoice(
        &self,
        subscription: &Subscription,
    ) -> Result<Invoice, Error> {
        let id = subscription
            .latest_invoice
            .as_ref()
            .and_then(|invoice| invoice.id().clone())
            .ok_or_else(|| anyhow!("Subscription {} has no invoice", subscription.id))?;
        self.invoice_with_payment(id).await
    }

    pub(super) async fn invoice_with_payment(
        &self,
        id: stripe_shared::InvoiceId,
    ) -> Result<Invoice, Error> {
        Ok(read_with_payment(id).send(&self.stripe).await?)
    }

    /// Writes a new subscription onto the org now, through the handler the subscription webhook
    /// runs, so the app unlocks and a license key passes check-in when the purchase returns rather
    /// than when the webhook arrives. The webhook then finds nothing new to announce. A failure is
    /// returned: the caller retries, and finds the same subscription in Stripe.
    async fn record_subscription(&self, subscription: Subscription) -> Result<(), Error> {
        self.handle_subscription_update(
            subscription,
            false,
            crate::server::shared::clock::now().timestamp(),
        )
        .await
        .map_err(|e| anyhow!("Could not record the new subscription: {e}"))
    }

    /// Sends Stripe the org's seat and site counts of now. Takes the org's lock, so none is sent
    /// while a plan change is on its way to Stripe, which would drop the change.
    pub async fn update_addon_prices(&self, organization: Organization) -> Result<(), Error> {
        self.one_purchase_at_a_time(organization.id, move |billing| async move {
            billing.send_addon_counts(organization).await
        })
        .await
    }

    async fn send_addon_counts(&self, organization: Organization) -> Result<(), Error> {
        let (site_count, seat_count) = self.site_and_seat_counts(organization.id).await?;
        tracing::info!(
            organization_id = %organization.id,
            site_count = %site_count,
            seat_count = %seat_count,
            "Updating addon prices"
        );

        if organization.base.plan.is_free() {
            // Free plan has no addons to update.
            return Ok(());
        }
        let customer_id = organization
            .base
            .stripe_customer_id
            .clone()
            .ok_or_else(|| {
                anyhow!(
                    "Organization {} doesn't have a Stripe customer ID",
                    organization.base.name
                )
            })?;

        // Query all subscriptions and filter for Active or Trialing status
        // This ensures trial subscriptions are included when syncing addon quantities
        let org_subscriptions = ListSubscription::new()
            .customer(customer_id)
            .send(&self.stripe)
            .await?;

        let subscription = org_subscriptions
            .data
            .iter()
            .find(|s| {
                // One made by hand in Stripe names no org, and keeps its own items.
                StripeSubscriptionMetadata::from_stripe(&s.metadata).organization_id
                    == Some(organization.id)
                    && matches!(
                        s.status,
                        SubscriptionStatus::Active | SubscriptionStatus::Trialing
                    )
            })
            .ok_or_else(|| anyhow!("No active or trialing subscription found"))?;

        // Stripe drops a plan change that waits for its payment when the items change. The counts
        // follow once it is paid or dropped, see `sync_addons_after_plan_change`.
        if subscription.pending_update.is_some() {
            tracing::info!(
                organization_id = %organization.id,
                subscription_id = %subscription.id,
                "Left the add-on quantities as they are while a plan change waits for its payment"
            );
            return Ok(());
        }

        let plan =
            StripeSubscriptionMetadata::plan_or(&subscription.metadata, organization.base.plan);
        let items_to_update = self
            .addon_items(subscription, plan, site_count, seat_count)
            .await?;

        // Update the subscription if there are changes
        if !items_to_update.is_empty() {
            UpdateSubscription::new(&subscription.id)
                .items(items_to_update)
                .proration_behavior(UpdateSubscriptionProrationBehavior::CreateProrations)
                .send(&self.stripe)
                .await?;

            tracing::info!(
                organization_id = %organization.id,
                subscription_id = %subscription.id,
                "Updated subscription addon quantities"
            );
        }

        Ok(())
    }

    /// Sends Stripe the seat and site counts of now, once `invoice`, for a plan change, is paid or
    /// void. [`Self::update_addon_prices`] sends none while the change waits.
    pub(super) async fn sync_addons_after_plan_change(
        &self,
        invoice: &Invoice,
    ) -> Result<(), Error> {
        if !is_for_plan_change(invoice) {
            return Ok(());
        }
        let Some(organization) = self.get_org_from_invoice(invoice).await? else {
            return Ok(());
        };
        let Some(sub) = self.current_subscription(&organization).await? else {
            return Ok(());
        };
        // An error, so Stripe sends the event again.
        if is_for_pending_change(invoice, &sub) {
            return Err(anyhow!(
                "Stripe has not finished the plan change of subscription {}",
                sub.id
            ));
        }
        if !is_running(&sub.status) {
            return Ok(());
        }
        self.update_addon_prices(organization).await
    }

    /// The subscription items that charge for `plan`'s extra seats and sites, each on one item at
    /// the plan's own price. An item at another of our prices, such as a monthly one on a plan that
    /// is now yearly, moves to that price. Any further item for the same add-on is removed.
    ///
    /// An add-on is left as it is when the customer pays a price we didn't list, and when Stripe
    /// doesn't have the plan's price.
    pub(super) async fn addon_items(
        &self,
        subscription: &Subscription,
        plan: BillingPlan,
        site_count: u64,
        seat_count: u64,
    ) -> Result<Vec<UpdateSubscriptionItems>, Error> {
        let config = plan.config();
        let extra = |count: u64, included: Option<u64>| {
            included.map_or(0, |included| count.saturating_sub(included))
        };
        let addons = [
            (
                SEAT_PRODUCTS,
                ["_seats_"].as_slice(),
                plan.stripe_seat_addon_price_lookup_key(),
                extra(seat_count, config.included_seats),
            ),
            (
                SITE_PRODUCTS,
                &["_sites_", "_networks_"],
                plan.stripe_site_addon_price_lookup_key(),
                extra(site_count, config.included_sites),
            ),
        ];

        let mut items = vec![];
        for (products, key_parts, lookup_key, quantity) in addons {
            let held: Vec<_> = subscription
                .items
                .data
                .iter()
                .filter(|item| products.contains(&item.price.product.id().as_str()))
                .collect();
            let is_ours = |price: &Price| {
                let key = price.lookup_key.as_ref();
                key.is_some_and(|key| key_parts.iter().any(|part| key.contains(part)))
            };
            if !held.iter().all(|item| is_ours(&item.price)) {
                tracing::info!(
                    subscription_id = %subscription.id,
                    ?products,
                    "Left an add-on at a negotiated price as it is"
                );
                continue;
            }
            let price = match lookup_key {
                Some(key) if quantity > 0 => {
                    let Some(price) = self.get_price_from_lookup_key(key.clone()).await? else {
                        tracing::error!(
                            subscription_id = %subscription.id,
                            lookup_key = %key,
                            "Stripe has no price for this add-on, so its quantity was not updated"
                        );
                        continue;
                    };
                    Some(price.id)
                }
                _ => None,
            };

            // One already at the price stays: moving another there would leave two at one price.
            let kept = price.as_ref().and_then(|price| {
                let at_price = held.iter().find(|item| item.price.id == *price);
                at_price.or(held.first()).map(|item| &item.id)
            });
            for item in &held {
                let is_kept = kept == Some(&item.id);
                items.push(UpdateSubscriptionItems {
                    id: Some(item.id.to_string()),
                    price: price.as_ref().filter(|_| is_kept).map(|id| id.to_string()),
                    quantity: is_kept.then_some(quantity),
                    deleted: (!is_kept).then_some(true),
                    ..Default::default()
                });
            }
            if let (Some(price), None) = (&price, kept) {
                items.push(UpdateSubscriptionItems {
                    price: Some(price.to_string()),
                    quantity: Some(quantity),
                    ..Default::default()
                });
            }
        }
        Ok(items)
    }

    /// How many sites and seats the org has.
    pub(crate) async fn site_and_seat_counts(
        &self,
        organization_id: Uuid,
    ) -> Result<(u64, u64), Error> {
        let sites = StorableFilter::<Site>::new_from_org_id(&organization_id);
        let users = StorableFilter::<User>::new_from_org_id(&organization_id);
        Ok((
            self.site_service.get_all(sites).await?.len() as u64,
            self.user_service.get_all(users).await?.len() as u64,
        ))
    }

    /// Get existing customer or create new one. On create or adopt, writes the
    /// customer id onto `organizations.stripe_customer_id` under the org lock
    /// before returning, then publishes `StripeCustomerCreated`. Webhooks that
    /// find the org by customer id can therefore find it as soon as Stripe
    /// sends them.
    ///
    /// The write runs after the customer exists in Stripe and can fail,
    /// leaving a customer the org row doesn't name. Before creating, this
    /// looks in Stripe for a customer carrying the org's id in metadata and
    /// adopts it, which heals the mirror. It looks and creates under the org's
    /// lock, so two requests close together end with one customer. The create
    /// carries no idempotency key: Stripe repeats a stored error under one for
    /// a day.
    pub(crate) async fn get_or_create_customer(
        &self,
        organization_id: Uuid,
        _authentication: AuthenticatedEntity,
    ) -> Result<CustomerId, Error> {
        let organization = self.get_organization(organization_id).await?;
        if let Some(customer_id) = organization.base.stripe_customer_id {
            return Ok(CustomerId::from(customer_id));
        }

        let (customer_id, to_record) = self
            .one_purchase_at_a_time(organization_id, move |billing| async move {
                // A request that held the lock before this one may have written it.
                let organization = billing.get_organization(organization_id).await?;
                if let Some(customer_id) = organization.base.stripe_customer_id {
                    return Ok((CustomerId::from(customer_id), None));
                }

                let organization_owners = billing
                    .user_service
                    .get_organization_owners(&organization_id)
                    .await?;
                let first_owner = organization_owners.first().ok_or_else(|| {
                    anyhow!("Organization {} doesn't have an owner.", organization_id)
                })?;
                let email = first_owner.base.email.to_string();

                let found = billing.find_org_customer(organization_id, &email).await?;
                let adopted = found.is_some();
                let customer_id = match found {
                    Some(customer_id) => customer_id,
                    // Every route creates the same customer: the org's name, its first owner's
                    // email, and the org id. The address and tax ID come from the form that
                    // collects them, the card dialog or invoice billing.
                    None => {
                        CreateCustomer::new()
                            .metadata(StripeOrgMetadata::new(organization_id).to_stripe())
                            .name(organization.base.name)
                            .email(email)
                            .send(&billing.stripe)
                            .await?
                            .id
                    }
                };
                let to_record = BillingOperation::StripeCustomerCreated {
                    customer_id: customer_id.to_string().into(),
                    adopted,
                };
                Ok((customer_id, Some(to_record)))
            })
            .await?;

        // After the lock is released: this takes it again.
        if let Some(operation) = to_record {
            self.organization_service
                .apply_billing(
                    organization_id,
                    vec![Event::new(
                        OrgScope { organization_id },
                        operation,
                        AuthenticatedEntity::System,
                    )],
                )
                .await?;
        }

        Ok(customer_id)
    }

    /// The oldest live Stripe customer whose metadata names this org, if any.
    /// Stripe leaves deleted customers out. More than one hit means
    /// duplicates were created before this lookup existed; the oldest is the
    /// one any earlier subscription most likely hangs off.
    ///
    /// Search finds a customer by the org's id, but lags writes by up to a minute (longer during
    /// incidents). The list shows a new customer at once, by `email`, the address it was created
    /// with.
    async fn find_org_customer(
        &self,
        organization_id: Uuid,
        email: &str,
    ) -> Result<Option<CustomerId>, Error> {
        let search = SearchCustomer::new(StripeOrgMetadata::search_query(organization_id));
        let list = ListCustomer::new().email(email).limit(100);
        let (searched, listed) =
            tokio::try_join!(search.send(&self.stripe), list.send(&self.stripe))?;

        let mut matching: Vec<_> = searched
            .data
            .into_iter()
            .chain(listed.data)
            .filter(|c| {
                c.metadata
                    .as_ref()
                    .map(StripeOrgMetadata::from_stripe)
                    .and_then(|m| m.organization_id)
                    == Some(organization_id)
            })
            .collect();
        matching.sort_by(|a, b| (a.created, a.id.as_str()).cmp(&(b.created, b.id.as_str())));
        matching.dedup_by(|a, b| a.id == b.id);

        if matching.len() > 1 {
            tracing::warn!(
                organization_id = %organization_id,
                customer_ids = ?matching.iter().map(|c| c.id.to_string()).collect::<Vec<_>>(),
                "Multiple Stripe customers carry this org's id; adopting the oldest"
            );
        }

        Ok(matching.into_iter().next().map(|c| c.id))
    }

    /// Permanently delete the Stripe customer. Stripe auto-cancels active
    /// subscriptions and retains invoices/charges as a deleted-customer
    /// tombstone for accounting.
    pub async fn delete_stripe_customer(&self, customer_id: &str) -> Result<(), Error> {
        DeleteCustomer::new(CustomerId::from(customer_id.to_owned()))
            .send(&self.stripe)
            .await?;
        Ok(())
    }
}

/// How long a purchase holds the org's lock. Shorter than [`DEFAULT_LOCK_TIMEOUT`], which a webhook
/// for the same org waits.
const PURCHASE_TIMEOUT: std::time::Duration =
    DEFAULT_LOCK_TIMEOUT.saturating_sub(std::time::Duration::from_secs(5));

pub(super) enum Purchase {
    /// The org had bought a plan already.
    Found(Subscription),
    Made(Subscription),
}

/// Whether Stripe is collecting on a paid plan here. A Free org can hold an old $0 subscription.
pub(super) fn is_running_paid_plan(sub: &Subscription, organization_id: Uuid) -> bool {
    let identity = StripeSubscriptionMetadata::from_stripe(&sub.metadata);
    matches!(
        sub.status,
        SubscriptionStatus::Active | SubscriptionStatus::Trialing
    ) && identity.organization_id == Some(organization_id)
        && identity.plan.is_some_and(|plan| !plan.is_free())
}

/// Whether `sub` is a purchase of this org whose first payment is still open.
fn is_unpaid_purchase(sub: &Subscription, organization_id: Uuid) -> bool {
    sub.status == SubscriptionStatus::Incomplete
        && StripeSubscriptionMetadata::from_stripe(&sub.metadata).organization_id
            == Some(organization_id)
}

/// Whether the invoice's payment failed and nothing about it is left to finish. A payment that is
/// processing or waits for the customer's bank isn't declined, and neither is one Stripe didn't
/// report on.
fn was_declined(invoice: &Invoice) -> bool {
    every_payment_is(
        invoice,
        &[
            PaymentIntentStatus::RequiresPaymentMethod,
            PaymentIntentStatus::Canceled,
        ],
    )
}

/// The request for an invoice with its payments.
pub(super) fn read_with_payment(id: stripe_shared::InvoiceId) -> RetrieveInvoice {
    RetrieveInvoice::new(id).expand(vec!["payments.data.payment.payment_intent".to_string()])
}

/// The charge of the newest attempt to pay an invoice read by [`read_with_payment`]. `None` when the payment failed before Stripe charged
/// anything.
pub(super) fn latest_charge(invoice: &Invoice) -> Option<String> {
    let payments = &invoice.payments.as_ref()?.data;
    let payment = payments.iter().find(|payment| payment.is_default)?;
    let intent = payment.payment.payment_intent.as_ref()?.as_object()?;
    Some(intent.latest_charge.as_ref()?.id().to_string())
}

/// Whether nothing happens to the invoice's payment until the customer acts: it was declined, or
/// their bank asks them to approve it.
fn waits_for_customer(invoice: &Invoice) -> bool {
    every_payment_is(
        invoice,
        &[
            PaymentIntentStatus::RequiresPaymentMethod,
            PaymentIntentStatus::Canceled,
            PaymentIntentStatus::RequiresAction,
            PaymentIntentStatus::RequiresConfirmation,
        ],
    )
}

fn every_payment_is(invoice: &Invoice, statuses: &[PaymentIntentStatus]) -> bool {
    let payments = invoice.payments.as_ref().map_or(&[][..], |list| &list.data);
    !payments.is_empty()
        && payments.iter().all(|payment| {
            payment
                .payment
                .payment_intent
                .as_ref()
                .and_then(|intent| intent.as_object())
                .is_some_and(|intent| statuses.contains(&intent.status))
        })
}

/// What to tell a customer whose payment for a plan is still open.
pub(super) fn unfinished_payment(invoice: &Invoice) -> Error {
    if was_declined(invoice) {
        return ApiError::card_declined().into();
    }
    open_payment(invoice)
}

/// Whether `invoice` is paid already, or will be without the customer: a bank debit takes days.
pub(super) fn payment_is_on_its_way(invoice: &Invoice) -> bool {
    every_payment_is(
        invoice,
        &[
            PaymentIntentStatus::Processing,
            PaymentIntentStatus::Succeeded,
        ],
    )
}

/// Where a customer pays `invoice`, or that its payment is on the way.
pub(super) fn open_payment(invoice: &Invoice) -> Error {
    if payment_is_on_its_way(invoice) {
        return ApiError::payment_processing().into();
    }
    match &invoice.hosted_invoice_url {
        Some(url) => ApiError::payment_unfinished(url.clone()).into(),
        None => anyhow!("The unpaid invoice has no payment page"),
    }
}
