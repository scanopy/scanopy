//! Links used by more than one email. A link that appears in a single email
//! stays in that email's file.
//!
//! In-app links carry the `{base_url}` and `{utm}` tokens that
//! [`Email::render_html`](super::Email::render_html) expands over the whole
//! message, so they work anywhere in a body, including as a `cta_href` value
//! handed to an email by `EmailService`.
//!
//! An org locked to Settings by a self-hosted plan lands on Settings → License
//! whichever of these it follows (`ui/src/routes/+page.svelte` reopens Settings
//! on the blocking tab), so emails to those orgs use [`SETTINGS_LICENSE`].

/// The app, on whatever tab it opens to.
pub const APP_HOME: &str = "{base_url}/?{utm}";

/// The Daemons tab.
pub const APP_DAEMONS: &str = "{base_url}/?{utm}#daemons";

/// The plan picker.
pub const PLAN_PICKER: &str = "{base_url}/?modal=billing-plan&{utm}";

/// Settings → Billing: payment method, invoices, subscription state.
pub const SETTINGS_BILLING: &str = "{base_url}/?modal=settings&tab=billing&{utm}";

/// The add-payment-method dialog, opened over the app.
pub const ADD_PAYMENT_METHOD: &str = "{base_url}/?modal=payment-method&{utm}";

/// Settings → License: the license key of an org on a self-hosted plan.
pub const SETTINGS_LICENSE: &str = "{base_url}/?modal=settings&tab=license&{utm}";

/// The server setup dialog of an org on a self-hosted plan: the install command with its key, and
/// a wait for the first check-in.
pub const SERVER_SETUP: &str = "{base_url}/?modal=server-setup&{utm}";

/// Settings → Email: per-category email preferences.
pub const SETTINGS_EMAIL: &str = "{base_url}/?modal=settings&tab=email&{utm}";

/// The Issues tab.
pub const APP_ISSUES: &str = "{base_url}/?{utm}#issues";

/// The Setup tab.
pub const APP_SETUP: &str = "{base_url}/?{utm}#setup";

/// The app link that follows an app-relative path, a Setup step's `fix_path` or an Issue's fix
/// (`?modal=create-daemon#daemons`): the path's params and `{utm}` in the query, and its tab in the
/// fragment, which a URL keeps last.
pub fn app_path(fix_path: &str) -> String {
    let (query, fragment) = match fix_path.split_once('#') {
        Some((query, fragment)) => (query, Some(fragment)),
        None => (fix_path, None),
    };
    let query = query.trim_start_matches('?');
    let mut link = String::from("{base_url}/?");
    if !query.is_empty() {
        link.push_str(query);
        link.push('&');
    }
    link.push_str("{utm}");
    if let Some(fragment) = fragment {
        link.push('#');
        link.push_str(fragment);
    }
    link
}

/// The one-click unsubscribe link (RFC 8058) for one pausable category,
/// served by `email/handlers.rs`. Built from the installed public URL rather
/// than a `{base_url}` token because it goes into a header, which is never
/// rendered.
pub fn unsubscribe_url(
    public_url: &str,
    token: uuid::Uuid,
    category: super::EmailCategory,
) -> String {
    use crate::server::shared::types::metadata::HasId;
    format!(
        "{}/api/email/unsubscribe/{token}/{}",
        public_url.trim_end_matches('/'),
        category.id()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::setup::types::SetupItemDiscriminants;
    use strum::IntoEnumIterator;

    /// Every Setup step's link, expanded as `render_html` expands it, opens the step's tab with its
    /// params and the UTM tags in the query.
    #[test]
    fn a_setup_item_link_keeps_its_tab_last_and_utm_in_the_query() {
        for item_type in SetupItemDiscriminants::iter() {
            for fix_path in item_type.sample_fix_paths() {
                let expanded = app_path(&fix_path)
                    .replace("{base_url}", "https://scanopy.example")
                    .replace("{utm}", "utm_source=email&utm_campaign=setup_digest");
                let link = url::Url::parse(&expanded).unwrap();
                let step = url::Url::parse("https://scanopy.example/")
                    .unwrap()
                    .join(&fix_path)
                    .unwrap();

                assert_eq!(link.path(), "/", "{expanded}");
                assert_eq!(link.fragment(), step.fragment(), "{expanded}");
                let pairs: Vec<(String, String)> = link.query_pairs().into_owned().collect();
                for pair in step.query_pairs().into_owned() {
                    assert!(pairs.contains(&pair), "{expanded} lost {pair:?}");
                }
                assert!(
                    pairs.contains(&("utm_source".into(), "email".into())),
                    "{expanded}"
                );
            }
        }
    }
}
