//! ARCH-SINGLE-SOURCE-LOGIC-1 calls copies in programs that cannot import from each other correct.
//! A decision may be a price, so the rows stay and are held for a person.

use super::*;

const RULE: CloneRule = CloneRule::SingleSourceLogic;

#[tokio::test]
async fn copies_in_an_edge_function_and_the_app_are_held_and_not_asserted() {
    let all = files(&[
        ("src/cart/total.ts", &discount("applyDiscount", "0.2")),
        (
            "supabase/functions/pay/index.ts",
            &discount("quoteTotal", "0.15"),
        ),
    ]);
    let stub = StubJudge::answering(RULE.affirmative_word(), "the premium discount calculation");
    let outcome = judge(Some(&stub), &all, set_for(&all, &[RULE])).await;
    assert_eq!(outcome.findings.len(), 2, "{:#?}", outcome.findings);
    for f in &outcome.findings {
        assert!(f.needs_review);
        assert_eq!(f.confidence.as_deref(), Some("needs-review"));
        assert_eq!(f.severity, "medium");
        assert!(
            f.detail
                .contains("The rule text calls this correct because"),
            "{}",
            f.detail
        );
        assert!(f.detail.contains("`0.15`"), "{}", f.detail);
        assert!(!f.detail.contains("Implement it once"), "{}", f.detail);
    }
}

#[tokio::test]
async fn copies_in_one_program_are_still_asserted() {
    let all = discount_repo("0.2", "0.15");
    let stub = StubJudge::answering(RULE.affirmative_word(), "the premium discount calculation");
    let outcome = judge(Some(&stub), &all, set_for(&all, &[RULE])).await;
    assert_eq!(outcome.findings.len(), 2);
    for f in &outcome.findings {
        assert!(!f.needs_review);
        assert_eq!(f.severity, "high");
    }
}
