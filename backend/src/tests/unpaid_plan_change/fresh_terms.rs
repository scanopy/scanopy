//! Changing the plan of a subscription billed by invoice, or leaving a license whose air-gapped key
//! is current: which changes start a fresh term, and what the customer pays for them.

use super::*;

/// An org that holds an air-gapped key pays for a full term when it moves to a cloud plan. When
/// Stripe's answer is lost and the buyer tries again, before the webhook moves the org's plan, the
/// repeat charges the difference, which is nothing, and not a second term.
#[tokio::test]
async fn a_repeated_move_off_an_air_gapped_license_charges_one_term() {
    let org = org_with_air_gapped_key(PlanStatus::Active, |stripe| stripe.card_works = true).await;
    for _ in 0..2 {
        org.go_yearly().await.unwrap();
        let charged = org.stripe.lock().unwrap().charged_for_changes();
        assert_eq!(charged, pro(YEARLY).config().base_cents);
    }
}

#[tokio::test]
async fn a_declined_move_off_an_air_gapped_license_charges_one_term_when_retried() {
    let org = org_with_air_gapped_key(PlanStatus::Active, |_| {}).await;
    org.go_yearly().await.unwrap_err();
    org.stripe.lock().unwrap().card_works = true;
    org.go_yearly().await.unwrap();

    assert_eq!(org.status(CHANGE), "void");
    let charged = org.stripe.lock().unwrap().charged_for_changes();
    assert_eq!(charged, pro(YEARLY).config().base_cents);
}

#[tokio::test]
async fn a_trial_with_an_air_gapped_key_moves_to_cloud_and_continues() {
    let org = org_with_air_gapped_key(PlanStatus::Trialing, |stripe| {
        stripe.subscription["status"] = "trialing".into();
    })
    .await;
    org.go_yearly().await.unwrap();
    let stripe = org.stripe.lock().unwrap();
    assert_eq!(stripe.last_update("proration_behavior"), Some("none"));
    assert_eq!(stripe.charged_for_changes(), 0);
}

/// The first move's invoice was never paid, so the next change credits none of it.
#[tokio::test]
async fn a_change_replaces_an_unpaid_invoice_for_a_whole_term() {
    let org = org_with_air_gapped_key(PlanStatus::Active, Stripe::sends_invoices).await;
    org.go_yearly().await.unwrap();
    assert_eq!(org.status(CHANGE), "open");

    org.change_to(pro(MONTHLY)).await.unwrap();
    assert_eq!(org.status(CHANGE), "void");
    let charged = org.stripe.lock().unwrap().charged_for_changes();
    assert_eq!(charged, pro(MONTHLY).config().base_cents);
}

/// The unpaid license invoice is voided before the change, and stays void when the change fails.
#[tokio::test]
async fn a_retry_after_a_failed_change_credits_no_unpaid_license() {
    let org = org_on_pro(PlanStatus::Active, |stripe| {
        stripe.sells(get_self_hosted_plus_plan());
        stripe.sends_invoices();
        stripe.add_invoice(RENEWAL, "subscription_cycle", "open");
        stripe.sell_plus(RENEWAL);
        stripe.refuses_updates = true;
    })
    .await;
    org.go_yearly().await.unwrap_err();
    assert_eq!(org.status(RENEWAL), "void");

    org.stripe.lock().unwrap().refuses_updates = false;
    org.go_yearly().await.unwrap();
    let charged = org.stripe.lock().unwrap().charged_for_changes();
    assert_eq!(charged, pro(YEARLY).config().base_cents);
}

/// The open invoice credits the term that was paid. Voided, that credit would be lost. A revision
/// of it made in Stripe has another billing reason.
#[tokio::test]
async fn an_unpaid_difference_is_paid_before_the_next_change() {
    let org = org_on_pro(PlanStatus::Active, Stripe::sends_invoices).await;
    org.go_yearly().await.unwrap();
    org.stripe.lock().unwrap().invoice(CHANGE)["billing_reason"] = "manual".into();

    let error = org.go_yearly().await.unwrap_err();
    assert!(matches!(
        code(error),
        Some(ErrorCode::BillingPaymentUnfinished { .. })
    ));
    assert_eq!(org.status(CHANGE), "open");
    org.stripe.lock().unwrap().pay(CHANGE);
    org.change_to(pro(MONTHLY)).await.unwrap();
    // Back on the plan that was paid for, at no cost.
    assert_eq!(org.stripe.lock().unwrap().charged_for_changes(), 0);
}

/// No later invoice carries the credit of a voided one, so neither a fresh term nor a proration
/// would charge the right amount.
#[tokio::test]
async fn a_change_after_a_voided_difference_is_left_to_a_person() {
    let org = org_on_pro(PlanStatus::Active, Stripe::sends_invoices).await;
    org.go_yearly().await.unwrap();
    org.stripe.lock().unwrap().void(CHANGE);

    let (refused, log) = logged(tracing::Level::ERROR, org.change_to(pro(MONTHLY))).await;
    refused.unwrap_err();
    assert!(log.contains(&org.org_id.to_string()), "{log}");
    assert_eq!(org.stripe.lock().unwrap().updates.len(), 1);
}

/// Stripe puts the credit for a removed seat on the next invoice, whatever that one bills.
#[tokio::test]
async fn a_seat_credit_leaves_a_whole_term_replaceable() {
    let org = org_with_air_gapped_key(PlanStatus::Active, Stripe::sends_invoices).await;
    org.go_yearly().await.unwrap();
    {
        let mut stripe = org.stripe.lock().unwrap();
        let lines = stripe.invoice(CHANGE)["lines"]["data"]
            .as_array_mut()
            .unwrap();
        let mut credit = lines[0].clone();
        credit["amount"] = (-1_000).into();
        lines.push(credit);
    }

    org.change_to(pro(MONTHLY)).await.unwrap();
    assert_eq!(org.status(CHANGE), "void");
}

/// The subscription still says that its last change was prorated, but a renewal bills a whole term.
#[tokio::test]
async fn an_unpaid_renewal_after_a_prorated_change_is_replaced() {
    let org = org_on_pro(PlanStatus::Active, Stripe::sends_invoices).await;
    org.go_yearly().await.unwrap();
    {
        let mut stripe = org.stripe.lock().unwrap();
        assert_eq!(
            stripe.last_update("proration_behavior"),
            Some("always_invoice")
        );
        stripe.pay(CHANGE);
        stripe.add_invoice(RENEWAL, "subscription_cycle", "open");
    }

    org.change_to(pro(MONTHLY)).await.unwrap();
    assert_eq!(org.status(RENEWAL), "void");
    assert_eq!(org.status(NEXT_CHANGE), "open");
    // That change billed a whole term too, so the next one replaces its invoice.
    let stripe = org.stripe.lock().unwrap();
    assert_eq!(stripe.last_update("proration_behavior"), Some("none"));
    let metadata = &stripe.subscription["metadata"];
    assert_eq!(metadata["scanopy_credited_old_plan"], "false");
}

/// A subscription that ends before its invoice is due leaves the invoice open.
#[tokio::test]
async fn a_change_voids_the_license_invoice_of_an_ended_subscription() {
    const ENDED: &str = "in_ended";
    let org = org_on_pro(PlanStatus::Active, |stripe| {
        stripe.sells(get_self_hosted_plus_plan());
        stripe.sends_invoices();
        stripe.add_invoice(ENDED, "subscription_create", "open");
        stripe.sell_plus(ENDED);
        stripe.invoice(ENDED)["parent"]["subscription_details"]["subscription"] =
            "sub_ended".into();
        stripe.subscription["latest_invoice"] = "in_paid".into();
    })
    .await;
    org.go_yearly().await.unwrap();
    assert_eq!(org.status(ENDED), "void");
    let stripe = org.stripe.lock().unwrap();
    assert_eq!(
        stripe.last_update("proration_behavior"),
        Some("always_invoice")
    );
}
