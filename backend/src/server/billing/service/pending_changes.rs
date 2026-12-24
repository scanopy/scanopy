//! Plan changes that wait for their payment, and the overdue renewals they replace.
use super::checkout::{open_payment, payment_is_on_its_way};
use super::*;
use std::collections::HashMap;
use stripe_billing::Invoice;
use stripe_billing::invoice::{ListInvoice, RetrieveInvoice};
use stripe_shared::{InvoiceBillingReason, InvoiceStatus, PaymentMethodType};

impl BillingService {
    /// The open invoices of `sub` that the customer owes.
    pub(super) async fn owed_invoices(&self, sub: &Subscription) -> Result<Vec<Invoice>, Error> {
        let mut open = ListInvoice::new()
            .subscription(sub.id.to_string())
            .status(InvoiceStatus::Open)
            .send(&self.stripe)
            .await?
            .data;
        open.retain(|invoice| is_owed(invoice, sub));
        Ok(open)
    }

    /// Whether Stripe charges `sub` by US bank debit: with the subscription's own payment method,
    /// or else the customer's default.
    pub(super) async fn pays_by_bank_debit(&self, sub: &Subscription) -> Result<bool, Error> {
        let sub = RetrieveSubscription::new(sub.id.clone())
            .expand(vec![
                "default_payment_method".to_string(),
                "customer.invoice_settings.default_payment_method".to_string(),
            ])
            .send(&self.stripe)
            .await?;
        let customers = sub.customer.as_object().and_then(|customer| {
            let settings = customer.invoice_settings.as_ref()?;
            settings.default_payment_method.as_ref()
        });
        Ok(sub
            .default_payment_method
            .as_ref()
            .or(customers)
            .and_then(|method| method.as_object())
            .is_some_and(|method| method.type_ == PaymentMethodType::UsBankAccount))
    }

    /// The unpaid renewals of `sub`, which a plan change replaces. One whose payment is on its way
    /// is not overdue.
    ///
    /// An unpaid invoice from an earlier plan change refuses the next one instead. The customer has
    /// that plan already, and the next change would credit its unused time as if it were paid.
    pub(super) async fn overdue_renewals(&self, sub: &Subscription) -> Result<Vec<Invoice>, Error> {
        let mut renewals = vec![];
        for invoice in self.owed_invoices(sub).await? {
            let Some(id) = invoice.id else {
                continue;
            };
            let invoice = self.invoice_with_payment(id).await?;
            if payment_is_on_its_way(&invoice) {
                continue;
            }
            match invoice.billing_reason {
                Some(InvoiceBillingReason::SubscriptionUpdate) => {
                    return Err(open_payment(&invoice));
                }
                Some(InvoiceBillingReason::SubscriptionCycle) => renewals.push(invoice),
                _ => {}
            }
        }
        Ok(renewals)
    }

    /// Whether nothing was paid for the current term of `sub`, which is billed by invoice, so that
    /// a plan change starts a fresh term. An open invoice for that term is voided, which leaves
    /// the buyer's finance team one invoice at the new price. The `invoice.voided` webhook gives
    /// back the license period it granted.
    ///
    /// The answer comes from the newest invoice alone, so a retry gets it again after a failed
    /// change has voided that invoice. A change that worked bills a newer one.
    ///
    /// An open invoice for the difference after an earlier change refuses the next one, as in
    /// [`Self::overdue_renewals`]: voiding it would drop its credit for the term that was paid.
    /// Once such an invoice is voided or written off, no change settles that credit, so a person
    /// does.
    pub(super) async fn drop_unpaid_term(
        &self,
        organization: &Organization,
        sub: &Subscription,
    ) -> Result<bool, Error> {
        // Stripe keeps a new invoice as a draft for an hour, and voids no draft.
        self.finalize_latest_invoice(sub.id.as_str()).await?;
        let invoice = self.latest_invoice(sub).await?;
        let is_whole_term = !credits_old_plan(&invoice, sub);
        match invoice.status {
            Some(InvoiceStatus::Open) => {
                if !is_whole_term || payment_is_on_its_way(&invoice) {
                    return Err(open_payment(&invoice));
                }
                tracing::info!(
                    organization_id = %organization.id,
                    invoice_id = ?invoice.id,
                    "Voiding the unpaid invoice for the plan being replaced"
                );
                self.void_unpaid_invoice(invoice).await?;
                Ok(true)
            }
            Some(InvoiceStatus::Void | InvoiceStatus::Uncollectible) if is_whole_term => Ok(true),
            Some(InvoiceStatus::Void | InvoiceStatus::Uncollectible) => {
                tracing::error!(
                    organization_id = %organization.id,
                    invoice_id = ?invoice.id,
                    "Plan change refused: the invoice for the last one was voided with its credit \
                     for paid time. Settle the credit in Stripe, then change the plan there"
                );
                Err(anyhow!(
                    "The invoice for the last plan change was voided with its credit"
                ))
            }
            Some(InvoiceStatus::Paid) => Ok(false),
            // Prorating would credit a term that may never have been paid.
            status => Err(anyhow!(
                "The newest invoice of subscription {} is {status:?}",
                sub.id
            )),
        }
    }

    /// Leaves the customer with one bill when a plan change replaces an overdue renewal. Runs when
    /// `paid` is paid, and reads the subscription and the invoices as Stripe has them now.
    ///
    /// - The change went through: the renewals it replaced are voided.
    /// - The renewal was paid while the change waits: the change's invoice is voided, which drops
    ///   the change, and the customer keeps the plan they renewed.
    ///
    /// An error makes Stripe send the event again.
    pub(super) async fn settle_replaced_renewals(
        &self,
        organization: &Organization,
        paid: &Invoice,
    ) -> Result<(), Error> {
        let is_renewal = paid.billing_reason == Some(InvoiceBillingReason::SubscriptionCycle);
        if !is_renewal && !is_for_plan_change(paid) {
            return Ok(());
        }
        let Some(sub) = self.current_subscription(organization).await? else {
            if is_for_plan_change(paid) {
                tracing::error!(
                    organization_id = %organization.id,
                    invoice_id = ?paid.id,
                    "A plan change was paid, and there is no subscription to apply it to. Check it for a refund"
                );
            }
            return Ok(());
        };
        if is_for_pending_change(paid, &sub) {
            return Err(anyhow!(
                "Stripe has not applied the paid plan change of subscription {}",
                sub.id
            ));
        }
        let replaced = replaced_invoices(&sub.metadata);
        if let Some(pending) = &sub.pending_update
            && let Some(paid_id) = paid.id.as_ref().map(|id| id.to_string())
            && !replaced.contains(&paid_id)
            && pending
                .metadata
                .as_ref()
                .is_some_and(|metadata| replaced_invoices(metadata).contains(&paid_id))
        {
            let invoice = self.latest_invoice(&sub).await?;
            tracing::info!(
                organization_id = %organization.id,
                invoice_id = ?invoice.id,
                "Dropping a plan change: the renewal it replaces was paid"
            );
            self.void_unpaid_invoice(invoice).await?;
        }

        if replaced.is_empty() {
            return Ok(());
        }
        for id in replaced {
            let invoice = RetrieveInvoice::new(id).send(&self.stripe).await?;
            if invoice.billing_reason != Some(InvoiceBillingReason::SubscriptionCycle)
                || subscription_of(&invoice) != Some(sub.id.as_str())
            {
                continue;
            }
            match invoice.status {
                Some(InvoiceStatus::Open) => self.void_unpaid_invoice(invoice).await?,
                Some(InvoiceStatus::Paid) => tracing::error!(
                    organization_id = %organization.id,
                    subscription_id = %sub.id,
                    renewal_invoice_id = ?invoice.id,
                    plan_change_invoice_id = ?sub.latest_invoice.as_ref().map(|i| i.id()),
                    "A renewal and the plan change that replaces it were both paid. Check them for a refund"
                ),
                _ => {}
            }
        }
        let settled = StripeSubscriptionMetadata {
            scanopy_replaced_invoices: Some(vec![]),
            ..Default::default()
        };
        UpdateSubscription::new(&sub.id)
            .metadata(settled.to_stripe())
            .send(&self.stripe)
            .await?;
        Ok(())
    }
}

/// Whether the customer owes `invoice`, open and for `sub`. Two are never owed:
///
/// - A plan change that waits for its payment. Unpaid, it is dropped.
/// - A renewal that a paid change replaced, which stays open until
///   [`BillingService::settle_replaced_renewals`] voids it.
pub(super) fn is_owed(invoice: &Invoice, sub: &Subscription) -> bool {
    let replaced = replaced_invoices(&sub.metadata);
    let id = invoice.id.as_ref().map(|id| id.to_string());
    !is_for_pending_change(invoice, sub) && !id.is_some_and(|id| replaced.contains(&id))
}

/// The renewals that a plan change replaced, by the metadata it wrote.
pub(super) fn replaced_invoices(metadata: &HashMap<String, String>) -> Vec<String> {
    StripeSubscriptionMetadata::from_stripe(metadata)
        .scanopy_replaced_invoices
        .unwrap_or_default()
}

/// The id of the subscription that `invoice` bills.
fn subscription_of(invoice: &Invoice) -> Option<&str> {
    let details = invoice.parent.as_ref()?.subscription_details.as_ref()?;
    Some(details.subscription.id().as_str())
}

/// Whether a change to a subscription, not a renewal or a first purchase, billed `invoice`.
pub(super) fn is_for_plan_change(invoice: &Invoice) -> bool {
    invoice.billing_reason == Some(InvoiceBillingReason::SubscriptionUpdate)
}

/// Whether `invoice`, the newest of `sub`, bills the difference after a plan change, with a credit
/// for the time left on the old plan. A renewal bills a whole term. Any other billing reason
/// counts, since a revision made in Stripe has the reason `manual`. A renewal revised there counts
/// too, so the next change is refused until it is paid.
fn credits_old_plan(invoice: &Invoice, sub: &Subscription) -> bool {
    let metadata = StripeSubscriptionMetadata::from_stripe(&sub.metadata);
    metadata.scanopy_credited_old_plan == Some(true)
        && invoice.billing_reason != Some(InvoiceBillingReason::SubscriptionCycle)
}

/// Whether `invoice` is for a plan change of `sub` that Stripe applies once it is paid. Leaving it
/// unpaid drops the change, and the customer owes nothing.
pub(super) fn is_for_pending_change(invoice: &Invoice, sub: &Subscription) -> bool {
    sub.pending_update.is_some()
        && invoice.id.is_some()
        && sub
            .latest_invoice
            .as_ref()
            .is_some_and(|latest| *latest.id() == invoice.id)
}
