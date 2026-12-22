//! The compare of one run and of several runs against the bar.

use std::collections::BTreeMap;

use super::judge::*;
use super::key::*;
use super::rows::{AlsoAt, Row, RunInput};

pub(super) const RULE: &str = "ARCH-EXAMPLE-1";
pub(super) const OTHER: &str = "ARCH-EXAMPLE-2";

fn lines(file: &str, first: usize, last: usize) -> Lines {
    Lines {
        file: file.into(),
        first,
        last,
    }
}

/// A key of `acme-x`: two planted cases of [`RULE`] (one across two files), one trap of
/// [`RULE`] and one planted case of [`OTHER`].
pub(super) fn key() -> ResolvedKey {
    let range = SeverityRange {
        min: Severity::Medium,
        max: Severity::High,
    };
    ResolvedKey {
        app: "acme-x".into(),
        twin: "acme-x-right".into(),
        rules: vec![
            KeyRule {
                id: RULE.into(),
                story: 1664,
                severity: range,
            },
            KeyRule {
                id: OTHER.into(),
                story: 1668,
                severity: SeverityRange {
                    min: Severity::Low,
                    max: Severity::Medium,
                },
            },
        ],
        cases: vec![
            ResolvedCase {
                id: "order-split".into(),
                rule: RULE.into(),
                expect: Expect::Finding,
                places: vec![lines("app/checkout.ts", 20, 24)],
                twin: vec![lines("app/checkout.ts", 20, 20)],
            },
            ResolvedCase {
                id: "page-and-route".into(),
                rule: RULE.into(),
                expect: Expect::Finding,
                places: vec![lines("app/page.tsx", 10, 10), lines("app/route.ts", 40, 41)],
                twin: vec![lines("app/route.ts", 40, 40)],
            },
            ResolvedCase {
                id: "log-only".into(),
                rule: RULE.into(),
                expect: Expect::NoFinding,
                places: vec![lines("app/audit.ts", 7, 7)],
                twin: vec![],
            },
            ResolvedCase {
                id: "no-time-limit".into(),
                rule: OTHER.into(),
                expect: Expect::Finding,
                places: vec![lines("lib/pay.ts", 12, 12)],
                twin: vec![lines("lib/pay.ts", 12, 12)],
            },
        ],
    }
}

pub(super) fn row(repo: &str, path: &str, line: usize, rule: &str, severity: &str) -> Row {
    Row {
        repo: repo.into(),
        path: path.into(),
        line,
        rules: vec![rule.into()],
        severity: severity.into(),
        kind: "defect".into(),
        also: vec![],
    }
}

/// Rows that report every planted case once, at the right severity, and nothing else.
pub(super) fn perfect_rows() -> Vec<Row> {
    vec![
        row("acme/acme-x", "app/checkout.ts", 22, RULE, "high"),
        row("acme/acme-x", "app/route.ts", 40, RULE, "medium"),
        row("acme/acme-x", "lib/pay.ts", 12, OTHER, "low"),
    ]
}

/// A run that inspected the app and its twin, with these rows.
pub(super) fn both(rows: Vec<Row>) -> RunInput {
    RunInput {
        rows,
        repos: vec!["acme/acme-x".into(), "acme/acme-x-right".into()],
    }
}

fn rule_run<'a>(result: &'a RunResult, rule: &str) -> &'a RuleRun {
    result
        .rules
        .iter()
        .find(|r| r.rule == rule)
        .unwrap_or_else(|| panic!("no result for {rule}: {result:?}"))
}

#[test]
fn a_run_that_reports_every_planted_case_finds_them_all() {
    let result = judge_run("run-1", &both(perfect_rows().to_vec()), &[key()], 3);
    let rule = rule_run(&result, RULE);
    assert!(rule.judged);
    let found: Vec<_> = rule.found.iter().map(|f| f.case.as_str()).collect();
    assert_eq!(found, ["order-split", "page-and-route"]);
    assert!(rule.found.iter().all(|f| f.in_range && f.rows == 1));
    assert!(rule.missed.is_empty() && rule.wrong.is_empty());
    assert_eq!(rule_run(&result, OTHER).found.len(), 1);
    assert!(result.apps_not_in_run.is_empty());
}

#[test]
fn a_case_nobody_reported_is_missed_with_its_first_place() {
    let rows = [row("acme-x", "app/checkout.ts", 22, RULE, "high")];
    let result = judge_run("run-1", &both(rows.to_vec()), &[key()], 3);
    let rule = rule_run(&result, RULE);
    assert_eq!(
        rule.missed,
        vec![Missed {
            case: "page-and-route".into(),
            app: "acme-x".into(),
            at: "app/page.tsx:10".into(),
        }]
    );
}

#[test]
fn a_row_on_either_file_of_a_two_file_case_finds_it() {
    let rows = [row("acme-x", "app/page.tsx", 10, RULE, "high")];
    let result = judge_run("r", &both(rows.to_vec()), &[key()], 0);
    assert!(rule_run(&result, RULE)
        .found
        .iter()
        .any(|f| f.case == "page-and-route"));
}

#[test]
fn a_row_whose_other_place_is_on_the_case_finds_it() {
    let mut r = row("acme-x", "app/other.ts", 1, RULE, "high");
    r.also = vec![AlsoAt {
        repo: "acme-x".into(),
        path: "app/route.ts".into(),
        line: 41,
    }];
    let result = judge_run("r", &both([r].to_vec()), &[key()], 0);
    let rule = rule_run(&result, RULE);
    assert!(rule.found.iter().any(|f| f.case == "page-and-route"));
    assert!(rule.wrong.is_empty(), "{:?}", rule.wrong);
}

#[test]
fn the_slack_counts_lines_before_and_after_a_place() {
    for (line, slack, found) in [
        (17, 3, true),
        (16, 3, false),
        (27, 3, true),
        (28, 3, false),
        (19, 0, false),
        (24, 0, true),
    ] {
        let rows = [row("acme-x", "app/checkout.ts", line, RULE, "high")];
        let result = judge_run("r", &both(rows.to_vec()), &[key()], slack);
        let hit = rule_run(&result, RULE)
            .found
            .iter()
            .any(|f| f.case == "order-split");
        assert_eq!(hit, found, "line {line} slack {slack}");
    }
}

#[test]
fn a_row_on_the_twin_is_wrong() {
    let mut rows = perfect_rows();
    rows.push(row(
        "acme/acme-x-right",
        "app/checkout.ts",
        20,
        RULE,
        "high",
    ));
    let result = judge_run("r", &both(rows.to_vec()), &[key()], 3);
    let rule = rule_run(&result, RULE);
    assert_eq!(rule.wrong.len(), 1);
    assert_eq!(rule.wrong[0].at, WrongAt::Twin);
    assert_eq!(rule.wrong[0].app, "acme-x-right");
    assert_eq!(rule.found.len(), 2, "the twin row finds nothing");
}

#[test]
fn a_row_on_a_trap_is_wrong_and_names_the_trap() {
    let mut rows = perfect_rows();
    rows.push(row("acme-x", "app/audit.ts", 7, RULE, "medium"));
    rows.push(row("acme-x", "app/audit.ts", 8, OTHER, "medium"));
    let result = judge_run("r", &both(rows.to_vec()), &[key()], 3);
    assert_eq!(
        rule_run(&result, RULE).wrong[0].at,
        WrongAt::Trap("log-only".into())
    );
    assert_eq!(
        rule_run(&result, OTHER).wrong[0].at,
        WrongAt::Trap("log-only".into()),
        "a trap is a trap for every rule"
    );
}

#[test]
fn a_row_where_nothing_is_planted_is_wrong() {
    let mut rows = perfect_rows();
    rows.push(row("acme-x", "lib/pay.ts", 12, RULE, "medium"));
    let result = judge_run("r", &both(rows.to_vec()), &[key()], 3);
    let rule = rule_run(&result, RULE);
    assert_eq!(rule.wrong.len(), 1);
    assert_eq!(rule.wrong[0].at, WrongAt::Unplanted);
    assert_eq!(
        (rule.wrong[0].path.as_str(), rule.wrong[0].line),
        ("lib/pay.ts", 12)
    );
}

#[test]
fn a_not_assessed_row_is_counted_and_finds_nothing() {
    let mut r = row("acme-x", "app/checkout.ts", 22, RULE, "info");
    r.kind = "not_assessed".into();
    let result = judge_run("r", &both([r].to_vec()), &[key()], 3);
    let rule = rule_run(&result, RULE);
    assert_eq!(rule.not_assessed, 1);
    assert!(rule.found.is_empty() && rule.wrong.is_empty());
    assert_eq!(rule.missed.len(), 2);
}

#[test]
fn rows_that_report_no_problem_are_not_judged() {
    for kind in ["convention_observed", "no_convention"] {
        let mut r = row("acme-x-right", "app/checkout.ts", 20, RULE, "info");
        r.kind = kind.into();
        let result = judge_run("r", &both([r].to_vec()), &[key()], 3);
        assert!(rule_run(&result, RULE).wrong.is_empty(), "{kind}");
    }
    for kind in ["defect", "deviation", "unspecified"] {
        let mut r = row("acme-x-right", "app/checkout.ts", 20, RULE, "high");
        r.kind = kind.into();
        let result = judge_run("r", &both([r].to_vec()), &[key()], 3);
        assert_eq!(rule_run(&result, RULE).wrong.len(), 1, "{kind}");
    }
}

#[test]
fn a_severity_outside_the_range_is_marked() {
    let rows = [row("acme-x", "app/checkout.ts", 22, RULE, "critical")];
    let result = judge_run("r", &both(rows.to_vec()), &[key()], 3);
    let found = &rule_run(&result, RULE).found[0];
    assert!(!found.in_range);
    assert_eq!(found.severity, "critical");
}

#[test]
fn two_rows_on_one_case_find_it_once_and_count_both() {
    let mut rows = perfect_rows();
    rows.push(row("acme-x", "app/checkout.ts", 23, RULE, "high"));
    let result = judge_run("r", &both(rows.to_vec()), &[key()], 3);
    let rule = rule_run(&result, RULE);
    let split: Vec<_> = rule
        .found
        .iter()
        .filter(|f| f.case == "order-split")
        .collect();
    assert_eq!(split.len(), 1);
    assert_eq!(split[0].rows, 2);
    assert!(rule.wrong.is_empty());
}

#[test]
fn a_row_counts_under_every_rule_it_carries() {
    let mut r = row("acme-x", "lib/pay.ts", 12, "SEC-SOMETHING-1", "low");
    r.rules.push(OTHER.into());
    let result = judge_run("r", &both([r].to_vec()), &[key()], 3);
    assert_eq!(rule_run(&result, OTHER).found.len(), 1);
    assert_eq!(result.outside_the_key.get("acme-x"), Some(&1));
}

#[test]
fn rows_of_rules_no_key_proves_are_counted_by_app_and_other_repos_ignored() {
    let mut rows = perfect_rows();
    rows.push(row("acme-x", "app/x.ts", 1, "SEC-ONE-1", "high"));
    rows.push(row("acme-x-right", "app/x.ts", 1, "SEC-ONE-1", "high"));
    rows.push(row("acme-x-right", "app/y.ts", 1, "SEC-TWO-1", "high"));
    rows.push(row("someone/elsewhere", "app/x.ts", 1, RULE, "high"));
    let result = judge_run("r", &both(rows.to_vec()), &[key()], 3);
    assert_eq!(result.outside_the_key.get("acme-x"), Some(&1));
    assert_eq!(result.outside_the_key.get("acme-x-right"), Some(&2));
    assert!(
        rule_run(&result, RULE).wrong.is_empty(),
        "another repository is not judged"
    );
}

#[test]
fn a_key_whose_app_or_twin_the_run_did_not_inspect_is_not_judged() {
    for repos in [
        vec!["acme/acme-y"],
        vec!["acme/acme-x-right"],
        vec!["acme-x"],
    ] {
        let input = RunInput {
            rows: vec![row("acme-x-right", "app/z.ts", 3, RULE, "high")],
            repos: repos.iter().map(|r| r.to_string()).collect(),
        };
        let result = judge_run("r", &input, &[key()], 3);
        assert_eq!(result.apps_not_in_run, ["acme-x"], "{repos:?}");
        let rule = rule_run(&result, RULE);
        assert!(!rule.judged, "{repos:?}");
        assert!(rule.missed.is_empty() && rule.wrong.is_empty(), "{repos:?}");
    }
}

#[test]
fn a_clean_twin_with_no_row_is_still_inspected() {
    let result = judge_run("r", &both(perfect_rows()), &[key()], 3);
    assert!(result.apps_not_in_run.is_empty());
    assert!(rule_run(&result, RULE).judged);
}

// ── Several runs and the bar ─────────────────────────────────────────────────────────────

fn verdict_of(runs: &[RunResult], bar: usize) -> RuleVerdict {
    verdicts(runs, &[key()], &BTreeMap::new(), bar)
        .into_iter()
        .find(|v| v.rule == RULE)
        .expect("a verdict for the rule")
}

fn run(name: &str, rows: &[Row]) -> RunResult {
    judge_run(name, &both(rows.to_vec()), &[key()], 3)
}

/// A run that inspected another app only.
fn run_of_y(name: &str) -> RunResult {
    let input = RunInput {
        rows: vec![row("acme/acme-y", "a.ts", 1, "SEC-ONE-1", "high")],
        repos: vec!["acme/acme-y".into()],
    };
    judge_run(name, &input, &[key()], 3)
}

#[test]
fn three_perfect_runs_pass_the_bar_of_three() {
    let runs: Vec<_> = (1..=3)
        .map(|n| run(&format!("run-{n}"), &perfect_rows()))
        .collect();
    let v = verdict_of(&runs, 3);
    assert_eq!(v.verdict, Verdict::Passes);
    assert_eq!(v.runs_judged, 3);
    assert_eq!(
        v.cases,
        vec![("order-split".into(), 3), ("page-and-route".into(), 3)]
    );
    assert_eq!((v.severity_outside, v.severity_checked), (0, 6));
    assert_eq!(v.story, 1664);
    assert_eq!(v.range_from, RangeFrom::Story);
}

#[test]
fn two_runs_are_not_enough_for_a_bar_of_three() {
    let runs: Vec<_> = (1..=2)
        .map(|n| run(&format!("run-{n}"), &perfect_rows()))
        .collect();
    assert_eq!(
        verdict_of(&runs, 3).verdict,
        Verdict::NotEnoughRuns { judged: 2, bar: 3 }
    );
    assert_eq!(
        verdict_of(&runs, 2).verdict,
        Verdict::Passes,
        "the bar is a setting"
    );
}

#[test]
fn a_case_missed_in_one_run_of_three_is_below_the_bar_and_named() {
    let mut runs: Vec<_> = (1..=2)
        .map(|n| run(&format!("run-{n}"), &perfect_rows()))
        .collect();
    runs.push(run("run-3", &perfect_rows()[..1]));
    let v = verdict_of(&runs, 3);
    let Verdict::Below(reasons) = &v.verdict else {
        panic!("{:?}", v.verdict)
    };
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("page-and-route") && r.contains("2 of 3")),
        "{reasons:?}"
    );
    assert_eq!(v.missed.len(), 1);
    assert_eq!(v.missed[0].0, "run-3");
}

#[test]
fn one_wrong_report_in_one_run_is_below_the_bar() {
    let mut rows = perfect_rows();
    rows.push(row("acme-x-right", "app/checkout.ts", 20, RULE, "high"));
    let runs = vec![
        run("run-1", &perfect_rows()),
        run("run-2", &rows),
        run("run-3", &perfect_rows()),
    ];
    let v = verdict_of(&runs, 3);
    let Verdict::Below(reasons) = &v.verdict else {
        panic!("{:?}", v.verdict)
    };
    assert!(
        reasons.iter().any(|r| r.contains("wrongly reported")),
        "{reasons:?}"
    );
    assert_eq!(v.wrong.len(), 1);
    assert_eq!(v.wrong[0].0, "run-2");
}

#[test]
fn a_severity_outside_the_range_is_counted_but_does_not_decide_the_bar() {
    let mut rows = perfect_rows();
    rows[0].severity = "low".into();
    let runs: Vec<_> = (1..=3).map(|n| run(&format!("run-{n}"), &rows)).collect();
    let v = verdict_of(&runs, 3);
    assert_eq!(v.verdict, Verdict::Passes);
    assert_eq!((v.severity_outside, v.severity_checked), (3, 6));
}

#[test]
fn the_corpus_range_wins_over_the_story_range_when_the_build_has_the_rule() {
    let mut corpus = BTreeMap::new();
    corpus.insert(
        RULE.to_string(),
        SeverityRange {
            min: Severity::Low,
            max: Severity::Low,
        },
    );
    let runs: Vec<_> = (1..=3)
        .map(|n| run(&format!("run-{n}"), &perfect_rows()))
        .collect();
    let v = verdicts(&runs, &[key()], &corpus, 3)
        .into_iter()
        .find(|v| v.rule == RULE)
        .unwrap();
    assert_eq!(v.range_from, RangeFrom::Corpus);
    assert_eq!(v.range.max, Severity::Low);
    assert_eq!(
        v.severity_outside, 6,
        "high and medium are outside low to low"
    );
}

#[test]
fn a_rule_no_run_inspected_has_not_enough_runs() {
    let runs: Vec<_> = (1..=3).map(|n| run_of_y(&format!("run-{n}"))).collect();
    assert_eq!(
        verdict_of(&runs, 3).verdict,
        Verdict::NotEnoughRuns { judged: 0, bar: 3 }
    );
}

#[test]
fn every_rule_of_every_key_gets_a_verdict_in_rule_order() {
    let runs = vec![run("run-1", &perfect_rows())];
    let ids: Vec<_> = verdicts(&runs, &[key()], &BTreeMap::new(), 1)
        .into_iter()
        .map(|v| v.rule)
        .collect();
    assert_eq!(ids, [RULE, OTHER]);
}

#[test]
fn a_bar_of_zero_is_read_as_one() {
    let v = verdict_of(&[], 0);
    assert_eq!(v.verdict, Verdict::NotEnoughRuns { judged: 0, bar: 1 });
}
