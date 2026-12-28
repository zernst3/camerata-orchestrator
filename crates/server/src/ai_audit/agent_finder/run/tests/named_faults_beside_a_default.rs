//! A rule with one right way and exceptions: a problem cited to it is a departure from that way, at
//! medium at most, unless the finder says that the rule's text names this very fault and the text
//! does name one. Then it keeps its severity.

use super::named_faults::{only_a_way, place, way, RULE};
use super::*;
use crate::onboard::Finding;
use camerata_api_types::audit::RuleConvention;
use camerata_api_types::decisions::{StandardChoice, StandardRuling};
use camerata_rules::severity_bounds::severity_rank;
use camerata_rules::{Rule, RuleKind, RuleSet};

pub(super) const OTHER: &str = "SEC-TWO-1";
pub(super) const TITLE: &str = "The page asks for the orders of every customer";
pub(super) const NAMES: &str =
    "Requests stand in services. The fault is a page that asks for rows of others.";
const NAMES_NONE: &str = "Requests stand in services.";

/// The right way, a way that breaks it and an exception that is fine.
pub(super) fn rule_of(text: &str) -> Rule {
    let mut r = camerata_rules::bare_rule(RULE, "universal");
    r.kind = Some(RuleKind::DefaultWithExceptions);
    r.options = vec![
        way("services", text, false),
        way("components", "Components make their own requests.", true),
        way(
            "one-off",
            "A single request in the one page that needs it.",
            false,
        ),
    ];
    r.default_option = Some("services".into());
    r
}

pub(super) fn corpus_with(rule: Rule) -> RuleSet {
    let mut set = RuleSet::default();
    set.push(rule);
    set.push(camerata_rules::bare_rule(OTHER, "universal"));
    set
}

/// The two ways a place can take beside the right one: always wrong, and an exception that is fine. At a
/// place of the first one every problem is a fault, with or without the finder's statement
/// ([`crate::conventions::is_at_a_wrong_way`]).
const OTHER_WAYS: [&str; 2] = ["components", "one-off"];

/// What the finder saw of the rule's ways: every place, or none, listed for the problem on line 2.
fn situations(default: &str, other: &str) -> Vec<(&'static str, Value)> {
    let ways = |here: &[usize], there: &[usize]| {
        let list = |id: &str, lines: &[usize]| {
            let places: Vec<Value> = lines.iter().map(|&n| place(n)).collect();
            json!({"id": id, "count": lines.len(), "places": places})
        };
        json!([list(default, here), list(other, there)])
    };
    vec![
        (
            "most of the code follows the rule",
            ways(&[1, 3, 4, 5], &[2]),
        ),
        ("a mix", ways(&[1, 3], &[2, 4])),
        (
            "most of the code does it another way",
            ways(&[1], &[2, 3, 4, 5]),
        ),
        ("a place that no way lists", ways(&[1, 3, 4], &[6])),
        (
            "every listed place follows the rule, and this one is not listed",
            ways(&[1, 3, 4, 5], &[]),
        ),
        ("no places", json!([])),
    ]
}

pub(super) fn told(severity: &str) -> Value {
    let mut p = problem(1, "src/a.rs", 2, severity, "fn item_2() { run(2); }");
    p["title"] = json!(TITLE);
    p["what"] = json!("Line 2 reads the rows of others.");
    p
}

/// One review: the problem and its citations.
async fn review(
    corpus: &RuleSet,
    rule: &AuditRule,
    seen: &Value,
    p: Value,
    citations: Vec<Value>,
) -> (Vec<Finding>, Vec<RuleConvention>) {
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![p],
        citations,
        vec![
            json!({"rule": rule.id, "answer": "problems", "problems": [1], "options": seen}),
            answer_clean(OTHER, "src/a.rs", 1),
        ],
    ));
    let rules = [rule.clone(), AuditRule::new(OTHER, "Check the caller.")];
    let r = run_with(&agent, &repo_files(), &rules, corpus, &options()).await;
    (r.0, r.5.conventions)
}

pub(super) fn cites(rule: &str, severity: &str, named: Option<Value>) -> Value {
    let mut c = json!({"n": 1, "rule": rule, "severity": severity});
    if let Some(named) = named {
        c["named_fault"] = named;
    }
    c
}

/// The problem as it ships: rule, severity and whether it is a deviation.
fn shipped(rows: &[Finding], corpus: &RuleSet) -> (String, String, bool) {
    let own: Vec<&Finding> = (rows.iter())
        .filter(|f| f.detail.starts_with(TITLE) && !crate::engine_discard::is_discarded(f))
        .collect();
    let [f] = own.as_slice() else {
        panic!("one row of the problem: {rows:#?}");
    };
    (
        f.rule_id.clone(),
        crate::severity_bounds::bounded_severity(f, Some(corpus)),
        matches!(f.kind, Some(FindingKind::Deviation(_))),
    )
}

fn is(rule: &str, severity: &str, deviation: bool) -> (String, String, bool) {
    (rule.to_string(), severity.to_string(), deviation)
}

pub(super) fn after_ruling(
    rows: &[Finding],
    records: &[RuleConvention],
    option: &str,
) -> Vec<Finding> {
    let (mut rows, mut records) = (rows.to_vec(), records.to_vec());
    let ruling = StandardRuling {
        id: "r1".into(),
        repo: REPO.into(),
        rule_id: records.first().map_or(String::new(), |c| c.rule_id.clone()),
        choice: StandardChoice::Accept {
            option_id: option.into(),
        },
        reason: String::new(),
        decided_by: "a reviewer".into(),
        decided_at: "2026-01-02T03:04:05Z".into(),
        run_id: "run-1".into(),
        engine_version: "e1".into(),
        revoked_at: None,
    };
    crate::conventions::resolve(&mut rows, &mut records, &[ruling]);
    rows
}

pub(super) fn the_rule() -> AuditRule {
    AuditRule::new(RULE, "Requests stand in services.")
}

#[tokio::test]
async fn a_fault_that_the_finder_and_the_text_name_keeps_its_severity() {
    let corpus = corpus_with(rule_of(NAMES));
    let seen = OTHER_WAYS
        .iter()
        .flat_map(|way| situations("services", way));
    for (name, seen) in seen {
        for severity in ["critical", "high", "medium", "low"] {
            for said in [json!(true), json!("yes")] {
                let c = cites(RULE, severity, Some(said));
                let (rows, records) =
                    review(&corpus, &the_rule(), &seen, told(severity), vec![c]).await;
                let expect = is(RULE, severity, false);
                assert_eq!(shipped(&rows, &corpus), expect, "{name}");
                for option in ["services", "one-off"] {
                    let ruled = after_ruling(&rows, &records, option);
                    assert_eq!(shipped(&ruled, &corpus), expect, "{name}, {option} ruled");
                }
                // Nobody says that the rule is never broken beside a problem under it.
                let observed = |f: &Finding| {
                    f.rule_id == RULE && matches!(f.kind, Some(FindingKind::ConventionObserved(_)))
                };
                assert!(!rows.iter().any(observed), "{name}: {rows:#?}");
                let ruled = after_ruling(&rows, &records, "services");
                assert!(!ruled.iter().any(observed), "{name}, ruled");
            }
        }
    }
}

/// The look-alikes: one of the two sides does not name the fault. Each ships as it does without
/// anything said, and a problem at a departing place stays a deviation at medium.
#[tokio::test]
async fn what_one_side_alone_names_stays_as_it_was() {
    let names = corpus_with(rule_of(NAMES));
    let names_none = corpus_with(rule_of(NAMES_NONE));
    let its_own_ceiling = corpus_with(Rule {
        deviation_ceiling: Some("high".into()),
        ..rule_of(NAMES)
    });
    let seen = (OTHER_WAYS.iter()).flat_map(|way| {
        situations("services", way)
            .into_iter()
            .map(move |s| (*way, s))
    });
    for (way, (name, seen)) in seen {
        for (corpus, said, only_way) in [
            (&names, Some(json!(false)), false),
            (&names, Some(json!("perhaps")), false),
            (&names, Some(json!(true)), true),
            (&names_none, Some(json!(true)), false),
            (&its_own_ceiling, Some(json!(true)), false),
        ] {
            let p = || match only_way {
                true => only_a_way(told("critical")),
                false => told("critical"),
            };
            let with = |said| vec![cites(RULE, "critical", said)];
            let (was, _) = review(corpus, &the_rule(), &seen, p(), with(None)).await;
            let (now, _) = review(corpus, &the_rule(), &seen, p(), with(said.clone())).await;
            assert_eq!(now, was, "{name}, {said:?}");
            if name == "most of the code follows the rule" && way == "one-off" {
                let own = std::ptr::eq(corpus, &its_own_ceiling);
                let ceiling = if own { "high" } else { "medium" };
                assert_eq!(shipped(&now, corpus), is(RULE, ceiling, true), "{name}");
            }
        }
    }
}

/// The statement counts for the rule it stands at, and the rule's own maximum still holds.
#[tokio::test]
async fn the_mark_counts_for_its_own_rule_and_under_the_rules_maximum() {
    let (_, seen) = situations("services", "one-off").remove(0);
    let corpus = corpus_with(rule_of(NAMES));
    let elsewhere = vec![
        cites(RULE, "critical", None),
        cites("ACME-UNKNOWN-1", "critical", Some(json!(true))),
    ];
    let (rows, _) = review(&corpus, &the_rule(), &seen, told("critical"), elsewhere).await;
    assert_eq!(shipped(&rows, &corpus), is(RULE, "medium", true));
    for (max, expect) in [("high", "high"), ("medium", "medium"), ("low", "low")] {
        let corpus = corpus_with(Rule {
            max_severity: Some(max.into()),
            ..rule_of(NAMES)
        });
        let c = vec![cites(RULE, "critical", Some(json!(true)))];
        let (rows, _) = review(&corpus, &the_rule(), &seen, told("critical"), c).await;
        assert_eq!(shipped(&rows, &corpus).1, expect, "at most {max}");
    }
}

/// A problem cited to two rules of this kind stands under the one that names it, whichever of them
/// comes first, also when its label is the id of the other one.
#[tokio::test]
async fn a_fault_stands_under_the_cited_rule_that_names_it() {
    let (_, seen) = situations("services", "one-off").remove(0);
    for first in ["ACME-AAA-1", "ACME-ZZZ-1"] {
        let mut set = corpus_with(rule_of(NAMES));
        let mut other = rule_of(NAMES);
        other.id = Rule::clone(&camerata_rules::bare_rule(first, "universal")).id;
        set.push(other);
        let list = [the_rule(), AuditRule::new(first, "Pages ask services.")];
        for label in [RULE, first, "orders of others"] {
            for (said, expect) in [
                (Some(json!(true)), is(RULE, "critical", false)),
                (None, is(first.min(RULE), "medium", true)),
            ] {
                let mut p = told("critical");
                p["label"] = json!(label);
                let answer = |rule: &str| json!({"rule": rule, "answer": "problems", "problems": [1], "options": seen});
                let agent = ScriptedAgent::new(full_script(
                    &[("src/a.rs", 6), ("src/b.rs", 4)],
                    vec![p],
                    vec![
                        cites(RULE, "critical", said),
                        cites(first, "critical", None),
                    ],
                    vec![answer(RULE), answer(first)],
                ));
                let rows = run_with(&agent, &repo_files(), &list, &set, &options())
                    .await
                    .0;
                let got = shipped(&rows, &set);
                assert_eq!((&got.1, got.2), (&expect.1, expect.2), "{first}, {label}");
                if expect.1 == "critical" {
                    assert_eq!(got.0, RULE, "{first}, {label}");
                }
            }
        }
    }
}

/// A problem cited to the rule and to a second one, both with the same places.
async fn under_two_rules(
    first: Rule,
    second: Rule,
    plain: bool,
    citations: Vec<Value>,
) -> (String, String, bool) {
    at_a_way_under_two_rules("one-off", first, second, plain, citations).await
}

async fn at_a_way_under_two_rules(
    way: &str,
    first: Rule,
    second: Rule,
    plain: bool,
    citations: Vec<Value>,
) -> (String, String, bool) {
    let id = second.id_str().to_string();
    let mut set = corpus_with(first);
    set.push(second);
    let list = [the_rule(), AuditRule::new(&id, "The second rule.")];
    let (_, seen) = situations("services", way).remove(0);
    let mut answer = json!({"rule": id, "answer": "problems", "problems": [1]});
    if !plain {
        answer["options"] = seen.clone();
    }
    let first = json!({"rule": RULE, "answer": "problems", "problems": [1], "options": seen});
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![told("critical")],
        citations,
        vec![first, answer],
    ));
    let rows = run_with(&agent, &repo_files(), &list, &set, &options()).await;
    shipped(&rows.0, &set)
}

/// The finder named the fault for this rule and said nothing of the kind about the other one: where
/// both make it equally severe it stays here. The other rule takes it when it is more severe there,
/// or when the finder named the fault for both.
#[tokio::test]
async fn a_fault_named_for_one_rule_stays_there_unless_another_makes_it_more_severe() {
    for id in ["ACME-AAA-1", "ACME-ZZZ-1"] {
        let plain = || camerata_rules::bare_rule(id, "universal");
        let both = |said| {
            vec![
                cites(RULE, "critical", Some(json!(true))),
                cites(id, "critical", said),
            ]
        };
        // The rule that comes first by its id is where a problem of two equal rules starts.
        if id > RULE {
            let got = under_two_rules(rule_of(NAMES), plain(), true, both(None)).await;
            assert_eq!(got, is(RULE, "critical", false), "{id}");
            let got = under_two_rules(rule_of(NAMES), plain(), true, both(Some(json!(true)))).await;
            assert_eq!(got, is(id, "critical", false), "{id}, named for both");
        }
        let lower = Rule {
            max_severity: Some("high".into()),
            ..plain()
        };
        let got = under_two_rules(rule_of(NAMES), lower, true, both(None)).await;
        assert_eq!(got, is(RULE, "critical", false), "{id}, less severe there");
        let here = Rule {
            max_severity: Some("high".into()),
            ..rule_of(NAMES)
        };
        // Our own policy stands behind a rule with a source, so the problem starts here.
        let policy = Rule {
            verification: camerata_rules::Verification::Policy,
            ..plain()
        };
        let got = under_two_rules(here, policy, true, both(None)).await;
        assert_eq!(got, is(id, "critical", false), "{id}, more severe there");
    }
}

/// A rule that names the fault and allows it only a low rating takes no problem from the one it
/// departs from: there it is medium.
#[tokio::test]
async fn a_problem_never_moves_to_a_rule_that_makes_it_less_severe() {
    for id in ["ACME-AAA-1", "ACME-ZZZ-1"] {
        for (max, expect) in [
            (None, is(id, "critical", false)),
            (Some("low"), is(RULE, "medium", true)),
        ] {
            let mut second = rule_of(NAMES);
            second.id = camerata_rules::bare_rule(id, "universal").id;
            second.max_severity = max.map(str::to_string);
            let citations = vec![
                cites(RULE, "critical", None),
                cites(id, "critical", Some(json!(true))),
            ];
            let got = under_two_rules(rule_of(NAMES), second, false, citations).await;
            assert_eq!(got, expect, "{id}, at most {max:?}");
        }
    }
}

/// The label names a rule whose text the place only uses in another accepted way. The problem leaves
/// that one, and the rule that names it takes it as a fault.
#[tokio::test]
async fn the_label_of_a_rule_that_the_problem_leaves_takes_nothing_from_the_one_that_names_it() {
    let choice = "ACME-CHOICE-1";
    let mut set = corpus_with(rule_of(NAMES));
    let mut ways = camerata_rules::bare_rule(choice, "universal");
    ways.kind = Some(RuleKind::Decision);
    ways.options = vec![
        way("one", "Pages are built one way.", false),
        way("two", "Pages are built another way.", false),
    ];
    ways.default_option = Some("one".into());
    set.push(ways);
    let list = [
        the_rule(),
        AuditRule::new(choice, "Pages are built one way."),
    ];
    for (said, expect) in [
        (Some(json!(true)), is(RULE, "critical", false)),
        (None, is(RULE, "medium", true)),
    ] {
        let mut p = told("critical");
        p["label"] = json!(choice);
        let agent = ScriptedAgent::new(full_script(
            &[("src/a.rs", 6), ("src/b.rs", 4)],
            vec![p],
            vec![
                cites(RULE, "critical", said),
                cites(choice, "critical", None),
            ],
            vec![
                json!({"rule": RULE, "answer": "problems", "problems": [1], "options": [
                    {"id": "services", "count": 4, "places": [place(1), place(3), place(4), place(5)]},
                    {"id": "one-off", "count": 1, "places": [place(2)]}
                ]}),
                json!({"rule": choice, "answer": "problems", "problems": [1], "options": [
                    {"id": "one", "count": 1, "places": [place(1)]},
                    {"id": "two", "count": 4, "places": [place(2), place(3), place(4), place(5)]}
                ]}),
            ],
        ));
        let rows = run_with(&agent, &repo_files(), &list, &set, &options())
            .await
            .0;
        assert_eq!(shipped(&rows, &set), expect);
    }
}

/// A rule that only notes which way the app does it takes no problem, whatever its text and the finder
/// say. Without that mark in the rule file it would.
#[tokio::test]
async fn a_rule_that_only_notes_the_way_names_no_fault() {
    for (note_only, expect) in [
        (false, is("ACME-ZZZ-1", "critical", false)),
        (true, is(RULE, "medium", true)),
    ] {
        let mut second = rule_of(NAMES);
        second.id = camerata_rules::bare_rule("ACME-ZZZ-1", "universal").id;
        second.note_only = note_only;
        let citations = vec![
            cites(RULE, "critical", None),
            cites("ACME-ZZZ-1", "critical", Some(json!(true))),
        ];
        let got = under_two_rules(rule_of(NAMES), second, false, citations).await;
        assert_eq!(got, expect, "note only: {note_only}");
    }
}

/// At a place of a way that is always wrong the problem is a fault under the rule it stands at. It moves
/// to no other rule that makes it no more severe, also when the finder named it for that one.
#[tokio::test]
async fn a_problem_at_a_way_that_is_always_wrong_stays_where_it_is() {
    let mut second = rule_of(NAMES);
    second.id = camerata_rules::bare_rule("ACME-ZZZ-1", "universal").id;
    let citations = vec![
        cites(RULE, "critical", None),
        cites("ACME-ZZZ-1", "critical", Some(json!(true))),
    ];
    let first = rule_of(NAMES);
    let got = at_a_way_under_two_rules("components", first, second, false, citations).await;
    assert_eq!(got, is(RULE, "critical", false));
}

/// At a place of a way that is always wrong the statement changes nothing: the problem is a fault there
/// anyway. The place stays in the count of that way, so the engine asks for no place a second time.
#[tokio::test]
async fn at_a_way_that_is_always_wrong_the_statement_adds_no_row() {
    let corpus = corpus_with(rule_of(NAMES));
    for places in [vec![], vec![place(2)], vec![place(4)]] {
        for (right, count) in [(9, 1), (9, 2), (9, 3), (2, 9)] {
            let seen = json!([
                {"id": "services", "count": right, "places": [place(1), place(3)]},
                {"id": "components", "count": count, "places": places}
            ]);
            let of = |said| vec![cites(RULE, "critical", said)];
            let rule = the_rule();
            let was = review(&corpus, &rule, &seen, told("critical"), of(None)).await;
            let now = review(
                &corpus,
                &rule,
                &seen,
                told("critical"),
                of(Some(json!(true))),
            )
            .await;
            assert_eq!(shipped(&now.0, &corpus), is(RULE, "critical", false));
            let texts = |rows: &[Finding]| {
                let mut all: Vec<_> = rows.iter().map(|f| (f.line, f.detail.clone())).collect();
                all.sort();
                all
            };
            assert_eq!(texts(&now.0), texts(&was.0), "{places:?}, {count} counted");
            for option in ["services", "one-off"] {
                let now = after_ruling(&now.0, &now.1, option);
                let was = after_ruling(&was.0, &was.1, option);
                assert_eq!(
                    texts(&now),
                    texts(&was),
                    "{places:?}, {count}, {option} ruled"
                );
            }
        }
    }
}

/// Every rule of the library of this kind, with and without the statement, before and after a
/// reviewer's ruling. Without it a row is what it was. With it none is less severe, and more severe
/// is only one whose rule names a fault and sets no ceiling for its departures.
#[tokio::test]
async fn under_every_rule_of_the_library_only_a_named_fault_rises() {
    let (library, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let (mut rules, mut rose) = (0, std::collections::BTreeSet::new());
    for rule in library.iter() {
        if rule.kind() != Some(RuleKind::DefaultWithExceptions) {
            continue;
        }
        rules += 1;
        let id = rule.id_str();
        let default = rule.default_option.clone().expect("a default");
        let other = (rule.options.iter().find(|o| o.id != default)).expect("another way");
        let may_rise = rule.deviation_ceiling.is_none()
            && crate::choice_rules::names_a_fault_beside_its_default(rule);
        let corpus = corpus_with(rule.clone());
        let listed = AuditRule::new(id, "The rule.");
        for (name, seen) in situations(&default, &other.id) {
            let severity = "critical";
            let of = |said| vec![cites(id, severity, said)];
            let was = review(&corpus, &listed, &seen, told(severity), of(None)).await;
            let now = review(
                &corpus,
                &listed,
                &seen,
                told(severity),
                of(Some(json!(true))),
            )
            .await;
            let mut pairs = vec![(was.0.clone(), now.0.clone())];
            for o in rule.options.iter().filter(|o| !o.violates) {
                pairs.push((
                    after_ruling(&was.0, &was.1, &o.id),
                    after_ruling(&now.0, &now.1, &o.id),
                ));
            }
            for (was, now) in pairs {
                if !may_rise {
                    assert_eq!(now, was, "{id}, {name}");
                    continue;
                }
                let (a, b) = (shipped(&was, &corpus), shipped(&now, &corpus));
                // The rank counts down.
                assert!(
                    severity_rank(&b.1) <= severity_rank(&a.1),
                    "{id}, {name}: {a:?} {b:?}"
                );
                if severity_rank(&b.1) < severity_rank(&a.1) {
                    assert_eq!(b.0, id, "{name}");
                    rose.insert(id.to_string());
                }
            }
        }
    }
    assert!(rules > 100, "{rules} rules");
    assert!(
        !rose.is_empty(),
        "some rule names a fault that is worse than medium"
    );
}

/// A later step of the finder that says nothing of the fault does not take the statement back.
#[test]
fn a_later_step_does_not_take_the_statement_back() {
    let checklist = |c: Value| {
        let answers = json!([{"rule": RULE, "answer": "problems", "problems": [1]}]);
        json!({"citations": [c], "answers": answers}).to_string()
    };
    let run = |c: Value| AgentRun {
        outputs: [("checklist.json".to_string(), checklist(c))].into(),
        ..AgentRun::empty(AgentStop::Finished)
    };
    for (first, second, expect) in [
        (Some(json!(true)), None, true),
        (None, Some(json!(true)), true),
        (None, None, false),
    ] {
        let runs = [
            run(cites(RULE, "high", first)),
            run(cites(RULE, "high", second)),
        ];
        let joined = super::super::piece::merged_checklist(&runs).expect("a checklist");
        assert_eq!(joined.citations.len(), 1);
        assert_eq!(joined.citations[0].named_fault, expect);
    }
}
