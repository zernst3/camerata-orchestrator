//! `ARCH-EXTERNAL-EFFECT-RECORDED-1`: what was done at another service can always be found again.

use super::*;

const RULE: Spec = Spec {
    id: "ARCH-EXTERNAL-EFFECT-RECORDED-1",
    kind: RuleKind::Defect,
    severity: ["medium", "high"],
    folder: "outside_services",
    samples: "effects_recorded",
    settled_by: &[
        ("charge-then-save", "a charge"),
        ("account-then-save", "an account"),
        ("order-then-save", "an order"),
        ("saved-first", "a record saved before the call as in progress, together with something that settles or shows the open ones"),
        ("webhook-creates-it", "a webhook that creates or corrects the record from what the provider reports"),
        ("regular-comparison", "a regular comparison with the provider"),
        ("repeated-until-saved", "work that something repeats until it is saved, with a key or an id that keeps the provider from doing it twice"),
        ("filled-in-later", "a later step that notices the missing record and creates it, such as the first sign in for an account at the sign in service"),
        ("taken-back", "a `catch` that takes the effect back when the save fails or notes it with the provider's id for a person to settle"),
        ("nothing-caused-yet", "a call that hasn't caused anything yet, such as opening a payment page that the customer still has to confirm"),
        ("harmless-when-lost", "an effect that does no harm when it is lost (an email, a notice, a cleared cache, a stored file that no record names, an empty customer record at a payment provider, an answer, a text or a picture of a service paid by the call, such as an AI model, that can be asked for again)"),
        ("answer-asked-again", "a picture of a service paid by the call, such as an AI model, that can be asked for again"),
        ("two-right-ways", "These are correct and not a fault"),
    ],
    says: &[
        "One action is one problem, at the call.",
        "the answer is \"not determined\" and no fault is asserted",
        "A payment that nothing ever compares with the provider is covered by the convention on comparing payments",
    ],
    fix: &[
        "Save the intent before the call",
        "as the idempotency key where the provider honors one",
        "looks each one up at the provider",
        "\"Not found\" isn't yet \"failed\"",
        "Never repeat a charge or an order only because the row is still open",
        "Verify by stopping the process right after the call",
    ],
    sources: &[
        "fulfillment",
        "error-low-level",
        "metadata",
    ],
};

#[tokio::test]
async fn the_rule_has_its_shape_its_fix_and_its_sources() {
    RULE.has_its_shape().await;
}

#[test]
fn every_line_of_the_brief_has_a_planted_case_and_a_right_twin_in_both_languages() {
    RULE.has_a_planted_case_and_a_right_twin_for_every_line();
}

#[tokio::test]
async fn the_finder_is_sent_the_words_that_settle_each_case_by_default() {
    RULE.is_sent_to_the_finder_by_default().await;
}

#[tokio::test]
async fn a_planted_case_is_one_problem_and_the_right_twin_is_none() {
    RULE.reports_one_problem_and_nothing_for_the_right_twin()
        .await;
}

#[test]
fn no_checker_reports_a_right_twin() {
    RULE.has_right_twins_that_no_checker_reports();
}

#[tokio::test]
async fn the_text_stays_short_enough_to_send_with_every_part() {
    RULE.stays_short().await;
}

#[tokio::test]
async fn a_provider_whose_webhook_may_be_elsewhere_is_not_settled() {
    let text = "export async function pay(cart: Cart) {\n  const paid = await gateway.charge(cart.total, { notifyUrl: process.env.HOOKS_URL });\n  await saveOrder(cart, paid.id);\n}\n";
    let files: Files = vec![("src/pay.ts".to_string(), text.to_string())];
    let why = "The address that the provider reports to is not in the code.";
    RULE.holds_what_the_code_does_not_settle(files, 2, why)
        .await;
}

#[tokio::test]
async fn a_payment_that_nothing_compares_is_reported_by_the_older_rule() {
    let older = "ARCH-PAYMENT-RECONCILIATION-1";
    let text = "export async function pay(cart: Cart) {\n  const paid = await gateway.charge(cart.total);\n  await saveOrder(cart, paid.id);\n}\n";
    assert_eq!(RULE.beside(older, "src/pay.ts", text, 2).await, older);
}

#[tokio::test]
async fn several_saves_in_the_apps_own_database_stay_with_their_rule() {
    let older = "ARCH-MULTI-WRITE-ATOMIC-1";
    let text = "export async function place(cart: Cart) {\n  const order = await orders.create({ data: { cart: cart.id } });\n  await lines.createMany({ data: cart.lines });\n}\n";
    assert_eq!(RULE.beside(older, "src/order.ts", text, 2).await, RULE.id);
}
