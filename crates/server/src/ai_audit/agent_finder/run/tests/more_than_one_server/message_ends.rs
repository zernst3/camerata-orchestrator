//! `ARCH-MESSAGE-BOTH-ENDS-1`: every message that is sent has code that handles it.

use super::*;

const RULE: Spec = Spec {
    id: "ARCH-MESSAGE-BOTH-ENDS-1",
    kind: RuleKind::Defect,
    severity: ["low", "medium"],
    folder: "more_than_one_server",
    samples: "message_ends",
    settled_by: &[
        ("nobody-handles", "a name that is sent and that no inspected code handles"),
        ("nobody-sends", "a handler for a name that nothing sends"),
        ("spelled-differently", "Two names that differ only in spelling are one problem with both places"),
        ("shared-constant", "names that match, also through a shared constant"),
        ("handler-for-a-pattern", "a handler for all names or for a pattern that fits"),
        ("name-of-the-platform", "a name that the platform, the browser, the framework or a library sends or handles itself"),
        ("built-at-run-time", "a name that is built at run time"),
        ("two-right-ways", "These are correct and not a fault"),
        ("outside-system", "an outside system on the other side (a payment provider, an analytics service, a mobile app)"),
    ],
    says: &[
        "There the answer is \"not compared\" with the reason, and no fault is asserted.",
        "and a repository or a part of the code that you can't see",
    ],
    fix: &[
        "Ask first which side is out of date",
        "write the name once as a shared constant",
        "Verify by sending the message once",
    ],
    sources: &["nodejs.org", "rabbitmq"],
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
async fn a_name_for_an_outside_system_is_not_compared() {
    let text = "import { bus } from \"./bus\";\n\nexport async function shipped(orderId: string) {\n  await bus.publish(\"partner.order.shipped\", { orderId });\n}\n";
    let files: Files = vec![("src/shipped.ts".to_string(), text.to_string())];
    let why = "Not compared: the partner's system is not part of this inspection.";
    RULE.holds_what_the_code_does_not_settle(files, 4, why)
        .await;
}

#[tokio::test]
async fn a_name_written_differently_is_reported_here_and_not_as_a_repeated_value() {
    let text = "bus.on(\"order.paid\", ship);\nbus.emit(\"order.payed\", order);\n";
    assert_eq!(
        RULE.beside("ARCH-SHARED-CONSTANT-1", "src/orders.ts", text, 2)
            .await,
        RULE.id
    );
}

#[tokio::test]
async fn the_check_of_governed_runs_stays_opt_in_and_this_rule_reports() {
    let corpus = shipped().await;
    let older = "INTEGRATION-EVENT-WIRING-1";
    assert!(corpus.get_by_id(older).unwrap().is_opt_in_only());
    let text = "bus.on(\"order.paid\", ship);\nbus.emit(\"order.refunded\", order);\n";
    RULE.reports_beside_a_rule_that_only_describes_a_choice(older, older, "src/orders.ts", text, 2)
        .await;
}
