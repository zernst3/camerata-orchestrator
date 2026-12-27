//! #1706: an answer that calls an accepted way of a choice rule wrong never becomes a finding,
//! while a mix, a way that is always wrong and a departure from the project's own way still do.

use super::super::rekey_non_departing;
use super::*;
use crate::ai_audit::agent_finder::reply::{Problem, FINDER_PROBLEM_CAPTURE};
use camerata_rules::{EnforcementKind, RuleKind, RuleOption};
use std::collections::HashSet;

pub(super) const RULE: &str = "ACME-IMAGES-1";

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
pub(super) fn corpus_of(kind: RuleKind, enforcement: EnforcementKind) -> camerata_rules::RuleSet {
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

pub(super) fn labeled(mut p: Value, label: &str) -> Value {
    p["label"] = json!(label);
    p
}

/// One review of both files: `options` are the counts for the rule, `problems` cite it.
pub(super) async fn review(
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

/// The reviewer says itself that the place only uses another accepted way.
pub(super) fn only_a_way(mut p: Value) -> Value {
    p["only_another_way"] = json!(true);
    p
}

pub(super) fn place(line: usize) -> Value {
    json!({"path": "src/a.rs", "line": line})
}

pub(super) fn wrong_at(line: usize, severity: &str) -> Value {
    problem(
        1,
        "src/a.rs",
        line,
        severity,
        &format!("fn item_{line}() {{ run({line}); }}"),
    )
}

/// The rows that ship and the rows the engine threw out for an accepted way.
pub(super) fn split(result: &FinderResult) -> (Vec<crate::onboard::Finding>, usize) {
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
pub(super) fn is_plain_problem(f: &crate::onboard::Finding) -> bool {
    use camerata_api_types::audit::FindingKind;
    !matches!(
        f.kind,
        Some(FindingKind::ConventionObserved(_) | FindingKind::NoConvention(_))
    )
}

#[tokio::test]
async fn an_app_that_uses_another_accepted_way_everywhere_is_silent() {
    let seen = json!([{"id": "primitive", "count": 6, "places": [place(2), place(5)]}]);
    {
        let label = RULE;
        let r = review(
            &choice_corpus(),
            seen.clone(),
            vec![only_a_way(labeled(wrong_at(5, "medium"), label))],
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
        vec![only_a_way(labeled(wrong_at(5, "low"), RULE))],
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
            vec![only_a_way(labeled(wrong_at(5, "medium"), RULE))],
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
        vec![only_a_way(labeled(wrong_at(5, "medium"), RULE))],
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
    let mut p = only_a_way(labeled(wrong_at(2, "medium"), RULE));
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

/// What the code does at the place: one accepted way that is not the default, the default way, a
/// mix of two, and an accepted way under a rule that also has a way that is always wrong.
fn situations() -> Vec<(&'static str, RuleKind, Value)> {
    let way = |id: &str| json!([{"id": id, "count": 6, "places": [place(2)]}]);
    vec![
        ("another way", RuleKind::Decision, way("primitive")),
        ("the default way", RuleKind::Decision, way("component")),
        (
            "a mix",
            RuleKind::Decision,
            json!([
                {"id": "component", "count": 3, "places": [place(3)]},
                {"id": "primitive", "count": 3, "places": [place(2)]}
            ]),
        ),
        (
            "beside a wrong way",
            RuleKind::DecisionWithFloor,
            way("primitive"),
        ),
    ]
}

/// The same place (line 2, listed under an accepted way) from both sides: a harm written there
/// stays whatever its label and severity, and only the reviewer's own statement that the place
/// just uses another way is refused.
#[tokio::test]
async fn at_one_place_a_harm_is_kept_and_only_the_bare_claim_is_refused() {
    for (name, kind, seen) in situations() {
        let corpus = corpus_of(kind, EnforcementKind::Architectural);
        for severity in ["critical", "high", "medium", "low"] {
            for label in [RULE, "one query for each row"] {
                let at = format!("{name}, {severity}, {label}");
                let harm = labeled(wrong_at(2, severity), label);
                let r = review(&corpus, seen.clone(), vec![harm.clone()], None).await;
                let (kept, refused) = split(&r);
                assert_eq!(refused, 0, "{at}");
                let row = kept
                    .iter()
                    .find(|f| f.line == 2 && is_plain_problem(f))
                    .unwrap_or_else(|| panic!("{at}: the harm is gone: {kept:?}"));
                assert_eq!(row.severity, severity, "{at}");
                // Written from the rule at a place the rule accepts: only a person can tell.
                assert_eq!(row.needs_review, label == RULE, "{at}: {row:?}");

                let r = review(&corpus, seen.clone(), vec![only_a_way(harm)], None).await;
                let (kept, refused) = split(&r);
                let bare = label == RULE && matches!(severity, "medium" | "low");
                assert_eq!(refused, usize::from(bare), "{at}");
                // The claim beside a severity or a label that says more is held.
                assert_eq!(
                    kept.iter()
                        .any(|f| f.line == 2 && is_plain_problem(f) && f.needs_review),
                    !bare,
                    "{at}: {kept:?}"
                );
            }
        }
    }
}

/// The open route of the review: the guarded places are listed under a way and this one under
/// none, so nobody said that it uses an accepted way.
#[tokio::test]
async fn a_place_that_no_way_lists_is_never_refused() {
    for (name, kind, seen) in situations() {
        let corpus = corpus_of(kind, EnforcementKind::Architectural);
        for severity in ["critical", "high", "medium", "low"] {
            for claim in [false, true] {
                let at = format!("{name}, {severity}, claim {claim}");
                let p = labeled(wrong_at(5, severity), RULE);
                let p = if claim { only_a_way(p) } else { p };
                let r = review(&corpus, seen.clone(), vec![p], None).await;
                let (kept, refused) = split(&r);
                assert_eq!(refused, 0, "{at}");
                let row = kept
                    .iter()
                    .find(|f| f.line == 5 && is_plain_problem(f))
                    .unwrap_or_else(|| panic!("{at}: the problem is gone: {kept:?}"));
                assert_eq!(row.severity, severity, "{at}");
                assert_eq!(row.needs_review, claim, "{at}");
            }
        }
    }
}

/// Each further place is judged alone: the one no way lists stays, held, when the problem at the
/// first place is refused.
#[tokio::test]
async fn a_further_place_that_no_way_lists_outlives_the_refused_one() {
    let mut p = only_a_way(labeled(wrong_at(2, "medium"), RULE));
    p["places"] = json!([place(3), place(5)]);
    let r = review(
        &choice_corpus(),
        json!([{"id": "primitive", "count": 6, "places": [place(2), place(3)]}]),
        vec![p],
        None,
    )
    .await;
    let (kept, refused) = split(&r);
    assert_eq!(refused, 2, "lines 2 and 3");
    let at: Vec<(usize, bool)> = kept
        .iter()
        .filter(|f| is_plain_problem(f))
        .map(|f| (f.line, f.needs_review))
        .collect();
    assert_eq!(at, vec![(5, true)], "{kept:?}");
}

/// The refusal at the full size of the standard: 8,500 problems, half of them bare claims at a
/// listed place and half at a place no way lists.
#[test]
fn a_run_at_real_size_refuses_only_the_bare_claims_and_stays_quick() {
    let census =
        |id: &str, count: usize, places: Vec<usize>| camerata_api_types::audit::OptionCensus {
            option_id: id.into(),
            label: id.into(),
            violates: false,
            count: Some(count),
            places: places
                .into_iter()
                .map(|line| camerata_api_types::audit::CensusPlace {
                    path: "src/a.rs".into(),
                    line,
                    ..Default::default()
                })
                .collect(),
        };
    let records: Vec<_> = (0..145)
        .map(|n| camerata_api_types::audit::RuleConvention {
            repo: "acme/app".into(),
            rule_id: format!("ACME-{n}"),
            default_option_id: Some("component".into()),
            judged_option_id: Some("component".into()),
            observed_option_id: Some("primitive".into()),
            assessed_places: Some(9),
            places_recorded: true,
            options: vec![
                census("component", 0, vec![]),
                census("primitive", 9, (1..10).collect()),
            ],
            standard: camerata_api_types::audit::StandardState {
                option_id: Some("primitive".into()),
                source: camerata_api_types::audit::StandardSource::Observed,
                ..Default::default()
            },
            finder_rows: Vec::new(),
            note_only: false,
            wrong_way_severity: None,
        })
        .collect();
    let open: HashSet<String> = records.iter().map(|r| r.rule_id.clone()).collect();
    for _repo in 0..13 {
        let problems: Vec<Problem> = (0..8_500 / 13)
            .map(|n| {
                let line = if n % 2 == 0 { 1 + n % 9 } else { 100 + n };
                let v = only_a_way(labeled(wrong_at(line, "low"), &format!("ACME-{}", n % 145)));
                crate::ai_audit::agent_finder::reply::parse_problem(&v).unwrap()
            })
            .collect();
        let mut findings: Vec<crate::onboard::Finding> = problems
            .iter()
            .map(|p| crate::onboard::Finding {
                repo: "acme/app".into(),
                path: "src/a.rs".into(),
                line: p.line,
                rule_id: p.label.clone(),
                severity: "low".into(),
                captures: [(FINDER_PROBLEM_CAPTURE.to_string(), "1".to_string())].into(),
                ..Default::default()
            })
            .collect();
        let started = std::time::Instant::now();
        let refused = rekey_non_departing(
            &mut findings,
            &problems,
            &records,
            &open,
            &HashSet::new(),
            &open,
        );
        assert!(
            started.elapsed().as_millis() < 1_000,
            "{:?}",
            started.elapsed()
        );
        assert_eq!(refused, problems.len().div_ceil(2));
        assert_eq!(
            findings.iter().filter(|f| f.needs_review).count(),
            problems.len() / 2
        );
    }
}

/// The way was picked for this inspection only: the saved project knows nothing, and the pick
/// arrives as the rule's directive.
#[tokio::test]
async fn a_way_picked_for_this_inspection_only_is_not_forgotten() {
    for (label, claim) in [(RULE, false), (RULE, true), ("wrong way", false)] {
        let p = labeled(wrong_at(5, "medium"), label);
        let agent = ScriptedAgent::new(full_script(
            &[("src/a.rs", 6), ("src/b.rs", 4)],
            vec![if claim { only_a_way(p) } else { p }],
            vec![],
            vec![
                json!({"rule": RULE, "answer": "problems", "problems": [1],
                       "options": [{"id": "component", "count": 6, "places": [place(5)]}]}),
                answer_clean("SEC-TWO-1", "src/a.rs", 1),
            ],
        ));
        let opts = options();
        assert!(opts.chosen_options.is_empty());
        let rules = vec![
            AuditRule::new(RULE, "Draw images the primitive way."),
            AuditRule::new("SEC-TWO-1", "Check the caller."),
        ];
        let r = run_with(&agent, &repo_files(), &rules, &choice_corpus(), &opts).await;
        let (kept, refused) = split(&r);
        assert_eq!(refused, 0, "{label}, {claim}");
        assert!(
            kept.iter().any(|f| f.line == 5 && is_plain_problem(f)),
            "{label}, {claim}: {kept:?}"
        );
    }
}

/// A way with a limit is never called right, so nothing about it is refused.
#[tokio::test]
async fn a_claim_about_a_way_with_a_limit_is_held() {
    let id = "RUST-SQLX-CONNECTION-POOL-SIZED-1";
    let mut set = camerata_rules::RuleSet::default();
    let mut r = camerata_rules::bare_rule(id, "universal");
    r.enforcement = EnforcementKind::Prose;
    r.options = vec![
        option("one-shared-pool", false),
        option("create-connection-per-query", false),
    ];
    r.default_option = Some("one-shared-pool".into());
    r.kind = Some(RuleKind::Decision);
    set.push(r);
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        vec![only_a_way(labeled(wrong_at(5, "medium"), id))],
        vec![],
        vec![json!({"rule": id, "answer": "problems", "problems": [1],
                    "options": [{"id": "create-connection-per-query", "count": 6, "places": [place(5)]}]})],
    ));
    let rules = vec![AuditRule::new(id, "Draw images the one-shared-pool way.")];
    let r = run_with(&agent, &repo_files(), &rules, &set, &options()).await;
    let (kept, refused) = split(&r);
    assert_eq!(refused, 0);
    assert!(
        kept.iter().any(|f| f.line == 5 && f.needs_review),
        "{kept:?}"
    );
}
