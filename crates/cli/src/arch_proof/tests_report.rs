//! The result for a person and as JSON, and the smoke test of #1663: a made-up result with one
//! miss and one wrong report, compared from files, names both.

use std::collections::BTreeMap;

use serde_json::json;

use super::judge::*;
use super::key::{load_keys, ResolvedKey};
use super::report::*;
use super::rows::{run_from_path, Row};
use super::tests_judge::{both, key, perfect_rows, row, OTHER, RULE};

fn judged(rows: Vec<Vec<Row>>, bar: usize) -> (Vec<RunResult>, Vec<RuleVerdict>) {
    let keys: Vec<ResolvedKey> = vec![key()];
    let runs: Vec<RunResult> = rows
        .into_iter()
        .enumerate()
        .map(|(n, r)| judge_run(&format!("run-{}", n + 1), &both(r), &keys, 3))
        .collect();
    let verdicts = verdicts(&runs, &keys, &BTreeMap::new(), bar);
    (runs, verdicts)
}

#[test]
fn a_perfect_result_says_each_rule_passes() {
    let (runs, verdicts) = judged(vec![perfect_rows(); 3], 3);
    let out = text(&runs, &verdicts, 3);
    assert!(out.contains("3 runs, bar 3"), "{out}");
    assert!(out.contains(&format!("{RULE} (story 1664")), "{out}");
    assert!(out.contains("order-split found in 3 of 3 runs"), "{out}");
    assert!(out.contains("passes the bar"), "{out}");
    assert!(out.contains("2 of 2 rules pass the bar"), "{out}");
    assert!(all_pass(&verdicts));
}

#[test]
fn a_miss_and_a_wrong_report_are_named_with_their_place_and_run() {
    let mut second = perfect_rows();
    second.remove(1);
    second.push(row("acme-x-right", "app/checkout.ts", 20, RULE, "high"));
    second.push(row("acme-x", "app/audit.ts", 7, RULE, "medium"));
    let (runs, verdicts) = judged(vec![perfect_rows(), second, perfect_rows()], 3);
    let out = text(&runs, &verdicts, 3);
    assert!(
        out.contains("missed: page-and-route in run-2 at acme-x app/page.tsx:10"),
        "{out}"
    );
    assert!(
        out.contains(
            "wrongly reported: run-2 at acme-x-right app/checkout.ts:20 (high) on the twin"
        ),
        "{out}"
    );
    assert!(
        out.contains(
            "wrongly reported: run-2 at acme-x app/audit.ts:7 (medium) on the trap log-only"
        ),
        "{out}"
    );
    assert!(out.contains("below the bar"), "{out}");
    assert!(out.contains("1 of 2 rules pass the bar"), "{out}");
    assert!(!all_pass(&verdicts));
}

#[test]
fn not_enough_runs_says_how_many() {
    let (runs, verdicts) = judged(vec![perfect_rows()], 3);
    let out = text(&runs, &verdicts, 3);
    assert!(out.contains("not enough runs: 1 of 3"), "{out}");
    assert!(!all_pass(&verdicts));
}

#[test]
fn the_severity_check_and_the_rows_outside_the_key_are_written() {
    let mut rows = perfect_rows();
    rows[0].severity = "critical".into();
    rows.push(row("acme-x", "app/x.ts", 1, "SEC-ONE-1", "high"));
    let (runs, verdicts) = judged(vec![rows], 1);
    let out = text(&runs, &verdicts, 1);
    assert!(
        out.contains("severity in the range medium to high (from the story): 1 of 2"),
        "{out}"
    );
    assert!(
        out.contains("rows of rules no key proves, not judged: run-1: acme-x 1"),
        "{out}"
    );
}

#[test]
fn a_key_a_run_did_not_judge_is_named() {
    let input = super::rows::RunInput {
        rows: vec![],
        repos: vec!["acme/acme-y".into()],
        ..Default::default()
    };
    let runs = vec![judge_run("run-1", &input, &[key()], 3)];
    let verdicts = verdicts(&runs, &[key()], &BTreeMap::new(), 1);
    let out = text(&runs, &verdicts, 1);
    assert!(
        out.contains("run-1 did not inspect both acme-x and its twin"),
        "{out}"
    );
}

#[test]
fn the_text_has_no_dash_a_client_must_not_read() {
    let mut second = perfect_rows();
    second.remove(1);
    let (runs, verdicts) = judged(vec![perfect_rows(), second], 3);
    let out = text(&runs, &verdicts, 3);
    assert!(
        !out.contains('\u{2014}') && !out.contains('\u{2013}'),
        "{out}"
    );
}

#[test]
fn the_json_holds_every_rule_with_its_verdict_and_counts() {
    let mut second = perfect_rows();
    second.remove(1);
    let (runs, verdicts) = judged(vec![perfect_rows(), second, perfect_rows()], 3);
    let value = json(&runs, &verdicts, &Bar::from(3));
    assert_eq!(value["bar"], json!(3));
    assert_eq!(
        (value["sealed_share"].clone(), value["minor_share"].clone()),
        (json!(90), json!(80))
    );
    assert_eq!(value["runs"], json!(["run-1", "run-2", "run-3"]));
    let rule = &value["rules"][RULE];
    assert_eq!(rule["verdict"], json!("below the bar"));
    assert_eq!(rule["story"], json!(1664));
    assert_eq!(rule["cases"]["page-and-route"]["found"], json!(2));
    assert_eq!(
        rule["cases"]["page-and-route"]["class"],
        json!("high or critical")
    );
    assert_eq!(rule["missed"].as_array().unwrap().len(), 1);
    assert_eq!(value["rules"][OTHER]["verdict"], json!("passes"));
}

/// The smoke test of #1663, through files: a key and two apps on disk, a made-up result in a
/// findings file with one miss and one wrong report, read and compared as the command does.
#[test]
fn the_smoke_test_names_one_miss_and_one_wrong_report() {
    let dir = tempfile::tempdir().unwrap();
    let apps = dir.path().join("apps");
    super::tests_key::good_apps(&apps);
    let keys = dir.path().join("keys");
    std::fs::create_dir_all(&keys).unwrap();
    std::fs::write(keys.join("acme-x.toml"), super::tests_key::GOOD).unwrap();
    let loaded = load_keys(&keys, &apps).expect("the key loads");

    // `saved-apart` (src/a.ts:3 and src/b.ts:2) is not reported: a miss. The twin is reported:
    // a wrong report.
    let result = json!([
        {
            "repo": "acme/acme-x-right", "path": "src/a.ts", "line": 3,
            "rule_id": "ARCH-EXAMPLE-1", "severity": "high", "kind": "defect"
        },
        {
            "repo": "acme/acme-x", "path": "src/unrelated.ts", "line": 1,
            "rule_id": "SEC-ONE-1", "severity": "low", "kind": "defect"
        }
    ]);
    let file = dir.path().join("all-findings.json");
    std::fs::write(&file, result.to_string()).unwrap();
    let mut input = run_from_path(&file).expect("the result reads");
    // A findings file on its own names only the repositories its rows name; both were inspected.
    input.repos = vec!["acme/acme-x".into(), "acme/acme-x-right".into()];
    let runs = vec![judge_run("smoke", &input, &loaded, 3)];
    let verdicts = verdicts(&runs, &loaded, &BTreeMap::new(), 1);
    let out = text(&runs, &verdicts, 1);
    assert!(
        out.contains("missed: saved-apart in smoke at acme-x src/a.ts:3"),
        "{out}"
    );
    assert!(
        out.contains("wrongly reported: smoke at acme-x-right src/a.ts:3 (high) on the twin"),
        "{out}"
    );
    assert!(out.starts_with("1 run, bar 1: smoke\n"), "{out}");
    assert!(
        out.contains("(story 1664), judged in 1 run: below the bar"),
        "{out}"
    );
    assert!(
        out.contains("  saved-apart found in 0 of 1 run (high or critical)\n"),
        "{out}"
    );
    assert!(!all_pass(&verdicts));
}

#[test]
fn one_run_is_one_run() {
    assert_eq!(super::runs(1), "1 run");
    assert_eq!(super::runs(0), "0 runs");
    assert_eq!(super::runs(3), "3 runs");
}

#[test]
fn a_wrong_row_with_a_very_long_path_in_another_script_is_written_whole() {
    let long = format!("app/{}/結算.ts", "ü".repeat(3_000));
    let mut rows = perfect_rows();
    rows.push(row("acme/acme-x-right", &long, 9, RULE, "high"));
    let (runs, verdicts) = judged(vec![rows], 1);
    let out = text(&runs, &verdicts, 1);
    assert!(
        out.contains(&format!("acme-x-right {long}:9")),
        "the place is written whole"
    );
}
