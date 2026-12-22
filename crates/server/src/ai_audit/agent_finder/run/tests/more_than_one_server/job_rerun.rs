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
        (
            "event-in-one-process",
            "an event inside one process (Node's `EventEmitter`, a Django signal)",
        ),
        (
            "never-delivered-again",
            "a queue that by its settings never delivers a started message again (RabbitMQ with `noAck`; Celery without `acks_late`, a retry or, on Redis or SQS, a delay longer than the visibility timeout",
        ),
        (
            "one-mail-at-the-end",
            "a handler of one queue message that sends one email or notice as its last step",
        ),
        ("same-end", "work that ends the same however often it runs"),
        (
            "provider-key",
            "an idempotency key made from the item (not a random one) and handed to a provider that honors it",
        ),
        (
            "key-that-expires",
            "for as long as the provider keeps it (Stripe may remove a key after 24 hours, so a job that can run again a day later needs a mark of its own as well)",
        ),
        (
            "one-delivery-queue",
            "a FIFO queue with a deduplication id whose handler deletes each message after its work and within the queue's own time, for a notice or a count that may be off by one",
        ),
        (
            "two-right-ways",
            "a saved mark or claim for each item that the next run checks",
        ),
        ("lock-while-running", "A lock that is held only while the job runs stops two runs at the same moment and not a second one later."),
        ("workflow-steps", "a workflow tool that saves each finished step"),
        ("team-notice", "a notice to the app's own team that may come twice"),
    ],
    says: &[
        "work that can really run twice",
        "sends, charges or adds up again",
        "also a claim that is only given back in a `catch`",
        "a FIFO queue whose handler you can't see",
        "not a charge, an order, points or stock: a handler that stops before the delete gets the message again",
        "the answer is \"not determined\" and no fault is asserted",
    ],
    fix: &[
        "save the mark in one transaction with it",
        "claim the item with the time",
        "set `sent_at` after the effect",
        "an old claim, which a later run takes, so the item isn't lost",
        "a stop at the wrong moment can still send one item twice. That is usually better than never.",
        "look a charge up at the provider before you repeat it a day later",
        "save the period in one transaction with the work",
        "Verify by running the job twice in a row and at the same moment and by stopping it between the claim and the effect",
    ],
    sources: &["kubernetes", "celery", "rabbitmq", "bullmq", "stripe", "sqs"],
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

/// A FIFO queue drops a message that is sent twice. Whether the work is done twice is settled by
/// the handler, and that one is not in the code.
#[tokio::test]
async fn a_fifo_queue_without_its_handler_is_not_settled() {
    let mut sender = cases(&RULE.bundles()[0])["one-delivery-queue"][1].clone();
    sender.retain(|(path, _)| path == "src/count-view.ts");
    let why = "The handler of the queue is not in the code.";
    RULE.holds_what_the_code_does_not_settle(sender, 6, why)
        .await;
}

/// What was wrong in the first version of the right twins: an item that is claimed and whose
/// process is stopped before the email was never sent.
#[test]
fn a_claim_in_a_right_twin_ends_by_itself() {
    let mut claims = 0;
    for bundle in RULE.bundles() {
        for (name, [_, right]) in cases(&bundle) {
            for (path, text) in right.iter().filter(|(_, t)| t.contains("claimed_at")) {
                claims += 1;
                assert!(
                    text.contains("interval '15 minutes'") || text.contains("minutes=15"),
                    "{name}: a claim in {path} never ends"
                );
            }
            assert!(
                !right.iter().any(|(_, t)| t.contains("= NULL WHERE id")),
                "{name}: gives a claim back only when the process is still there"
            );
        }
    }
    assert_eq!(claims, 6, "three twins in two languages");
}
