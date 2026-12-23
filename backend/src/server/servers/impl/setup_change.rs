//! What setting up a server changes in the organization's plan, trial and license key, worked out
//! before anything happens so the user can agree to it.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::bail_validation;
use crate::server::billing::types::base::{BillingPlan, BillingRate, PlanStatus};
use crate::server::email::service::format_timestamp as date;
use crate::server::license::mint::covers_offline_key;
use crate::server::license::online::InstanceUsage;
use crate::server::license::types::LicenseKeyType;
use crate::server::organizations::r#impl::base::Organization;
use crate::server::servers::r#impl::base::Server;
use crate::server::shared::types::api::{ApiError, ValidationError};
use crate::server::shared::types::metadata::{HasId, TypeMetadataProvider};

/// The server someone is about to set up.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServerSetupPreviewRequest {
    /// `Offline` for an air-gapped server.
    pub key_type: LicenseKeyType,
    /// The server is for staging, testing or recovery.
    #[serde(default)]
    pub non_production: bool,
    /// The self-hosted plan to run it on, by id. Unset keeps the organization's own, or takes the
    /// cheapest that fits.
    #[serde(default)]
    pub plan: Option<String>,
}

/// What the user must agree to before the setup.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServerSetupChange {
    /// Names this change. A setup agreed to under one name isn't agreed to under another.
    pub name: String,
    // Scanopy writes them, so no agent words what the user pays. Claude Code shows three rows of a
    // question and cuts it at a line break, so each is one short paragraph with the money first.
    /// What to ask the user before the change. They agree by saying yes to every question.
    pub questions: Vec<String>,
    /// Each effect in full, for a user whose agent shows no questions.
    pub effects: Vec<String>,
    /// The page in the app where the user can make the change themselves.
    pub link: String,
    /// The plan to choose first. Unset when the organization keeps its plan.
    pub plan: Option<BillingPlan>,
}

fn plan_page(app_url: &str, plan: &BillingPlan) -> String {
    format!("{app_url}/?modal=billing-plan&plan={}", plan.id())
}

fn billing_page(app_url: &str) -> String {
    format!("{app_url}/?modal=settings&tab=billing")
}

/// Joins the effects a change's name lists. No effect holds it. A name also holds the organization
/// and, for each effect that can come back, a value that has moved on by then. An agreement kept in
/// a chat therefore can't be used a second time.
const AND: char = '+';

/// A change the user agreed to, sent with each step of its setup so that nothing else happens.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AgreedServerSetup {
    /// The setup the change was previewed for.
    pub setup: ServerSetupPreviewRequest,
    /// The change's name. Unset when the preview named none.
    #[serde(default)]
    pub change: Option<String>,
}

impl AgreedServerSetup {
    fn includes(&self, effect: &str) -> bool {
        let agreed = self.change.as_deref().unwrap_or_default();
        agreed.split(AND).any(|agreed| agreed == effect)
    }

    /// Whether the user agreed to all of `change`. Each step leaves less of it: once the plan has
    /// moved, only the effects on the license key and the servers remain.
    pub fn covers(&self, change: &ServerSetupChange) -> bool {
        change.name.split(AND).all(|effect| self.includes(effect))
    }

    /// Whether the user agreed that this setup takes over the waiting `server`.
    pub fn takes_over(&self, server: &Server) -> bool {
        self.includes(&taking_over(server))
    }

    /// The answer to a step that would do more than the user agreed to.
    pub fn refusal() -> ApiError {
        ApiError::conflict(
            "This setup now changes something the user has not agreed to, so this step was not done. Set up the server again to see the change.",
        )
    }
}

/// Names the waiting server as it is now. Another setup saved on it since makes this another effect.
pub(crate) fn taking_over(server: &Server) -> String {
    format!(
        "take-over-{}-{}",
        server.id,
        server.updated_at.timestamp_micros()
    )
}

/// The change the setup brings on `target`, or `None` when it brings none. Refuses a setup the
/// billing and license routes would refuse, so nobody agrees to a change that then fails. Follows
/// `BillingService::choose_plan` and `ensure_license_trial`.
///
/// `usage` counts against `target`'s limits. `trial_end` is `BillingService::setup_move`'s answer
/// for a move to `target`. `waiting` is the server of an earlier setup that this one takes over.
pub fn setup_change(
    organization: &Organization,
    target: BillingPlan,
    trial_end: Option<DateTime<Utc>>,
    waiting: Option<&Server>,
    usage: &InstanceUsage,
    request: &ServerSetupPreviewRequest,
    app_url: &str,
) -> Result<Option<ServerSetupChange>, ValidationError> {
    let now = crate::server::shared::clock::now();
    let app_url = app_url.trim_end_matches('/');
    let current = organization.base.plan;
    let air_gapped = request.key_type == LicenseKeyType::Offline;
    let held = organization
        .has_issued_license_key()
        .then(|| organization.base.license_key_type.unwrap_or_default());
    let moves = target.id() != current.id();
    let keeps_trial = trial_end.is_some()
        || (organization.has_live_subscription() && organization.is_in_trial(now));
    let starts_trial = !keeps_trial
        && organization.trial_available()
        && target.current_trial_days() > 0
        && (moves || organization.base.plan_status.is_none());

    if let Some(until) = organization.air_gapped_key_current_until()
        && (moves || !air_gapped)
    {
        bail_validation!(
            "The organization's air-gapped license key is current until {}. Until then it can't change to another self-hosted plan or run a server that connects to the internet.",
            date(until)
        );
    }
    if !moves {
        if organization.base.plan_status == Some(PlanStatus::PastDue) {
            bail_validation!(
                "The payment for this organization's plan is overdue. The user pays it first, here: {}",
                billing_page(app_url)
            );
        }
        if organization.is_lapsed() || (organization.base.plan_status.is_none() && !starts_trial) {
            bail_validation!(
                "This organization has no running subscription. The user chooses a plan first, here: {}",
                plan_page(app_url, &target)
            );
        }
        let paid_through =
            organization.air_gapped_key_paid_through(organization.base.license_unpaid_from);
        if air_gapped && !starts_trial && !covers_offline_key(organization, paid_through) {
            bail_validation!(
                "An air-gapped license key needs a trial or a paid subscription with a payment method and no overdue invoice. The user settles this first, here: {}",
                billing_page(app_url)
            );
        }
    }
    if !air_gapped {
        refuse_without_slot(usage, request.non_production)?;
    }
    if moves && !keeps_trial && !starts_trial && !organization.can_pay() {
        bail_validation!(
            "{} needs a payment method, because this organization has used its trial. The user adds one and confirms the plan first, here: {}",
            target.name(),
            plan_page(app_url, &target)
        );
    }

    let price = price(&target);
    let mut name = vec![format!("org-{}", organization.id)];
    let mut effects = Vec::new();
    let mut questions = Vec::new();
    let (from, to) = (current.name(), target.name());
    let closes_cloud = moves && current.license_plan().is_none();
    if moves {
        name.push(format!(
            "move-from-{}-to-{}-for-{}-at-{}",
            current.id(),
            target.id(),
            target.config().base_cents,
            // Every plan change updates the organization.
            organization.updated_at.timestamp_micros()
        ));
        effects.push(format!("Moves the plan from {from} to {to}."));
    }
    if starts_trial {
        let days = target.current_trial_days();
        let end = now + Duration::days(days.into());
        name.push(format!(
            "start-trial-of-{}-for-{}-until-{}",
            target.id(),
            target.config().base_cents,
            end.format("%Y-%m-%d")
        ));
        effects.push(format!(
            "Starts the {days}-day free trial of {to}, which ends on {}. An organization gets one trial. Then the plan costs {price} plus tax.",
            date(end)
        ));
        questions.push(format!(
            "Start your one {days}-day free trial of {to}, until {}? Then it costs {price} plus tax.",
            date(end)
        ));
    } else if moves && let Some(end) = trial_end {
        name.push(format!("trial-until-{}", end.format("%Y-%m-%d")));
        effects.push(format!(
            "The free trial goes on until {}. Then {to} costs {price} plus tax.",
            date(end)
        ));
        questions.push(format!(
            "Move from {from} to {to}, at {price} plus tax once your free trial ends on {}?",
            date(end)
        ));
    } else if moves {
        name.push("pay-now".to_string());
        effects.push(format!(
            "Charges you now: {to} costs {price} plus tax, less the unused part of a paid plan that is still running."
        ));
        questions.push(format!(
            "Pay {price} plus tax now, less unused paid time, and move from {from} to {to}?"
        ));
    }
    if closes_cloud {
        name.push("close-cloud-inventory".to_string());
        effects.push(
            "Closes this organization's inventory in Scanopy Cloud: its hosts, topology and scans. The new server starts empty, and the daemons connected to Scanopy Cloud stop scanning. Moving back to a Cloud plan opens the inventory again."
                .to_string(),
        );
        if let Some(question) = questions.last_mut() {
            question.push_str(" This closes your Scanopy Cloud inventory and stops its daemons.");
        }
    }
    let replaces_key = held.is_some_and(|held| held != request.key_type);
    if replaces_key {
        name.push(format!(
            "replace-license-key-{}",
            organization.base.license_key_version
        ));
        effects.push(
            "Replaces the license key. Every server the organization runs needs the new key."
                .to_string(),
        );
    }
    if air_gapped && held != Some(LicenseKeyType::Offline) {
        name.push(format!(
            "air-gapped-key-{}",
            organization.base.license_key_version
        ));
        effects.push(
            "Issues an air-gapped license key. Until it expires, the organization can't move to another self-hosted plan or run a server that connects to the internet."
                .to_string(),
        );
    }
    match (
        replaces_key,
        air_gapped && held != Some(LicenseKeyType::Offline),
    ) {
        (true, true) => questions.push("Replace the license key with an air-gapped one? Every server you run needs the new key. Until it expires, you can't change to another self-hosted plan or run a server that connects to the internet.".to_string()),
        (true, false) => questions.push(
            "Replace the license key? Every server you run needs the new key.".to_string(),
        ),
        (false, true) => questions.push("Issue an air-gapped license key? Until it expires, you can't change to another self-hosted plan or run a server that connects to the internet.".to_string()),
        (false, false) => {}
    }
    // The page for the first change to make. The next call names the page for what is left.
    let link = if moves {
        plan_page(app_url, &target)
    } else if !effects.is_empty() {
        format!("{app_url}/?modal=server-setup&tab=deployment")
    } else {
        format!("{app_url}/#servers")
    };
    if let Some(waiting) = waiting {
        name.push(taking_over(waiting));
        let called = waiting
            .base
            .name
            .as_deref()
            .and_then(quotable)
            .unwrap_or_else(|| "without a name".to_string());
        effects.push(format!(
            "Replaces the saved setup of a server ({called}) that hasn't connected yet. When this is the same server, nothing is lost. To run both, let that one connect first."
        ));
        questions.push(format!(
            "Replace the saved setup of a server ({called}) that hasn't connected yet? If this is the same server, nothing is lost. To run both, let that one connect first."
        ));
    }
    Ok((!effects.is_empty()).then(|| ServerSetupChange {
        name: name.join(&AND.to_string()),
        questions,
        effects,
        link,
        plan: moves.then_some(target),
    }))
}

/// Refuses a server the license key has no room for, which would install and then be read-only.
fn refuse_without_slot(usage: &InstanceUsage, non_production: bool) -> Result<(), ValidationError> {
    let (active, limit) = usage.for_class(non_production);
    if limit.is_none_or(|limit| active < limit) {
        return Ok(());
    }
    if non_production {
        bail_validation!(
            "The license key already runs its limit of non-production servers ({active}). The user can delete one they no longer run under Settings > License."
        );
    }
    bail_validation!(
        "The license key already runs its limit of production servers ({active}). The user can delete one they no longer run under Settings > License. A staging, testing or recovery server can be set up as non-production."
    );
}

/// The self-hosted plan the server runs on: the one the user picked, else the organization's own,
/// else the cheapest. An air-gapped server needs a plan that includes it.
pub fn target_plan(
    current: BillingPlan,
    plans: &[BillingPlan],
    request: &ServerSetupPreviewRequest,
) -> Result<BillingPlan, ValidationError> {
    let wanted = request.plan.as_deref();
    let air_gapped = request.key_type == LicenseKeyType::Offline;
    let fits = |plan: &BillingPlan| {
        plan.license_plan().is_some() && (!air_gapped || plan.features().air_gapped_deployment)
    };
    if fits(&current) && wanted.is_none_or(|wanted| wanted == current.id()) {
        return Ok(current);
    }
    let mut offered: Vec<BillingPlan> = plans
        .iter()
        .copied()
        .filter(|plan| fits(plan) && wanted.is_none_or(|wanted| wanted == plan.id()))
        .collect();
    // The organization's own billing rate first, as the app offers it.
    let other_rate = |plan: &BillingPlan| plan.config().rate != current.config().rate;
    offered.sort_by_key(|plan| (other_rate(plan), plan.config().base_cents));
    offered.first().copied().ok_or_else(|| {
        ValidationError::new(match wanted {
            Some(wanted) if air_gapped => format!("{wanted} doesn't include air-gapped servers."),
            Some(wanted) => format!("{wanted} isn't a self-hosted plan Scanopy sells."),
            None => "Scanopy sells no self-hosted plan for this server.".to_string(),
        })
    })
}

/// A name as Scanopy's own question can show it. An agent can set the name, so it stays one short
/// run of plain words that can't pass for another line of the question.
fn quotable(name: &str) -> Option<String> {
    let plain: String = name
        .chars()
        .map(|c| match c {
            '-' | '_' | '.' => c,
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = words.chars().take(40).collect();
    (!short.is_empty()).then(|| format!("\"{short}\""))
}

fn price(plan: &BillingPlan) -> String {
    let config = plan.config();
    let per = match config.rate {
        BillingRate::Month => "month",
        BillingRate::Year => "year",
    };
    let dollars = (config.base_cents / 100).to_string();
    let cents = match config.base_cents % 100 {
        0 => String::new(),
        cents => format!(".{cents:02}"),
    };
    let groups: Vec<&str> = dollars
        .as_bytes()
        .rchunks(3)
        .rev()
        .filter_map(|group| std::str::from_utf8(group).ok())
        .collect();
    format!("${}{cents} a {per}", groups.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::billing::plans::get_purchasable_plans;
    use LicenseKeyType::{Offline, Online};

    const APP: &str = "https://app.scanopy.test";

    fn organization(plan_id: &str, plan_status: Option<PlanStatus>) -> Organization {
        let mut organization = Organization::default();
        organization.base.plan = *get_purchasable_plans()
            .iter()
            .find(|plan| plan.id() == plan_id)
            .unwrap();
        organization.base.plan_status = plan_status;
        organization
    }

    fn change_with(
        organization: &Organization,
        key_type: LicenseKeyType,
        usage: InstanceUsage,
    ) -> Result<Option<ServerSetupChange>, ValidationError> {
        let request = ServerSetupPreviewRequest {
            key_type,
            non_production: false,
            plan: None,
        };
        let current = organization.base.plan;
        setup_change(
            organization,
            target_plan(current, &get_purchasable_plans(), &request)?,
            organization.base.trial_end_date,
            None,
            &usage,
            &request,
            APP,
        )
    }

    fn change(
        organization: &Organization,
        key_type: LicenseKeyType,
    ) -> Result<Option<ServerSetupChange>, ValidationError> {
        change_with(organization, key_type, usage(0))
    }

    fn usage(active: u32) -> InstanceUsage {
        InstanceUsage {
            active,
            limit: Some(1),
            non_production_active: 0,
            non_production_limit: Some(1),
        }
    }

    #[test]
    fn a_server_on_a_running_plan_changes_nothing_until_the_key_is_full() {
        let organization = organization("SelfHostedStandard", Some(PlanStatus::Active));
        assert!(change(&organization, Online).unwrap().is_none());
        assert!(change_with(&organization, Online, usage(1)).is_err());
    }

    #[test]
    fn the_first_key_of_a_license_plan_starts_its_trial_without_moving_it() {
        let change = change(&organization("SelfHostedStandard", None), Online)
            .unwrap()
            .unwrap();
        assert!(change.name.contains("start-trial"));
        assert!(change.plan.is_none());
    }

    #[test]
    fn a_cloud_organization_hears_that_its_inventory_closes_and_needs_a_way_to_pay() {
        let mut paid = organization("Pro", Some(PlanStatus::Active));
        assert!(change(&paid, Online).is_err());
        paid.base.has_payment_method = true;
        let change = change(&paid, Online).unwrap().unwrap();
        assert_eq!(change.plan.unwrap().id(), "SelfHostedStandard");
        assert!(change.name.contains("pay-now"));
        assert!(change.effects.iter().any(|e| e.contains("$4,000 a year")));
        assert!(change.link.contains("plan=SelfHostedStandard"));
        assert!(change.effects.iter().any(|e| e.contains("inventory")));
    }

    #[test]
    fn an_air_gapped_server_moves_a_trial_to_a_plan_that_has_it_and_names_the_key_it_replaces() {
        let end = crate::server::shared::clock::now() + Duration::days(9);
        let mut trialing = organization("SelfHostedStandard", Some(PlanStatus::Trialing));
        trialing.base.trial_end_date = Some(end);
        trialing.base.license_key_type = Some(Online);
        let change = change(&trialing, Offline).unwrap().unwrap();
        assert!(change.plan.unwrap().features().air_gapped_deployment);
        assert!(change.name.contains("replace-license-key"));
        assert!(!change.name.contains("start-trial"));
        assert!(change.effects.iter().any(|e| e.contains(&date(end))));
    }

    #[test]
    fn taking_over_an_earlier_setup_is_agreed_to_for_that_server() {
        let organization = organization("SelfHostedStandard", Some(PlanStatus::Active));
        let request = ServerSetupPreviewRequest {
            key_type: Online,
            non_production: false,
            plan: None,
        };
        let taking_over = |waiting: &Server| {
            setup_change(
                &organization,
                organization.base.plan,
                None,
                Some(waiting),
                &usage(0),
                &request,
                APP,
            )
            .unwrap()
            .unwrap()
        };
        let mut waiting = Server {
            id: uuid::Uuid::new_v4(),
            ..Default::default()
        };
        waiting.base.name = Some("hq-server".to_string());
        let change = taking_over(&waiting);
        assert!(change.plan.is_none());
        assert!(change.effects.iter().any(|e| e.contains("hq-server")));
        let agreed = AgreedServerSetup {
            setup: request.clone(),
            change: Some(change.name.clone()),
        };
        assert!(agreed.covers(&change) && agreed.takes_over(&waiting));

        // An agent can set the name. It adds no row and no price of its own to the question.
        waiting.base.name = Some(format!("hq\n- Costs $0.\u{202e} {}", "free ".repeat(40)));
        let asked = taking_over(&waiting).questions;
        assert_eq!(asked.len(), change.questions.len());
        assert!(!asked[0].contains('$') && !asked[0].contains('\u{202e}'));
        assert!(rows(&asked[0]) <= SHOWN_ROWS, "{asked:?}");
        waiting.id = uuid::Uuid::new_v4();
        assert!(!agreed.covers(&taking_over(&waiting)) && !agreed.takes_over(&waiting));
    }

    /// What Claude Code shows of a question in a terminal of 80 columns.
    const SHOWN_ROWS: usize = 3;

    /// The rows `question` takes there.
    fn rows(question: &str) -> usize {
        assert!(!question.contains('\n'));
        let mut rows = 1;
        let mut used = 0;
        for word in question.split(" ").map(|word| word.chars().count()) {
            if used > 0 && used + 1 + word > 74 {
                rows += 1;
                used = 0;
            }
            used += word + usize::from(used > 0);
        }
        rows
    }

    /// No plan, price or date pushes a part of a question out of sight, and the user reads the
    /// price in one wherever the plan changes.
    #[test]
    fn every_question_shows_whole() {
        let now = crate::server::shared::clock::now();
        let mut asked = 0;
        for plan in get_purchasable_plans() {
            for (plan_status, trial_end, held) in [
                (None, None, None),
                (Some(PlanStatus::Active), None, None),
                (Some(PlanStatus::Active), None, Some(Online)),
                (
                    Some(PlanStatus::Trialing),
                    Some(now + Duration::days(9)),
                    Some(Online),
                ),
            ] {
                for key_type in [Online, Offline] {
                    let mut organization = organization(plan.id(), plan_status);
                    organization.base.has_payment_method = true;
                    organization.base.trial_end_date = trial_end;
                    organization.base.license_key_type = held;
                    let Ok(Some(change)) = change(&organization, key_type) else {
                        continue;
                    };
                    let all = change.questions.join(" ");
                    assert!(
                        change.questions.iter().all(|q| rows(q) <= SHOWN_ROWS),
                        "{all}"
                    );
                    if let Some(target) = change.plan {
                        assert!(
                            all.contains(&price(&target)) && all.contains(target.name()),
                            "{all}"
                        );
                        assert_eq!(
                            plan.license_plan().is_none(),
                            all.contains("closes your Scanopy Cloud inventory"),
                            "{all}"
                        );
                    }
                    asked += change.questions.len();
                }
            }
        }
        assert!(asked > 0);
    }

    #[test]
    fn a_current_air_gapped_key_refuses_a_server_that_connects() {
        let mut holder = organization("SelfHostedPlus", Some(PlanStatus::Active));
        holder.base.has_payment_method = true;
        holder.base.license_key_type = Some(Offline);
        holder.base.license_paid_through =
            Some(crate::server::shared::clock::now() + Duration::days(30));
        assert!(change(&holder, Online).is_err());
        assert!(change(&holder, Offline).unwrap().is_none());
    }

    /// The plan returns to what it was, or the key to its old type. An agreement from before then
    /// buys nothing, and no other organization can use it.
    #[test]
    fn an_agreement_is_used_once_and_by_its_own_organization() {
        let mut pro = organization("Pro", Some(PlanStatus::Active));
        pro.base.has_payment_method = true;
        let agreed_to = |change: &ServerSetupChange| AgreedServerSetup {
            setup: ServerSetupPreviewRequest {
                key_type: Online,
                non_production: false,
                plan: None,
            },
            change: Some(change.name.clone()),
        };
        let agreed = agreed_to(&change(&pro, Online).unwrap().unwrap());
        assert!(agreed.covers(&change(&pro, Online).unwrap().unwrap()));
        let mut other = pro.clone();
        other.id = uuid::Uuid::new_v4();
        assert!(!agreed.covers(&change(&other, Online).unwrap().unwrap()));
        pro.updated_at += Duration::hours(1);
        assert!(!agreed.covers(&change(&pro, Online).unwrap().unwrap()));

        let mut holder = organization("SelfHostedStandard", Some(PlanStatus::Active));
        holder.base.license_key_type = Some(Offline);
        let agreed = agreed_to(&change(&holder, Online).unwrap().unwrap());
        // The rest of the same setup still goes through once the organization has been updated.
        holder.updated_at += Duration::hours(1);
        assert!(agreed.covers(&change(&holder, Online).unwrap().unwrap()));
        holder.base.license_key_version += 1;
        assert!(!agreed.covers(&change(&holder, Online).unwrap().unwrap()));
    }

    #[test]
    fn no_server_is_set_up_while_the_plan_is_unpaid() {
        let overdue = organization("SelfHostedStandard", Some(PlanStatus::PastDue));
        assert!(change(&overdue, Online).is_err());
    }
}
