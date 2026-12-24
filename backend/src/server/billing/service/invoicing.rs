//! Paying for a self-hosted license by invoice: billing details, sent
//! invoices, quotes, and the purchase order number printed on them.
use super::checkout::{Purchase, is_running_paid_plan};
use super::pending_changes::is_owed;
use super::*;
use crate::server::billing::types::api::{
    CardBillingDetails, InvoiceBillingAddress, InvoiceBillingDetails, InvoiceBillingMode,
    InvoiceBillingStatus, InvoiceBillingTaxId, InvoiceSummary, PendingQuote,
};
use crate::server::billing::types::base::{InvoiceCollection, PO_NUMBER_FIELD};
use crate::server::metrics::dependency::{Dependency, observe_http};
use crate::server::shared::types::api::ValidationError;
use stripe_billing::invoice::{
    FinalizeInvoiceInvoice, ListInvoice, MarkUncollectibleInvoice, RetrieveInvoice,
    VoidInvoiceInvoice,
};
use stripe_billing::quote::{
    AcceptQuote, CancelQuote, CreateQuote, CreateQuoteInvoiceSettings, CreateQuoteLineItems,
    CreateQuoteSubscriptionData, FinalizeQuoteQuote, ListQuote,
};
use stripe_billing::subscription::{
    CreateSubscriptionProrationBehavior, UpdateSubscriptionTrialSettings,
    UpdateSubscriptionTrialSettingsEndBehavior,
    UpdateSubscriptionTrialSettingsEndBehaviorMissingPaymentMethod,
};
use stripe_billing::tax_id::{CreateCustomerTaxId, CreateCustomerTaxIdType, ListCustomerTaxId};
use stripe_billing::{Quote, QuoteCollectionMethod, QuoteStatus};
use stripe_core::customer::{
    CustomFieldParams, OptionalFieldsCustomerAddress, RetrieveCustomer, RetrieveCustomerReturned,
};
use stripe_shared::{InvoiceStatus, SubscriptionCollectionMethod};

/// Days a buyer has to pay a sent invoice.
pub const INVOICE_DAYS_UNTIL_DUE: u32 = 30;

/// Days a quote stays open for the buyer's procurement to raise a PO.
const QUOTE_VALID_DAYS: i64 = 30;

/// Stripe serves rendered quote PDFs from this host, not the API host.
const STRIPE_FILES_BASE: &str = "https://files.stripe.com/v1";

impl BillingService {
    /// Record the billing entity on the Stripe customer and switch the org to
    /// paying by invoice: either issue the first invoice now or open a quote.
    ///
    /// With a live subscription (a trial, or a card subscription) the plan is
    /// the org's current one. Without one, `plan` names what to invoice for.
    pub async fn set_up_invoice_billing(
        &self,
        organization_id: Uuid,
        details: InvoiceBillingDetails,
        mode: InvoiceBillingMode,
        plan: Option<BillingPlan>,
        authentication: AuthenticatedEntity,
    ) -> Result<String, Error> {
        let organization = self.get_organization(organization_id).await?;
        self.require_good_credit(&organization).await?;
        let current = self.current_subscription(&organization).await?;

        let plan = plan_to_invoice(
            current.is_some(),
            Some(organization.base.plan),
            plan,
            &self.get_plans(),
        )?;

        let customer_id = self
            .get_or_create_customer(organization_id, authentication.clone())
            .await?;
        self.apply_invoice_billing_details(&customer_id, &details)
            .await?;

        let base_price = self
            .get_price_from_lookup_key(plan.stripe_base_price_lookup_key())
            .await?
            .ok_or_else(|| anyhow!("Could not find base price for selected plan"))?;

        match mode {
            InvoiceBillingMode::Quote => {
                self.create_quote(organization_id, &customer_id, plan, &base_price)
                    .await?;
                Ok("Quote created. Download it from the Billing tab.".to_string())
            }
            InvoiceBillingMode::SendInvoice => {
                let requested = plan;
                let running = match current {
                    Some(sub) => Purchase::Found(sub),
                    None => {
                        self.one_purchase_at_a_time(organization_id, move |billing| async move {
                            // Bought since the read above, by card or by a request like this one.
                            if let Some(bought) = billing
                                .unended_subscriptions(&customer_id)
                                .await?
                                .into_iter()
                                .find(|sub| is_running_paid_plan(sub, organization_id))
                            {
                                return Ok(Purchase::Found(bought));
                            }
                            billing
                                .drop_unpaid_purchases(organization_id, &customer_id)
                                .await?;
                            let made = CreateSubscription::new()
                                .customer(customer_id)
                                .items(vec![CreateSubscriptionItems {
                                    price: Some(base_price.id.to_string()),
                                    quantity: Some(1),
                                    ..Default::default()
                                }])
                                .collection_method(SubscriptionCollectionMethod::SendInvoice)
                                .days_until_due(INVOICE_DAYS_UNTIL_DUE)
                                .metadata(
                                    StripeSubscriptionMetadata::identity(
                                        organization_id,
                                        requested,
                                    )
                                    .to_stripe(),
                                )
                                .send(&billing.stripe)
                                .await?;
                            Ok(Purchase::Made(made))
                        })
                        .await?
                    }
                };
                let subscription = match running {
                    Purchase::Made(sub) => sub,
                    Purchase::Found(sub) => {
                        let mut update = UpdateSubscription::new(&sub.id)
                            .collection_method(SubscriptionCollectionMethod::SendInvoice)
                            .days_until_due(INVOICE_DAYS_UNTIL_DUE);
                        // A trial ends now so the buyer's finance team has an
                        // invoice to pay; the key stays valid throughout.
                        if sub.status == SubscriptionStatus::Trialing {
                            update = update
                                .trial_end(UpdateSubscriptionTrialEnd::Now)
                                .trial_settings(UpdateSubscriptionTrialSettings::new(
                                    UpdateSubscriptionTrialSettingsEndBehavior::new(
                                        UpdateSubscriptionTrialSettingsEndBehaviorMissingPaymentMethod::CreateInvoice,
                                    ),
                                ));
                        }
                        update.send(&self.stripe).await?
                    }
                };
                let plan = StripeSubscriptionMetadata::from_stripe(&subscription.metadata)
                    .plan
                    .unwrap_or(plan);

                self.finalize_latest_invoice(subscription.id.as_str())
                    .await?;

                // An org with no live subscription has none on its row until
                // something says otherwise, and only `CheckoutCompleted`
                // implies Active: `InvoiceIssued` cannot, because it fires on
                // renewals too. The subscription webhook publishes the same
                // event, but waiting for it leaves a lapsed org looking at a
                // locked app with its invoice already sent, and leaves an org
                // that never subscribed with no status, so a license key
                // requested before the webhook lands starts a trial whose
                // own update cancels this subscription as a duplicate. So say
                // it here as well. Publishing after finalizing means an
                // invoice that could not be issued never grants anything, and
                // applying it writes only on a difference, so the webhook
                // arriving later changes nothing.
                if !organization.has_live_subscription() {
                    self.organization_service
                        .apply_billing(
                            organization_id,
                            vec![Event::new(
                                OrgScope { organization_id },
                                BillingOperation::CheckoutCompleted {
                                    plan,
                                    included_sites: plan.config().included_sites,
                                    included_seats: plan.config().included_seats,
                                    mrr_amount_cents: mrr_from_subscription(&subscription),
                                    is_trialing: false,
                                    next_renewal_at: next_renewal_from_subscription(&subscription),
                                },
                                authentication,
                            )],
                        )
                        .await?;
                }

                Ok(
                    "Invoice sent. You can keep using your license key while it is paid."
                        .to_string(),
                )
            }
        }
    }

    /// Put an organization that settled a written-off invoice back on its plan,
    /// with the service it is still owed running to `term_end`.
    ///
    /// Stripe cannot revive a cancelled subscription, so this creates one
    /// anchored at `term_end`. `proration_behavior: none` leaves the stub
    /// period between now and then free and raises no invoice for it, so the
    /// customer is billed once, at `term_end`, for the year after that. They
    /// keep the payment terms they just proved good.
    ///
    /// The create carries `idempotency_key`, so a retried webhook whose first
    /// attempt created the subscription gets that one back instead of a second.
    pub(crate) async fn resume_license_subscription(
        &self,
        organization: &Organization,
        plan: BillingPlan,
        term_end: DateTime<Utc>,
        idempotency_key: IdempotencyKey,
    ) -> Result<stripe_billing::Subscription, Error> {
        let customer_id = organization
            .base
            .stripe_customer_id
            .clone()
            .map(CustomerId::from)
            .ok_or_else(|| anyhow!("Organization has no billing account"))?;

        let base_price = self
            .get_price_from_lookup_key(plan.stripe_base_price_lookup_key())
            .await?
            .ok_or_else(|| anyhow!("Could not find base price for {}", plan.name()))?;

        Ok(CreateSubscription::new()
            .customer(customer_id)
            .items(vec![CreateSubscriptionItems {
                price: Some(base_price.id.to_string()),
                quantity: Some(1),
                ..Default::default()
            }])
            .collection_method(SubscriptionCollectionMethod::SendInvoice)
            .days_until_due(INVOICE_DAYS_UNTIL_DUE)
            .billing_cycle_anchor(term_end.timestamp())
            .proration_behavior(CreateSubscriptionProrationBehavior::None)
            .metadata(StripeSubscriptionMetadata::identity(organization.id, plan).to_stripe())
            .customize()
            .request_strategy(RequestStrategy::Idempotent(idempotency_key))
            .send(&self.stripe)
            .await?)
    }

    /// Invoice billing state for the Billing tab: collection method, PO
    /// number, the unpaid invoice, and an open quote.
    pub async fn invoice_billing_status(
        &self,
        organization_id: Uuid,
    ) -> Result<InvoiceBillingStatus, Error> {
        let organization = self.get_organization(organization_id).await?;
        if organization.base.plan.license_plan().is_none() {
            return Err(refused(SELF_HOSTED_ONLY));
        }
        let Some(customer_id) = organization
            .base
            .stripe_customer_id
            .clone()
            .map(CustomerId::from)
        else {
            return Ok(InvoiceBillingStatus {
                bills_by_invoice: false,
                po_number: None,
                open_invoice: None,
                written_off_invoice: None,
                pending_quote: None,
            });
        };

        let bills_by_invoice = organization.base.bills_by_invoice;

        let owed = self.owed_license_invoices(&organization).await?;
        let open_invoice = owed.first().map(InvoiceSummary::from);

        let written_off_invoice =
            license_invoices(&self.stripe, &customer_id, InvoiceStatus::Uncollectible)
                .await?
                .first()
                .map(InvoiceSummary::from);

        let pending_quote = self
            .open_quote(&customer_id)
            .await?
            .map(|quote| PendingQuote {
                number: quote.number.clone(),
                amount_total_cents: quote.amount_total,
                currency: quote
                    .currency
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "usd".to_string()),
                expires_at: DateTime::<Utc>::from_timestamp(quote.expires_at, 0)
                    .unwrap_or_else(crate::server::shared::clock::now),
            });

        Ok(InvoiceBillingStatus {
            bills_by_invoice,
            po_number: self.po_number(&customer_id).await?,
            open_invoice,
            written_off_invoice,
            pending_quote,
        })
    }

    /// Whether the org on a license plan has a quote out that it hasn't accepted, so it is
    /// arranging payment by invoice and the card prompts stand down. False for an org on any other
    /// plan, or with no Stripe customer, which can't have one.
    pub async fn has_open_quote(&self, organization: &Organization) -> Result<bool, Error> {
        if organization.base.plan.license_plan().is_none() {
            return Ok(false);
        }
        let Some(customer_id) = organization
            .base
            .stripe_customer_id
            .clone()
            .map(CustomerId::from)
        else {
            return Ok(false);
        };
        Ok(self.open_quote(&customer_id).await?.is_some())
    }

    /// Start of the earliest license period an open (unpaid) invoice bills
    /// for, or `None` when every license invoice is paid. Air-gapped keys are
    /// capped here, since nothing can take one back once minted.
    pub async fn license_unpaid_from(
        &self,
        organization_id: Uuid,
    ) -> Result<Option<DateTime<Utc>>, Error> {
        let organization = self.get_organization(organization_id).await?;
        Ok(self
            .owed_license_invoices(&organization)
            .await?
            .iter()
            .filter_map(|invoice| BillingInvoice::from(invoice).license_unpaid_from())
            .min())
    }

    /// The open license invoices the org owes, see [`is_owed`].
    async fn owed_license_invoices(
        &self,
        organization: &Organization,
    ) -> Result<Vec<stripe_billing::Invoice>, Error> {
        let Some(customer_id) = organization.base.stripe_customer_id.clone() else {
            return Ok(vec![]);
        };
        let mut open =
            license_invoices(&self.stripe, &customer_id.into(), InvoiceStatus::Open).await?;
        if !open.is_empty()
            && let Some(sub) = self.current_subscription(organization).await?
        {
            open.retain(|invoice| is_owed(invoice, &sub));
        }
        Ok(open)
    }

    /// ONE-SHOT (remove next release, with the call in `bin/server.rs`): fill
    /// `license_unpaid_from` for invoice-billed license orgs whose sent
    /// invoice was already open when the column was added. The billing
    /// mirror sets it only on `InvoiceIssued`, so without this those orgs'
    /// air-gapped expiry warning and plan-change lock would read the
    /// provisional date until their next invoice. Reads the same open
    /// invoices the mint does, and writes only an empty column, so running it
    /// at every boot this release is harmless. One org's Stripe failure is
    /// logged and skipped.
    pub async fn fill_license_unpaid_from(&self) -> Result<usize, Error> {
        let organizations = self
            .organization_service
            .get_all(StorableFilter::<Organization>::new())
            .await?;
        let mut filled = 0;
        for organization in organizations.into_iter().filter(|organization| {
            organization.base.bills_by_invoice
                && organization.base.license_unpaid_from.is_none()
                && organization.base.plan.license_plan().is_some()
        }) {
            let Some(customer_id) = organization
                .base
                .stripe_customer_id
                .clone()
                .map(CustomerId::from)
            else {
                continue;
            };
            let unpaid_from =
                match license_invoices(&self.stripe, &customer_id, InvoiceStatus::Open).await {
                    // The mirror records sent invoices only; match it.
                    Ok(invoices) => invoices
                        .iter()
                        .map(BillingInvoice::from)
                        .filter(|invoice| invoice.provisional_paid_through().is_some())
                        .filter_map(|invoice| invoice.license_unpaid_from())
                        .min(),
                    Err(error) => {
                        tracing::warn!(
                            organization_id = %organization.id,
                            error = %error,
                            "Could not read open invoices to fill license_unpaid_from"
                        );
                        continue;
                    }
                };
            if let Some(unpaid_from) = unpaid_from
                && self
                    .organization_service
                    .fill_license_unpaid_from(organization.id, unpaid_from)
                    .await?
            {
                filled += 1;
            }
        }
        Ok(filled)
    }

    /// Accept the open quote: Stripe creates the invoiced subscription from
    /// it, and the subscription webhook retires any trial subscription.
    pub async fn accept_quote(&self, organization_id: Uuid) -> Result<String, Error> {
        // A quote raised before the default would otherwise be a way back to
        // payment terms without settling what is owed.
        let organization = self.get_organization(organization_id).await?;
        self.require_good_credit(&organization).await?;
        let customer_id = self.customer_id(organization_id).await?;
        let quote = self
            .open_quote(&customer_id)
            .await?
            .ok_or_else(|| refused("There is no open quote to accept"))?;

        // A quote names the plan it was priced for, which a plan change since can have left
        // behind. Accepting it is a plan change too, so it follows the same rules.
        let quote_plan = quote
            .subscription_data
            .metadata
            .as_ref()
            .and_then(|metadata| StripeSubscriptionMetadata::from_stripe(metadata).plan);
        if let Some(reason) = quote_acceptance_refusal(&organization, quote_plan) {
            return Err(refused(reason));
        }

        // The PO number the customer already carries is what the invoice
        // prints; `update_po_number` is the single writer, so accepting does
        // not offer a second place to set it.
        let quote_id = quote.id.clone();
        let accepted = self
            .one_purchase_at_a_time(organization_id, move |billing| async move {
                billing
                    .drop_unpaid_purchases(organization_id, &customer_id)
                    .await?;
                AcceptQuote::new(quote_id)
                    .send(&billing.stripe)
                    .await
                    .map_err(|e| anyhow!("Stripe rejected the quote acceptance: {e}"))
            })
            .await?;

        // Stripe creates the subscription and leaves its first invoice in
        // draft for an hour. The buyer asked for an invoice, so send it now.
        // The `invoice.created` webhook catches anything raised after this
        // returns, so a slow subscription creation loses nothing.
        if let Some(subscription) = accepted.subscription.as_ref() {
            self.finalize_latest_invoice(subscription.id().as_str())
                .await?;
        }

        tracing::info!(
            organization_id = %organization_id,
            quote_id = %quote.id,
            "Quote accepted"
        );
        Ok("Quote accepted. Your invoice is on its way.".to_string())
    }

    pub async fn cancel_quote(&self, organization_id: Uuid) -> Result<(), Error> {
        let customer_id = self.customer_id(organization_id).await?;
        let quote = self
            .open_quote(&customer_id)
            .await?
            .ok_or_else(|| refused("There is no open quote to cancel"))?;
        CancelQuote::new(quote.id).send(&self.stripe).await?;
        Ok(())
    }

    /// Bring the open quote along with a plan change. A quote names the plan it was priced for,
    /// and accepting one for a plan the org has left is refused, so the change reissues it for
    /// `plan` from the billing details already on the customer, or withdraws it when `plan` is a
    /// cloud plan, which is not invoiced. Says what it did, for the change's message.
    pub(crate) async fn carry_quote_to_plan(
        &self,
        organization: &Organization,
        plan: BillingPlan,
        base_price: &Price,
    ) -> Result<Option<String>, Error> {
        let Some(customer_id) = organization
            .base
            .stripe_customer_id
            .clone()
            .map(CustomerId::from)
        else {
            return Ok(None);
        };
        let Some(quote) = self.open_quote(&customer_id).await? else {
            return Ok(None);
        };
        if plan.license_plan().is_none() {
            CancelQuote::new(quote.id).send(&self.stripe).await?;
            return Ok(Some("Your quote is withdrawn.".to_string()));
        }
        // `create_quote` cancels the open one before it issues the new one.
        self.create_quote(organization.id, &customer_id, plan, base_price)
            .await?;
        Ok(Some(format!(
            "Your quote is reissued for {}. Download it from the Billing tab.",
            plan.name()
        )))
    }

    /// The open quote rendered as a PDF. Stripe serves it from its files host
    /// behind the secret key, so the browser downloads it through us.
    pub async fn quote_pdf(&self, organization_id: Uuid) -> Result<(String, Vec<u8>), Error> {
        let customer_id = self.customer_id(organization_id).await?;
        let quote = self
            .open_quote(&customer_id)
            .await?
            .ok_or_else(|| refused("There is no open quote to download"))?;

        self.stripe.acquire().await?;
        let request = self
            .files_http
            .get(format!("{STRIPE_FILES_BASE}/quotes/{}/pdf", quote.id))
            .bearer_auth(&self.stripe_secret)
            .send();
        let response = observe_http(Dependency::Stripe, request)
            .await?
            .error_for_status()?;
        let bytes = response.bytes().await?.to_vec();

        let filename = format!(
            "scanopy-quote-{}.pdf",
            quote.number.as_deref().unwrap_or(quote.id.as_str())
        );
        Ok((filename, bytes))
    }

    /// Replace the PO number printed on this org's future invoices.
    pub async fn update_po_number(
        &self,
        organization_id: Uuid,
        po_number: Option<String>,
    ) -> Result<(), Error> {
        let organization = self.get_organization(organization_id).await?;
        if organization.base.plan.license_plan().is_none() {
            return Err(refused(SELF_HOSTED_ONLY));
        }
        let customer_id = self.customer_id(organization_id).await?;
        self.set_po_number(&customer_id, po_number).await
    }

    /// Webhook: a sent invoice was finalized. Licenses the org's servers until
    /// the invoice's due date plus grace.
    pub(crate) async fn handle_invoice_finalized(
        &self,
        invoice: stripe_billing::Invoice,
    ) -> Result<(), Error> {
        let snapshot = BillingInvoice::from(&invoice);
        if snapshot.collection != InvoiceCollection::SendInvoice
            || snapshot.provisional_paid_through().is_none()
        {
            return Ok(());
        }
        let Some(organization) = self.get_org_from_invoice(&invoice).await? else {
            tracing::debug!("No org found for invoice.finalized — ignoring");
            return Ok(());
        };

        self.organization_service
            .apply_billing(
                organization.id,
                vec![Event::new(
                    OrgScope {
                        organization_id: organization.id,
                    },
                    BillingOperation::InvoiceIssued { invoice: snapshot },
                    AuthenticatedEntity::System,
                )],
            )
            .await?;
        Ok(())
    }

    /// Webhook: a draft invoice exists. A sent invoice for a self-hosted
    /// licence is finalized at once rather than waiting out Stripe's hour-long
    /// draft window, since finalizing is what emails it to the buyer.
    ///
    /// This is the general rule behind the eager calls at the paths that
    /// create subscriptions: it also covers renewals, and quote acceptance,
    /// where Stripe creates the subscription itself.
    pub(crate) async fn handle_invoice_created(
        &self,
        invoice: stripe_billing::Invoice,
    ) -> Result<(), Error> {
        let is_draft = invoice.status == Some(InvoiceStatus::Draft);
        if !should_finalize_now(is_draft, &BillingInvoice::from(&invoice)) {
            return Ok(());
        }
        let Some(id) = invoice.id.clone() else {
            return Ok(());
        };
        self.finalize_invoice(id).await
    }

    /// Webhook: Stripe could not finalize a draft invoice.
    ///
    /// Finalizing is what issues and emails a sent invoice, so a failure here
    /// is silent in every direction: no invoice reaches the buyer, no licence
    /// period is granted, and the app has already said the invoice went. A
    /// rejected tax ID is the usual cause, which is why the details are worth
    /// naming to the owner rather than only logging.
    pub(crate) async fn handle_invoice_finalization_failed(
        &self,
        invoice: stripe_billing::Invoice,
    ) -> Result<(), Error> {
        let snapshot = BillingInvoice::from(&invoice);
        if !is_sent_licence_invoice(&snapshot) {
            return Ok(());
        }
        let reason = invoice
            .last_finalization_error
            .as_ref()
            .and_then(|error| error.message.clone())
            .unwrap_or_else(|| "Stripe gave no reason".to_string());

        let Some(organization) = self.get_org_from_invoice(&invoice).await? else {
            tracing::error!(
                invoice_id = %snapshot.stripe_invoice_id,
                reason = %reason,
                "A licence invoice could not be finalized, and no org matches it"
            );
            return Ok(());
        };

        self.event_bus
            .publish(Event::new(
                OrgScope {
                    organization_id: organization.id,
                },
                BillingOperation::InvoiceFinalizationFailed {
                    invoice: snapshot,
                    reason: reason.into(),
                },
                AuthenticatedEntity::System,
            ))
            .await;
        Ok(())
    }

    /// Move an organization to past due for an unpaid sent invoice, once.
    ///
    /// Called when the subscription goes `past_due`, which Stripe does by
    /// itself at the due date on `send_invoice` collection. No charge is
    /// attempted on such an invoice, so `invoice.payment_failed` never fires
    /// for one and this is the only notice that a licence buyer stopped
    /// paying.
    pub(crate) async fn report_invoice_overdue(
        &self,
        organization_id: Uuid,
        invoice: BillingInvoice,
    ) -> Result<(), Error> {
        let Some(locked) = self
            .organization_service
            .lock_for_update(organization_id)
            .await?
        else {
            return Ok(());
        };
        let organization = &locked.org;

        // Going past due is a transition, not a repeatable fact, and how often
        // the subscription update arrives is Stripe's to decide: deliveries
        // are retried, and later updates carry the same status. Without this
        // guard each one sends the customer another overdue email. Read under
        // the org lock, so two deliveries together report it once.
        if organization.base.plan_status == Some(PlanStatus::PastDue) {
            return Ok(());
        }

        // Past due is a lesser state than lapsed: it keeps the app writable,
        // and the scheduler and daemon work handout keep serving. An org that
        // lapsed still holding an open invoice would be let back in by this,
        // since nothing voids its invoices when the subscription ends.
        if organization.is_lapsed() {
            tracing::debug!(
                organization_id = %organization.id,
                "Org has lapsed; leaving it there rather than moving it to past due"
            );
            return Ok(());
        }
        let event = Event::new(
            OrgScope { organization_id },
            BillingOperation::InvoiceOverdue { invoice },
            AuthenticatedEntity::System,
        );
        self.organization_service
            .commit_billing(locked, vec![event])
            .await
    }

    /// The organization's oldest unpaid licence invoice, for the paths that
    /// start from a subscription rather than an invoice.
    pub(crate) async fn open_license_invoice(
        &self,
        organization: &Organization,
    ) -> Result<Option<BillingInvoice>, Error> {
        let Some(customer_id) = organization
            .base
            .stripe_customer_id
            .clone()
            .map(CustomerId::from)
        else {
            return Ok(None);
        };
        Ok(
            license_invoices(&self.stripe, &customer_id, InvoiceStatus::Open)
                .await?
                .iter()
                .map(BillingInvoice::from)
                .find(|invoice| invoice.provisional_paid_through().is_some()),
        )
    }

    /// Webhook: a sent invoice was voided or marked uncollectible, so it will
    /// never be paid.
    pub(crate) async fn handle_invoice_voided(
        &self,
        invoice: stripe_billing::Invoice,
    ) -> Result<(), Error> {
        self.sync_addons_after_plan_change(&invoice).await?;
        let snapshot = BillingInvoice::from(&invoice);
        if snapshot.provisional_paid_through().is_none() {
            return Ok(());
        }
        let Some(organization) = self.get_org_from_invoice(&invoice).await? else {
            tracing::debug!("No org found for voided invoice — ignoring");
            return Ok(());
        };

        self.organization_service
            .apply_billing(
                organization.id,
                vec![Event::new(
                    OrgScope {
                        organization_id: organization.id,
                    },
                    BillingOperation::InvoiceVoided { invoice: snapshot },
                    AuthenticatedEntity::System,
                )],
            )
            .await?;
        Ok(())
    }

    /// Void every open invoice carrying a self-hosted license line, and report
    /// whether there was one. Called before a plan change on an invoice-billed
    /// subscription: an unpaid invoice for the old plan would otherwise stand
    /// beside the new one, and neither would match the buyer's purchase order.
    /// The `invoice.voided` webhook gives back the license period each granted.
    pub(crate) async fn void_open_license_invoices(
        &self,
        organization: &Organization,
    ) -> Result<bool, Error> {
        let Some(customer_id) = organization
            .base
            .stripe_customer_id
            .clone()
            .map(CustomerId::from)
        else {
            return Ok(false);
        };

        let mut voided = false;
        for invoice in license_invoices(&self.stripe, &customer_id, InvoiceStatus::Open).await? {
            let Some(id) = invoice.id.clone() else {
                continue;
            };
            VoidInvoiceInvoice::new(id.clone())
                .send(&self.stripe)
                .await?;
            voided = true;
            tracing::info!(
                organization_id = %organization.id,
                invoice_id = %id,
                "Voided the unpaid invoice for the plan being replaced"
            );
        }
        Ok(voided)
    }

    /// The license invoice this customer defaulted on, if any.
    ///
    /// A written-off invoice is the record that they took payment terms and
    /// did not pay, so it is what refuses them those terms again. Settling it
    /// in Stripe, by marking it paid or voiding it, clears the refusal.
    pub(crate) async fn written_off_license_invoice(
        &self,
        organization: &Organization,
    ) -> Result<Option<BillingInvoice>, Error> {
        let Some(customer_id) = organization
            .base
            .stripe_customer_id
            .clone()
            .map(CustomerId::from)
        else {
            return Ok(None);
        };
        Ok(
            license_invoices(&self.stripe, &customer_id, InvoiceStatus::Uncollectible)
                .await?
                .iter()
                .map(BillingInvoice::from)
                .next(),
        )
    }

    /// Refuse payment terms to a customer carrying a written-off invoice.
    /// They can still buy, on a card.
    async fn require_good_credit(&self, organization: &Organization) -> Result<(), Error> {
        match self.written_off_license_invoice(organization).await? {
            Some(invoice) => {
                tracing::info!(
                    organization_id = %organization.id,
                    invoice_id = %invoice.stripe_invoice_id,
                    "Refused invoice billing: this customer defaulted on an earlier invoice"
                );
                Err(refused(INVOICE_TERMS_REFUSED))
            }
            None => Ok(()),
        }
    }

    async fn create_quote(
        &self,
        organization_id: Uuid,
        customer_id: &CustomerId,
        plan: BillingPlan,
        base_price: &Price,
    ) -> Result<Quote, Error> {
        // One open quote at a time: a new request replaces the old one.
        if let Some(existing) = self.open_quote(customer_id).await? {
            CancelQuote::new(existing.id).send(&self.stripe).await?;
        }

        let mut line_item = CreateQuoteLineItems::new();
        line_item.price = Some(base_price.id.to_string());
        line_item.quantity = Some(1);

        let mut invoice_settings = CreateQuoteInvoiceSettings::new();
        invoice_settings.days_until_due = Some(INVOICE_DAYS_UNTIL_DUE);

        let mut subscription_data = CreateQuoteSubscriptionData::new();
        subscription_data.metadata =
            Some(StripeSubscriptionMetadata::identity(organization_id, plan).to_stripe());

        let draft = CreateQuote::new()
            .customer(customer_id.to_string())
            .collection_method(QuoteCollectionMethod::SendInvoice)
            .invoice_settings(invoice_settings)
            .line_items(vec![line_item])
            .subscription_data(subscription_data)
            .expires_at(
                (crate::server::shared::clock::now() + chrono::Duration::days(QUOTE_VALID_DAYS))
                    .timestamp(),
            )
            .send(&self.stripe)
            .await
            .map_err(|e| anyhow!("Stripe rejected the quote: {e}"))?;

        let quote = FinalizeQuoteQuote::new(draft.id)
            .send(&self.stripe)
            .await
            .map_err(|e| anyhow!("Stripe could not finalize the quote: {e}"))?;

        tracing::info!(
            organization_id = %organization_id,
            quote_id = %quote.id,
            plan = %plan.name(),
            "Quote created"
        );
        Ok(quote)
    }

    pub(crate) async fn open_quote(
        &self,
        customer_id: &CustomerId,
    ) -> Result<Option<Quote>, Error> {
        Ok(ListQuote::new()
            .customer(customer_id.to_string())
            .status(QuoteStatus::Open)
            .limit(1)
            .send(&self.stripe)
            .await?
            .data
            .into_iter()
            .next())
    }

    /// Finalize the subscription's draft invoice now instead of after
    /// Stripe's hour-long draft window, so the buyer receives it immediately.
    /// Finalizing a sent invoice with auto-advance on emails it.
    pub(crate) async fn finalize_latest_invoice(&self, subscription_id: &str) -> Result<(), Error> {
        let drafts = ListInvoice::new()
            .subscription(subscription_id.to_string())
            .status(InvoiceStatus::Draft)
            .send(&self.stripe)
            .await?;
        for id in drafts.data.into_iter().filter_map(|invoice| invoice.id) {
            self.finalize_invoice(id).await?;
        }
        Ok(())
    }

    /// Finalize one invoice, treating "already finalized" as done.
    ///
    /// Two paths race to finalize the same draft: the eager call at each site
    /// that creates a subscription, and the `invoice.created` webhook. Either
    /// order sends the invoice exactly once, so the loser's
    /// [`ApiErrorsCode::InvoiceNotEditable`] reports the work already
    /// happened. Left unhandled it surfaced as a 500 on quote acceptance and
    /// made Stripe redeliver `invoice.created` forever.
    async fn finalize_invoice(&self, id: stripe_shared::InvoiceId) -> Result<(), Error> {
        let Err(finalize_error) = FinalizeInvoiceInvoice::new(id.clone())
            .auto_advance(true)
            .send(&self.stripe)
            .await
        else {
            return Ok(());
        };

        // Ask the invoice what state it reached rather than reading the
        // failure: Stripe leaves `code` unset on the re-finalize rejection, so
        // only its English message identifies it and that is copy, not API.
        // A draft that is no longer a draft was finalized by whoever won, and
        // this also covers Stripe auto-advancing it out from under us.
        match RetrieveInvoice::new(id.clone()).send(&self.stripe).await {
            // Already finalized: the invoice is out, and `invoice_issued` reports it.
            Ok(invoice) if invoice.status != Some(InvoiceStatus::Draft) => Ok(()),
            Ok(_) => Err(finalize_error.into()),
            Err(retrieve_error) => Err(anyhow!(
                "Invoice {id} could not be finalized ({finalize_error}) \
                 or read back ({retrieve_error})"
            )),
        }
    }

    async fn apply_invoice_billing_details(
        &self,
        customer_id: &CustomerId,
        details: &InvoiceBillingDetails,
    ) -> Result<(), Error> {
        let mut invoice_settings = UpdateCustomerInvoiceSettings::new();
        invoice_settings.custom_fields = Some(
            self.custom_fields_with_po(customer_id, details.po_number.clone())
                .await?,
        );

        UpdateCustomer::new(customer_id.clone())
            .name(details.entity_name.clone())
            .email(details.billing_email.clone())
            .address(customer_address(&details.address))
            .invoice_settings(invoice_settings)
            .send(&self.stripe)
            .await?;

        self.add_customer_tax_id(customer_id, details.tax_id.as_ref())
            .await
    }

    /// Save the card form's billing details before the card is entered, so Stripe refuses an
    /// invalid tax ID while the buyer is still on that step. Stripe can't validate a tax ID
    /// without saving it.
    pub async fn save_card_billing_details(
        &self,
        organization_id: Uuid,
        details: CardBillingDetails,
        authentication: AuthenticatedEntity,
    ) -> Result<(), Error> {
        let customer_id = self
            .get_or_create_customer(organization_id, authentication)
            .await?;
        self.apply_card_billing_details(&customer_id, &details)
            .await
    }

    /// Record the name, address and tax ID collected beside a card on the Stripe customer.
    pub(crate) async fn apply_card_billing_details(
        &self,
        customer_id: &CustomerId,
        details: &CardBillingDetails,
    ) -> Result<(), Error> {
        UpdateCustomer::new(customer_id.clone())
            .name(details.name.clone())
            .address(customer_address(&details.address))
            .send(&self.stripe)
            .await?;
        self.add_customer_tax_id(customer_id, details.tax_id.as_ref())
            .await
    }

    /// Add `tax_id` to the customer unless it already holds that number.
    async fn add_customer_tax_id(
        &self,
        customer_id: &CustomerId,
        tax_id: Option<&InvoiceBillingTaxId>,
    ) -> Result<(), Error> {
        if let Some(tax_id) = tax_id {
            let existing = ListCustomerTaxId::new(customer_id.clone())
                .send(&self.stripe)
                .await?;
            if !existing.data.iter().any(|t| t.value == tax_id.value) {
                let type_: CreateCustomerTaxIdType =
                    tax_id.tax_id_type.parse().unwrap_or_else(|e| match e {});
                CreateCustomerTaxId::new(customer_id.clone(), type_, tax_id.value.clone())
                    .send(&self.stripe)
                    .await
                    .map_err(|e| match e {
                        // The Tax ID Element checks only the format; Stripe also checks the
                        // number itself, such as a VAT number's check digits.
                        stripe::StripeError::Stripe(errors, _)
                            if errors.code == Some(stripe_shared::ApiErrorsCode::TaxIdInvalid) =>
                        {
                            refused(format!(
                                "Tax ID {} isn't valid. Check the number and try again.",
                                tax_id.value
                            ))
                        }
                        other => other.into(),
                    })?;
            }
        }
        Ok(())
    }

    async fn set_po_number(
        &self,
        customer_id: &CustomerId,
        po_number: Option<String>,
    ) -> Result<(), Error> {
        let mut invoice_settings = UpdateCustomerInvoiceSettings::new();
        invoice_settings.custom_fields =
            Some(self.custom_fields_with_po(customer_id, po_number).await?);
        UpdateCustomer::new(customer_id.clone())
            .invoice_settings(invoice_settings)
            .send(&self.stripe)
            .await?;
        Ok(())
    }

    /// The customer's invoice custom fields with the PO field replaced (or
    /// removed when `po_number` is empty). Other fields are kept.
    async fn custom_fields_with_po(
        &self,
        customer_id: &CustomerId,
        po_number: Option<String>,
    ) -> Result<Vec<CustomFieldParams>, Error> {
        let mut fields: Vec<CustomFieldParams> = self
            .customer_custom_fields(customer_id)
            .await?
            .into_iter()
            .filter(|field| field.name != PO_NUMBER_FIELD)
            .map(|field| CustomFieldParams::new(field.name, field.value))
            .collect();
        if let Some(po) = po_number.map(|po| po.trim().to_string())
            && !po.is_empty()
        {
            fields.push(CustomFieldParams::new(PO_NUMBER_FIELD, po));
        }
        Ok(fields)
    }

    async fn po_number(&self, customer_id: &CustomerId) -> Result<Option<String>, Error> {
        Ok(self
            .customer_custom_fields(customer_id)
            .await?
            .into_iter()
            .find(|field| field.name == PO_NUMBER_FIELD)
            .map(|field| field.value))
    }

    /// The customer, or `None` once Stripe has deleted it.
    pub(super) async fn customer(
        &self,
        customer_id: &CustomerId,
    ) -> Result<Option<stripe_shared::Customer>, Error> {
        match RetrieveCustomer::new(customer_id.clone())
            .send(&self.stripe)
            .await?
        {
            RetrieveCustomerReturned::Customer(customer) => Ok(Some(customer)),
            RetrieveCustomerReturned::DeletedCustomer(_) => Ok(None),
        }
    }

    async fn customer_custom_fields(
        &self,
        customer_id: &CustomerId,
    ) -> Result<Vec<stripe_shared::InvoiceSettingCustomField>, Error> {
        Ok(self
            .customer(customer_id)
            .await?
            .and_then(|customer| customer.invoice_settings)
            .and_then(|settings| settings.custom_fields)
            .unwrap_or_default())
    }

    async fn customer_id(&self, organization_id: Uuid) -> Result<CustomerId, Error> {
        self.get_organization(organization_id)
            .await?
            .base
            .stripe_customer_id
            .map(CustomerId::from)
            .ok_or_else(|| refused("Organization has no billing account"))
    }
}

const SELF_HOSTED_ONLY: &str = "Invoice billing is available on self-hosted plans only";

/// The customer's invoices in `status` that carry a self-hosted license line,
/// newest first.
///
/// A free function rather than a method because the subscription-deleted
/// webhook writes off what it finds here from a spawned task that holds the
/// Stripe client but no service.
pub(crate) async fn license_invoices(
    stripe: &RateLimitedStripe,
    customer_id: &CustomerId,
    status: InvoiceStatus,
) -> Result<Vec<stripe_billing::Invoice>, Error> {
    Ok(ListInvoice::new()
        .customer(customer_id.to_string())
        .status(status)
        .send(stripe)
        .await?
        .data
        .into_iter()
        .filter(|invoice| {
            BillingInvoice::from(invoice)
                .license_unpaid_from()
                .is_some()
        })
        .collect())
}

/// Write off the license invoices a customer never paid, at the moment their
/// subscription ends. Reports how many.
///
/// Two things follow from the write-off. Stripe's
/// `invoice.marked_uncollectible` webhook takes back the license period each
/// invoice granted, which is right: a sent invoice licenses the buyer before
/// they pay, and they did not. And the written-off invoice stays on the
/// customer as the record that they took payment terms and defaulted, which is
/// what [`BillingService::written_off_license_invoice`] reads.
///
/// `as_of` is Stripe's own timestamp for the cancellation. Due dates live in
/// the customer's billing clock, which under a test clock is not the server's,
/// so comparing against `crate::server::shared::clock::now()` reads a different calendar.
pub(crate) async fn write_off_unpaid_license_invoices(
    stripe: &RateLimitedStripe,
    customer_id: &CustomerId,
    as_of: DateTime<Utc>,
) -> Result<usize, Error> {
    let open: Vec<BillingInvoice> = license_invoices(stripe, customer_id, InvoiceStatus::Open)
        .await?
        .iter()
        .map(BillingInvoice::from)
        .collect();

    let defaulted = defaulted_license_invoices(&open, as_of);
    for id in &defaulted {
        MarkUncollectibleInvoice::new(id.clone())
            .send(stripe)
            .await?;
    }
    Ok(defaulted.len())
}

const INVOICE_TERMS_REFUSED: &str = "Payment terms are not available while an earlier invoice is unpaid. \
     Settle it, or pay by card, or contact support.";

/// When the term resumes for a customer who settles an invoice we had written
/// off, or `None` when they used it all and there is nothing left to resume.
///
/// A licence term owes a year of working product, and the key dies at the
/// write-off, so the days between the write-off and the original term end are
/// what the customer is still owed. Paying moves that remainder to start now.
///
/// Settle the day it was written off and this lands on the original term end.
/// Settle a year later and it lands a year later, still carrying the same
/// remainder: the only thing a late payer keeps is the ~60 days that ran
/// between the invoice being issued and the key dying. Resuming on the
/// original end date instead would give the prompt payer less service than the
/// late one, for the same money.
///
/// Every timestamp comes from the invoice Stripe just told us was paid.
pub(super) fn resumed_term_end(
    original_term_end: DateTime<Utc>,
    written_off_at: DateTime<Utc>,
    paid_at: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let remaining = original_term_end - written_off_at;
    (remaining > chrono::TimeDelta::zero()).then(|| paid_at + remaining)
}

/// The ids of the license invoices this customer defaulted on, out of the ones
/// still open at `as_of`.
///
/// Merely open is not evidence of a default: a plan change leaves two invoices
/// open for a moment, and a renewal is issued before the previous period ends.
/// Only a due date that has passed says the customer stopped paying.
fn defaulted_license_invoices(open: &[BillingInvoice], as_of: DateTime<Utc>) -> Vec<String> {
    open.iter()
        .filter(|invoice| invoice.due_date.is_some_and(|due| due < as_of))
        .map(|invoice| invoice.stripe_invoice_id.0.clone())
        .collect()
}

/// Whether this invoice is one we sent a self-hosted licence buyer, rather
/// than one Stripe collects automatically or a cloud invoice. The licence
/// emails speak about keys and servers, so a cloud customer must never
/// receive one.
fn is_sent_licence_invoice(invoice: &BillingInvoice) -> bool {
    invoice.collection == InvoiceCollection::SendInvoice && invoice.license_unpaid_from().is_some()
}

/// Whether a freshly created invoice should be finalized straight away: a
/// draft, sent to the customer rather than charged, for a self-hosted licence.
/// Anything else is left to Stripe, including invoices already finalized by
/// the path that created them.
fn should_finalize_now(is_draft: bool, invoice: &BillingInvoice) -> bool {
    is_draft
        && invoice.collection == InvoiceCollection::SendInvoice
        && invoice.license_unpaid_from().is_some()
}

/// Which plan an invoice covers.
///
/// A live subscription settles it: the org's own plan is what it pays for.
/// Without one the request names the plan, and when it doesn't — a reload
/// mid-flow loses it, since it travels in transient UI state — the org's own
/// licensed plan stands in rather than dead-ending the buyer.
fn plan_to_invoice(
    has_live_subscription: bool,
    org_plan: Option<BillingPlan>,
    requested: Option<BillingPlan>,
    purchasable: &[BillingPlan],
) -> Result<BillingPlan, Error> {
    let plan = match (has_live_subscription, requested) {
        (true, _) => org_plan.ok_or_else(|| anyhow!("Organization has no plan"))?,
        (false, Some(requested)) if purchasable.contains(&requested) => requested,
        (false, Some(_)) => return Err(refused("That plan cannot be invoiced")),
        (false, None) => org_plan
            .filter(|plan| plan.license_plan().is_some())
            .ok_or_else(|| refused("Choose a plan to invoice for"))?,
    };
    if plan.license_plan().is_none() {
        return Err(refused(SELF_HOSTED_ONLY));
    }
    Ok(plan)
}

/// Why the org can't accept a quote for `quote_plan` now, or `None` when it can. A quote for
/// the org's own plan, or one that names no plan, is always accepted. A quote for another plan is
/// refused while an air-gapped key holds the org to its plan, and while the org has a live
/// subscription, since accepting it would replace that plan with one the buyer moved away from.
fn quote_acceptance_refusal(
    organization: &Organization,
    quote_plan: Option<BillingPlan>,
) -> Option<String> {
    let quote_plan = quote_plan?;
    let current = organization.base.plan;
    if quote_plan.name() == current.name() {
        return None;
    }
    if let Some(until) = organization.air_gapped_plan_change_blocked_until(quote_plan) {
        return Some(format!(
            "This quote is for {}, and your air-gapped key covers {} until {}. Request a new \
             quote for {}.",
            quote_plan.name(),
            current.name(),
            until.format("%B %-d, %Y"),
            current.name()
        ));
    }
    organization.has_live_subscription().then(|| {
        format!(
            "This quote is for {}, and you're on {}. Request a new quote for {}.",
            quote_plan.name(),
            current.name(),
            current.name()
        )
    })
}

/// A request the buyer can correct, returned as 400 rather than 500.
fn refused(message: impl Into<String>) -> Error {
    ValidationError::new(message).into()
}

/// The Stripe customer address for a billing address from the Address Element.
fn customer_address(address: &InvoiceBillingAddress) -> OptionalFieldsCustomerAddress {
    let mut customer = OptionalFieldsCustomerAddress::new();
    customer.line1 = Some(address.line1.clone());
    customer.line2 = address.line2.clone();
    customer.city = Some(address.city.clone());
    customer.state = address.state.clone();
    customer.postal_code = Some(address.postal_code.clone());
    customer.country = Some(address.country.clone());
    customer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::billing::plans::{
        get_enterprise_plan, get_free_plan, get_self_hosted_plus_plan,
        get_self_hosted_standard_plan,
    };

    use crate::server::billing::types::base::BillingReason;

    fn licensed_invoice(collection: InvoiceCollection, licensed: bool) -> BillingInvoice {
        let now = crate::server::shared::clock::now();
        BillingInvoice {
            paid_at: None,
            paid_outside_stripe: false,
            stripe_invoice_id: "in_test".to_string().into(),
            amount_paid_cents: 0,
            currency: "usd".to_string().into(),
            created_at: now,
            period_start: now,
            period_end: now,
            billing_reason: BillingReason::SubscriptionCycle,
            line_items: vec![
                crate::server::billing::types::base::BillingInvoiceLineItem {
                    description: None.into(),
                    amount_cents: 400_000,
                    period_start: now,
                    period_end: now + chrono::Duration::days(365),
                    product: Some(if licensed {
                        get_self_hosted_standard_plan().stripe_product_id()
                    } else {
                        get_enterprise_plan().stripe_product_id()
                    })
                    .into(),
                },
            ],
            invoice_pdf: None.into(),
            hosted_invoice_url: None.into(),
            collection,
            due_date: Some(now + chrono::Duration::days(30)),
            po_number: None.into(),
            amount_due_cents: 400_000,
            total_cents: 400_000,
        }
    }

    /// Finalizing is what emails a sent invoice, and a draft otherwise sits in
    /// Stripe's auto-advance window for an hour.
    #[test]
    fn only_a_draft_sent_licence_invoice_is_finalized_on_creation() {
        let sent = licensed_invoice(InvoiceCollection::SendInvoice, true);
        assert!(should_finalize_now(true, &sent));
        // Already finalized by the path that created it.
        assert!(!should_finalize_now(false, &sent));
        // Charged automatically: Stripe collects it, nothing to send.
        assert!(!should_finalize_now(
            true,
            &licensed_invoice(InvoiceCollection::ChargeAutomatically, true)
        ));
        // A cloud invoice is none of our business here.
        assert!(!should_finalize_now(
            true,
            &licensed_invoice(InvoiceCollection::SendInvoice, false)
        ));
    }

    /// A failed finalize tells the owner their licence invoice never went out.
    /// Sending that to a cloud customer, or about an invoice Stripe charges
    /// automatically, would describe a licence they do not have.
    #[test]
    fn only_a_sent_licence_invoice_reports_a_failed_finalize() {
        assert!(is_sent_licence_invoice(&licensed_invoice(
            InvoiceCollection::SendInvoice,
            true
        )));
        assert!(!is_sent_licence_invoice(&licensed_invoice(
            InvoiceCollection::ChargeAutomatically,
            true
        )));
        assert!(!is_sent_licence_invoice(&licensed_invoice(
            InvoiceCollection::SendInvoice,
            false
        )));
    }

    /// Which invoices a cancellation writes off. Getting this wrong either
    /// forgives a debt the customer still owes, or writes off an invoice that
    /// was never late and refuses that customer payment terms afterwards.
    #[test]
    fn only_a_past_due_invoice_is_written_off() {
        // Stands for Stripe's own timestamp for the cancellation, which is
        // what the caller passes: every timestamp here is one Stripe reported.
        let cancelled_at = crate::server::shared::clock::now();
        let with = |id: &str, due: Option<DateTime<Utc>>| BillingInvoice {
            paid_at: None,
            paid_outside_stripe: false,
            stripe_invoice_id: id.to_string().into(),
            due_date: due,
            ..licensed_invoice(InvoiceCollection::SendInvoice, true)
        };

        let overdue = with("in_old", Some(cancelled_at - chrono::Duration::days(1)));
        let upcoming = with("in_next", Some(cancelled_at + chrono::Duration::days(30)));

        assert_eq!(
            defaulted_license_invoices(&[overdue.clone(), upcoming.clone()], cancelled_at),
            vec!["in_old".to_string()]
        );
        // Cancelling with nothing yet due owes nothing: a customer who leaves
        // mid-term keeps a collectible invoice, not a written-off one.
        assert!(defaulted_license_invoices(&[upcoming], cancelled_at).is_empty());
        // An invoice Stripe collects automatically carries no due date.
        assert!(defaulted_license_invoices(&[with("in_card", None)], cancelled_at).is_empty());
        assert!(defaulted_license_invoices(&[], cancelled_at).is_empty());

        // Both timestamps come from Stripe. Comparing a Stripe due date
        // against our own clock is what broke the guard this replaced: under a
        // test clock Stripe's dates run months ahead, so an invoice long
        // overdue in Stripe's frame looked not yet due in ours.
        let stripe_frame = cancelled_at + chrono::Duration::days(60);
        assert_eq!(
            defaulted_license_invoices(
                &[with(
                    "in_old",
                    Some(stripe_frame - chrono::Duration::days(1))
                )],
                stripe_frame
            ),
            vec!["in_old".to_string()]
        );
    }

    /// How much service a customer gets for settling an invoice we wrote off.
    /// A year is a year of working product, so the days the key was dead are
    /// still owed whenever they pay.
    #[test]
    fn settling_moves_the_unused_term_to_the_payment_date() {
        let term_start = crate::server::shared::clock::now();
        let term_end = term_start + chrono::Duration::days(365);
        // The licence runs 30 days to the due date plus 30 days of grace, and
        // Stripe cancels at the same point, so the key dies around day 60.
        let written_off = term_start + chrono::Duration::days(60);

        // Settling the day it was written off resumes the original term: the
        // remaining 305 days start now, and now is where they left off.
        assert_eq!(
            resumed_term_end(term_end, written_off, written_off),
            Some(term_end)
        );

        // Settling a year later still carries those 305 days, so the late
        // payer gets the same service, just later. Anchoring to the original
        // end instead would give them nothing while the prompt payer above
        // gets ten months.
        let a_year_late = written_off + chrono::Duration::days(365);
        assert_eq!(
            resumed_term_end(term_end, written_off, a_year_late),
            Some(a_year_late + chrono::Duration::days(305))
        );

        // A customer whose key outlived the term used all of it. Their payment
        // settles the debt and buys nothing forward.
        assert_eq!(
            resumed_term_end(term_end, term_end, crate::server::shared::clock::now()),
            None
        );
        assert_eq!(
            resumed_term_end(
                term_end,
                term_end + chrono::Duration::days(1),
                crate::server::shared::clock::now()
            ),
            None
        );
    }

    fn purchasable() -> Vec<BillingPlan> {
        crate::server::billing::plans::get_purchasable_plans()
    }

    #[test]
    fn a_live_subscription_invoices_the_orgs_own_plan() {
        let plan = plan_to_invoice(
            true,
            Some(get_self_hosted_standard_plan()),
            Some(get_self_hosted_plus_plan()),
            &purchasable(),
        )
        .unwrap();
        assert_eq!(plan, get_self_hosted_standard_plan());
    }

    #[test]
    fn without_a_subscription_the_request_names_the_plan() {
        let plan = plan_to_invoice(
            false,
            None,
            Some(get_self_hosted_plus_plan()),
            &purchasable(),
        )
        .unwrap();
        assert_eq!(plan, get_self_hosted_plus_plan());
    }

    /// The plan travels in transient UI state, so a reload mid-flow arrives
    /// without one. An org already on a licensed plan is not asked again.
    #[test]
    fn a_request_with_no_plan_falls_back_to_the_orgs_licensed_plan() {
        let plan = plan_to_invoice(
            false,
            Some(get_self_hosted_standard_plan()),
            None,
            &purchasable(),
        )
        .unwrap();
        assert_eq!(plan, get_self_hosted_standard_plan());

        assert!(plan_to_invoice(false, Some(get_free_plan()), None, &purchasable()).is_err());
        assert!(plan_to_invoice(false, None, None, &purchasable()).is_err());
    }

    #[test]
    fn plans_that_cannot_be_invoiced_are_refused() {
        // Cloud and Enterprise both reach here only by direct API call.
        assert!(plan_to_invoice(false, None, Some(get_enterprise_plan()), &purchasable()).is_err());
        assert!(plan_to_invoice(true, Some(get_free_plan()), None, &purchasable()).is_err());
    }

    /// A Standard quote raised before the org moved to Plus for an air-gapped key would move it
    /// back to Standard under a Plus key, skipping the lock. A quote for the org's own plan, or one
    /// on a lapsed org with no key holding it, is accepted.
    #[test]
    fn a_quote_for_another_plan_is_refused_while_a_plan_or_key_holds_the_org() {
        let now = crate::server::shared::clock::now();
        let mut org = Organization::default();
        org.base.plan = get_self_hosted_plus_plan();
        org.base.plan_status = Some(PlanStatus::Trialing);
        org.base.license_key_type = Some(LicenseKeyType::Offline);
        org.base.license_paid_through = Some(now + chrono::Duration::days(20));

        let standard = Some(get_self_hosted_standard_plan());
        let refusal = quote_acceptance_refusal(&org, standard).unwrap();
        assert!(refusal.contains("air-gapped"), "{refusal}");
        assert_eq!(
            quote_acceptance_refusal(&org, Some(get_self_hosted_plus_plan())),
            None
        );
        assert_eq!(quote_acceptance_refusal(&org, None), None);

        // An online key holds nothing, but the live trial is on Plus.
        org.base.license_key_type = Some(LicenseKeyType::Online);
        assert!(quote_acceptance_refusal(&org, standard).is_some());

        // Lapsed, with no key current: the quote is how it comes back, on any plan.
        org.base.plan_status = Some(PlanStatus::Cancelled);
        assert_eq!(quote_acceptance_refusal(&org, standard), None);
    }
}
