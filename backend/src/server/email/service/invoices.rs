//! The emails about one invoice: the receipt, and the notices of a sent invoice.
use super::*;

impl EmailService {
    /// A plan change that credits more than it charges. Nothing is payable, so
    /// this says what the credit is and where it goes rather than presenting a
    /// negative invoice.
    pub async fn send_invoice_credited_email(
        &self,
        to: EmailAddress,
        plan: BillingPlan,
        invoice: &BillingInvoice,
    ) -> Result<()> {
        self.send(
            to,
            &InvoiceCredited {
                plan,
                credit_cents: invoice.total_cents.abs(),
                currency: &invoice.currency,
                invoice_id: &invoice.stripe_invoice_id,
            },
        )
        .await
    }

    /// A sent invoice for a self-hosted licence was finalized. Stripe mails the
    /// document; this says what it covers and that the licence keeps working
    /// until it is paid.
    pub async fn send_invoice_issued_email(
        &self,
        to: EmailAddress,
        plan: BillingPlan,
        invoice: &BillingInvoice,
        po_number: Option<String>,
    ) -> Result<()> {
        let cta_href = invoice
            .hosted_invoice_url
            .0
            .clone()
            .unwrap_or_else(|| links::SETTINGS_BILLING.to_string());
        self.send(
            to,
            &InvoiceIssued {
                plan,
                amount_cents: invoice.amount_due_cents,
                currency: &invoice.currency,
                invoice_id: &invoice.stripe_invoice_id,
                due_date: invoice.due_date,
                po_number: po_number.as_deref(),
                cta_href: &cta_href,
            },
        )
        .await
    }

    /// Stripe refused to finalize a licence invoice, so it was never issued.
    pub async fn send_invoice_finalization_failed_email(
        &self,
        to: EmailAddress,
        plan: BillingPlan,
        reason: &str,
    ) -> Result<()> {
        self.send(to, &InvoiceFinalizationFailed { plan, reason })
            .await
    }

    /// A sent invoice passed its due date. The licence still has its grace
    /// period, so this names the date the key stops rather than the due date.
    pub async fn send_invoice_overdue_email(
        &self,
        to: EmailAddress,
        plan: BillingPlan,
        invoice: &BillingInvoice,
        po_number: Option<String>,
    ) -> Result<()> {
        let key_expires = invoice
            .provisional_paid_through()
            .map(format_timestamp)
            .unwrap_or_default();
        let cta_href = invoice
            .hosted_invoice_url
            .0
            .clone()
            .unwrap_or_else(|| links::SETTINGS_BILLING.to_string());
        self.send(
            to,
            &InvoiceOverdue {
                plan,
                amount_cents: invoice.amount_due_cents,
                currency: &invoice.currency,
                invoice_id: &invoice.stripe_invoice_id,
                due_date: invoice.due_date,
                key_expires: &key_expires,
                po_number: po_number.as_deref(),
                cta_href: &cta_href,
            },
        )
        .await
    }

    /// The receipt for `invoice`. `renews` is false once a cancellation is scheduled, when there
    /// is no next charge to name.
    pub async fn send_usage_summary_email(
        &self,
        to: EmailAddress,
        invoice: &BillingInvoice,
        renews: bool,
    ) -> Result<()> {
        // Use line item period (actual service dates), not invoice-level period
        // (which is when items were added to the invoice)
        let period = invoice
            .line_items
            .first()
            .map(|item| format_invoice_period(item.period_start, item.period_end))
            .unwrap_or_else(|| format_invoice_period(invoice.period_start, invoice.period_end));

        // `amount_paid` already reflects discounts, account credits and pause
        // credits, so this total is authoritative — but we never re-render line
        // items here, because a hand-built table won't reconcile against those
        // separate Stripe credit lines. The canonical breakdown is the invoice
        // itself: attach the PDF, falling back to the hosted link if Stripe
        // hasn't rendered the PDF yet.
        let attachment = self.fetch_invoice_pdf(invoice).await;

        self.send(
            to,
            &UsageSummary {
                period: &period,
                invoice_date: invoice.charged_at(),
                paid_outside_stripe: invoice.paid_outside_stripe,
                total_cents: invoice.amount_paid_cents,
                currency: &invoice.currency,
                invoice_id: &invoice.stripe_invoice_id,
                next_charge_at: invoice.next_charge_at().filter(|_| renews),
                attachment,
                hosted_invoice_url: invoice.hosted_invoice_url.as_deref(),
            },
        )
        .await
    }

    /// Best-effort fetch of the Stripe invoice PDF for attaching. Stripe
    /// renders the PDF lazily and `invoice_pdf` is a public signed link, so we
    /// GET it directly with a short timeout; any miss (not ready, slow, error)
    /// returns `None` and the caller falls back to the hosted invoice URL.
    async fn fetch_invoice_pdf(&self, invoice: &BillingInvoice) -> Option<EmailAttachment> {
        let url = invoice.invoice_pdf.as_deref()?;
        let response = self
            .http
            .get(url)
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let bytes = response.bytes().await.ok()?;
        Some(EmailAttachment {
            filename: format!("scanopy-invoice-{}.pdf", invoice.stripe_invoice_id),
            content_type: "application/pdf".to_string(),
            bytes: bytes.to_vec(),
        })
    }
}
