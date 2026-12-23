use anyhow::Error;
use async_trait::async_trait;
use email_address::EmailAddress;

use super::messages::{BillingFacts, Email, EmailRecord};
use crate::server::{
    shared::types::metadata::{HasId, TypeMetadataProvider},
    users::r#impl::base::User,
};

/// The header SES reads message tags from. SES strips it before delivery.
pub const SES_MESSAGE_TAGS: &str = "X-SES-MESSAGE-TAGS";

/// The `X-SES-MESSAGE-TAGS` value for one send. SES publishes the tags with each event, so the
/// event archive can say who was sent what. Every email carries its category, its campaign and
/// this build's version, which together name the template it was rendered from, and the
/// recipient's user and org ids when they have an account. An email with a lasting record
/// ([`Email::record`]) adds what the record holds; `customer` is the Stripe customer a billing
/// record is found by.
pub fn ses_message_tags(
    email: &dyn Email,
    recipient: Option<&User>,
    customer: Option<&str>,
) -> String {
    let mut tags = vec![
        ("category", email.category().id().to_string()),
        ("campaign", email.campaign().to_string()),
        ("app_version", env!("CARGO_PKG_VERSION").to_string()),
    ];
    if let Some(user) = recipient {
        tags.push(("user_id", user.id.to_string()));
        tags.push(("org_id", user.base.organization_id.to_string()));
    }
    match email.record() {
        Some(EmailRecord::Billing(facts)) => {
            let BillingFacts {
                plan,
                amount_cents,
                plan_price_cents,
                currency,
                charge_date,
                invoice_id,
            } = facts;
            // The Firehose query keeps an event by this tag.
            tags.push(("record", "billing".to_string()));
            let optional = [
                ("customer", customer.map(str::to_string)),
                ("plan", plan.map(|plan| plan.name().to_string())),
                ("amount_cents", amount_cents.map(|cents| cents.to_string())),
                (
                    "plan_price_cents",
                    plan_price_cents.map(|cents| cents.to_string()),
                ),
                ("currency", currency),
                (
                    "charge_date",
                    charge_date.map(|at| at.format("%Y-%m-%d").to_string()),
                ),
                ("invoice_id", invoice_id),
            ];
            tags.extend(
                optional
                    .into_iter()
                    .filter_map(|(name, value)| Some((name, value?))),
            );
        }
        Some(EmailRecord::Legal { terms_version }) => tags.push((
            "terms_version",
            terms_version.format("%Y-%m-%d").to_string(),
        )),
        None => {}
    }
    tags.iter()
        .map(|(name, value)| format!("{name}={}", tag_value(value)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `value` with every character SES refuses in a tag replaced by `-`: a tag holds ASCII letters,
/// digits, `_` and `-` only.
fn tag_value(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' => c,
            _ => '-',
        })
        .collect()
}

/// Delivers a rendered email to a recipient.
///
/// Implementors own *how* a message is sent (SMTP, or logging to disk) and ask
/// the [`Email`] for exactly the renderings they need — HTML, plaintext, the
/// subject, the category tag. They never inspect which concrete email it is,
/// so a new email never requires a transport change.
#[async_trait]
pub trait EmailTransport: Send + Sync {
    /// Render `email` against `base_url` and deliver it to `to`. `self_hosted`
    /// gates the footer's sender-identification block (see
    /// [`Email::render_html`](super::messages::Email::render_html)).
    /// `unsubscribe_url` is the recipient's one-click unsubscribe link (RFC 8058),
    /// present only for a pausable email to a known user.
    /// `ses_tags` is the `X-SES-MESSAGE-TAGS` value, present only on Scanopy
    /// Cloud (see [`ses_message_tags`]).
    async fn send(
        &self,
        to: EmailAddress,
        email: &dyn Email,
        base_url: &str,
        self_hosted: bool,
        unsubscribe_url: Option<&str>,
        ses_tags: Option<&str>,
    ) -> Result<(), Error>;
}
