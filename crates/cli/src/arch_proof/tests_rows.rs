//! Reading a finished run: the rows, the repositories it inspected, from a package or a file.

use std::io::Write;

use camerata_api_types::package_paths::{ALL_FINDINGS_JSON, DS_ALL_FINDINGS, INSPECTION_JSON};
use serde_json::json;

use super::rows::*;
use super::ProofError;

pub(super) fn exported_row() -> serde_json::Value {
    json!({
        "severity": "High",
        "headline": "Order saved without its items",
        "repo": "acme/acme-x",
        "path": "app/checkout.ts",
        "line": 22,
        "rule_id": "SEC-FINDER-NAMED-1",
        "fitted_rule_id": "ARCH-EXAMPLE-1",
        "fix_merged_rules": ["ARCH-EXAMPLE-2"],
        "kind": "defect",
        "also_locations": [
            { "repo": "acme/acme-x", "path": "app/route.ts", "line": 41, "rule_id": "x", "snippet": "s" }
        ],
        "a_field_a_later_version_adds": true
    })
}

fn run_problem(result: Result<impl std::fmt::Debug, ProofError>) -> String {
    match result {
        Err(ProofError::Run { run, problem }) => format!("{run}: {problem}"),
        other => panic!("expected a run error, got {other:?}"),
    }
}

#[test]
fn a_row_reads_with_its_counted_rule_first_and_its_other_places() {
    let text = json!([exported_row()]).to_string();
    let rows = rows_from_json(&text, "r").expect("reads");
    assert_eq!(
        rows,
        vec![Row {
            repo: "acme/acme-x".into(),
            path: "app/checkout.ts".into(),
            line: 22,
            rules: vec!["ARCH-EXAMPLE-1".into(), "ARCH-EXAMPLE-2".into()],
            severity: "high".into(),
            kind: "defect".into(),
            reason: String::new(),
            also: vec![AlsoAt {
                repo: "acme/acme-x".into(),
                path: "app/route.ts".into(),
                line: 41
            }],
            cited: vec![],
        }]
    );
    assert_eq!(rows[0].app(), "acme-x");
    assert!(rows[0].is_report());
}

#[test]
fn a_row_with_no_fitted_rule_counts_under_its_own() {
    let mut row = exported_row();
    row["fitted_rule_id"] = json!("");
    row.as_object_mut().unwrap().remove("fix_merged_rules");
    row.as_object_mut().unwrap().remove("also_locations");
    let rows = rows_from_json(&json!([row]).to_string(), "r").unwrap();
    assert_eq!(rows[0].rules, ["SEC-FINDER-NAMED-1"]);
    assert!(rows[0].also.is_empty());
}

#[test]
fn a_rule_the_finder_named_counts_under_the_name_it_gave() {
    let mut row = exported_row();
    row["fitted_rule_id"] = json!("");
    row["rule_id"] = json!("AI-ARCH-SLOW-WORK-OUT-OF-REQUEST-1");
    row["fix_merged_rules"] = json!(["AI-ARCH-OTHER-1", "ARCH-OTHER-1"]);
    let rows = rows_from_json(&json!([row]).to_string(), "r").unwrap();
    assert_eq!(
        rows[0].rules,
        ["ARCH-SLOW-WORK-OUT-OF-REQUEST-1", "ARCH-OTHER-1"]
    );
}

#[test]
fn only_rows_that_report_a_problem_are_reports() {
    for (kind, report) in [
        ("defect", true),
        ("deviation", true),
        ("unspecified", true),
        ("not_assessed", false),
        ("convention_observed", false),
        ("no_convention", false),
    ] {
        let mut row = exported_row();
        row["kind"] = json!(kind);
        let rows = rows_from_json(&json!([row]).to_string(), "r").unwrap();
        assert_eq!(rows[0].is_report(), report, "{kind}");
    }
}

#[test]
fn a_row_missing_a_field_the_compare_needs_fails_naming_it() {
    for field in ["repo", "path", "line", "rule_id", "severity", "kind"] {
        let mut row = exported_row();
        row.as_object_mut().unwrap().remove(field);
        let problem = run_problem(rows_from_json(&json!([row]).to_string(), "run-1"));
        assert!(problem.starts_with("run-1: "), "{problem}");
        assert!(problem.contains(field), "{field}: {problem}");
    }
}

#[test]
fn a_file_that_is_not_a_list_of_rows_fails() {
    assert!(!run_problem(rows_from_json("{}", "r")).is_empty());
    assert!(!run_problem(rows_from_json("not json", "r")).is_empty());
}

#[test]
fn the_app_is_the_last_part_of_a_repository_name() {
    assert_eq!(app_of("acme/acme-arch-shop"), "acme-arch-shop");
    assert_eq!(app_of("acme-arch-shop"), "acme-arch-shop");
    assert_eq!(app_of("a/b/c"), "c");
}

#[test]
fn the_repositories_come_from_the_provenance() {
    let text =
        json!({ "provenance": { "repos": ["acme/acme-x", "acme/acme-x-right"] } }).to_string();
    assert_eq!(
        repos_from_inspection_json(&text, "r").unwrap(),
        ["acme/acme-x", "acme/acme-x-right"]
    );
    assert!(!run_problem(repos_from_inspection_json("{}", "r")).is_empty());
}

fn package(dir: &std::path::Path, files: &[(&str, String)]) -> std::path::PathBuf {
    let path = dir.join("inspection.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, text) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

#[test]
fn a_package_is_read_whole() {
    let dir = tempfile::tempdir().unwrap();
    let path = package(
        dir.path(),
        &[
            (ALL_FINDINGS_JSON, json!([exported_row()]).to_string()),
            (
                INSPECTION_JSON,
                json!({ "provenance": {
                    "repos": ["acme/acme-x", "acme/acme-x-right"],
                    "generated_at": "2026-12-20 10:00 UTC",
                } })
                .to_string(),
            ),
        ],
    );
    let run = run_from_path(&path).expect("reads");
    assert_eq!(run.rows.len(), 1);
    assert_eq!(run.repos, ["acme/acme-x", "acme/acme-x-right"]);
}

#[test]
fn a_package_without_its_findings_or_its_repositories_fails() {
    let dir = tempfile::tempdir().unwrap();
    let only_repos = package(
        dir.path(),
        &[(
            INSPECTION_JSON,
            json!({"provenance": {"repos": []}}).to_string(),
        )],
    );
    assert!(run_problem(run_from_path(&only_repos)).contains(ALL_FINDINGS_JSON));
    let only_rows = package(dir.path(), &[(ALL_FINDINGS_JSON, "[]".to_string())]);
    assert!(run_problem(run_from_path(&only_rows)).contains(INSPECTION_JSON));
}

#[test]
fn a_findings_file_on_its_own_takes_its_repositories_from_its_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DS_ALL_FINDINGS).with_extension("json");
    std::fs::write(&path, json!([exported_row()]).to_string()).unwrap();
    let run = run_from_path(&path).unwrap();
    assert_eq!(run.repos, ["acme/acme-x"]);
}

#[test]
fn a_missing_or_broken_run_fails_naming_it() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("gone.zip");
    assert!(run_problem(run_from_path(&missing)).contains("gone.zip"));
    let broken = dir.path().join("broken.zip");
    std::fs::write(&broken, "not a zip").unwrap();
    assert!(run_problem(run_from_path(&broken)).contains("broken.zip"));
}

/// A saved run's `report.json`: the repositories and the findings as the run store writes them.
fn saved_report(findings: Vec<camerata_server::onboard::Finding>) -> String {
    json!({
        "repos": ["acme/acme-x", "acme/acme-x-right"],
        "files_scanned": 3,
        "findings": findings,
        "a_field_a_later_version_adds": true
    })
    .to_string()
}

fn finding(rule: &str, severity: &str) -> camerata_server::onboard::Finding {
    camerata_server::onboard::Finding {
        repo: "acme/acme-x".into(),
        path: "app/checkout.ts".into(),
        line: 22,
        rule_id: rule.into(),
        severity: severity.into(),
        ..Default::default()
    }
}

#[test]
fn a_saved_run_counts_a_finder_named_row_under_the_rule_it_was_fitted_to() {
    let mut fitted = finding("AI-ORDER-SAVED-APART", "High");
    fitted.captures.insert(
        camerata_server::rule_fit::RULE_FIT_CAPTURE.into(),
        "ARCH-EXAMPLE-1".into(),
    );
    let own = finding("AI-ARCH-EXAMPLE-2", "medium");
    let rows = rows_from_report(&saved_report(vec![fitted, own]), "run-1").unwrap();
    assert_eq!(rows.repos, ["acme/acme-x", "acme/acme-x-right"]);
    assert_eq!(rows.rows[0].rules, ["ARCH-EXAMPLE-1"]);
    assert_eq!(rows.rows[0].severity, "high");
    assert_eq!(rows.rows[1].rules, ["ARCH-EXAMPLE-2"]);
    assert!(rows.rows.iter().all(Row::is_report));
}

/// The finder's own row names the rules it cites. Those it is not filed under are kept, so a case
/// found under a neighbour can be named as such.
#[test]
fn a_saved_run_keeps_the_rules_a_row_cites_but_is_not_filed_under() {
    let mut cited = finding("ARCH-NEIGHBOUR-1", "medium");
    cited.captures.insert(
        camerata_server::ai_audit::agent_finder::reply::FINDER_RULES_CAPTURE.into(),
        "ARCH-NEIGHBOUR-1, ARCH-EXAMPLE-1".into(),
    );
    let plain = finding("ARCH-EXAMPLE-1", "medium");
    let rows = rows_from_report(&saved_report(vec![cited, plain]), "run-1").unwrap();
    assert_eq!(rows.rows[0].rules, ["ARCH-NEIGHBOUR-1"]);
    assert_eq!(rows.rows[0].cited, ["ARCH-EXAMPLE-1"]);
    assert!(rows.rows[1].cited.is_empty());
}

#[test]
fn a_saved_run_keeps_the_rules_folded_into_a_row_and_its_other_places() {
    let mut merged = finding("ARCH-EXAMPLE-1", "medium");
    merged.flagged_by = vec![
        camerata_server::review_tree::FlaggedBy {
            rule_id: "AI-ARCH-EXAMPLE-2".into(),
            tool: None,
            site_key: "k".into(),
            path: "app/checkout.ts".into(),
            line: 24,
        },
        camerata_server::review_tree::FlaggedBy {
            rule_id: "eslint/no-floating-promises".into(),
            tool: Some("eslint".into()),
            site_key: "k2".into(),
            path: "app/checkout.ts".into(),
            line: 22,
        },
    ];
    merged.also_locations = vec![serde_json::from_value(json!({
        "repo": "acme/acme-x", "path": "app/route.ts", "line": 41,
        "rule_id": "ARCH-EXAMPLE-1", "snippet": "s", "consequence": false
    }))
    .unwrap()];
    let rows = rows_from_report(&saved_report(vec![merged]), "run-1").unwrap();
    assert_eq!(rows.rows[0].rules, ["ARCH-EXAMPLE-1", "ARCH-EXAMPLE-2"]);
    assert_eq!(
        rows.rows[0].also,
        [AlsoAt {
            repo: "acme/acme-x".into(),
            path: "app/route.ts".into(),
            line: 41
        }]
    );
}

#[test]
fn a_saved_run_tells_an_observed_convention_from_a_report() {
    let mut observed = finding("ARCH-EXAMPLE-1", "low");
    observed.kind = Some(camerata_api_types::audit::FindingKind::ConventionObserved(
        camerata_api_types::audit::ConventionObservedKind {
            convention_option_id: "one-client".into(),
            convention_label: "One client".into(),
            standard_source: None,
            differs_from_default: None,
            other_places: 0,
            open_places: 0,
            checked_places: None,
        },
    ));
    let rows = rows_from_report(&saved_report(vec![observed]), "run-1").unwrap();
    assert_eq!(rows.rows[0].kind, "convention_observed");
    assert!(!rows.rows[0].is_report());
    let plain = rows_from_report(&saved_report(vec![finding("X-1", "low")]), "r").unwrap();
    assert_eq!(plain.rows[0].kind, "defect");
    assert!(plain.rows[0].is_report());
}

#[test]
fn a_saved_run_is_read_from_its_folder_or_its_report_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("report.json"),
        saved_report(vec![finding("ARCH-EXAMPLE-1", "high")]),
    )
    .unwrap();
    for path in [dir.path().to_path_buf(), dir.path().join("report.json")] {
        let run = run_from_path(&path).unwrap();
        assert_eq!(run.rows.len(), 1, "{}", path.display());
        assert_eq!(run.repos.len(), 2);
    }
    let empty = tempfile::tempdir().unwrap();
    assert!(run_problem(run_from_path(empty.path())).contains("report.json"));
}

#[test]
fn a_saved_report_without_its_repositories_or_findings_fails() {
    assert!(run_problem(rows_from_report(r#"{"findings": []}"#, "run-1")).contains("repos"));
    assert!(run_problem(rows_from_report(r#"{"repos": []}"#, "run-1")).contains("findings"));
    let bad_row = r#"{"repos": [], "findings": [{"path": 3}]}"#;
    assert!(run_problem(rows_from_report(bad_row, "run-1")).contains("finding 1"));
}

#[test]
fn a_state_folder_with_one_saved_run_is_read_as_that_run() {
    let state = tempfile::tempdir().unwrap();
    let run = state.path().join("runs").join("20261222T090000Z-abc123");
    std::fs::create_dir_all(&run).unwrap();
    std::fs::write(
        run.join("report.json"),
        saved_report(vec![finding("ARCH-EXAMPLE-1", "high")]),
    )
    .unwrap();
    assert_eq!(run_from_path(state.path()).unwrap().rows.len(), 1);

    // Two runs in one state folder: which one is meant is not guessed.
    let second = state.path().join("runs").join("20261222T100000Z-def456");
    std::fs::create_dir_all(&second).unwrap();
    std::fs::write(second.join("report.json"), saved_report(vec![])).unwrap();
    let problem = run_problem(run_from_path(state.path()));
    assert!(problem.contains("2 saved runs"), "{problem}");
}

#[test]
fn a_state_folder_as_camerata_inspect_leaves_it_is_read_as_its_run() {
    // `CAMERATA_STATE_DIR=run/state` keeps the runs under `camerata/runs/<id>`: the folder the
    // printed compare line names.
    let state = tempfile::tempdir().unwrap();
    let run = camerata_api_types::state_dir::dir_from(Some(state.path().as_os_str()), None, None)
        .join("runs")
        .join("20261222T090000Z-abc123");
    std::fs::create_dir_all(&run).unwrap();
    std::fs::write(
        run.join("report.json"),
        saved_report(vec![finding("ARCH-EXAMPLE-1", "high")]),
    )
    .unwrap();
    assert_eq!(run_from_path(state.path()).unwrap().rows.len(), 1);
}

// ── Edges and damage (#1661 points 1 and 5) ───────────────────────────────────────────────────

#[test]
fn a_saved_run_with_no_finding_reads_as_no_rows_with_its_repositories() {
    let input = rows_from_report(&saved_report(vec![]), "empty").expect("reads");
    assert!(input.rows.is_empty());
    assert_eq!(input.repos, ["acme/acme-x", "acme/acme-x-right"]);
}

#[test]
fn a_cut_off_report_or_package_fails_naming_it() {
    let dir = tempfile::tempdir().unwrap();
    let whole = saved_report(vec![finding("ARCH-EXAMPLE-1", "high")]);
    let cut = dir.path().join("report.json");
    std::fs::write(&cut, &whole[..whole.len() / 2]).unwrap();
    assert!(run_problem(run_from_path(&cut)).contains("report.json"));

    let good = package(
        dir.path(),
        &[
            (ALL_FINDINGS_JSON, json!([exported_row()]).to_string()),
            (
                INSPECTION_JSON,
                json!({ "provenance": { "repos": ["acme/acme-x"] } }).to_string(),
            ),
        ],
    );
    let bytes = std::fs::read(&good).unwrap();
    let cut_zip = dir.path().join("cut.zip");
    std::fs::write(&cut_zip, &bytes[..bytes.len() / 2]).unwrap();
    assert!(run_problem(run_from_path(&cut_zip)).contains("cut.zip"));
}

#[test]
fn a_row_in_another_script_with_a_very_long_path_reads_as_written() {
    let long = format!("src/{}/結算.ts", "ü".repeat(5_000));
    let mut f = finding("ARCH-EXAMPLE-1", "high");
    f.path = long.clone();
    let input = rows_from_report(&saved_report(vec![f]), "r").expect("reads");
    assert_eq!(input.rows[0].path, long);
}

/// The library has rules of its own whose ids start with `AI-`: they count under their whole id.
#[test]
fn a_library_rule_with_an_ai_id_counts_under_its_whole_id() {
    let mut row = exported_row();
    row["fitted_rule_id"] = json!("");
    row["rule_id"] = json!("AI-APP-SEARCH-SCOPED-1");
    row["fix_merged_rules"] = json!(["AI-AI-APP-FAILURE-HANDLED-1", "AI-ARCH-OTHER-1"]);
    let rows = rows_from_json(&json!([row]).to_string(), "r").expect("reads");
    assert_eq!(
        rows[0].rules,
        [
            "AI-APP-SEARCH-SCOPED-1",
            "AI-APP-FAILURE-HANDLED-1",
            "ARCH-OTHER-1"
        ]
    );
}
