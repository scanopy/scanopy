use super::{Body, Content, Email, EmailCategory, links};

/// Sent before a self-hosted licence renews, to an organization holding an
/// air-gapped key. Their server never contacts Scanopy, so without this the
/// first they hear of the renewal is the charge. It is also the only moment
/// their plan is about to become changeable: leaving an air-gapped key is
/// refused while the current key still has time to run.
pub struct AirgapExpiring<'a> {
    pub plan_name: &'a str,
    /// The date the key installed on their server stops working.
    pub key_expires: &'a str,
    /// The date the subscription renews and bills.
    pub renews_at: &'a str,
    /// Formatted renewal amount, e.g. "$6,000.00".
    pub amount: &'a str,
    /// The org pays by sent invoice: the renewal invoice is sent on `renews_at`, and the
    /// renewed key, ready that day, runs until 30 days after its due date.
    pub bills_by_invoice: bool,
}

impl Email for AirgapExpiring<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::AirGapKeyExpiring)
    }

    fn subject(&self) -> String {
        format!("Your Scanopy license key expires {}", self.key_expires)
    }

    fn preview(&self) -> String {
        if self.bills_by_invoice {
            format!(
                "Your renewal invoice for {} plus applicable taxes is sent on {}, and a renewed key is ready to copy from Settings that day.",
                self.amount, self.renews_at
            )
        } else {
            format!(
                "Your subscription renews on {} for {} plus applicable taxes. Copy the renewed key then.",
                self.renews_at, self.amount
            )
        }
    }

    fn category(&self) -> EmailCategory {
        // Missing this one means an unexpected charge, or a server that goes
        // read-only with no warning.
        EmailCategory::Billing
    }

    fn campaign(&self) -> &'static str {
        "airgap_expiring"
    }

    fn body_html(&self) -> String {
        // An invoice org's renewal is an invoice to pay, not a charge, so the email names the
        // invoice and how long the renewed key runs before it is paid.
        let renewal = if self.bills_by_invoice {
            format!(
                "The air-gapped key on your server stops working on <strong>{}</strong>. Your {} subscription renews on {}, and the invoice for {} plus applicable taxes is sent that day. A renewed key is ready to copy from Settings then, valid until 30 days after the invoice's due date. Once the invoice is overdue, no new key is issued until it is paid.",
                self.key_expires, self.plan_name, self.renews_at, self.amount
            )
        } else {
            format!(
                "The air-gapped key on your server stops working on <strong>{}</strong>. Your {} subscription renews on {} for {} plus applicable taxes, and a renewed key is ready to copy from Settings once it does.",
                self.key_expires, self.plan_name, self.renews_at, self.amount
            )
        };
        let content = Content::new()
            .heading("Your license key expires soon")
            .paragraph("Hi there,")
            .paragraph(&renewal)
            .paragraph(&format!(
                "From {} you can also switch to an online key, which picks up renewals by itself, so there is nothing to copy by hand again.",
                self.renews_at
            ));

        Body::new()
            .content(content)
            .cta(links::SETTINGS_BILLING, "Open your license settings")
            .render()
    }
}
