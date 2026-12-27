//! What a row says of itself in the detail pane: who found it, once and rightly, the code it is
//! about, its own problem as its headline and its review flags in words. The inspection
//! (`tests/fixtures/result-texts`) has a linter's row, a problem nobody settled, saved with the
//! older headline, and a row with a review flag; a finding typed in by hand is added to it.

use serde_json::json;

use super::review_queue_parity::{pick_order, wait_flat};
use super::support::{js_str, Seed, SeededProject, Stack};

const SEED: Seed = Seed::variant("base")
    .with_fixture("result-texts")
    .then(add_a_finding_by_hand);

fn add_a_finding_by_hand(project: &SeededProject) {
    project.post(
        &format!("/api/projects/{}/added-findings", project.project),
        &json!({
            "repo": "acme/portal", "path": "src/invoice/pdf.ts", "line": 21,
            "rule_id": "ARCH-SERVER-AUTHZ-1", "severity": "medium",
            "snippet": "return invoices.pdf(id);",
            "headline": "An invoice opens without a check of its owner",
            "detail": "Anyone with the number of an invoice can open it.",
            "kind": { "kind": "defect" }, "reason": "seen while reading", "by": "the reviewer"
        }),
    );
}

/// Open the row at `place` and wait until its pane holds `text`; the pane's whole text.
pub(super) fn pane_of(stack: &Stack, place: &str, text: &str) -> String {
    stack.click(".site-row .col-loc", place);
    let shows = |sel: &str, what: &str| format!("T.has({}, {})", js_str(sel), js_str(what));
    stack.wait_for(
        &format!("the pane of {place} to say {text}"),
        &format!(
            "{} && {}",
            shows(".site-detail .site-detail-where", place),
            shows(".site-detail", text)
        ),
    );
    stack.text(".site-detail")
}

#[test]
fn a_row_says_who_found_it_what_is_wrong_and_which_code() {
    let stack = Stack::open(SEED);
    pick_order(&stack, "flat");
    wait_flat(&stack);

    // The linter's row: found by the linter, said once, with the code and no doubt of a model.
    let linter = pane_of(&stack, "src/cart/total.ts:14", "found by eslint");
    assert!(!linter.contains("engine verified"), "{linter}");
    assert!(!linter.contains("Model only"), "{linter}");
    let code = stack.text(".site-detail .pane-snippet");
    assert_eq!(code.trim(), "const total: any = load(cart);");

    // The finding typed in by hand is the reviewer's.
    let by_hand = pane_of(&stack, "src/invoice/pdf.ts:21", "found by the reviewer");
    assert!(!by_hand.contains("engine verified"), "{by_hand}");

    // The unsettled problem is headed by the problem; that nobody settled it is said beside it.
    let headline = "The refund route does not check the role";
    let unsettled = pane_of(&stack, "src/refund/route.ts:30", headline);
    assert!(
        unsettled.contains("no later step settled it"),
        "{unsettled}"
    );
    // The source file of the fixture holds the row's snippet, so only the texts above the code count.
    let (texts, _) = unsettled.split_once("\nWhere\n").expect("the code part");
    assert!(
        !texts.contains("A problem seen outside its part"),
        "{texts}"
    );

    // A review flag is read in words.
    let flagged = pane_of(&stack, "src/share/links.ts:12", "found by the AI reviewer");
    assert!(flagged.contains("Wording flags"), "{flagged}");
    assert!(!flagged.contains("fix_ungrounded"), "{flagged}");
    stack.assert_no_model_calls();
}
