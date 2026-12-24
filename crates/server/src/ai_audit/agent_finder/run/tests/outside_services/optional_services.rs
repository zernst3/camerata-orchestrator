//! `ARCH-OPTIONAL-SERVICE-FAILURE-1`: a service the action doesn't need can't stop the action.

use super::*;

const RULE: Spec = Spec {
    id: "ARCH-OPTIONAL-SERVICE-FAILURE-1",
    kind: RuleKind::DefaultWithExceptions,
    severity: ["low", "medium"],
    folder: "outside_services",
    samples: "optional_services",
    settled_by: &[
        ("analytics-at-sign-up", "a call to analytics"),
        ("notice-to-the-team", "a notification"),
        ("recommendations-on-a-page", "leaves the page empty"),
        ("search-index", "a search index"),
        ("all-at-once", "inside one `Promise.all` or `asyncio.gather` with the data that the page needs"),
        ("really-needed", "a service that the action really needs, such as the charge in a payment, the email with a login code, a check for permission or a check against misuse"),
        ("caught-and-noted", "a failure that is caught and passed over, because the action goes on"),
        ("after-the-answer", "work that a queue or the platform's own way to work after the answer takes over"),
        ("does-not-throw", "a call that reports its failure in its result and doesn't throw (as the Supabase client does)"),
        ("error-boundary", "a page that shows its other parts through an error boundary around the extra one"),
        ("two-right-ways", "These are correct and not a fault"),
    ],
    says: &[
        "shows it as failed after it was saved",
        "One action is one problem with its places.",
        "the answer is \"not determined\" and no fault is asserted",
    ],
    fix: &[
        "catch it around that one call",
        "note it with enough detail",
        "do the work after the answer",
        "Give the call a short time limit as well",
        "Verify in a test environment: point the call at a test address that fails and then at one that never answers",
    ],
    sources: &[
        "promise/all",
        "after.mdx",
        "background-tasks",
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
async fn a_function_that_may_handle_its_own_failure_is_not_settled() {
    let text = "import { track } from \"@acme/analytics\";\n\nexport async function signUp(email: string) {\n  await createUser(email);\n  await track(\"signed up\");\n}\n";
    let files: Files = vec![("src/sign-up.ts".to_string(), text.to_string())];
    let why = "The package that sends the event is not in the code, so whether it handles a failure is open.";
    RULE.holds_what_the_code_does_not_settle(files, 5, why)
        .await;
}

#[tokio::test]
async fn a_rejection_that_nobody_waits_for_is_reported_by_the_older_rule() {
    let older = "JAVASCRIPT-ASYNC-REJECTION-HANDLED-1";
    let text = "export function Like({ id }: { id: string }) {\n  const like = async () => {\n    await fetch(`/api/like/${id}`, { method: \"POST\" });\n  };\n  return <button onClick={like}>Like</button>;\n}\n";
    assert_eq!(RULE.beside(older, "src/button.tsx", text, 3).await, older);
}

#[tokio::test]
async fn a_failure_that_vanishes_in_csharp_is_reported_by_the_older_rule() {
    let older = "CSHARP-NO-SWALLOWED-EXCEPTIONS-1";
    let text = "public async Task SignUp(string email)\n{\n    await users.Create(email);\n    try { await analytics.Track(\"signed up\"); } catch { }\n}\n";
    assert_eq!(RULE.beside(older, "src/SignUp.cs", text, 4).await, older);
}
