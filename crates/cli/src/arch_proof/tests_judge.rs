//! The compare of one run and of several runs against the bar.

use std::collections::BTreeMap;

use super::judge::*;
use super::key::*;
use super::rows::{AlsoAt, Row, RunInput};

pub(super) const RULE: &str = "ARCH-EXAMPLE-1";
pub(super) const OTHER: &str = "ARCH-EXAMPLE-2";

fn lines(file: &str, first: usize, last: usize) -> Lines {
    Lines {
        app: "acme-x".into(),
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
                severity: None,
                shape: Some(Shape::Plain),
                area: None,
            },
            ResolvedCase {
                id: "page-and-route".into(),
                rule: RULE.into(),
                expect: Expect::Finding,
                places: vec![lines("app/page.tsx", 10, 10), lines("app/route.ts", 40, 41)],
                twin: vec![lines("app/route.ts", 40, 40)],
                severity: None,
                shape: Some(Shape::AcrossParts),
                area: Some(Area::AppAndServer),
            },
            ResolvedCase {
                id: "log-only".into(),
                rule: RULE.into(),
                expect: Expect::NoFinding,
                places: vec![lines("app/audit.ts", 7, 7)],
                twin: vec![],
                severity: None,
                shape: None,
                area: None,
            },
            ResolvedCase {
                id: "no-time-limit".into(),
                rule: OTHER.into(),
                expect: Expect::Finding,
                places: vec![lines("lib/pay.ts", 12, 12)],
                twin: vec![lines("lib/pay.ts", 12, 12)],
                severity: None,
                shape: Some(Shape::Plain),
                area: Some(Area::Payments),
            },
        ],
        with: None,
        sealed: false,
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
        reason: String::new(),
        also: vec![],
        cited: vec![],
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
        ..Default::default()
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
            filed_under: None,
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
    assert_eq!(rule.not_assessed.len(), 1);
    assert_eq!(rule.not_assessed[0].at, "app/checkout.ts:22");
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
    assert_eq!(
        result.outside_the_key.get("acme-x"),
        Some(&1),
        "a row that reports no problem is not counted"
    );
}

#[test]
fn rows_of_rules_no_key_proves_are_counted_by_app_and_other_repos_ignored() {
    let mut rows = perfect_rows();
    rows.push(row("acme-x", "app/x.ts", 1, "SEC-ONE-1", "high"));
    rows.push(row("acme-x-right", "app/x.ts", 1, "SEC-ONE-1", "high"));
    rows.push(row("acme-x-right", "app/y.ts", 1, "SEC-TWO-1", "high"));
    rows.push(row("someone/elsewhere", "app/x.ts", 1, RULE, "high"));
    let mut observed = row("acme-x", "app/z.ts", 1, "SEC-THREE-1", "info");
    observed.kind = "convention_observed".into();
    rows.push(observed);
    let result = judge_run("r", &both(rows.to_vec()), &[key()], 3);
    assert_eq!(
        result.outside_the_key.get("acme-x"),
        Some(&1),
        "a row that reports no problem is not counted"
    );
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
            ..Default::default()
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
        ..Default::default()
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
    let tally: Vec<_> = v
        .cases
        .iter()
        .map(|c| (c.case.as_str(), c.found, c.class))
        .collect();
    assert_eq!(
        tally,
        [
            ("order-split", 3, CaseClass::Major),
            ("page-and-route", 3, CaseClass::Major)
        ],
        "a case is as severe as its rule's highest severity unless it says otherwise"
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
fn a_rule_no_run_inspected_is_not_inspected_and_no_pass() {
    let runs: Vec<_> = (1..=3).map(|n| run_of_y(&format!("run-{n}"))).collect();
    let v = verdict_of(&runs, 3);
    assert_eq!(v.verdict, Verdict::NotInspected);
    assert_eq!(v.not_inspected, ["acme-x"]);
    assert!(v.cases.is_empty(), "no case is counted: {:?}", v.cases);
}

/// The key of a second app, `acme-y`, with one high case of [`RULE`].
pub(super) fn key_y() -> ResolvedKey {
    let mut key = key();
    key.app = "acme-y".into();
    key.twin = "acme-y-right".into();
    key.rules.truncate(1);
    key.cases.truncate(1);
    key.cases[0].id = "stock-split".into();
    for place in &mut key.cases[0].places {
        place.app = key.app.clone();
    }
    key
}

/// A run of `acme-y` and its twin against both keys, that finds its case or misses it.
fn run_y(name: &str, finds: bool) -> RunResult {
    let mut rows = Vec::new();
    if finds {
        rows.push(row("acme/acme-y", "app/checkout.ts", 20, RULE, "high"));
    }
    let input = RunInput {
        rows,
        repos: vec!["acme/acme-y".into(), "acme/acme-y-right".into()],
        ..Default::default()
    };
    judge_run(name, &input, &[key(), key_y()], 3)
}

/// `n` runs of `acme-x` against both keys, each perfect.
fn runs_x(n: usize) -> Vec<RunResult> {
    (1..=n)
        .map(|n| {
            judge_run(
                &format!("x-{n}"),
                &both(perfect_rows()),
                &[key(), key_y()],
                3,
            )
        })
        .collect()
}

fn verdict_of_two(runs: &[RunResult]) -> RuleVerdict {
    verdict_for(runs, &[key(), key_y()], RULE, Bar::from(3))
}

#[test]
fn a_run_counts_only_for_the_cases_of_the_app_it_inspected() {
    let mut runs = runs_x(3);
    runs.extend((1..=3).map(|n| run_y(&format!("y-{n}"), true)));
    let v = verdict_of_two(&runs);
    assert_eq!(v.verdict, Verdict::Passes);
    let tally: Vec<_> = v
        .cases
        .iter()
        .map(|c| (c.case.as_str(), c.found, c.runs))
        .collect();
    assert_eq!(
        tally,
        [
            ("order-split", 3, 3),
            ("page-and-route", 3, 3),
            ("stock-split", 3, 3)
        ]
    );
    assert_eq!(v.runs_judged, 6);
    assert!(v.not_inspected.is_empty());
}

#[test]
fn a_key_without_a_run_is_named_and_its_cases_are_not_counted() {
    let v = verdict_of_two(&runs_x(3));
    assert_eq!(v.verdict, Verdict::Passes);
    assert_eq!(v.not_inspected, ["acme-y"]);
    assert!(v.cases.iter().all(|c| c.case != "stock-split"));
}

#[test]
fn a_case_missed_in_its_own_app_is_a_miss_beside_the_runs_of_another() {
    let mut runs = runs_x(3);
    runs.extend([run_y("y-1", true), run_y("y-2", false), run_y("y-3", true)]);
    let v = verdict_of_two(&runs);
    assert_eq!(
        v.verdict,
        Verdict::Below(vec!["stock-split found in 2 of 3 runs".into()])
    );
}

#[test]
fn the_runs_of_one_app_do_not_fill_the_bar_of_another() {
    let mut runs = runs_x(3);
    runs.push(run_y("y-1", true));
    let v = verdict_of_two(&runs);
    assert_eq!(v.verdict, Verdict::NotEnoughRuns { judged: 1, bar: 3 });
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
    let v = verdict_of(&[run("run-1", &[not_assessed_in("acme-x")])], 0);
    assert_eq!(v.verdict, Verdict::NotEnoughRuns { judged: 0, bar: 1 });
}

// ── The bar of #1663: every open high and critical case in every run, the sealed ones in 90 of
// 100, medium and low cases in 80 of 100, and nothing wrongly reported ──────────────────────────

fn verdict_for(runs: &[RunResult], keys: &[ResolvedKey], rule: &str, bar: Bar) -> RuleVerdict {
    verdicts(runs, keys, &BTreeMap::new(), bar)
        .into_iter()
        .find(|v| v.rule == rule)
        .expect("a verdict for the rule")
}

/// `n` runs of `key`, where the runs named in `without` leave out the row at that index of the
/// perfect rows.
fn runs_of(key: &ResolvedKey, n: usize, without: &[(usize, usize)]) -> Vec<RunResult> {
    (1..=n)
        .map(|i| {
            let rows: Vec<Row> = perfect_rows()
                .into_iter()
                .enumerate()
                .filter(|(at, _)| !without.contains(&(i, *at)))
                .map(|(_, r)| r)
                .collect();
            judge_run(
                &format!("run-{i}"),
                &both(rows),
                std::slice::from_ref(key),
                3,
            )
        })
        .collect()
}

#[test]
fn a_bar_of_a_number_of_runs_has_the_shares_of_the_table() {
    assert_eq!(
        Bar::from(3),
        Bar {
            runs: 3,
            sealed_share: 90,
            minor_share: 80,
            every_app: false,
        }
    );
}

#[test]
fn medium_and_low_cases_pass_when_found_in_eighty_of_a_hundred_tries() {
    let key = key();
    // OTHER's range is low to medium, so its case is a medium case.
    let one_miss = runs_of(&key, 5, &[(2, 2)]);
    let v = verdict_for(&one_miss, std::slice::from_ref(&key), OTHER, Bar::from(5));
    assert_eq!(v.cases[0].class, CaseClass::Minor);
    assert_eq!(v.verdict, Verdict::Passes, "4 of 5 is 80 of 100");
    assert_eq!(v.missed.len(), 1, "the miss is still listed");

    let two_misses = runs_of(&key, 5, &[(2, 2), (4, 2)]);
    let v = verdict_for(&two_misses, std::slice::from_ref(&key), OTHER, Bar::from(5));
    let Verdict::Below(reasons) = &v.verdict else {
        panic!("{:?}", v.verdict)
    };
    assert!(
        reasons.iter().any(
            |r| r.contains("medium and low cases of acme-x found in 3 of 5 tries")
                && r.contains("80")
        ),
        "{reasons:?}"
    );
}

/// `n` medium cases of [`RULE`] in `app`, one file each, named `{app}-1` and so on.
fn key_of_medium_cases(app: &str, n: usize, sealed: bool) -> ResolvedKey {
    let mut out = key();
    let case = out.cases[0].clone();
    out.app = app.into();
    out.twin = format!("{app}-right");
    out.rules.truncate(1);
    out.sealed = sealed;
    out.cases = (1..=n)
        .map(|at| ResolvedCase {
            id: format!("{app}-{at}"),
            places: vec![Lines {
                app: app.into(),
                ..lines(&format!("app/{at}.ts"), 5, 5)
            }],
            severity: (!sealed).then_some(Severity::Medium),
            ..case.clone()
        })
        .collect();
    out
}

/// Three runs over both apps that find every case of `keys` but the one named `missed`.
fn three_runs_without(keys: &[ResolvedKey], missed: &str) -> Vec<RunResult> {
    let mut input = RunInput::default();
    for key in keys {
        input.repos.push(format!("acme/{}", key.app));
        input.repos.push(format!("acme/{}", key.twin));
        for case in key.cases.iter().filter(|c| c.id != missed) {
            let repo = format!("acme/{}", key.app);
            input
                .rows
                .push(row(&repo, &case.places[0].file, 5, RULE, "medium"));
        }
    }
    (1..=3)
        .map(|n| judge_run(&format!("run-{n}"), &input, keys, 3))
        .collect()
}

/// The cases of a second app must not cover for the first: 15 of 18 tries over both apps are 83
/// of 100, while the small app has 3 of 6.
#[test]
fn the_share_of_medium_and_low_cases_holds_for_each_app() {
    let keys = [
        key_of_medium_cases("acme-big", 4, false),
        key_of_medium_cases("acme-small", 2, false),
    ];
    let v = verdict_for(
        &three_runs_without(&keys, "acme-small-2"),
        &keys,
        RULE,
        Bar::from(3),
    );
    assert_eq!(
        v.verdict,
        Verdict::Below(vec![
            "medium and low cases of acme-small found in 3 of 6 tries, the bar is 80 of 100".into()
        ])
    );
    let never: Vec<&str> = v
        .cases
        .iter()
        .filter(|c| c.found == 0)
        .map(|c| c.case.as_str())
        .collect();
    assert_eq!(never, ["acme-small-2"], "the case no run found is listed");

    let v = verdict_for(&three_runs_without(&keys, ""), &keys, RULE, Bar::from(3));
    assert_eq!(v.verdict, Verdict::Passes);
}

/// The sealed share is held the same way: 30 of 33 tries are 90 of 100, the small app has none.
#[test]
fn the_share_of_sealed_cases_holds_for_each_app() {
    let keys = [
        key_of_medium_cases("acme-big", 10, true),
        key_of_medium_cases("acme-small", 1, true),
    ];
    let v = verdict_for(
        &three_runs_without(&keys, "acme-small-1"),
        &keys,
        RULE,
        Bar::from(3),
    );
    assert_eq!(
        v.verdict,
        Verdict::Below(vec![
            "sealed high and critical cases of acme-small found in 0 of 3 tries, the bar is 90 of 100"
                .into()
        ])
    );
}

/// With one app the share is what it always was: one case of five may be missed in every run. It
/// passes, and the case is still listed with its misses.
#[test]
fn a_case_of_five_in_one_app_that_no_run_found_passes_and_is_listed() {
    let keys = [key_of_medium_cases("acme-big", 5, false)];
    let runs = three_runs_without(&keys, "acme-big-3");
    let v = verdict_for(&runs, &keys, RULE, Bar::from(3));
    assert_eq!(v.verdict, Verdict::Passes);
    let out = super::report::text(&runs, &[v], 3);
    assert!(out.contains("  acme-big-3 found in 0 of 3 runs"), "{out}");
    assert_eq!(
        out.matches("missed: acme-big-3 in run-").count(),
        3,
        "{out}"
    );
}

#[test]
fn an_open_high_case_missed_once_is_below_the_bar_but_a_case_marked_medium_is_not() {
    let key = key();
    let runs = runs_of(&key, 5, &[(3, 1)]);
    assert!(matches!(
        verdict_for(&runs, std::slice::from_ref(&key), RULE, Bar::from(5)).verdict,
        Verdict::Below(_)
    ));
    let mut medium = key.clone();
    medium.cases[1].severity = Some(Severity::Medium);
    let runs = runs_of(&medium, 5, &[(3, 1)]);
    let v = verdict_for(&runs, std::slice::from_ref(&medium), RULE, Bar::from(5));
    assert_eq!(v.cases[1].class, CaseClass::Minor);
    assert_eq!(v.verdict, Verdict::Passes);
}

#[test]
fn sealed_high_cases_pass_when_found_in_ninety_of_a_hundred_tries() {
    let mut sealed = key();
    sealed.sealed = true;
    let keys = std::slice::from_ref(&sealed);
    // Two high cases over five runs: ten tries.
    let one_miss = runs_of(&sealed, 5, &[(3, 1)]);
    let v = verdict_for(&one_miss, keys, RULE, Bar::from(5));
    assert_eq!(v.cases[0].class, CaseClass::SealedMajor);
    assert_eq!(v.verdict, Verdict::Passes, "9 of 10 is 90 of 100");
    let two_misses = runs_of(&sealed, 5, &[(3, 1), (4, 0)]);
    let v = verdict_for(&two_misses, keys, RULE, Bar::from(5));
    let Verdict::Below(reasons) = &v.verdict else {
        panic!("{:?}", v.verdict)
    };
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("sealed high and critical cases of acme-x found in 8 of 10")),
        "{reasons:?}"
    );
}

#[test]
fn the_shares_are_settings() {
    let key = key();
    let runs = runs_of(&key, 5, &[(2, 2)]);
    let strict = Bar {
        runs: 5,
        sealed_share: 90,
        minor_share: 100,
        every_app: false,
    };
    assert!(matches!(
        verdict_for(&runs, std::slice::from_ref(&key), OTHER, strict).verdict,
        Verdict::Below(_)
    ));
}

#[test]
fn a_wrong_report_is_below_the_bar_whatever_the_shares() {
    let key = key();
    let mut runs = runs_of(&key, 4, &[]);
    let mut rows = perfect_rows();
    rows.push(row("acme/acme-x-right", "lib/pay.ts", 12, OTHER, "low"));
    runs.push(judge_run(
        "run-5",
        &both(rows),
        std::slice::from_ref(&key),
        3,
    ));
    let v = verdict_for(&runs, std::slice::from_ref(&key), OTHER, Bar::from(5));
    assert!(matches!(v.verdict, Verdict::Below(_)), "{:?}", v.verdict);
}

// ── Real size (#1661 point 4): 13 repositories and 8,500 rows, with the work counted ─────────

/// 8,500 rows over 13 repositories: the app, its twin and eleven others. One row in ten carries
/// a rule of the key, the rest rules no key proves.
fn rows_at_real_size() -> RunInput {
    let mut repos = vec!["acme/acme-x".to_string(), "acme/acme-x-right".to_string()];
    repos.extend((1..=11).map(|n| format!("acme/other-{n}")));
    let rows = (0..8_500)
        .map(|n| {
            let repo = &repos[n % repos.len()];
            let rule = if n % 10 == 0 { RULE } else { "SEC-ELSEWHERE-1" };
            row(
                repo,
                &format!("src/file-{n}.ts"),
                n % 400 + 1,
                rule,
                "medium",
            )
        })
        .collect();
    RunInput {
        rows,
        repos,
        ..Default::default()
    }
}

#[test]
fn a_run_of_thirteen_repositories_and_8500_rows_is_judged_in_bounded_work() {
    let input = rows_at_real_size();
    // A key with 30 rules: a judge that looks at every row for every rule does 30 times the work.
    let mut key = key();
    for n in 3..=30 {
        key.rules.push(KeyRule {
            id: format!("ARCH-EXAMPLE-{n}"),
            story: 1664,
            severity: key.rules[0].severity,
        });
    }
    let result = judge_run("run-1", &input, std::slice::from_ref(&key), 3);
    let cases = key.cases.len();
    let of_rule = input.rows.iter().filter(|r| r.rules[0] == RULE).count();
    // Each row is read once, and each row of a rule of the key is held against each case of it.
    let limit = input.rows.len() * 2 + of_rule * (cases + 2);
    assert!(
        result.work <= limit,
        "{} looks for 8,500 rows, the limit is {limit}",
        result.work
    );
    assert!(result.work >= input.rows.len(), "every row is read");
    let rule = result.rules.iter().find(|r| r.rule == RULE).unwrap();
    assert!(rule.judged);
    assert_eq!(rule.found.len(), 0);
    let in_the_key = |app: &str| {
        input
            .rows
            .iter()
            .filter(|r| r.rules[0] == RULE && r.app() == app)
            .count()
    };
    assert_eq!(
        rule.wrong.len(),
        in_the_key("acme-x") + in_the_key("acme-x-right")
    );
    let outside = input
        .rows
        .iter()
        .filter(|r| r.rules[0] != RULE && r.app() == "acme-x")
        .count();
    assert_eq!(result.outside_the_key["acme-x"], outside);
}

#[test]
fn a_run_with_no_rows_misses_every_planted_case_and_reports_nothing_wrong() {
    let result = judge_run("run-1", &both(vec![]), &[key()], 3);
    let rule = rule_run(&result, RULE);
    assert!(rule.judged, "the run inspected the app and its twin");
    assert!(rule.found.is_empty() && rule.wrong.is_empty());
    let missed: Vec<_> = rule.missed.iter().map(|m| m.case.as_str()).collect();
    assert_eq!(missed, ["order-split", "page-and-route"]);
    assert!(result.outside_the_key.is_empty());
}

#[test]
fn a_run_with_one_row_finds_that_case_only() {
    let result = judge_run("run-1", &both(perfect_rows()[..1].to_vec()), &[key()], 3);
    let rule = rule_run(&result, RULE);
    assert_eq!(rule.found.len(), 1);
    assert_eq!(rule.missed.len(), 1);
    assert_eq!(rule_run(&result, OTHER).missed.len(), 1);
}

#[test]
fn one_try_is_one_try() {
    let key = key();
    let runs = runs_of(&key, 1, &[(1, 2)]);
    let v = verdict_for(&runs, std::slice::from_ref(&key), OTHER, Bar::from(1));
    let Verdict::Below(reasons) = &v.verdict else {
        panic!("{:?}", v.verdict)
    };
    assert!(
        reasons.iter().any(|r| r.contains("found in 0 of 1 try,")),
        "{reasons:?}"
    );
}

// ── Not assessed is never a pass (review of PR 1702) ──────────────────────────────────────

fn not_assessed_in(app: &str) -> Row {
    let mut r = row(app, "src/a.ts", 1, RULE, "info");
    r.kind = "not_assessed".into();
    r
}

#[test]
fn a_rule_not_assessed_in_the_twin_does_not_count_the_run() {
    let runs: Vec<RunResult> = (1..=3)
        .map(|n| {
            let mut rows = perfect_rows();
            rows.push(not_assessed_in("acme-x-right"));
            judge_run(&format!("run-{n}"), &both(rows), &[key()], 3)
        })
        .collect();
    let v = verdicts(&runs, &[key()], &BTreeMap::new(), 3)
        .into_iter()
        .find(|v| v.rule == RULE)
        .unwrap();
    assert_eq!(v.verdict, Verdict::NotEnoughRuns { judged: 0, bar: 3 });
    assert_eq!(v.not_assessed.len(), 3, "{v:?}");
    assert_eq!(v.not_assessed[0].1.app, "acme-x-right");
    let out = super::report::text(&runs, &[v], 3);
    assert!(
        out.contains("  not assessed: in run-1 at acme-x-right src/a.ts:1, so run-1 does not count for this rule"),
        "{out}"
    );
}

#[test]
fn a_rule_not_assessed_in_the_app_in_one_run_leaves_two_runs() {
    let mut runs: Vec<RunResult> = (1..=2)
        .map(|n| judge_run(&format!("run-{n}"), &both(perfect_rows()), &[key()], 3))
        .collect();
    let mut rows = perfect_rows();
    rows.push(not_assessed_in("acme-x"));
    runs.push(judge_run("run-3", &both(rows), &[key()], 3));
    let v = verdicts(&runs, &[key()], &BTreeMap::new(), 3)
        .into_iter()
        .find(|v| v.rule == RULE)
        .unwrap();
    assert_eq!(v.verdict, Verdict::NotEnoughRuns { judged: 2, bar: 3 });
    let json = super::report::json(&runs, &[v], &3.into());
    assert_eq!(
        json["rules"][RULE]["not_assessed"][0]["run"], "run-3",
        "{json}"
    );
}

#[test]
fn a_rule_not_assessed_in_another_app_still_counts_the_run() {
    let runs: Vec<RunResult> = (1..=3)
        .map(|n| {
            let mut rows = perfect_rows();
            rows.push(not_assessed_in("acme-elsewhere"));
            judge_run(&format!("run-{n}"), &both(rows), &[key()], 3)
        })
        .collect();
    let v = verdicts(&runs, &[key()], &BTreeMap::new(), 3)
        .into_iter()
        .find(|v| v.rule == RULE)
        .unwrap();
    assert_eq!(v.verdict, Verdict::Passes, "{v:?}");
}
