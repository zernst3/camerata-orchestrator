//! `ARCH-JOB-SAFE-RERUN-1`: a job or a message handler can run twice without doing its work twice.

use super::*;

const RULE: Spec = Spec {
    id: "ARCH-JOB-SAFE-RERUN-1",
    kind: RuleKind::Defect,
    severity: ["medium", "high"],
    folder: "more_than_one_server",
    samples: "job_rerun",
    settled_by: &[
        ("nightly-invoices", "A schedule can fire twice"),
        ("message-again", "a queue can deliver a message again"),
        (
            "runs-overlap",
            "a record or a lock for the period that stays after the run",
        ),
        ("mark-after-the-run", "saves that only after the whole run"),
        ("same-end", "work that ends the same however often it runs"),
        (
            "provider-key",
            "an idempotency key made from the item (not a random one) and handed to a provider that honors it",
        ),
        (
            "one-delivery-queue",
            "a queue that promises one delivery and is set up for it",
        ),
        (
            "two-right-ways",
            "a saved mark for each item that the next run checks",
        ),
        ("lock-while-running", "A lock that is held only while the job runs stops two runs at the same moment and not a second one later."),
        ("workflow-steps", "a workflow tool that saves each finished step"),
        ("team-notice", "a notice to the app's own team that may come twice"),
    ],
    says: &[
        "sends, charges or adds up again",
        "the answer is \"not determined\" and no fault is asserted",
    ],
    fix: &[
        "together with the effect",
        "claim the item in one step",
        "Give the claim back when the work fails",
        "save the period in one transaction with the work",
        "Verify by running the job twice in a row and at the same moment",
    ],
    sources: &["kubernetes", "celery", "rabbitmq", "bullmq"],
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
async fn a_mark_that_may_be_saved_elsewhere_is_not_ruled_out() {
    let text = "import { sendDue } from \"@acme/invoices\";\n\nexport async function nightly() {\n  await sendDue();\n}\n";
    let files: Files = vec![("src/jobs/nightly.ts".to_string(), text.to_string())];
    let why = "The package that sends the invoices is not in the code.";
    RULE.holds_what_the_code_does_not_settle(files, 4, why)
        .await;
}

#[tokio::test]
async fn a_payment_event_is_reported_by_the_older_rule() {
    let older = "ARCH-WEBHOOK-EVENT-DEDUP-1";
    let text = "export async function onPaid(event: PaymentEvent) {\n  await db.wallet.update({ where: { id: event.wallet }, data: { cents: { increment: event.cents } } });\n}\n";
    assert_eq!(RULE.beside(older, "src/paid.ts", text, 2).await, older);
}

#[tokio::test]
async fn an_endpoint_that_is_called_again_is_reported_by_the_older_rule() {
    let older = "ARCH-IDEMPOTENCY-KEYS-1";
    let text = "export async function POST(request: Request) {\n  await sendInvoice(await request.json());\n  return new Response(null, { status: 204 });\n}\n";
    let path = "src/app/api/invoices/route.ts";
    assert_eq!(RULE.beside(older, path, text, 2).await, older);
}
