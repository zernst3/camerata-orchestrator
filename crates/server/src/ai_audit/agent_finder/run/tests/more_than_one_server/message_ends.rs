//! `ARCH-MESSAGE-BOTH-ENDS-1`: every message that is sent has code that handles it.

use super::*;
use crate::onboard::Finding;

const RULE: Spec = Spec {
    id: "ARCH-MESSAGE-BOTH-ENDS-1",
    kind: RuleKind::Defect,
    severity: ["low", "medium"],
    folder: "more_than_one_server",
    samples: "message_ends",
    settled_by: &[
        ("nobody-handles", "a name that is sent and that no inspected code handles"),
        ("nobody-sends", "a handler for a name that nothing sends"),
        ("only-a-test-sends", "A handler that only a test sends to counts as one that nothing sends to."),
        ("spelled-differently", "Two names that differ only in spelling are one problem with both places"),
        ("shared-constant", "names that match, also through a shared constant"),
        ("handler-for-a-pattern", "a handler for all names or for a pattern that fits"),
        ("name-of-the-platform", "a name that the platform, the browser, the framework or a library sends or handles itself"),
        ("built-at-run-time", "a name that is built at run time"),
        ("component-offers", "an event that a package or a component offers to those who use it (`emit` in Vue, `@Output()` in Angular)"),
        ("started-from-outside", "a job that is started from outside the code (a schedule kept in the database, the host's cron, an admin page, a console)"),
        ("two-right-ways", "These are correct and not a fault"),
        ("outside-system", "an outside system on the other side (a payment provider, an analytics service, a mobile app)"),
    ],
    says: &[
        "a table of handlers with the event names as keys",
        "low when the event only announces something",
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

/// A run in two parts: the sender is in one, the other part is `other`, and the joining step
/// answers with `joined`. Gives the rows and what the joining step was handed.
async fn read_in_two_parts(other: &str, joined: Vec<Value>) -> (Vec<Finding>, String) {
    struct Keeps(ByPiece, std::sync::Mutex<String>);
    #[async_trait::async_trait]
    impl PieceAgent for Keeps {
        async fn run(
            &self,
            room: &Room,
            brief: &str,
            limits: &PieceLimits,
        ) -> anyhow::Result<AgentRun> {
            if !room.extra_files().is_empty() {
                let cards = room
                    .file_pairs()
                    .into_iter()
                    .find(|(path, _)| path.ends_with("joints/cards.md"));
                *self.1.lock().unwrap() = cards.expect("the cards are handed over").1;
            }
            self.0.run(room, brief, limits).await
        }

        async fn follow_up(
            &self,
            room: &Room,
            prior: &AgentRun,
            turn: &FollowUp,
            limits: &PieceLimits,
        ) -> anyhow::Result<AgentRun> {
            self.0.follow_up(room, prior, turn, limits).await
        }
    }
    let files: Files = vec![
        ("src/a.ts".into(), SENDER.into()),
        ("src/b.ts".into(), other.into()),
    ];
    let open = json!({"rule": RULE.id, "answer": "not_a_problem_here",
        "place": {"path": "src/a.ts", "line": 4},
        "reason": "No handler for order.paid is in this part."});
    let mut first = full_script(&[("src/a.ts", 5)], vec![], vec![], vec![open]);
    for step in &mut first {
        if let ScriptStep::Write { path, text } = step {
            if path.ends_with("card.md") {
                *text = "Open question: who handles order.paid, sent at src/a.ts:4?".into();
            }
        }
    }
    let lines = other.lines().count();
    let clean = vec![answer_clean(RULE.id, "src/b.ts", 1)];
    let second = full_script(&[("src/b.ts", lines)], vec![], vec![], clean);
    let joints = vec![
        out("problems-1.json", &Value::Array(joined)),
        out("leads-answers.json", &json!([])),
    ];
    let agent = Keeps(
        ByPiece::new(vec![
            ("src/a.ts", ScriptedAgent::new(first)),
            ("src/b.ts", ScriptedAgent::new(second)),
            ("joints", ScriptedAgent::new(joints)),
        ]),
        std::sync::Mutex::default(),
    );
    let corpus = shipped().await;
    let mut in_two = options();
    in_two.force_pieces = Some(2);
    let rules = rules_named(&corpus, &[RULE.id]);
    let (rows, _, _, failed, _, _) = run_with(&agent, &files, &rules, &corpus, &in_two).await;
    assert!(failed.is_empty(), "{failed:?}");
    let cards = agent.1.lock().unwrap().clone();
    (rows, cards)
}

const SENDER: &str = "import { bus } from \"./bus\";\n\nexport async function paid(orderId: string) {\n  await bus.publish(\"order.paid\", { orderId });\n}\n";

#[tokio::test]
async fn a_handler_in_another_part_leaves_no_row() {
    let handler = "import { bus } from \"./bus\";\n\nbus.subscribe(\"order.paid\", sendThanks);\n";
    let (rows, cards) = read_in_two_parts(handler, vec![]).await;
    assert!(cards.contains("who handles order.paid"), "{cards}");
    assert!(rows.is_empty(), "{rows:?}");
}

/// The joining step has no list of rules, so the row carries a general label and not yet this
/// rule's id. And it hears of the name only when the reader wrote it on the card (PR 1727).
#[tokio::test]
async fn a_name_that_no_part_handles_is_one_row_when_the_joining_step_reports_it() {
    let other = "export const prices = { basic: 5 };\n";
    let code = "await bus.publish(\"order.paid\", { orderId });";
    let lost = problem(1, "src/a.ts", 4, "medium", code);
    let (rows, cards) = read_in_two_parts(other, vec![lost]).await;
    assert!(cards.contains("who handles order.paid"), "{cards}");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!((rows[0].path.as_str(), rows[0].line), ("src/a.ts", 4));
}
