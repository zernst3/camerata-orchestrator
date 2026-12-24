//! `ARCH-RETRY-BOUNDED-1`: a repeated try has a limit and waits longer each time.

use super::*;

const RULE: Spec = Spec {
    id: "ARCH-RETRY-BOUNDED-1",
    kind: RuleKind::DefaultWithExceptions,
    severity: ["low", "medium"],
    folder: "outside_services",
    samples: "call_retries",
    settled_by: &[
        ("without-an-end", "goes on without an end"),
        ("at-once", "tries again and again with no wait"),
        ("answer-that-stays", "repeats a request after an answer that will never change, such as 400, 401, 403 or 404"),
        ("library-set-to-forever", "A plain `@retry` of Tenacity is such code: it tries forever without a wait."),
        ("same-wait", "a small number of tries with a wait, also one that stays the same"),
        ("wait-from-the-answer", "a wait that the answer names (`Retry-After`)"),
        ("library-does-it", "a library or a provider's package that tries again itself"),
        ("queue-tries", "a queue, a scheduler or a workflow tool with its own number of tries"),
        ("handed-straight-back", "a failed message that is handed straight back to its queue"),
        ("next-run-takes-it", "a job on a schedule that takes up at its next run what is still open"),
        ("new-token", "one more try after something was put right, such as a new token after a 401"),
        ("database-conflict", "a transaction that is repeated a few times after a conflict in the database"),
        ("not-a-failed-call", "a loop that isn't a repeated failure"),
        ("two-right-ways", "These are correct and not a fault"),
    ],
    says: &[
        "a start that waits for the app's own database",
        "One loop is one problem.",
        "the answer is \"not determined\" and no fault is asserted",
        "is covered by the convention on idempotency keys",
    ],
    fix: &[
        "three to five tries",
        "a wait that doubles each time",
        "Stop at once at an answer that stays the same",
        "`Retry-After`",
        "Verify by calling a test server that always fails and confirming that the calls end",
    ],
    sources: &[
        "tenacity",
        "stripe",
        "429",
        "celery",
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
async fn a_helper_that_decides_about_the_next_try_is_not_settled() {
    let text = "import { withRetry } from \"@acme/calls\";\nimport { readRates } from \"./bank\";\n\nexport const rates = () => withRetry(readRates);\n";
    let files: Files = vec![("src/rates.ts".to_string(), text.to_string())];
    let why = "The helper that decides about the next try is not in the code.";
    RULE.holds_what_the_code_does_not_settle(files, 4, why)
        .await;
}

#[tokio::test]
async fn a_charge_that_is_repeated_without_a_key_is_reported_by_the_older_rule() {
    let older = "ARCH-IDEMPOTENCY-KEYS-1";
    let text = "export async function charge(card: string, cents: number) {\n  while (true) {\n    const paid = await gateway.charge({ card, cents }).catch(() => null);\n    if (paid) return paid;\n  }\n}\n";
    assert_eq!(RULE.beside(older, "src/charge.ts", text, 3).await, older);
}
