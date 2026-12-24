//! What a failed payment reports, and what it leaves of the plan.

use super::*;

#[tokio::test]
async fn a_declined_plan_change_leaves_the_org_as_it_was() {
    let org = org_on_pro(PlanStatus::Active, |_| {}).await;

    let error = org.go_yearly().await.unwrap_err();
    assert!(matches!(code(error), Some(ErrorCode::BillingCardDeclined)));
    org.report_subscription().await;
    let failed = org.read(CHANGE);
    org.billing
        .handle_invoice_payment_failed(failed.clone())
        .await
        .unwrap();
    org.billing
        .handle_invoice_payment_action_required(failed)
        .await
        .unwrap();
    assert_eq!(org.plan().await, (pro(MONTHLY), Some(PlanStatus::Active)));

    // Paid later on Stripe's page, with the app closed.
    org.pay(CHANGE).await;
    org.report_subscription().await;
    assert_eq!(org.plan().await, (pro(YEARLY), Some(PlanStatus::Active)));
}

#[tokio::test]
async fn a_failed_renewal_makes_the_org_past_due_beside_a_waiting_change() {
    let org = org_on_pro(PlanStatus::Active, |stripe| stripe.overdue()).await;
    org.go_yearly().await.unwrap_err();

    org.billing
        .handle_invoice_payment_failed(org.read(CHANGE))
        .await
        .unwrap();
    assert_eq!(org.plan().await.1, Some(PlanStatus::Active));
    org.billing
        .handle_invoice_payment_failed(org.read(RENEWAL))
        .await
        .unwrap();
    assert_eq!(org.plan().await.1, Some(PlanStatus::PastDue));
}

/// Stripe sends an event again when our answer to it was lost. A later attempt has a new charge,
/// and one the customer makes leaves Stripe's count of attempts as it is.
#[tokio::test]
async fn a_failed_payment_event_sent_again_reports_nothing() {
    let org = org_on_pro(PlanStatus::Active, |stripe| stripe.overdue()).await;
    let mut events = billing_events(&org.state);
    for (charge, attempts, reported) in [
        ("ch_1", 1, 1),
        ("ch_1", 1, 0),
        ("ch_2", 1, 1),
        ("ch_3", 2, 1),
        ("ch_3", 2, 0),
    ] {
        {
            let mut stripe = org.stripe.lock().unwrap();
            let invoice = stripe.invoice(RENEWAL);
            invoice["attempt_count"] = attempts.into();
            let payment = &mut invoice["payments"]["data"][0]["payment"];
            payment["payment_intent"]["latest_charge"] = charge.into();
        }
        org.billing
            .handle_invoice_payment_failed(org.read(RENEWAL))
            .await
            .unwrap();
        let count = published(&mut events, |operation| {
            matches!(operation, BillingOperation::PaymentFailed { .. })
        });
        assert_eq!(count, reported, "{charge}, attempt {attempts}");
    }
}
