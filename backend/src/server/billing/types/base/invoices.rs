//! Domain invoice snapshot types and Stripe conversions.
use super::*;
use strum::IntoEnumIterator;

use crate::server::shared::telemetry::{Disclosed, Redacted, Withheld};

// ===========================================================================
// Domain invoice snapshot — typed projection of `stripe_billing::Invoice` for
// event payloads. Carries exactly the fields the usage-summary email needs to
// render the line-item breakdown without reaching back into Stripe.
// ===========================================================================

#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    Hash,
    Display,
    VariantNames,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum BillingReason {
    /// Recurring renewal — triggers the usage-summary email.
    SubscriptionCycle,
    /// Initial subscription creation invoice.
    SubscriptionCreate,
    /// Plan change / proration invoice.
    SubscriptionUpdate,
    /// Manually-issued invoice.
    Manual,
    /// Anything else Stripe sends us.
    Other,
}

#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    Hash,
)]
pub struct BillingInvoiceLineItem {
    /// Stripe's line text, which can carry a custom description.
    pub description: Redacted<Option<String>>,
    pub amount_cents: i64,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    /// Stripe product the line's price belongs to (`BillingPlan::stripe_product_id`
    /// for plan lines). `None` for a line without a price.
    #[serde(default)]
    #[telemetry(reason = "a Stripe product id")]
    pub product: Disclosed<Option<String>>,
}

#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    Hash,
)]
pub struct BillingInvoice {
    #[telemetry(reason = "a Stripe invoice id")]
    pub stripe_invoice_id: Disclosed<String>,
    pub amount_paid_cents: i64,
    #[telemetry(reason = "an ISO 4217 currency code")]
    pub currency: Disclosed<String>,
    pub created_at: DateTime<Utc>,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub billing_reason: BillingReason,
    pub line_items: Vec<BillingInvoiceLineItem>,
    /// Public link to Stripe's rendered PDF for this invoice. Stripe generates
    /// it lazily, so it can be `None` immediately after payment.
    /// Sent as `has_invoice_pdf`: the URL opens the PDF without signing in.
    pub invoice_pdf: Withheld<Option<String>>,
    /// Public link to Stripe's hosted invoice page — the fallback when the PDF
    /// isn't ready in time to attach.
    /// Sent as `has_hosted_invoice_url`.
    pub hosted_invoice_url: Withheld<Option<String>>,
    /// How Stripe collects this invoice. Defaulted for events published
    /// before this field existed, all of which were card charges.
    #[serde(default)]
    pub collection: InvoiceCollection,
    /// When a sent invoice is due. `None` for invoices charged automatically.
    #[serde(default)]
    pub due_date: Option<DateTime<Utc>>,
    /// Purchase order number printed on this invoice, stamped from the
    /// customer's invoice custom fields when Stripe finalized it.
    #[serde(default)]
    pub po_number: Redacted<Option<String>>,
    /// What the customer actually owes on this invoice, as Stripe computed it.
    /// A proration that credits more than it charges comes to zero here, with
    /// the difference going to the customer's balance rather than a refund.
    #[serde(default)]
    pub amount_due_cents: i64,
    /// The invoice's total, which is negative when it is net a credit. Summing
    /// the line items is not the same thing: a proration carries a credit line
    /// beside a charge line, and Stripe applies its own rounding.
    #[serde(default)]
    pub total_cents: i64,
    /// When Stripe took the payment, which a retry makes later than `created_at`. `None` before it
    /// is paid, and for events published before this field existed.
    #[serde(default)]
    pub paid_at: Option<DateTime<Utc>>,
    /// It was marked paid in Stripe by hand, for money that came another way (a bank transfer), so
    /// Stripe charged nobody. Known only when the invoice was read with its `payments`.
    #[serde(default)]
    pub paid_outside_stripe: bool,
}

/// One failed attempt to pay an invoice.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct FailedPayment {
    pub invoice_id: String,
    /// Stripe's count of its own attempts. One the customer makes leaves it as it is.
    pub attempt_count: u64,
    /// The declined charge, a new one for each attempt. `None` when the payment failed before
    /// Stripe charged anything.
    pub charge_id: Option<String>,
}

impl From<&stripe_billing::Invoice> for FailedPayment {
    /// Reads an invoice expanded to its payments' payment intents.
    fn from(invoice: &stripe_billing::Invoice) -> Self {
        let mut payments = invoice.payments.iter().flat_map(|list| &list.data);
        Self {
            invoice_id: invoice
                .id
                .as_ref()
                .map(|id| id.to_string())
                .unwrap_or_default(),
            attempt_count: invoice.attempt_count,
            charge_id: payments
                .find(|payment| payment.is_default)
                .and_then(|payment| payment.payment.payment_intent.as_ref()?.as_object())
                .and_then(|intent| intent.latest_charge.as_ref())
                .map(|charge| charge.id().to_string()),
        }
    }
}

/// Name of the invoice custom field carrying the buyer's purchase order.
pub const PO_NUMBER_FIELD: &str = "PO Number";

/// How Stripe collects payment for an invoice.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    Default,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum InvoiceCollection {
    /// Charged to the customer's saved payment method.
    #[default]
    ChargeAutomatically,
    /// Emailed to the customer, who pays it by its due date.
    SendInvoice,
}

impl From<stripe_shared::InvoiceCollectionMethod> for InvoiceCollection {
    fn from(method: stripe_shared::InvoiceCollectionMethod) -> Self {
        match method {
            stripe_shared::InvoiceCollectionMethod::SendInvoice => Self::SendInvoice,
            _ => Self::ChargeAutomatically,
        }
    }
}

/// Days a sent, unpaid self-hosted invoice keeps the license valid past its
/// due date. Public-sector payment runs routinely miss net-30, and minted keys
/// add their own buffer and grace window on top.
pub const INVOICE_PAYMENT_GRACE_DAYS: i64 = 30;

/// The next invoice of a subscription, as Stripe previewed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpcomingInvoice {
    /// What Stripe would collect: after discounts, account credit and tax.
    pub amount_cents: i64,
    pub currency: String,
    pub bills_at: DateTime<Utc>,
}

impl TryFrom<&stripe_billing::Invoice> for UpcomingInvoice {
    type Error = anyhow::Error;

    fn try_from(preview: &stripe_billing::Invoice) -> Result<Self, Self::Error> {
        Ok(Self {
            amount_cents: preview.amount_due,
            currency: preview.currency.to_string(),
            // A previewed invoice covers usage up to the moment it bills.
            bills_at: DateTime::from_timestamp(preview.period_end, 0)
                .ok_or_else(|| anyhow::anyhow!("The previewed invoice has no valid date"))?,
        })
    }
}

impl BillingInvoice {
    /// The invoice came to nothing and nothing was taken: a $0 price or a
    /// 100%-off coupon. An invoice that the customer's account credit paid in
    /// full has a real total and is not this. Reads both amounts so that an
    /// event recorded before `total_cents` existed, where it defaults to zero,
    /// still counts as charged when money was paid.
    pub fn charged_nothing(&self) -> bool {
        self.amount_paid_cents == 0 && self.total_cents <= 0
    }

    /// A recurring invoice for a cloud plan, with no self-hosted license on it.
    pub fn is_cloud_renewal(&self) -> bool {
        self.billing_reason == BillingReason::SubscriptionCycle
            && self.license_paid_through().is_none()
    }

    /// Whether the customer is emailed our receipt for this paid invoice: every card charge, and
    /// a cloud renewal however it is paid, unless it charged nothing.
    pub fn sends_receipt(&self) -> bool {
        if self.is_cloud_renewal() {
            !self.charged_nothing()
        } else {
            self.collection == InvoiceCollection::ChargeAutomatically && self.amount_paid_cents > 0
        }
    }

    /// The day the customer was charged.
    pub fn charged_at(&self) -> DateTime<Utc> {
        self.paid_at.unwrap_or(self.created_at)
    }

    /// When the subscription next bills after this paid invoice: the latest period end among the
    /// lines it charges for. Credit lines are left out, since a plan change credits the old
    /// plan's period, which can end later. `None` when no charged period runs past the payment.
    pub fn next_charge_at(&self) -> Option<DateTime<Utc>> {
        self.line_items
            .iter()
            .filter(|line| line.amount_cents > 0)
            .map(|line| line.period_end)
            .max()
            .filter(|end| *end > self.charged_at())
    }

    /// End of the latest service period this invoice pays for on a
    /// self-hosted license plan, or `None` when no line is for one. Read from
    /// the invoice's own lines rather than the org row: `invoice.paid` can
    /// arrive before the subscription webhook that moves the org onto the
    /// plan. Uses line periods, not the invoice-level period, which on a
    /// subscription's first invoice is just its creation time.
    pub fn license_paid_through(&self) -> Option<DateTime<Utc>> {
        self.licensed_lines().map(|line| line.period_end).max()
    }

    /// End of the latest service period this invoice pays for on any plan, cloud or self-hosted:
    /// the subscription's next renewal once the invoice is paid. A plan change credits the old plan's
    /// period, which can end later, so credits are left out. A line at $0 pays for its period.
    /// `None` when no line is for a plan.
    pub fn plan_paid_through(&self) -> Option<DateTime<Utc>> {
        let plan_products: Vec<String> = BillingPlan::iter()
            .map(|plan| plan.stripe_product_id())
            .collect();
        self.line_items
            .iter()
            .filter(|line| line.amount_cents >= 0)
            .filter(|line| {
                line.product
                    .as_ref()
                    .is_some_and(|product| plan_products.contains(product))
            })
            .map(|line| line.period_end)
            .max()
    }

    /// How long a sent, unpaid invoice for a self-hosted license keeps that
    /// license valid: its due date plus [`INVOICE_PAYMENT_GRACE_DAYS`]. `None`
    /// for invoices charged automatically, invoices with no due date, and
    /// invoices with no self-hosted license line.
    pub fn provisional_paid_through(&self) -> Option<DateTime<Utc>> {
        if self.collection != InvoiceCollection::SendInvoice {
            return None;
        }
        self.licensed_lines().next()?;
        self.due_date
            .map(|due| due + chrono::Duration::days(INVOICE_PAYMENT_GRACE_DAYS))
    }

    /// Start of the earliest service period this invoice bills on a
    /// self-hosted license plan. Everything before it was already paid (or was
    /// a trial), so an unpaid or voided invoice licenses nothing past it.
    pub fn license_unpaid_from(&self) -> Option<DateTime<Utc>> {
        self.licensed_lines().map(|line| line.period_start).min()
    }

    fn licensed_lines(&self) -> impl Iterator<Item = &BillingInvoiceLineItem> {
        let licensed_products: Vec<String> = BillingPlan::iter()
            .filter(|plan| plan.license_plan().is_some())
            .map(|plan| plan.stripe_product_id())
            .collect();

        self.line_items.iter().filter(move |line| {
            line.product
                .as_ref()
                .is_some_and(|product| licensed_products.contains(product))
        })
    }
}

// Stripe ships unix-epoch i64 timestamps; fall back to `crate::server::shared::clock::now()` on a
// malformed value rather than failing the event publish.
pub(crate) fn ts_to_chrono(ts: i64) -> DateTime<Utc> {
    DateTime::<Utc>::from_timestamp(ts, 0).unwrap_or_else(crate::server::shared::clock::now)
}

/// Stripe reports the same `amount_paid` for a card charge and for an invoice marked paid by hand.
/// Only the payment behind it differs: a payment record, not a payment intent.
fn paid_outside_stripe(inv: &stripe_billing::Invoice) -> bool {
    use stripe_shared::InvoicesPaymentsInvoicePaymentAssociatedPaymentType::PaymentRecord;

    let mut paid = inv
        .payments
        .iter()
        .flat_map(|payments| &payments.data)
        .filter(|payment| payment.status == "paid")
        .peekable();
    paid.peek().is_some() && paid.all(|payment| payment.payment.type_ == PaymentRecord)
}

impl From<&stripe_billing::Invoice> for BillingInvoice {
    fn from(inv: &stripe_billing::Invoice) -> Self {
        Self {
            stripe_invoice_id: inv
                .id
                .as_ref()
                .map(|id| id.to_string())
                .unwrap_or_default()
                .into(),
            amount_paid_cents: inv.amount_paid,
            currency: inv.currency.to_string().into(),
            created_at: ts_to_chrono(inv.created),
            period_start: ts_to_chrono(inv.period_start),
            period_end: ts_to_chrono(inv.period_end),
            billing_reason: inv.billing_reason.clone().into(),
            line_items: inv
                .lines
                .data
                .iter()
                .map(BillingInvoiceLineItem::from)
                .collect(),
            invoice_pdf: inv.invoice_pdf.clone().into(),
            hosted_invoice_url: inv.hosted_invoice_url.clone().into(),
            collection: inv.collection_method.clone().into(),
            due_date: inv.due_date.map(ts_to_chrono),
            po_number: inv
                .custom_fields
                .as_ref()
                .and_then(|fields| fields.iter().find(|field| field.name == PO_NUMBER_FIELD))
                .map(|field| field.value.clone())
                .into(),
            amount_due_cents: inv.amount_due,
            total_cents: inv.total,
            paid_at: inv.status_transitions.paid_at.map(ts_to_chrono),
            paid_outside_stripe: paid_outside_stripe(inv),
        }
    }
}

impl From<&stripe_billing::InvoiceLineItem> for BillingInvoiceLineItem {
    fn from(item: &stripe_billing::InvoiceLineItem) -> Self {
        Self {
            description: item.description.clone().into(),
            amount_cents: item.amount,
            period_start: ts_to_chrono(item.period.start),
            period_end: ts_to_chrono(item.period.end),
            product: item
                .pricing
                .as_ref()
                .and_then(|pricing| pricing.price_details.as_ref())
                .map(|details| details.product.clone())
                .into(),
        }
    }
}

impl From<Option<stripe_billing::InvoiceBillingReason>> for BillingReason {
    fn from(reason: Option<stripe_billing::InvoiceBillingReason>) -> Self {
        use stripe_billing::InvoiceBillingReason::*;
        match reason {
            Some(SubscriptionCycle) => Self::SubscriptionCycle,
            Some(SubscriptionCreate) => Self::SubscriptionCreate,
            Some(SubscriptionUpdate) => Self::SubscriptionUpdate,
            Some(Manual) => Self::Manual,
            _ => Self::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::billing::plans::{get_enterprise_plan, get_self_hosted_standard_plan};

    fn line(product: Option<String>, period_end: DateTime<Utc>) -> BillingInvoiceLineItem {
        BillingInvoiceLineItem {
            description: None.into(),
            amount_cents: 0,
            period_start: period_end - chrono::Duration::days(365),
            period_end,
            product: product.into(),
        }
    }

    fn invoice(line_items: Vec<BillingInvoiceLineItem>) -> BillingInvoice {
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
            billing_reason: BillingReason::SubscriptionCreate,
            line_items,
            invoice_pdf: None.into(),
            hosted_invoice_url: None.into(),
            collection: InvoiceCollection::ChargeAutomatically,
            po_number: None.into(),
            amount_due_cents: 0,
            total_cents: 0,
            due_date: None,
        }
    }

    #[test]
    fn license_paid_through_takes_latest_self_hosted_line() {
        let now = crate::server::shared::clock::now();
        let self_hosted = Some(get_self_hosted_standard_plan().stripe_product_id());
        let cloud = Some(get_enterprise_plan().stripe_product_id());

        // A proration invoice: credit for the old period, charge for the new.
        let paid = invoice(vec![
            line(self_hosted.clone(), now + chrono::Duration::days(30)),
            line(self_hosted, now + chrono::Duration::days(365)),
            line(cloud, now + chrono::Duration::days(900)),
        ]);
        assert_eq!(
            paid.license_paid_through(),
            Some(now + chrono::Duration::days(365))
        );
    }

    #[test]
    fn license_paid_through_ignores_cloud_and_priceless_lines() {
        let now = crate::server::shared::clock::now();
        let paid = invoice(vec![
            line(Some(get_enterprise_plan().stripe_product_id()), now),
            line(None, now),
        ]);
        assert_eq!(paid.license_paid_through(), None);
    }

    #[test]
    fn provisional_paid_through_needs_a_sent_self_hosted_invoice_with_a_due_date() {
        let due = crate::server::shared::clock::now() + chrono::Duration::days(30);
        let self_hosted = Some(get_self_hosted_standard_plan().stripe_product_id());
        let sent = |line_items, due_date| BillingInvoice {
            collection: InvoiceCollection::SendInvoice,
            due_date,
            ..invoice(line_items)
        };

        let open = sent(vec![line(self_hosted.clone(), due)], Some(due));
        assert!(open.provisional_paid_through().is_some_and(|d| d > due));

        let charged = BillingInvoice {
            due_date: Some(due),
            ..invoice(vec![line(self_hosted.clone(), due)])
        };
        assert_eq!(charged.provisional_paid_through(), None);

        let cloud_only = sent(
            vec![line(Some(get_enterprise_plan().stripe_product_id()), due)],
            Some(due),
        );
        assert_eq!(cloud_only.provisional_paid_through(), None);

        assert_eq!(
            sent(vec![line(self_hosted, due)], None).provisional_paid_through(),
            None
        );
    }
}
