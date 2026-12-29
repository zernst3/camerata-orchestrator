//! What the rows and the counts of the earlier inspection come to when only some files, or none,
//! are read again (#1798).

use camerata_api_types::audit::{ConventionObservedKind, NoConventionKind};

use super::*;
use crate::ai_audit::not_assessed_findings;
use crate::scan_ledger::CellState;

const REPO: &str = "acme/app";
const RULE: &str = "JAVASCRIPT-WAYS-1";
const OTHER: &str = "JAVASCRIPT-OTHER-1";
const NO_FILES: &str = "no javascript files matched this inspection's file set";

fn row(rule: &str, path: &str, kind: Option<FindingKind>) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        rule_id: rule.to_string(),
        kind,
        ..Finding::default()
    }
}

fn no_single_way(snippet: &str) -> Finding {
    Finding {
        snippet: snippet.to_string(),
        ..row(
            RULE,
            "",
            Some(FindingKind::NoConvention(NoConventionKind {
                observed_options: Vec::new(),
                left_to_client: false,
            })),
        )
    }
}

fn follows(option: &str, path: &str) -> Finding {
    let kind = ConventionObservedKind {
        convention_option_id: option.to_string(),
        convention_label: option.to_string(),
        standard_source: None,
        differs_from_default: None,
        other_places: 0,
        open_places: 0,
        checked_places: None,
    };
    row(RULE, path, Some(FindingKind::ConventionObserved(kind)))
}

/// The earlier inspection: both rules checked, and `rows` found.
struct Earlier {
    prior: ScanManifest,
}

impl Earlier {
    fn with(rows: &[Finding]) -> Self {
        let mut ledger = ScanLedger::new();
        let (mut fired, _) = split_fired_and_not_assessed(rows);
        for rule in [RULE, OTHER] {
            let found = fired.remove(rule).unwrap_or(0);
            ledger.record_rule(REPO, rule, RuleTier::Semantic, true, None, 3, found);
        }
        let judgments = judgments_of(&ledger, REPO, [RULE, OTHER].into_iter(), rows, |_| true);
        let mut prior = ScanManifest::default();
        prior.judgments.insert(REPO.to_string(), judgments);
        Self { prior }
    }

    fn rules(&self) -> EarlierRules<'_> {
        EarlierRules {
            prior: &self.prior,
            repo: REPO,
            commit: None,
        }
    }
}

fn selected() -> Vec<(String, String)> {
    [RULE, OTHER]
        .map(|rule| (rule.to_string(), String::new()))
        .to_vec()
}

/// The ledger and the rows after `fresh` came of the files read again.
fn joined(
    earlier: &Earlier,
    mut fresh: Vec<Finding>,
    mut kept: Vec<Finding>,
    about_the_repo: Vec<Finding>,
) -> (ScanLedger, Vec<Finding>) {
    let mut ledger = ScanLedger::new();
    let (mut fired, not_assessed) = split_fired_and_not_assessed(&fresh);
    for (rule, _) in selected() {
        let why = not_assessed.get(&rule).cloned();
        let found = fired.remove(&rule).unwrap_or(0);
        let ran = why.is_none();
        ledger.record_rule(REPO, rule, RuleTier::Semantic, ran, why, 1, found);
    }
    let rules = selected();
    earlier
        .rules()
        .join(&mut ledger, &rules, &mut fresh, &mut kept, about_the_repo);
    kept.extend(fresh);
    (ledger, kept)
}

fn found(ledger: &ScanLedger, rule: &str) -> usize {
    ledger.rule_for_repo(rule, REPO).unwrap().findings_emitted
}

fn is_open(ledger: &ScanLedger, rule: &str) -> bool {
    matches!(
        ledger.cell_state(rule, REPO, true),
        CellState::NotReviewed { .. }
    )
}

#[test]
fn no_file_to_look_at_is_no_answer_for_the_repository() {
    let whole = no_single_way("3 / 2");
    let earlier = Earlier::with(std::slice::from_ref(&whole));
    let nothing_read = not_assessed_findings(REPO, &[(RULE.to_string(), NO_FILES.to_string())]);
    let (ledger, rows) = joined(&earlier, nothing_read, Vec::new(), vec![whole.clone()]);
    assert_eq!(rows, [whole]);
    assert_eq!(found(&ledger, RULE), 1);
    assert!(ledger.rule_for_repo(RULE, REPO).unwrap().ran);
}

#[test]
fn a_part_of_the_files_does_not_overrule_the_row_of_the_whole_repository() {
    let whole = no_single_way("3 / 2");
    let earlier = Earlier::with(std::slice::from_ref(&whole));
    for of_a_part in [follows("a", "src/new.ts"), no_single_way("1 / 1")] {
        let problem = row(RULE, "src/new.ts", None);
        let fresh = vec![of_a_part, problem.clone()];
        let (ledger, rows) = joined(&earlier, fresh, Vec::new(), vec![whole.clone()]);
        assert_eq!(rows, [whole.clone(), problem], "a problem is never dropped");
        assert_eq!(found(&ledger, RULE), 2, "each row once");
    }
}

#[test]
fn another_way_in_a_part_of_the_files_stands_beside_the_way_seen_before() {
    let whole = follows("a", "");
    let earlier = Earlier::with(std::slice::from_ref(&whole));
    let (_, same) = joined(
        &earlier,
        vec![follows("a", "src/new.ts")],
        Vec::new(),
        vec![whole.clone()],
    );
    assert_eq!(same, std::slice::from_ref(&whole), "said once");
    let split = no_single_way("1 / 1");
    let (_, both) = joined(
        &earlier,
        vec![split.clone()],
        Vec::new(),
        vec![whole.clone()],
    );
    assert_eq!(both, [whole, split]);
}

#[test]
fn a_problem_of_the_repository_is_not_lost_to_another_one_of_the_same_rule() {
    let about = |snippet: &str| Finding {
        snippet: snippet.to_string(),
        ..row(RULE, "", None)
    };
    let earlier = Earlier::with(&[about("no test runs")]);
    let (ledger, rows) = joined(
        &earlier,
        vec![about("no build runs")],
        Vec::new(),
        vec![about("no test runs")],
    );
    assert_eq!(rows, [about("no test runs"), about("no build runs")]);
    assert_eq!(found(&ledger, RULE), 2);
    let (ledger, rows) = joined(
        &earlier,
        vec![about("no test runs")],
        Vec::new(),
        vec![about("no test runs")],
    );
    assert_eq!(rows, [about("no test runs")]);
    assert_eq!(found(&ledger, RULE), 1);
}

/// The same words, rated higher in the files read again: the earlier row stays, with the higher
/// severity. A lower one changes nothing.
#[test]
fn one_problem_rated_twice_keeps_the_higher_severity() {
    let about = |severity: &str| Finding {
        snippet: "no test runs".to_string(),
        severity: severity.to_string(),
        ..row(RULE, "", None)
    };
    for (before, now, after) in [
        ("medium", "high", "high"),
        ("high", "medium", "high"),
        ("low", "low", "low"),
    ] {
        let earlier = Earlier::with(&[about(before)]);
        let whole = vec![about(before)];
        let (ledger, rows) = joined(&earlier, vec![about(now)], Vec::new(), whole);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].severity, after, "{before} then {now}");
        assert_eq!(found(&ledger, RULE), 1);
        let said = crate::severity_bounds::recorded_adjustments(&rows[0]);
        assert_eq!(said.is_empty(), before == after, "{said:?}");
    }
}

/// Nothing is left of the way the repository followed, whether or not a file was read again.
#[test]
fn a_way_without_its_row_is_open() {
    let earlier = Earlier::with(&[follows("a", "src/old.ts")]);
    let mut ledger = ScanLedger::new();
    earlier.rules().keep(&mut ledger, &selected(), &[]);
    assert_eq!(found(&ledger, RULE), 0);
    assert!(is_open(&ledger, RULE));
    assert_eq!(ledger.cell_state(OTHER, REPO, true), CellState::Clean);

    let nothing_read = not_assessed_findings(REPO, &[(RULE.to_string(), NO_FILES.to_string())]);
    let (ledger, rows) = joined(&earlier, nothing_read, Vec::new(), Vec::new());
    assert!(rows.is_empty());
    assert!(is_open(&ledger, RULE));
}

/// The count follows the rows, and a rule cited second on a row has a problem too.
#[test]
fn only_the_rows_that_are_left_count() {
    let gone = row(RULE, "src/old.ts", None);
    let stays = Finding {
        also_matches: vec![OTHER.to_string()],
        ..row(RULE, "src/other.ts", None)
    };
    let earlier = Earlier::with(&[gone.clone(), stays.clone()]);
    let mut ledger = ScanLedger::new();
    earlier
        .rules()
        .keep(&mut ledger, &selected(), std::slice::from_ref(&stays));
    assert_eq!((found(&ledger, RULE), found(&ledger, OTHER)), (1, 1));
    let (ledger, _) = joined(&earlier, Vec::new(), vec![stays], Vec::new());
    assert_eq!((found(&ledger, RULE), found(&ledger, OTHER)), (1, 1));

    let earlier = Earlier::with(&[gone]);
    let mut ledger = ScanLedger::new();
    earlier.rules().keep(&mut ledger, &selected(), &[]);
    assert_eq!(ledger.cell_state(RULE, REPO, true), CellState::Clean);
}
