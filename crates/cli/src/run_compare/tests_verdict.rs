//! What each share of the verdict counts, and what the result says about it.

use serde_json::{json, Value};

use super::report::text;
use super::test_runs::{ai, compared, loaded, run, SavedRun};
use super::verdict::{judge, overall, shares, Answer, Margin, Problem, Report, Severities};
use super::{compare_loaded, Against, Comparison};

const HIGH: Option<Report> = Some(Report {
    major: true,
    held: false,
});
const LOW: Option<Report> = Some(Report {
    major: false,
    held: false,
});
const HIGH_HELD: Option<Report> = Some(Report {
    major: true,
    held: true,
});

/// What the four shares count of one problem, as `differ of of`.
fn counted(problem: Problem, severities: Severities) -> [(usize, usize); 4] {
    let others: Vec<usize> = (0..problem.len() - 1).collect();
    let run = others.len();
    shares(&[problem], &others, run, severities).map(|s| (s.differ, s.of))
}

#[test]
fn each_share_counts_its_own_kind_of_difference() {
    let none = (0, 0);
    for (problem, major, all) in [
        // In all three alike.
        (
            vec![HIGH, HIGH, HIGH],
            [(0, 1), (0, 1), (0, 1), (0, 1)],
            [(0, 1), (0, 1), (0, 1), (0, 1)],
        ),
        // Lost, and nothing else can be said of it.
        (
            vec![HIGH, HIGH, None],
            [(1, 1), none, none, none],
            [(1, 1), none, none, none],
        ),
        // Rated lower: found, on the other side, and no critical or high problem of the run.
        (
            vec![HIGH, HIGH, LOW],
            [(0, 1), (1, 1), (0, 1), none],
            [(0, 1), (1, 1), (0, 1), (0, 1)],
        ),
        // Rated higher shows among all severities.
        (
            vec![LOW, LOW, HIGH],
            [none, none, none, (0, 1)],
            [(0, 1), (1, 1), (0, 1), (0, 1)],
        ),
        // The baseline does not agree on the side: there is no other side.
        (
            vec![HIGH, LOW, LOW],
            [(0, 1), none, (0, 1), none],
            [(0, 1), none, (0, 1), (0, 1)],
        ),
        (
            vec![HIGH, HIGH, HIGH_HELD],
            [(0, 1), (0, 1), (1, 1), (0, 1)],
            [(0, 1), (0, 1), (1, 1), (0, 1)],
        ),
        // A run of the baseline holds it too, so this is not the judged run alone.
        (
            vec![HIGH_HELD, HIGH, HIGH_HELD],
            [(0, 1), (0, 1), none, (0, 1)],
            [(0, 1), (0, 1), none, (0, 1)],
        ),
        // In one of two is not steady, and in one of the baseline is not new.
        (
            vec![HIGH, None, HIGH],
            [none, none, none, (0, 1)],
            [none, none, none, (0, 1)],
        ),
        (
            vec![None, None, HIGH],
            [none, none, none, (1, 1)],
            [none, none, none, (1, 1)],
        ),
        // Two of three is steady, two of four is not.
        (
            vec![LOW, LOW, None, None],
            [none; 4],
            [(1, 1), none, none, none],
        ),
        (vec![LOW, LOW, None, None, None], [none; 4], [none; 4]),
    ] {
        assert_eq!(
            counted(problem.clone(), Severities::CriticalAndHigh),
            major,
            "critical and high of {problem:?}"
        );
        assert_eq!(
            counted(problem.clone(), Severities::All),
            all,
            "all severities of {problem:?}"
        );
    }
}

/// `n` problems like `problem`.
fn times(n: usize, problem: &Problem) -> Vec<Problem> {
    vec![problem.clone(); n]
}

#[test]
fn a_share_is_held_to_the_mean_of_the_baseline_plus_the_margin() {
    // The three runs of the baseline: 60 problems in all, 12 more in the first two only.
    let rows = |lost: usize| -> Vec<Problem> {
        let mut rows = times(60 - lost, &vec![HIGH, HIGH, HIGH, HIGH]);
        rows.extend(times(lost, &vec![HIGH, HIGH, HIGH, None]));
        rows.extend(times(12, &vec![HIGH, HIGH, None, HIGH]));
        rows
    };
    let judged = |lost: usize| judge(&rows(lost), 3, 3, Margin::DEFAULT, &|r| r + 1);
    let groups = judged(0);
    let lost = &groups[0].measures[0];
    // 1 and 2 differ in nothing; the third lacks 12 of 72 of each and has nothing they lack.
    let mean = (0.0 + 100.0 / 12.0 + 100.0 / 12.0) / 3.0;
    assert!((lost.baseline_percent - mean).abs() < 1e-9, "{lost:?}");
    assert!((lost.limit_percent - mean - 15.0).abs() < 1e-9);
    assert!((lost.widest_pair.percent - 100.0 / 12.0).abs() < 1e-9);
    assert!(lost.widest_pair.runs.contains(&3), "{lost:?}");
    // The limit is 20.6 percent of 72 steady problems: 14 are within, 15 are not.
    assert_eq!(overall(&judged(14)), Answer::Within);
    assert_eq!(overall(&judged(15)), Answer::Outside);
}

#[test]
fn a_group_nobody_reports_asks_for_nothing_and_a_small_one_is_no_pass() {
    let low = times(60, &vec![LOW, LOW, LOW]);
    let groups = judge(&low, 2, 2, Margin::DEFAULT, &|r| r + 1);
    assert_eq!(groups.len(), 1);
    assert_eq!(overall(&groups), Answer::Within);
    // One critical or high problem in any run is a group.
    for one in [vec![HIGH, HIGH, HIGH], vec![None, None, HIGH]] {
        let mut rows = low.clone();
        rows.push(one);
        let groups = judge(&rows, 2, 2, Margin::DEFAULT, &|r| r + 1);
        assert_eq!(overall(&groups), Answer::TooFew);
    }
    // A clear difference among all severities is not hidden by a small group.
    let mut rows = times(60, &vec![LOW, LOW, None]);
    rows.push(vec![HIGH, HIGH, HIGH]);
    let groups = judge(&rows, 2, 2, Margin::DEFAULT, &|r| r + 1);
    assert_eq!(overall(&groups), Answer::Outside);
    assert_eq!(overall(&[]), Answer::TooFew);
}

fn rows(from: usize, to: usize, severity: &str) -> Vec<Value> {
    (from..to)
        .map(|n| {
            let code = format!("x{n}();");
            ai("ACME-ONE-1", "a.ts", 10 * n + 1, severity, &code)
        })
        .collect()
}

#[test]
fn every_lost_critical_problem_is_named_whatever_the_verdict() {
    let mut lower = rows(1, 60, "critical");
    lower[0]["severity"] = json!("low");
    let judge = |a: Vec<Value>, b: Vec<Value>, c: Vec<Value>| {
        compared(&[run("run-a", a), run("run-b", b), run("run-c", c)], true).unwrap()
    };
    // Within: one lost, one rated low.
    let sixty = || rows(0, 60, "critical");
    let done = judge(sixty(), sixty(), lower);
    assert_eq!(done.exit_code, 0, "{}", text(&done));
    let b = &done.baseline[0];
    assert_eq!(b.lost_critical_and_high.len(), 1);
    assert_eq!(b.lost_critical_and_high[0].place.line, 1);
    assert_eq!(b.lost_critical_and_high[0].found_in, [1, 2]);
    assert_eq!(b.lowered_critical_and_high[0].place.line, 11);
    let said = text(&done);
    assert!(
        said.contains("in 2 of 2 (run 1 and 2): acme-shop/a.ts:1 ACME-ONE-1"),
        "{said}"
    );
    // Too few to tell: the one that only one run of the baseline reports is named as well.
    let done = judge(rows(0, 5, "high"), rows(1, 5, "high"), rows(1, 4, "high"));
    let lost = &done.baseline[0].lost_critical_and_high;
    let found: Vec<(usize, Vec<usize>)> = lost
        .iter()
        .map(|l| (l.place.line, l.found_in.clone()))
        .collect();
    assert_eq!(found, [(1, vec![1]), (41, vec![1, 2])]);
}

#[test]
fn too_few_problems_are_no_pass() {
    let few = |id: &str| run(id, rows(0, 51, "critical"));
    let done = compared(&[few("run-a"), few("run-b"), few("run-c")], true).unwrap();
    assert_eq!(done.baseline[0].answer, Some(Answer::TooFew));
    assert_eq!(done.exit_code, 3);
    let said = text(&done);
    assert!(said.contains("TOO FEW PROBLEMS TO TELL"), "{said}");
    assert!(said.contains("from 52 steady problems on"), "{said}");
    assert!(said.contains("critical and high has 51"), "{said}");
    assert!(!said.contains("WITHIN THE BASELINE"), "{said}");
}

/// The first `baseline` runs are the baseline.
fn against(runs: &[SavedRun], baseline: usize, margin: u32) -> Comparison {
    let margin = Margin::new(margin).unwrap();
    let against = Against {
        runs: baseline,
        margin,
    };
    compare_loaded(&loaded(runs), Some(against)).expect("compared")
}

#[test]
fn a_baseline_may_have_more_than_two_runs() {
    let runs = [
        run("run-a", rows(0, 60, "high")),
        run("run-b", rows(0, 57, "high")),
        run("run-c", rows(3, 60, "high")),
        run("run-d", rows(0, 60, "high")),
    ];
    let done = against(&runs, 3, 15);
    assert_eq!(done.exit_code, 0, "{}", text(&done));
    assert_eq!(done.baseline.len(), 1);
    let b = &done.baseline[0];
    assert_eq!((b.run, &b.baseline_runs[..]), (4, &[1, 2, 3][..]));
    assert_eq!(b.groups[0].measures[0].widest_pair.runs, [2, 3]);
    let said = text(&done);
    assert!(said.contains("against runs 1, 2 and 3"), "{said}");
    assert!(said.contains("widest 5.3% between 2 and 3"), "{said}");
    // Every run of the baseline must agree with the first.
    let mut runs = runs;
    runs[2].record["models"]["audit"] = json!("model-z");
    let done = against(&runs, 3, 15);
    assert_eq!(done.exit_code, 2);
    let why = done.baseline[0].not_judged.clone().unwrap();
    assert!(why.contains("runs 1 and 3 are no baseline"), "{why}");
}

#[test]
fn the_margin_is_printed_and_in_the_json() {
    let same = |id: &str| run(id, rows(0, 60, "low"));
    let runs = [same("run-a"), same("run-b"), same("run-c")];
    let done = against(&runs, 2, 10);
    // Sixty are enough for 15 points, not for 10.
    assert_eq!(done.exit_code, 3);
    let v = serde_json::to_value(&done).unwrap();
    assert_eq!(v["baseline"][0]["margin_points"], 10);
    assert_eq!(v["baseline"][0]["needed"], 115);
    assert_eq!(v["baseline"][0]["answer"], "too_few");
    assert!(text(&done).contains("10 points above the mean"));
    assert_eq!(against(&runs, 2, 15).exit_code, 0);
}
