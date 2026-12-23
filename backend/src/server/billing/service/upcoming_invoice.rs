//! What Stripe bills an organization's subscription next, read before a notice names the amount.
use super::*;
use crate::server::billing::types::base::UpcomingInvoice;
use stripe::StripeError;
use stripe_billing::invoice::CreatePreviewInvoice;
use stripe_shared::ApiErrorsCode;

impl BillingService {
    /// The next invoice of `organization`'s subscription, as Stripe would bill it now: after
    /// discounts, credit and tax, with extra seats and sites. `None` when nothing will be billed:
    /// no current subscription, one that ends first, or one paused past its renewal.
    pub async fn upcoming_invoice(
        &self,
        organization: &Organization,
    ) -> Result<Option<UpcomingInvoice>, Error> {
        let Some(sub) = self.current_subscription(organization).await? else {
            return Ok(None);
        };
        let preview = match CreatePreviewInvoice::new()
            .subscription(sub.id.to_string())
            .send(&self.stripe)
            .await
        {
            Ok(invoice) => UpcomingInvoice::try_from(&invoice)?,
            Err(StripeError::Stripe(errors, _))
                if errors.code == Some(ApiErrorsCode::InvoiceUpcomingNone) =>
            {
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };
        let paused_until = sub.pause_collection.as_ref().map(|pause| pause.resumes_at);
        Ok(collected(preview.bills_at.timestamp(), paused_until).then_some(preview))
    }
}

/// Whether an invoice billed at `bills_at` is charged. The preview leaves a pause out: a renewal
/// during one stays a draft, and one after it is charged as usual. `paused_until` holds the
/// pause's end, or `None` inside for a pause with no end.
fn collected(bills_at: i64, paused_until: Option<Option<i64>>) -> bool {
    match paused_until {
        None => true,
        Some(ends) => ends.is_some_and(|ends| ends <= bills_at),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_stops_only_the_renewal_it_covers() {
        let renewal = 1_000;
        assert!(collected(renewal, None));
        assert!(
            collected(renewal, Some(Some(900))),
            "ends before the renewal"
        );
        assert!(!collected(renewal, Some(Some(1_100))), "spans the renewal");
        assert!(!collected(renewal, Some(None)), "no end");
    }

    /// A preview Stripe returned in test mode for a $100 plan with two extra sites at $25, 25% off
    /// and $5 of account credit. Stripe then charged the card exactly 10750.
    #[test]
    fn the_amount_counts_the_discount_the_extra_sites_and_the_credit() {
        let preview: stripe_billing::Invoice = serde_json::from_str(include_str!(
            "fixtures/invoice_preview.discount_extras.json"
        ))
        .unwrap();
        let upcoming = UpcomingInvoice::try_from(&preview).unwrap();
        assert_eq!(upcoming.amount_cents, 10_750);
        assert_eq!(upcoming.currency, "usd");
        let trial_end = preview.lines.data[0].period.start;
        assert_eq!(upcoming.bills_at.timestamp(), trial_end);
    }
}
