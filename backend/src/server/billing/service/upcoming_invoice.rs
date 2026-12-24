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
        let paused = sub
            .pause_collection
            .as_ref()
            .is_some_and(|pause| pause_covers(pause.resumes_at, preview.bills_at.timestamp()));
        Ok((!paused).then_some(preview))
    }
}

/// Whether a pause that ends at `resumes_at`, if ever, leaves an invoice billed at `bills_at`
/// uncollected. Stripe keeps a renewal during a pause as a draft and charges one after it. Its
/// preview shows both.
fn pause_covers(resumes_at: Option<i64>, bills_at: i64) -> bool {
    resumes_at.is_none_or(|ends| ends > bills_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_stops_only_the_renewal_it_covers() {
        let renewal = 1_000;
        assert!(!pause_covers(Some(900), renewal), "ends before the renewal");
        assert!(pause_covers(Some(1_100), renewal), "spans the renewal");
        assert!(pause_covers(None, renewal), "no end");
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
