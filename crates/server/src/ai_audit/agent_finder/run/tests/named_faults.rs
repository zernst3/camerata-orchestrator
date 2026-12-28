//! Findings that keep their rule: a fault that the text of a rule with several accepted ways names
//! stays under the rule, whatever the finder called it. A place that only uses another accepted way
//! still leaves it, and no finding is lost or rated lower.

use super::*;
use crate::ai_audit::agent_finder::reply::{FINDER_NAMED_FAULT_CAPTURE, FINDER_PROBLEM_CAPTURE};
use crate::onboard::Finding;
use camerata_rules::severity_bounds::severity_rank;
use camerata_rules::{RuleKind, RuleOption};

pub(super) const RULE: &str = "ACME-REQUESTS-1";
const OWN_LABEL: &str = "repeated request";
const OWN_ID: &str = "AI-REPEATED-REQUEST";

/// The same choice twice: a text that names a fault beside the ways, and one that names none.
pub(super) const NAMES_A_FAULT: &str =
    "Requests stand in services. This is a matter of upkeep. Worth a note \
     is a component that repeats a request the app already has in a service. These are correct and \
     not a fault: a single request in the one component that needs it.";
pub(super) const NAMES_NONE: &str =
    "Requests stand in services. This is a matter of upkeep and no fault. \
     These are correct and not a fault: a single request in the one component that needs it.";

pub(super) fn way(id: &str, directive: &str, violates: bool) -> RuleOption {
    RuleOption {
        id: id.into(),
        label: format!("way {id}"),
        directive: directive.into(),
        why: "w".into(),
        remediation: None,
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates,
    }
}

pub(super) fn corpus_of(text: &str, max: Option<&str>) -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    let mut r = camerata_rules::bare_rule(RULE, "universal");
    r.options = vec![
        way("services", text, false),
        way("components", "Components make their own requests.", false),
    ];
    r.default_option = Some("services".into());
    r.kind = Some(RuleKind::Decision);
    r.max_severity = max.map(str::to_string);
    set.push(r);
    set.push(camerata_rules::bare_rule("SEC-TWO-1", "universal"));
    set
}

pub(super) fn place(line: usize) -> Value {
    json!({"path": "src/a.rs", "line": line})
}

/// What the code does around line 2, which every problem here is about.
fn situations() -> Vec<(&'static str, Value)> {
    vec![
        (
            "the other way everywhere",
            json!([{"id": "components", "count": 6, "places": [place(2)]}]),
        ),
        (
            "the default everywhere",
            json!([{"id": "services", "count": 6, "places": [place(2)]}]),
        ),
        (
            "a mix",
            json!([
                {"id": "services", "count": 3, "places": [place(3)]},
                {"id": "components", "count": 3, "places": [place(2)]}
            ]),
        ),
        (
            "a place that no way lists",
            json!([
                {"id": "services", "count": 3, "places": [place(3)]},
                {"id": "components", "count": 3, "places": [place(4)]}
            ]),
        ),
    ]
}

fn at_line_2(severity: &str, label: &str) -> Value {
    let mut p = problem(1, "src/a.rs", 2, severity, "fn item_2() { run(2); }");
    p["label"] = json!(label);
    p
}

pub(super) fn only_a_way(mut p: Value) -> Value {
    p["only_another_way"] = json!(true);
    p
}

/// One review: the problem is cited to the rule, or to none.
async fn review(
    corpus: &camerata_rules::RuleSet,
    seen: Value,
    p: Value,
    cited: bool,
) -> Vec<Finding> {
    let answer = if cited {
        json!({"rule": RULE, "answer": "problems", "problems": [1], "options": seen})
    } else {
        json!({"rule": RULE, "answer": "clean", "places": [place(3)], "options": seen})
    };
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![p],
        vec![],
        vec![answer, answer_clean("SEC-TWO-1", "src/a.rs", 1)],
    ));
    let rules = [
        AuditRule::new(RULE, "Requests stand in services."),
        AuditRule::new("SEC-TWO-1", "Check the caller."),
    ];
    run_with(&agent, &repo_files(), &rules, corpus, &options())
        .await
        .0
}

/// The problem's row, when it ships.
fn the_problem(rows: &[Finding]) -> Option<&Finding> {
    rows.iter().find(|f| {
        f.line == 2
            && f.captures.contains_key(FINDER_PROBLEM_CAPTURE)
            && !crate::engine_discard::is_discarded(f)
    })
}

#[tokio::test]
async fn a_fault_that_the_rules_text_names_stays_under_the_rule() {
    let corpus = corpus_of(NAMES_A_FAULT, None);
    for (name, seen) in situations() {
        for label in [RULE, OWN_LABEL] {
            for severity in ["critical", "high", "medium", "low"] {
                let at = format!("{name}, {label}, {severity}");
                let rows = review(&corpus, seen.clone(), at_line_2(severity, label), true).await;
                let row = the_problem(&rows).unwrap_or_else(|| panic!("{at}: {rows:?}"));
                assert_eq!(row.rule_id, RULE, "{at}");
                assert_eq!(row.severity, severity, "{at}");
                assert!(!row.needs_review, "{at}: found, not held");
                assert!(
                    !matches!(row.kind, Some(FindingKind::Deviation(_))),
                    "{at}: a fault, not another way: {:?}",
                    row.kind
                );
            }
        }
    }
}

#[tokio::test]
async fn a_place_that_only_uses_another_accepted_way_still_leaves_the_rule() {
    let corpus = corpus_of(NAMES_A_FAULT, None);
    for (name, seen) in situations() {
        for (label, severity) in [(RULE, "low"), (RULE, "high"), (OWN_LABEL, "medium")] {
            let at = format!("{name}, {label}, {severity}");
            let claim = only_a_way(at_line_2(severity, label));
            let rows = review(&corpus, seen.clone(), claim, true).await;
            // Thrown out as before, or kept for a person.
            if let Some(row) = the_problem(&rows) {
                assert!(row.needs_review, "{at}: {row:?}");
                assert!(
                    !row.captures.contains_key(FINDER_NAMED_FAULT_CAPTURE),
                    "{at}"
                );
            }
        }
    }
}

#[tokio::test]
async fn under_a_text_that_names_no_fault_a_problem_keeps_the_name_it_got() {
    let corpus = corpus_of(NAMES_NONE, None);
    for (name, seen) in situations() {
        let own = at_line_2("medium", OWN_LABEL);
        let rows = review(&corpus, seen.clone(), own, true).await;
        assert_eq!(the_problem(&rows).unwrap().rule_id, OWN_ID, "{name}");

        // Written from the rule: code that uses none of the ways is what the rule reports, and at
        // a place that uses one a person decides.
        let from_the_rule = at_line_2("medium", RULE);
        let rows = review(&corpus, seen, from_the_rule, true).await;
        let row = the_problem(&rows).unwrap();
        let uses_none = name == "a place that no way lists";
        assert_eq!(row.rule_id == RULE, uses_none, "{name}: {row:?}");
        assert_eq!(row.needs_review, !uses_none, "{name}: {row:?}");
    }
}

/// Every problem, before and after: the text that names no fault gives the names of before. No
/// row is lost, none is rated lower and none that a person saw is hidden from them, also when the
/// rule allows no more than low.
#[tokio::test]
async fn no_problem_is_lost_or_rated_lower() {
    let weakness = |severity: &str, label: &str| {
        let mut p = at_line_2(severity, label);
        p["title"] = json!("Anyone can read every order without a login");
        p["what"] = json!("The route has no authentication check.");
        p
    };
    for max in [None, Some("low")] {
        let (before, after) = (corpus_of(NAMES_NONE, max), corpus_of(NAMES_A_FAULT, max));
        for (name, seen) in situations() {
            for label in ["missing check", OWN_LABEL] {
                for severity in ["critical", "high", "medium", "low"] {
                    let at = format!("{name}, {label}, {severity}, at most {max:?}");
                    let p = weakness(severity, label);
                    let was = review(&before, seen.clone(), p.clone(), true).await;
                    let is = review(&after, seen.clone(), p, true).await;
                    let was = the_problem(&was).unwrap_or_else(|| panic!("{at}"));
                    let is = the_problem(&is).unwrap_or_else(|| panic!("{at}: lost"));
                    let rank = |f: &Finding, c| {
                        severity_rank(&crate::severity_bounds::bounded_severity(f, Some(c)))
                    };
                    assert!(rank(is, &after) <= rank(was, &before), "{at}: {is:?}");
                    assert_eq!(
                        (is.needs_review, &is.detail),
                        (was.needs_review, &was.detail)
                    );
                }
            }
        }
    }
}

/// A claim that a place only uses another accepted way is held under a name of its own too.
#[tokio::test]
async fn the_claim_under_a_label_of_its_own_is_held_like_the_others() {
    let corpus = corpus_of(NAMES_A_FAULT, None);
    for (name, seen) in situations() {
        for claim in [true, false] {
            let p = at_line_2("medium", OWN_LABEL);
            let p = if claim { only_a_way(p) } else { p };
            let rows = review(&corpus, seen.clone(), p, false).await;
            let row = the_problem(&rows).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(row.rule_id, OWN_ID, "{name}");
            assert_eq!(row.severity, "medium", "{name}");
            assert_eq!(row.needs_review, claim, "{name}");
        }
    }
    // Also when the answer gave no counts, so the rule has no record.
    let claim = only_a_way(at_line_2("medium", OWN_LABEL));
    let rows = review(&corpus, json!([]), claim, false).await;
    assert!(the_problem(&rows).unwrap().needs_review);
}

/// Without a rule that describes a choice the mark means nothing, and the problem stands.
#[tokio::test]
async fn the_claim_means_nothing_where_no_rule_describes_a_choice() {
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![only_a_way(at_line_2("medium", OWN_LABEL))],
        vec![],
        vec![
            answer_clean("ARCH-ONE-1", "src/a.rs", 1),
            answer_clean("SEC-TWO-1", "src/a.rs", 1),
        ],
    ));
    let rows = run_with(&agent, &repo_files(), &rules(), &corpus(), &options())
        .await
        .0;
    assert!(!the_problem(&rows).unwrap().needs_review);
}

/// The check of a citation against the rule's full text ([`crate::rule_fit`]) is about names the
/// finder made up. A finding that stands under a library rule is not in it, whether the finder
/// filed it there or the rule's own text kept it. A problem that left the rule goes through rule
/// fit, and the rule it left is not among those it may be filed under. If rule fit ever takes
/// findings that stand under a library rule, a kept one belongs in it too, and this test changes.
#[tokio::test]
async fn a_kept_fault_is_in_the_full_text_check_no_more_than_any_cited_finding() {
    use crate::rule_fit::{settle_by_engine, RuleFitBlock};
    for (text, kept) in [(NAMES_A_FAULT, true), (NAMES_NONE, false)] {
        // Both rules sound like the problem, so rule fit would offer both.
        let mut corpus = camerata_rules::RuleSet::default();
        let mut other = camerata_rules::bare_rule("ACME-REQUESTS-2", "universal");
        other.title = "A repeated request".into();
        corpus.push(other);
        for mut rule in corpus_of(text, None).iter().cloned() {
            if rule.id_str() == RULE {
                rule.title = "A repeated request".into();
            }
            corpus.push(rule);
        }
        for (name, seen) in situations() {
            let rows = review(&corpus, seen, at_line_2("medium", OWN_LABEL), true).await;
            let row = the_problem(&rows).unwrap().clone();
            let marked = row.captures.get(FINDER_NAMED_FAULT_CAPTURE);
            assert_eq!(marked.map(String::as_str), kept.then_some(RULE), "{name}");
            let mut block = RuleFitBlock::default();
            let asked = settle_by_engine(&[row], &mut block, Some(&corpus), &[], None);
            let ids: Vec<&str> = asked.iter().map(|item| item.id.id.as_str()).collect();
            if kept {
                assert!(ids.is_empty() && block.is_empty(), "{name}: {asked:?}");
                continue;
            }
            assert_eq!(ids, [OWN_ID], "{name}");
            let listed: Vec<&str> = asked[0].rules.iter().map(|r| r.id.as_str()).collect();
            assert_eq!(listed, ["ACME-REQUESTS-2"], "{name}: not the rule it left");
        }
    }
}

/// A problem filed under the library's own rule `id`, at a place that uses an accepted way beside
/// the usual one, and what comes out of it.
async fn filed_under(id: &str) -> Vec<Finding> {
    let library = camerata_rules::load_corpus(&camerata_rules::corpus_path())
        .await
        .expect("the library loads");
    let rule = library.get_by_id(id).expect("the rule is in the library");
    let mut accepted = rule
        .options
        .iter()
        .filter(|o| crate::choice_rules::is_accepted(id, &o.id, o.violates));
    let usual = accepted.next().expect("a way");
    let other = accepted.next().expect("another way");
    let seen = json!([
        {"id": usual.id, "count": 3, "places": [place(3)]},
        {"id": other.id, "count": 3, "places": [place(2)]}
    ]);
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![at_line_2("low", OWN_LABEL)],
        vec![],
        vec![
            json!({"rule": id, "answer": "problems", "problems": [1], "options": seen}),
            answer_clean("SEC-TWO-1", "src/a.rs", 1),
        ],
    ));
    let mut corpus = camerata_rules::RuleSet::default();
    corpus.push(rule.clone());
    corpus.push(camerata_rules::bare_rule("SEC-TWO-1", "universal"));
    let rules = [
        AuditRule::new(
            id,
            crate::onboard::selection::library_default_directive(rule),
        ),
        AuditRule::new("SEC-TWO-1", "Check the caller."),
    ];
    run_with(&agent, &repo_files(), &rules, &corpus, &options())
        .await
        .0
}

async fn keeps_its_rule(id: &str) {
    let rows = filed_under(id).await;
    let row = the_problem(&rows).expect("the problem ships");
    assert_eq!(row.rule_id, id, "{row:?}");
    assert_eq!(row.severity, "low", "{row:?}");
    assert!(row.captures.contains_key(FINDER_NAMED_FAULT_CAPTURE));
}

/// Its text says "Both are low" of a repeated load and of a failed load that looks like an empty list.
#[tokio::test]
async fn a_failed_load_that_looks_like_an_empty_list_keeps_its_rule() {
    keeps_its_rule("UI-QUERY-LIBRARY-1").await;
}

/// Its text says "Report a mix as low".
#[tokio::test]
async fn a_mix_of_version_styles_keeps_its_rule() {
    keeps_its_rule("ARCH-API-VERSIONING-1").await;
}

/// Its text says "The gap is low".
#[tokio::test]
async fn a_repository_with_no_security_scan_keeps_its_rule() {
    keeps_its_rule("CICD-SEMGREP-SECURITY-SCAN-1").await;
}
