//! A fault that the text of a rule with several accepted ways names, beside what else stands at its
//! place: a second problem on the same line, another rule the problem breaks, a place that departs
//! from the standard, and the pass over the joints of the parts.

use super::named_faults::{corpus_of, only_a_way, place, way, NAMES_A_FAULT, NAMES_NONE, RULE};
use super::*;
use crate::ai_audit::agent_finder::reply::{FINDER_NAMED_FAULT_CAPTURE, FINDER_PROBLEM_CAPTURE};
use crate::onboard::Finding;
use camerata_rules::severity_bounds::severity_rank;
use camerata_rules::{RuleKind, RuleSet};

const OTHER: &str = "SEC-TWO-1";
const REPEATS: &str = "The component repeats the request of the orders service";
const EVERY_ORDER: &str = "The request returns the orders of every customer";

/// The rule with a floor: the same ways, and no service at all, which is always wrong.
fn floor_corpus(text: &str) -> RuleSet {
    let mut set = RuleSet::default();
    for mut rule in corpus_of(text, None).iter().cloned() {
        if rule.id_str() == RULE {
            rule.kind = Some(RuleKind::DecisionWithFloor);
            rule.options
                .push(way("none", "Nobody makes requests.", true));
        }
        set.push(rule);
    }
    set
}

fn census(services: Value, components: Value) -> Value {
    json!([
        {"id": "services", "count": services.as_array().unwrap().len(), "places": services},
        {"id": "components", "count": components.as_array().unwrap().len(), "places": components}
    ])
}

/// Line 2 uses the way that is not the default, in a mix of both.
pub(super) fn a_mix() -> Value {
    census(
        json!([place(1), place(3), place(4)]),
        json!([place(2), place(5), place(6)]),
    )
}

/// Line 2 uses the way that is not the default, and most places use the default.
pub(super) fn mostly_the_default() -> Value {
    census(
        json!([place(1), place(3), place(4), place(5), place(6)]),
        json!([place(2)]),
    )
}

fn told(n: u32, label: &str, severity: &str, title: &str) -> Value {
    let mut p = problem(n, "src/a.rs", 2, severity, "fn item_2() { run(2); }");
    p["label"] = json!(label);
    p["title"] = json!(title);
    p["what"] = json!(format!("{title}, as line 2 shows."));
    p
}

/// One review of `problems`, all cited to the rule and those in `other` to the plain rule as well.
async fn review(
    corpus: &RuleSet,
    seen: Value,
    problems: Vec<Value>,
    other: &[u32],
    chosen: Option<&str>,
) -> Vec<Finding> {
    let all: Vec<Value> = problems.iter().map(|p| p["n"].clone()).collect();
    let plain = if other.is_empty() {
        answer_clean(OTHER, "src/a.rs", 1)
    } else {
        json!({"rule": OTHER, "answer": "problems", "problems": other})
    };
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        problems,
        vec![],
        vec![
            json!({"rule": RULE, "answer": "problems", "problems": all, "options": seen}),
            plain,
        ],
    ));
    let mut opts = options();
    if let Some(way) = chosen {
        opts.chosen_options.insert(RULE.into(), way.into());
    }
    let rules = [
        AuditRule::new(RULE, "Requests stand in services."),
        AuditRule::new(OTHER, "Check the caller."),
    ];
    run_with(&agent, &repo_files(), &rules, corpus, &opts)
        .await
        .0
}

/// The problems at line 2 that ship: rule, severity as shipped and whether the row is a deviation.
fn shipped(rows: &[Finding], corpus: &RuleSet) -> Vec<(String, String, bool)> {
    rows.iter()
        .filter(|f| f.line == 2 && f.captures.contains_key(FINDER_PROBLEM_CAPTURE))
        .filter(|f| !crate::engine_discard::is_discarded(f))
        .map(|f| {
            (
                f.rule_id.clone(),
                crate::severity_bounds::bounded_severity(f, Some(corpus)),
                matches!(f.kind, Some(FindingKind::Deviation(_))),
            )
        })
        .collect()
}

fn row(rule: &str, severity: &str) -> (String, String, bool) {
    (rule.to_string(), severity.to_string(), false)
}

// ── Two faults on one line ──────────────────────────────────────────────────────────────────

#[tokio::test]
async fn two_faults_on_one_line_stay_two_rows() {
    let corpus = corpus_of(NAMES_A_FAULT, None);
    for (first, second) in [
        ("medium", "critical"),
        ("high", "high"),
        ("critical", "low"),
    ] {
        for (one, two) in [
            ("repeated request", "missing owner filter"),
            // Written from the rule, as the checklist asks for.
            (RULE, RULE),
        ] {
            let at = format!("{first} and {second}, {one} and {two}");
            let problems = vec![
                told(1, one, first, REPEATS),
                told(2, two, second, EVERY_ORDER),
            ];
            let rows = review(&corpus, a_mix(), problems, &[], None).await;
            for (title, severity) in [(REPEATS, first), (EVERY_ORDER, second)] {
                let row = rows.iter().find(|f| f.detail.contains(title));
                let row = row.unwrap_or_else(|| panic!("{at}: the text is gone: {title}"));
                assert_eq!((row.rule_id.as_str(), row.line), (RULE, 2), "{at}");
                assert_eq!(row.severity, severity, "{at}: its own severity");
                assert!(!row.detail.contains(if title == REPEATS {
                    EVERY_ORDER
                } else {
                    REPEATS
                }));
            }
            assert_eq!(shipped(&rows, &corpus).len(), 2, "{at}");
        }
    }
}

/// The look-alike: one problem written twice in the same words is one row, at the higher severity.
#[tokio::test]
async fn one_fault_told_twice_is_one_row() {
    let corpus = corpus_of(NAMES_A_FAULT, None);
    let problems = vec![
        told(1, "repeated request", "medium", REPEATS),
        told(2, "same request again", "high", REPEATS),
    ];
    let rows = review(&corpus, a_mix(), problems, &[], None).await;
    assert_eq!(shipped(&rows, &corpus), vec![row(RULE, "high")]);
}

// ── Another rule the problem breaks ─────────────────────────────────────────────────────────

#[tokio::test]
async fn a_fault_of_another_cited_rule_stays_under_that_rule() {
    let title = "The route has no owner check";
    let corpus = corpus_of(NAMES_A_FAULT, None);
    for (name, seen) in [
        ("a mix", a_mix()),
        ("the default most of the time", mostly_the_default()),
        (
            "the other way everywhere",
            census(json!([]), json!([place(1), place(2), place(3)])),
        ),
        (
            "the default everywhere",
            census(json!([place(1), place(2), place(3)]), json!([])),
        ),
    ] {
        for label in ["no owner check", RULE, OTHER] {
            for severity in ["critical", "high", "medium", "low"] {
                let p = told(1, label, severity, title);
                let rows = review(&corpus, seen.clone(), vec![p], &[1], None).await;
                assert_eq!(
                    shipped(&rows, &corpus),
                    vec![row(OTHER, severity)],
                    "{name}, {label}, {severity}"
                );
            }
        }
    }
}

/// The other rule allows no more than low: a fault that the rule's own text names is not filed there
/// when the row would be less severe than it is now.
#[tokio::test]
async fn a_fault_moves_to_no_rule_that_would_rate_it_lower() {
    let mut corpus = RuleSet::default();
    for mut rule in corpus_of(NAMES_A_FAULT, None).iter().cloned() {
        if rule.id_str() == OTHER {
            rule.max_severity = Some("low".into());
        }
        corpus.push(rule);
    }
    let p = told(1, RULE, "critical", EVERY_ORDER);
    let rows = review(&corpus, mostly_the_default(), vec![p], &[1], None).await;
    assert_eq!(shipped(&rows, &corpus), vec![row(RULE, "critical")]);
}

/// A label that is another rule of the list says that the problem was written from that rule.
#[tokio::test]
async fn a_problem_labeled_with_another_rule_is_no_named_fault() {
    let corpus = corpus_of(NAMES_A_FAULT, None);
    for seen in [a_mix(), mostly_the_default()] {
        let p = told(1, OTHER, "high", EVERY_ORDER);
        let rows = review(&corpus, seen, vec![p], &[], None).await;
        let marked = |f: &Finding| f.captures.contains_key(FINDER_NAMED_FAULT_CAPTURE);
        assert!(!rows.iter().any(marked), "{rows:?}");
        assert_eq!(shipped(&rows, &corpus).len(), 1);
    }
}

// ── A place that departs from the standard ──────────────────────────────────────────────────

#[tokio::test]
async fn a_named_fault_at_a_departing_place_is_no_deviation_and_keeps_its_severity() {
    for (kind, corpus) in [
        ("decision", corpus_of(NAMES_A_FAULT, None)),
        ("decision with floor", floor_corpus(NAMES_A_FAULT)),
    ] {
        for (name, seen, chosen) in [
            ("a mix", a_mix(), None),
            ("mostly the default", mostly_the_default(), None),
            ("a chosen way", a_mix(), Some("services")),
        ] {
            for label in [RULE, "repeated request"] {
                for severity in ["critical", "high", "medium", "low"] {
                    let p = told(1, label, severity, REPEATS);
                    let rows = review(&corpus, seen.clone(), vec![p], &[], chosen).await;
                    assert_eq!(
                        shipped(&rows, &corpus),
                        vec![row(RULE, severity)],
                        "{kind}, {name}, {label}, {severity}"
                    );
                }
            }
        }
    }
}

/// The rule's own maximum still holds.
#[tokio::test]
async fn a_named_fault_is_never_rated_above_what_its_rule_allows() {
    let corpus = corpus_of(NAMES_A_FAULT, Some("high"));
    let p = told(1, RULE, "critical", REPEATS);
    let rows = review(&corpus, mostly_the_default(), vec![p], &[], None).await;
    assert_eq!(shipped(&rows, &corpus), vec![row(RULE, "high")]);
}

/// The look-alikes: a rule whose text names no fault, and a problem that says itself that the place
/// only uses another way. Both are what they were.
#[tokio::test]
async fn a_departing_place_that_only_uses_another_way_is_still_a_deviation() {
    let names_none = corpus_of(NAMES_NONE, None);
    let names_one = corpus_of(NAMES_A_FAULT, None);
    let own = || told(1, RULE, "high", REPEATS);
    for (corpus, p) in [(&names_none, own()), (&names_one, only_a_way(own()))] {
        let rows = review(corpus, mostly_the_default(), vec![p], &[], None).await;
        let deviation = (RULE.to_string(), "medium".to_string(), true);
        assert_eq!(shipped(&rows, corpus), vec![deviation]);
    }
}

/// A way that the rule calls always wrong is a fault as a whole, also when no accepted way's text
/// names one. The row that the program writes at such a place on its own is a fault as well.
#[tokio::test]
async fn a_problem_at_an_always_wrong_place_keeps_its_severity() {
    let corpus = floor_corpus(NAMES_NONE);
    let seen = json!([
        {"id": "services", "count": 3, "places": [place(1), place(3), place(4)]},
        {"id": "none", "count": 2, "places": [place(2), place(5)]}
    ]);
    for severity in ["critical", "high", "medium", "low"] {
        let p = told(1, RULE, severity, "Nobody loads the orders");
        let rows = review(&corpus, seen.clone(), vec![p], &[], None).await;
        assert_eq!(shipped(&rows, &corpus), vec![row(RULE, severity)]);
        let own = rows.iter().find(|f| f.line == 5).expect("the other place");
        assert_eq!(own.severity, "low");
        assert_eq!(own.kind, Some(FindingKind::Defect));
    }
}

/// The same at a place that no way lists, when the wrong way is the only other one in use. The place
/// is one of the two that were counted, so no row says that one more place follows it.
#[tokio::test]
async fn a_problem_at_an_unlisted_place_of_the_only_other_way_is_a_fault_of_it() {
    let corpus = floor_corpus(NAMES_NONE);
    let seen = json!([
        {"id": "services", "count": 3, "places": [place(1), place(3), place(4)]},
        {"id": "none", "count": 2, "places": [place(5)]}
    ]);
    for label in [RULE, "orders never load"] {
        let p = told(1, label, "high", "Nobody loads the orders");
        let rows = review(&corpus, seen.clone(), vec![p], &[], None).await;
        assert_eq!(shipped(&rows, &corpus), vec![row(RULE, "high")], "{label}");
        let without_a_place = rows.iter().filter(|f| f.rule_id == RULE && !f.located);
        assert_eq!(without_a_place.count(), 0, "{label}: {rows:?}");
    }
}

/// The rules of the shipped library that the review names: a critical fault stays critical whatever
/// the rest of the code does, as far as the rule's own maximum allows.
#[tokio::test]
async fn the_librarys_rules_keep_a_critical_fault_critical() {
    let (library, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    for (id, expect) in [
        ("ARCH-EXPAND-CONTRACT-1", "critical"),
        ("PROC-MIGRATION-ROLE-GRANTS-1", "critical"),
        ("ARCH-UTC-TIMESTAMPS-1", "critical"),
        ("ARCH-WORKFLOW-ONE-PATH-1", "critical"),
    ] {
        let rule = library.get_by_id(id).expect("a rule of the library");
        let default = rule.default_option.clone().expect("a default");
        let accepted = rule
            .options
            .iter()
            .find(|o| o.id != default && crate::choice_rules::is_accepted(id, &o.id, o.violates));
        let other = accepted.expect("another accepted way").id.clone();
        for (name, here, there) in [
            ("a mix", vec![place(1), place(3)], vec![place(2), place(4)]),
            (
                "mostly the default",
                vec![place(1), place(3), place(4), place(5)],
                vec![place(2)],
            ),
            ("the other way", vec![], vec![place(1), place(2), place(3)]),
        ] {
            let seen = json!([
                {"id": default, "count": here.len(), "places": here},
                {"id": other, "count": there.len(), "places": there}
            ]);
            let agent = ScriptedAgent::new(full_script(
                &[("src/a.rs", 6), ("src/b.rs", 4)],
                vec![told(1, id, "critical", "A running client breaks")],
                vec![],
                vec![json!({"rule": id, "answer": "problems", "problems": [1], "options": seen})],
            ));
            let rules = super::data_kept_together::rules_named(&library, &[id]);
            let rows = run_with(&agent, &repo_files(), &rules, &library, &options())
                .await
                .0;
            assert_eq!(
                shipped(&rows, &library),
                vec![row(id, expect)],
                "{id}, {name}"
            );
        }
    }
}

/// The findings before and after, for every mix, label and severity: none is lost, none is rated
/// lower and none that says anything of its own is folded away.
#[tokio::test]
async fn beside_other_rows_no_problem_is_lost_or_rated_lower() {
    let (before, after) = (corpus_of(NAMES_NONE, None), corpus_of(NAMES_A_FAULT, None));
    let rank = |s: &str| severity_rank(s);
    for seen in [a_mix(), mostly_the_default()] {
        for other in [&[][..], &[1], &[1, 2]] {
            for label in [RULE, "missing owner filter", OTHER] {
                for severity in ["critical", "high", "medium", "low"] {
                    let problems = || {
                        vec![
                            told(
                                1,
                                label,
                                severity,
                                "Anyone can read every order without a login",
                            ),
                            told(2, "repeated request", "medium", REPEATS),
                        ]
                    };
                    let at = format!("{other:?}, {label}, {severity}");
                    let was = review(&before, seen.clone(), problems(), other, None).await;
                    let is = review(&after, seen.clone(), problems(), other, None).await;
                    for title in ["Anyone can read every order", REPEATS] {
                        let severity_in = |rows: &[Finding], corpus| {
                            let f = rows.iter().find(|f| f.detail.contains(title));
                            let f = f.unwrap_or_else(|| panic!("{at}: lost: {title}"));
                            rank(&crate::severity_bounds::bounded_severity(f, Some(corpus)))
                        };
                        assert!(
                            severity_in(&is, &after) <= severity_in(&was, &before),
                            "{at}: {title}"
                        );
                    }
                }
            }
        }
    }
}

// ── The engine's own row at the place of another problem ────────────────────────────────────

const LONG_ROUTES: &str = "The routes are long";

/// A fault that the rule's text names, high, from line `from` to line 6, beside a problem at line 6
/// that is cited to the plain rule too. The rows as an inspection has them after its last merge.
async fn beside_a_second_problem(seen: Value, from: usize, label: &str) -> Vec<Finding> {
    let mut fault = told(1, label, "high", REPEATS);
    fault["line"] = json!(from);
    fault["end_line"] = json!(6);
    let quote: Vec<String> = (from..=6)
        .map(|n| format!("fn item_{n}() {{ run({n}); }}"))
        .collect();
    fault["code"] = json!(quote.join("\n"));
    let mut second = told(2, OTHER, "medium", LONG_ROUTES);
    second["line"] = json!(6);
    second["code"] = json!("fn item_6() { run(6); }");
    let corpus = corpus_of(NAMES_A_FAULT, None);
    let rows = review(&corpus, seen, vec![fault, second], &[2], None).await;
    let tools = crate::review_tree::ToolMap::builtin();
    crate::review_tree::collapse_identical_in(rows, &tools, &repo_files()).rows
}

/// Both problems with their own title, rule and severity.
fn assert_both_ship(rows: &[Finding], at: &str) {
    for (title, rule, severity) in [(REPEATS, RULE, "high"), (LONG_ROUTES, OTHER, "medium")] {
        let mut own = rows.iter().filter(|f| f.detail.starts_with(title));
        let row = own
            .next()
            .unwrap_or_else(|| panic!("{at}: lost {title}: {rows:#?}"));
        assert!(own.next().is_none(), "{at}: {title} twice");
        assert_eq!((&*row.rule_id, &*row.severity), (rule, severity), "{at}");
        assert!(!matches!(row.kind, Some(FindingKind::Deviation(_))), "{at}");
    }
}

/// The engine's own rows about departing places: line and text.
fn notes(rows: &[Finding]) -> Vec<(usize, &str)> {
    rows.iter()
        .filter(|f| crate::conventions::is_engine_departure(f))
        .map(|f| (f.line, f.detail.as_str()))
        .collect()
}

#[tokio::test]
async fn a_named_fault_that_covers_a_second_problem_keeps_its_title_and_severity() {
    let seen = census(
        json!([place(1), place(2), place(4), place(5), place(6)]),
        json!([place(3)]),
    );
    for label in [RULE, "repeated request"] {
        for from in [5, 6] {
            let at = format!("{label}, from line {from}");
            let rows = beside_a_second_problem(seen.clone(), from, label).await;
            assert_both_ship(&rows, &at);
            // Line 6 uses the standard, so the engine has nothing to say about it.
            let departs =
                "This place uses \"way components\". Most of the code follows \"way services\".";
            assert_eq!(notes(&rows), vec![(3, departs)], "{at}");
        }
    }
}

#[tokio::test]
async fn a_named_fault_is_never_one_row_with_the_engines_note_on_a_departing_place() {
    let seen = census(
        json!([place(1), place(2), place(3), place(4), place(5)]),
        json!([place(6)]),
    );
    for label in [RULE, "repeated request"] {
        for from in [5, 6] {
            let at = format!("{label}, from line {from}");
            let rows = beside_a_second_problem(seen.clone(), from, label).await;
            assert_both_ship(&rows, &at);
            let departs =
                "This place uses \"way components\". Most of the code follows \"way services\".";
            assert_eq!(notes(&rows), vec![(6, departs)], "{at}");
        }
    }
}

/// A problem that breaks the rule and stands under another one speaks against "zero violations",
/// also when its place uses the standard and the engine writes no row of its own.
#[tokio::test]
async fn nobody_says_zero_violations_beside_a_problem_cited_to_the_rule() {
    use camerata_api_types::decisions::{StandardChoice, StandardRuling};
    // This text names no fault, so a problem with a label of its own leaves the rule.
    let corpus = corpus_of(NAMES_NONE, None);
    let all = census(
        json!([place(1), place(2), place(3), place(4), place(5), place(6)]),
        json!([]),
    );
    let observed = |rows: &[Finding]| {
        rows.iter()
            .filter(|f| matches!(f.kind, Some(FindingKind::ConventionObserved(_))))
            .filter(|f| f.rule_id == RULE)
            .count()
    };
    // Cited to both rules, to this one alone, and to the other one alone.
    for (cited, to_other, expect) in [(true, true, 0), (true, false, 0), (false, true, 1)] {
        let answer = if cited {
            json!({"rule": RULE, "answer": "problems", "problems": [1], "options": all})
        } else {
            json!({"rule": RULE, "answer": "clean", "places": [place(1)], "options": all})
        };
        let agent = ScriptedAgent::new(full_script(
            &[("src/a.rs", 6), ("src/b.rs", 4)],
            vec![told(1, "long routes", "medium", LONG_ROUTES)],
            vec![],
            vec![
                answer,
                if to_other {
                    json!({"rule": OTHER, "answer": "problems", "problems": [1]})
                } else {
                    answer_clean(OTHER, "src/a.rs", 1)
                },
            ],
        ));
        let rules = [
            AuditRule::new(RULE, "Requests stand in services."),
            AuditRule::new(OTHER, "Check the caller."),
        ];
        let r = run_with(&agent, &repo_files(), &rules, &corpus, &options()).await;
        let (mut rows, mut records) = (r.0, r.5.conventions);
        assert!(rows.iter().any(|f| f.detail.starts_with(LONG_ROUTES)));
        assert_eq!(observed(&rows), expect, "{cited} {to_other}: {rows:#?}");
        assert!(notes(&rows).is_empty(), "{cited} {to_other}");
        // The same after a reviewer accepts the standard.
        let ruling = StandardRuling {
            id: "r1".into(),
            repo: REPO.into(),
            rule_id: RULE.into(),
            choice: StandardChoice::Accept {
                option_id: "services".into(),
            },
            reason: String::new(),
            decided_by: "a reviewer".into(),
            decided_at: "2026-01-02T03:04:05Z".into(),
            run_id: "run-1".into(),
            engine_version: "e1".into(),
            revoked_at: None,
        };
        crate::conventions::resolve(&mut rows, &mut records, &[ruling]);
        assert_eq!(observed(&rows), expect, "{cited} {to_other}: {rows:#?}");
        assert!(notes(&rows).is_empty(), "{cited} {to_other}");
    }
}

// ── The pass over the joints ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_named_fault_of_the_joints_pass_stays_under_its_rule() {
    let corpus = corpus_of(NAMES_A_FAULT, None);
    let part = |path: &str, lines: usize, seen: Value| {
        ScriptedAgent::new(full_script(
            &[(path, lines)],
            vec![],
            vec![],
            vec![
                json!({"rule": RULE, "answer": "clean", "places": [{"path": path, "line": 1}],
                       "options": seen}),
                answer_clean(OTHER, path, 1),
            ],
        ))
    };
    // The joints call has no checklist, so its label is all that cites the rule.
    let joints = ScriptedAgent::new(vec![out(
        "problems-1.json",
        &json!([told(1, RULE, "critical", REPEATS)]),
    )]);
    let agent = ByPiece::new(vec![
        ("src/a.rs", part("src/a.rs", 6, a_mix())),
        ("src/b.rs", part("src/b.rs", 4, json!([]))),
        ("joints", joints),
    ]);
    let mut opts = options();
    opts.force_pieces = Some(2);
    let rules = [
        AuditRule::new(RULE, "Requests stand in services."),
        AuditRule::new(OTHER, "Check the caller."),
    ];
    let rows = run_with(&agent, &repo_files(), &rules, &corpus, &opts)
        .await
        .0;
    assert_eq!(shipped(&rows, &corpus), vec![row(RULE, "critical")]);
}
