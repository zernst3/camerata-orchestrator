//! The result for a person and as JSON, and the smoke test of #1663: a made-up result with one
//! miss and one wrong report, compared from files, names both.

use std::collections::BTreeMap;

use camerata_api_types::package_paths::DS_ALL_FINDINGS;
use serde_json::json;

use super::judge::*;
use super::key::{load_keys, ResolvedKey};
use super::report::*;
use super::rows::{run_from_path, Row};
use super::tests_judge::{both, key, key_y, perfect_rows, row, OTHER, RULE};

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

/// A key with no run beside a key that passes: said once in plain words, in the text and the JSON,
/// and never among the rules that pass.
#[test]
fn a_key_without_a_run_is_said_plainly_and_never_counted_as_passed() {
    let mut other = key_y();
    other.rules[0].id = "ARCH-EXAMPLE-3".into();
    other.cases[0].rule = "ARCH-EXAMPLE-3".into();
    let keys = [key(), other];
    let runs: Vec<RunResult> = (1..=3)
        .map(|n| judge_run(&format!("run-{n}"), &both(perfect_rows()), &keys, 3))
        .collect();
    let verdicts = verdicts(&runs, &keys, &BTreeMap::new(), 3);
    let out = text(&runs, &verdicts, 3);
    assert!(
        out.contains("ARCH-EXAMPLE-3 (story 1664): not inspected in these runs\n"),
        "{out}"
    );
    assert_eq!(
        out.matches("acme-y: not inspected in these runs").count(),
        1,
        "{out}"
    );
    assert!(!out.contains("stock-split"), "{out}");
    assert!(
        out.contains("2 of 2 rules pass the bar in the apps inspected, 1 rule was not inspected"),
        "{out}"
    );
    assert!(all_pass(&verdicts), "every rule that was inspected passes");
    let value = json(&runs, &verdicts, &Bar::from(3));
    assert_eq!(value["not_inspected"], json!(["acme-y"]));
    assert_eq!(value["passing"], json!(2));
    assert_eq!(
        value["rules"]["ARCH-EXAMPLE-3"]["verdict"],
        json!("not inspected")
    );
    assert_eq!(
        value["rules"][RULE]["cases"]["order-split"]["runs"],
        json!(3)
    );
}

#[test]
fn runs_that_inspected_no_app_of_a_key_are_no_pass() {
    let input = super::rows::RunInput {
        repos: vec!["acme/acme-z".into()],
        ..Default::default()
    };
    let runs = vec![judge_run("run-1", &input, &[key()], 3)];
    let verdicts = verdicts(&runs, &[key()], &BTreeMap::new(), 1);
    assert!(!all_pass(&verdicts));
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
    let file = dir.path().join(DS_ALL_FINDINGS).with_extension("json");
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

/// A row filed under a neighbour rule that cites the rule of a missed case, on that case, is
/// named as what it is: found, filed under the neighbour. It is still a miss for the bar, so the
/// EM sees it and decides (#1663).
#[test]
fn a_case_found_under_a_neighbour_rule_says_so_and_still_holds_the_rule_below_the_bar() {
    let mut second = perfect_rows();
    second.remove(1);
    let mut neighbour = row(
        "acme/acme-x",
        "app/route.ts",
        41,
        "ARCH-NEIGHBOUR-1",
        "medium",
    );
    neighbour.cited = vec!["ARCH-NEIGHBOUR-1".into(), RULE.into()];
    second.push(neighbour);
    let (runs, verdicts) = judged(vec![perfect_rows(), second, perfect_rows()], 3);
    let out = text(&runs, &verdicts, 3);
    assert!(
        out.contains(
            "found, filed under ARCH-NEIGHBOUR-1: page-and-route in run-2 at acme-x app/route.ts:41"
        ),
        "{out}"
    );
    assert!(!out.contains("missed: page-and-route"), "{out}");
    assert!(out.contains("page-and-route found in 2 of 3 runs"), "{out}");
    assert!(out.contains("below the bar"), "{out}");
    assert!(!all_pass(&verdicts));
    let value = json(&runs, &verdicts, &Bar::from(3));
    let missed = &value["rules"][RULE]["missed"][0];
    assert_eq!(missed["case"], json!("page-and-route"));
    assert_eq!(missed["filed_under"], json!("ARCH-NEIGHBOUR-1"));
    assert_eq!(missed["filed_at"], json!("acme-x app/route.ts:41"));
}

/// A citing row that is not on the case, or that cites another rule, leaves a plain miss.
#[test]
fn a_neighbour_row_away_from_the_case_or_citing_another_rule_leaves_a_plain_miss() {
    let mut second = perfect_rows();
    second.remove(1);
    let mut away = row(
        "acme/acme-x",
        "app/other.ts",
        41,
        "ARCH-NEIGHBOUR-1",
        "medium",
    );
    away.cited = vec![RULE.into()];
    let mut elsewhere = row(
        "acme/acme-x",
        "app/route.ts",
        41,
        "ARCH-NEIGHBOUR-1",
        "medium",
    );
    elsewhere.cited = vec!["ARCH-THIRD-1".into()];
    second.extend([away, elsewhere]);
    let (runs, verdicts) = judged(vec![perfect_rows(), second, perfect_rows()], 3);
    let out = text(&runs, &verdicts, 3);
    assert!(
        out.contains("missed: page-and-route in run-2 at acme-x app/page.tsx:10"),
        "{out}"
    );
    assert!(!out.contains("filed under"), "{out}");
    let value = json(&runs, &verdicts, &Bar::from(3));
    assert!(value["rules"][RULE]["missed"][0]
        .get("filed_under")
        .is_none());
}

/// A row of the rule itself that also cites it is simply found.
#[test]
fn a_row_of_the_rule_that_also_cites_it_is_found() {
    let mut rows = perfect_rows();
    rows[1].cited = vec![RULE.into(), "ARCH-NEIGHBOUR-1".into()];
    let (runs, verdicts) = judged(vec![rows.clone(), rows.clone(), rows], 3);
    let out = text(&runs, &verdicts, 3);
    assert!(!out.contains("filed under"), "{out}");
    assert!(all_pass(&verdicts), "{out}");
}
