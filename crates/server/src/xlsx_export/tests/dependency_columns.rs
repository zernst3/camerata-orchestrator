//! The Dependencies sheet says each package's scope and why its severity changed, in two columns
//! of its own right after Severity, and `csv/dependencies.csv` carries the same two facts last.

use camerata_api_types::edits::{Edit, EditField};

use super::*;

const LOWERED: &str = "Severity lowered from high to medium: development-only package.";

/// A dependency advisory row with the captures the real scope pass writes.
fn dep(package: &str, severity: &str, scope: Option<&str>, lowered_from: Option<&str>) -> Finding {
    let mut f = Finding {
        repo: "owner/repo".to_string(),
        path: "package-lock.json".to_string(),
        line: 0,
        rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
        severity: severity.to_string(),
        snippet: package.to_string(),
        detail: format!("{package} has an advisory."),
        status: "active".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.captures
        .insert("advisory".to_string(), format!("GHSA-{package}"));
    f.captures
        .insert("osv_fixed_version".to_string(), "9.9.9".to_string());
    if let Some(scope) = scope {
        f.captures.insert(
            crate::dep_scope::SCOPE_CAPTURE.to_string(),
            scope.to_string(),
        );
        match scope {
            "production" => f.detail.push_str(" Dependency scope: production."),
            "development" => f.detail.push_str(" Dependency scope: development."),
            _ => {}
        }
    }
    if let Some(from) = lowered_from {
        f.captures.insert(
            crate::dep_scope::ORIGINAL_SEVERITY_CAPTURE.to_string(),
            from.to_string(),
        );
        f.captures.insert(
            crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE.to_string(),
            format!("severity lowered from {from} to {severity}: development-only package"),
        );
        f.detail.push_str(&format!(
            " Severity lowered from {from} to {severity}: development-only package."
        ));
    }
    f
}

fn carried(mut f: Finding) -> Finding {
    f.status = "carried-baseline".to_string();
    f
}

fn dependencies_grid(rows: Vec<Finding>) -> Vec<Vec<String>> {
    let sealed = report_with(rows, vec![]).seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let bytes =
        build_workbook(&reviewed, None, &ReportOptions::default()).expect("workbook builds");
    crate::release_gate::xlsx_sheet_grid(&bytes, vocabulary::DEPENDENCIES)
        .expect("the Dependencies sheet")
}

fn rows_by_package(grid: &[Vec<String>]) -> HashMap<String, Vec<String>> {
    let header = &grid[0];
    let package_col = header
        .iter()
        .position(|h| h == vocabulary::H_PACKAGE)
        .expect("a Package column");
    grid.iter()
        .skip(1)
        .filter_map(|row| {
            let package = row.get(package_col).cloned().unwrap_or_default();
            (!package.is_empty()).then(|| (package, row.clone()))
        })
        .collect()
}

fn cell(row: &[String], header: &[String], column: &str) -> String {
    let at = header
        .iter()
        .position(|h| h == column)
        .unwrap_or_else(|| panic!("no {column:?} column in {header:?}"));
    row.get(at).cloned().unwrap_or_default()
}

#[test]
fn the_dependencies_sheet_has_scope_and_the_severity_reason_after_severity() {
    let grid = dependencies_grid(vec![
        dep("prod@1.0.0", "high", Some("production"), None),
        dep("dev@1.0.0", "high", Some("development"), None),
        dep("unk@1.0.0", "high", Some("unknown"), None),
        // No capture at all, yet the detail names production: the column reads the capture only.
        dep("none@1.0.0", "high", None, None),
        dep("weird@1.0.0", "high", Some("sometimes"), None),
    ]);
    let header = &grid[0];
    let at = |h: &str| {
        header
            .iter()
            .position(|x| x == h)
            .unwrap_or_else(|| panic!("no {h:?} column in {header:?}"))
    };
    assert_eq!(
        at("Dependency scope"),
        at(vocabulary::H_SEVERITY) + 1,
        "{header:?}"
    );
    assert_eq!(
        at("Why the severity changed"),
        at(vocabulary::H_SEVERITY) + 2,
        "{header:?}"
    );
    assert_eq!(
        at(vocabulary::H_REPO),
        at(vocabulary::H_SEVERITY) + 3,
        "{header:?}"
    );
    let rows = rows_by_package(&grid);
    for (package, want) in [
        ("prod@1.0.0", "Production"),
        ("dev@1.0.0", "Development"),
        ("unk@1.0.0", "Unknown"),
        ("none@1.0.0", "Unknown"),
        ("weird@1.0.0", "Unknown"),
    ] {
        assert_eq!(
            cell(&rows[package], header, "Dependency scope"),
            want,
            "{package}: the scope cell"
        );
    }
}

#[test]
fn only_a_lowered_row_has_a_reason() {
    let grid = dependencies_grid(vec![
        dep(
            "devlowered@1.0.0",
            "medium",
            Some("development"),
            Some("high"),
        ),
        dep("prod@1.0.0", "high", Some("production"), None),
        dep("unk@1.0.0", "high", Some("unknown"), None),
        dep("dev@1.0.0", "high", Some("development"), None),
    ]);
    let header = &grid[0];
    let rows = rows_by_package(&grid);
    assert_eq!(
        cell(
            &rows["devlowered@1.0.0"],
            header,
            "Why the severity changed"
        ),
        LOWERED
    );
    for package in ["prod@1.0.0", "unk@1.0.0", "dev@1.0.0"] {
        assert_eq!(
            cell(&rows[package], header, "Why the severity changed"),
            "",
            "{package}: no reason"
        );
    }
}

#[test]
fn reviewer_edits_keep_scope_and_only_a_set_severity_gives_the_reviewers_reason() {
    let rows = vec![
        dep("set@1.0.0", "medium", Some("development"), Some("high")),
        dep(
            "reworded@1.0.0",
            "medium",
            Some("development"),
            Some("high"),
        ),
    ];
    let sealed = report_with(rows, vec![]).seal();
    let row_of = |package: &str| {
        sealed
            .findings
            .iter()
            .find(|f| f.snippet == package)
            .expect("the row")
            .clone()
    };
    let edit = |n: usize, f: &Finding, field: EditField, new: &str| Edit {
        id: format!("edit-{n}"),
        key: f.site_key.clone(),
        field,
        old: String::new(),
        new: new.to_string(),
        reason: "reviewed".to_string(),
        by: "reviewer".to_string(),
        at: "2026-12-21T00:00:00Z".to_string(),
        run_id: "run".to_string(),
        fingerprint_at_edit: camerata_api_types::fingerprint::fingerprint(&f.rule_id, &f.snippet),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    };
    let set = row_of("set@1.0.0");
    let reworded = row_of("reworded@1.0.0");
    let edits = vec![
        edit(1, &set, EditField::Severity, "high"),
        edit(2, &reworded, EditField::Detail, "Reworded by the reviewer."),
    ];
    let reviewed = crate::report_export::apply_overlay(&sealed, &[], &edits, &[]);
    let bytes =
        build_workbook(&reviewed, None, &ReportOptions::default()).expect("workbook builds");
    let grid = crate::release_gate::xlsx_sheet_grid(&bytes, vocabulary::DEPENDENCIES)
        .expect("the Dependencies sheet");
    let header = &grid[0];
    let rows = rows_by_package(&grid);
    assert_eq!(
        cell(&rows["set@1.0.0"], header, "Dependency scope"),
        "Development"
    );
    assert_eq!(
        cell(&rows["set@1.0.0"], header, "Why the severity changed"),
        "reviewed",
        "the reviewer's reason, not the engine's"
    );
    assert_eq!(
        cell(&rows["reworded@1.0.0"], header, "Dependency scope"),
        "Development"
    );
    assert_eq!(
        cell(&rows["reworded@1.0.0"], header, "Why the severity changed"),
        LOWERED
    );
}

const OLD_COLUMNS: [&str; 19] = [
    "package",
    "path",
    "site_id",
    "review_level",
    "group",
    "fix_id",
    "sub_group",
    "sub_group_cause",
    "escalated",
    "merged_into",
    "carried_by",
    "reviewer_edited",
    "edit_ids",
    "advisory",
    "severity",
    "repo",
    "fixed_version",
    "ownership",
    "action",
];

/// The columns added since, in the order they came.
const NEW_COLUMNS: [&str; 4] = [
    "scope",
    "severity_adjustments",
    "disposition_kind",
    "disposition_label",
];

fn dependencies_csv_header(rows: Vec<Finding>) -> Vec<String> {
    let sealed = report_with(rows, vec![]).seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let csvs = build_csv_exports(&reviewed, None, &ReportOptions::default()).expect("csv exports");
    let bytes = csvs
        .into_iter()
        .find(|(path, _)| path.ends_with("dependencies.csv"))
        .expect("csv/dependencies.csv")
        .1;
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    reader
        .headers()
        .expect("a header row")
        .iter()
        .map(str::to_string)
        .collect()
}

#[test]
fn the_dependencies_csv_keeps_old_columns_and_puts_the_new_ones_last() {
    let active_a = dep("a@1.0.0", "high", Some("production"), None);
    let active_b = dep("b@1.0.0", "high", Some("development"), None);
    let carried_a = carried(dep("a@1.0.0", "high", Some("production"), None));

    let mut want_active: Vec<String> = OLD_COLUMNS.iter().map(|s| s.to_string()).collect();
    want_active.extend(NEW_COLUMNS.map(String::from));
    assert_eq!(
        dependencies_csv_header(vec![active_a.clone(), active_b.clone()]),
        want_active,
        "all rows active"
    );

    let mut want_mixed: Vec<String> = OLD_COLUMNS.iter().map(|s| s.to_string()).collect();
    let action_at = want_mixed
        .iter()
        .position(|c| c == "action")
        .expect("an action column");
    want_mixed.insert(action_at + 1, "status".to_string());
    want_mixed.extend(NEW_COLUMNS.map(String::from));
    assert_eq!(
        dependencies_csv_header(vec![active_a, carried_a.clone()]),
        want_mixed,
        "an active row then a carried-baseline row"
    );
    assert_eq!(
        dependencies_csv_header(vec![carried_a, active_b]),
        want_mixed,
        "a carried-baseline row then an active row"
    );
}

#[test]
fn only_the_dependencies_csv_puts_the_new_keys_last() {
    let rows = serde_json::json!([
        {"action": "Upgrade", "scope": "production", "severity_adjustments": ""},
        {"action": "Upgrade", "status": "carried-baseline", "scope": "production", "severity_adjustments": ""}
    ]);
    let bytes = super::super::json_array_to_csv("all-findings", &rows).expect("csv");
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    let headers: Vec<String> = reader
        .headers()
        .expect("a header row")
        .iter()
        .map(str::to_string)
        .collect();
    assert_eq!(
        headers,
        ["action", "scope", "severity_adjustments", "status"],
        "another dataset keeps first-seen order"
    );
}

#[test]
fn an_empty_dependencies_csv_gets_the_full_header_with_the_new_columns_last() {
    let sealed = report_with(vec![], vec![]).seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let mut csvs =
        build_csv_exports(&reviewed, None, &ReportOptions::default()).expect("csv exports");
    let mut findings_json = serde_json::to_vec(&serde_json::json!({ "findings": [] })).unwrap();
    crate::machine_files::finish(&mut findings_json, &mut csvs).expect("finishes");
    let bytes = csvs
        .into_iter()
        .find(|(path, _)| path.ends_with("dependencies.csv"))
        .expect("csv/dependencies.csv")
        .1;
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    let headers: Vec<String> = reader
        .headers()
        .expect("a header row")
        .iter()
        .map(str::to_string)
        .collect();
    let mut want: Vec<String> = OLD_COLUMNS.iter().map(|s| s.to_string()).collect();
    want.extend(NEW_COLUMNS.map(String::from));
    assert_eq!(headers, want);
}
