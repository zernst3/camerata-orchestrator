//! #1706: an answer that calls an accepted way of a choice rule wrong never becomes a finding,
//! while a mix, a way that is always wrong and a departure from the project's own way still do.

use super::*;
use camerata_rules::{EnforcementKind, RuleKind, RuleOption};

const RULE: &str = "ACME-IMAGES-1";

fn option(id: &str, violates: bool) -> RuleOption {
    RuleOption {
        id: id.into(),
        label: format!("way {id}"),
        directive: format!("Draw images the {id} way."),
        why: "w".into(),
        remediation: None,
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates,
    }
}

/// A rule like UI-IMAGE-COMPONENT-1: a choice, enforced by a checker nobody ships.
fn corpus_of(kind: RuleKind, enforcement: EnforcementKind) -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    let mut r = camerata_rules::bare_rule(RULE, "universal");
    r.enforcement = enforcement;
    r.options = vec![
        option("component", false),
        option("primitive", false),
        option("hotlink", kind == RuleKind::DecisionWithFloor),
    ];
    r.default_option = Some("component".into());
    r.kind = Some(kind);
    set.push(r);
    set.push(camerata_rules::bare_rule("SEC-TWO-1", "universal"));
    set
}

fn choice_corpus() -> camerata_rules::RuleSet {
    corpus_of(RuleKind::Decision, EnforcementKind::Architectural)
}

fn labeled(mut p: Value, label: &str) -> Value {
    p["label"] = json!(label);
    p
}

/// One review of both files: `options` are the counts for the rule, `problems` cite it.
async fn review(
    corpus: &camerata_rules::RuleSet,
    options_seen: Value,
    problems: Vec<Value>,
    chosen: Option<&str>,
) -> FinderResult {
    let numbers: Vec<Value> = problems.iter().map(|p| p["n"].clone()).collect();
    let answer = if numbers.is_empty() {
        json!({"rule": RULE, "answer": "clean",
               "places": [{"path": "src/a.rs", "line": 1}], "options": options_seen})
    } else {
        json!({"rule": RULE, "answer": "problems", "problems": numbers, "options": options_seen})
    };
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        problems,
        vec![],
        vec![answer, answer_clean("SEC-TWO-1", "src/a.rs", 1)],
    ));
    let mut opts = options();
    if let Some(way) = chosen {
        opts.chosen_options.insert(RULE.into(), way.into());
    }
    let directive = format!("Draw images the {} way.", chosen.unwrap_or("component"));
    let rules = vec![
        AuditRule::new(RULE, directive),
        AuditRule::new("SEC-TWO-1", "Check the caller."),
    ];
    run_with(&agent, &repo_files(), &rules, corpus, &opts).await
}

fn place(line: usize) -> Value {
    json!({"path": "src/a.rs", "line": line})
}

fn wrong_at(line: usize, severity: &str) -> Value {
    problem(
        1,
        "src/a.rs",
        line,
        severity,
        &format!("fn item_{line}() {{ run({line}); }}"),
    )
}

/// The rows that ship and the rows the engine threw out for an accepted way.
fn split(result: &FinderResult) -> (Vec<crate::onboard::Finding>, usize) {
    let (thrown, kept) = crate::engine_discard::split_discarded(result.0.clone());
    let refused = thrown
        .iter()
        .filter(|f| {
            crate::engine_discard::reason_of(f) == Some(crate::engine_discard::ACCEPTED_WAY)
        })
        .count();
    (kept, refused)
}

/// A row that reports something wrong: not the information row that says which way the code uses
/// with nothing wrong, nor the one that says it mixes them.
fn is_plain_problem(f: &crate::onboard::Finding) -> bool {
    use camerata_api_types::audit::FindingKind;
    !matches!(
        f.kind,
        Some(FindingKind::ConventionObserved(_) | FindingKind::NoConvention(_))
    )
}

#[tokio::test]
async fn an_app_that_uses_another_accepted_way_everywhere_is_silent() {
    let seen = json!([{"id": "primitive", "count": 6, "places": [place(2), place(5)]}]);
    for label in [RULE, "images without component"] {
        let r = review(
            &choice_corpus(),
            seen.clone(),
            vec![labeled(wrong_at(5, "medium"), label)],
            None,
        )
        .await;
        let (kept, refused) = split(&r);
        assert!(!kept.iter().any(is_plain_problem), "{label}: {kept:?}");
        assert_eq!(
            refused, 1,
            "{label}: the refused problem is kept and counted"
        );
        let mut ledger = crate::scan_ledger::ScanLedger::default();
        ledger.record_discarded(&r.0);
        assert_eq!(
            ledger
                .discarded()
                .by_reason
                .get(crate::engine_discard::ACCEPTED_WAY),
            Some(&1),
            "{label}"
        );
        assert!(
            r.4.iter()
                .any(|s| s.stage == "agent-finder-accepted-way-refusal"
                    && s.rows_in == s.rows_out + 1),
            "{label}: {:?}",
            r.4
        );
        assert!(
            r.5.notes
                .iter()
                .any(|n| n.contains("1 problem(s) called an accepted way")),
            "{label}: {:?}",
            r.5.notes
        );
    }
}

#[tokio::test]
async fn an_app_that_uses_the_default_way_everywhere_is_silent_too() {
    let seen = json!([{"id": "component", "count": 6, "places": [place(5)]}]);
    let r = review(
        &choice_corpus(),
        seen,
        vec![labeled(wrong_at(5, "low"), RULE)],
        None,
    )
    .await;
    let (kept, refused) = split(&r);
    assert!(!kept.iter().any(is_plain_problem), "{kept:?}");
    assert_eq!(refused, 1);
}

#[tokio::test]
async fn every_enforcement_kind_is_checked() {
    for enforcement in [
        EnforcementKind::Mechanical,
        EnforcementKind::Structured,
        EnforcementKind::Architectural,
        EnforcementKind::Prose,
    ] {
        let r = review(
            &corpus_of(RuleKind::Decision, enforcement.clone()),
            json!([{"id": "primitive", "count": 6, "places": [place(5)]}]),
            vec![labeled(wrong_at(5, "medium"), RULE)],
            None,
        )
        .await;
        let (kept, refused) = split(&r);
        assert!(
            !kept.iter().any(is_plain_problem),
            "{enforcement:?}: {kept:?}"
        );
        assert_eq!(refused, 1, "{enforcement:?}");
    }
}

#[tokio::test]
async fn a_mix_with_no_majority_is_reported_once() {
    let seen = json!([
        {"id": "component", "count": 3, "places": [place(2)]},
        {"id": "primitive", "count": 3, "places": [place(5)]}
    ]);
    let r = review(
        &choice_corpus(),
        seen,
        vec![labeled(wrong_at(5, "medium"), RULE)],
        None,
    )
    .await;
    let (kept, _) = split(&r);
    let rows: Vec<_> = kept.iter().filter(|f| f.rule_id.contains(RULE)).collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(kinds_of(&kept, RULE), vec!["no_convention"]);
}

#[tokio::test]
async fn a_place_that_departs_from_what_most_of_the_code_does_is_still_reported() {
    let seen = json!([
        {"id": "primitive", "count": 6, "places": [place(2)]},
        {"id": "component", "count": 1, "places": [place(5)]}
    ]);
    // The rule's default is spared by the convention model, so the departing way is the third.
    let r = review(
        &choice_corpus(),
        json!([seen[0], {"id": "hotlink", "count": 1, "places": [place(5)]}]),
        vec![labeled(wrong_at(5, "medium"), RULE)],
        None,
    )
    .await;
    let (kept, refused) = split(&r);
    assert_eq!(refused, 0);
    assert!(
        kept.iter()
            .any(|f| f.rule_id == RULE && f.path == "src/a.rs" && f.line == 5),
        "{kept:?}"
    );
}

#[tokio::test]
async fn a_departing_place_of_a_refused_problem_keeps_its_own_row() {
    let mut p = labeled(wrong_at(2, "medium"), RULE);
    p["places"] = json!([place(5)]);
    let r = review(
        &choice_corpus(),
        json!([
            {"id": "primitive", "count": 6, "places": [place(2)]},
            {"id": "hotlink", "count": 1, "places": [place(5)]}
        ]),
        vec![p],
        None,
    )
    .await;
    let (kept, refused) = split(&r);
    assert!(refused >= 1);
    let at: Vec<usize> = kept
        .iter()
        .filter(|f| f.rule_id == RULE && is_plain_problem(f))
        .map(|f| f.line)
        .collect();
    assert_eq!(at, vec![5], "{kept:?}");
}

#[tokio::test]
async fn a_way_marked_as_wrong_is_reported() {
    let corpus = corpus_of(RuleKind::DecisionWithFloor, EnforcementKind::Architectural);
    let seen = json!([{"id": "hotlink", "count": 6, "places": [place(5)]}]);
    for problems in [vec![], vec![labeled(wrong_at(5, "medium"), RULE)]] {
        let asked = problems.len();
        let r = review(&corpus, seen.clone(), problems, None).await;
        let (kept, refused) = split(&r);
        assert_eq!(refused, 0);
        assert!(
            kept.iter().any(|f| f.rule_id == RULE && f.line == 5),
            "{asked}: {kept:?}"
        );
    }
}

#[tokio::test]
async fn a_serious_problem_with_a_label_of_its_own_stays_a_problem() {
    let seen = json!([{"id": "primitive", "count": 6, "places": [place(5)]}]);
    for severity in ["critical", "high"] {
        let r = review(
            &choice_corpus(),
            seen.clone(),
            vec![labeled(wrong_at(5, severity), "missing check")],
            None,
        )
        .await;
        let (kept, refused) = split(&r);
        assert_eq!(refused, 0, "{severity}");
        assert!(
            kept.iter()
                .any(|f| f.rule_id == "AI-MISSING-CHECK" && f.line == 5),
            "{severity}: {kept:?}"
        );
    }
}

#[tokio::test]
async fn nothing_is_refused_where_the_project_chose_a_way_itself() {
    let r = review(
        &choice_corpus(),
        json!([{"id": "component", "count": 6, "places": [place(5)]}]),
        vec![labeled(wrong_at(5, "medium"), "wrong way")],
        Some("primitive"),
    )
    .await;
    let (kept, refused) = split(&r);
    assert_eq!(refused, 0);
    assert!(kept.iter().any(|f| f.line == 5), "{kept:?}");
}

/// Where the code mixes the ways, only the mix is known: a problem with a label of its own stays.
#[tokio::test]
async fn in_a_mix_a_problem_with_a_label_of_its_own_stays_a_problem() {
    let r = review(
        &choice_corpus(),
        json!([
            {"id": "component", "count": 3, "places": [place(2)]},
            {"id": "primitive", "count": 3, "places": [place(5)]}
        ]),
        vec![labeled(wrong_at(5, "medium"), "missing check")],
        None,
    )
    .await;
    let (kept, refused) = split(&r);
    assert_eq!(refused, 0);
    assert!(
        kept.iter()
            .any(|f| f.rule_id == "AI-MISSING-CHECK" && f.line == 5),
        "{kept:?}"
    );
}
