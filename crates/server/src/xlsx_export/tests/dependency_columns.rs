//! The Dependencies sheet states each advisory's scope and why its severity changed in columns
//! of their own, after Severity (#692 follow-up). Both values come from the row detail that
//! carried them before.

use super::*;

fn advisory(coord: &str, severity: &str, detail: &str) -> Finding {
    let mut f = Finding {
        repo: "owner/repo".to_string(),
        path: "package-lock.json".to_string(),
        line: 0,
        rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
        severity: severity.to_string(),
        snippet: coord.to_string(),
        detail: detail.to_string(),
        status: "active".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.captures.insert("advisory".to_string(), coord.to_string());
    f.captures
        .insert("osv_fixed_version".to_string(), "9.9.9".to_string());
    f
}

fn dependencies_grid(findings: Vec<Finding>) -> Vec<Vec<String>> {
    let report = report_with(findings, vec![]);
    let bytes = build_workbook(
        &crate::report_export::ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        None,
        &empty_opts(),
    )
    .expect("build_workbook must succeed");
    table_grid(&bytes, vocabulary::DEPENDENCIES)
}

fn header_at(grid: &[Vec<String>], header: &str) -> usize {
    grid[0]
        .iter()
        .position(|h| h == header)
        .unwrap_or_else(|| panic!("no {header:?} column on Dependencies: {:?}", grid[0]))
}

fn cell(grid: &[Vec<String>], package: &str, header: &str) -> String {
    let package_col = header_at(grid, vocabulary::H_PACKAGE);
    let header_col = header_at(grid, header);
    grid.iter()
        .skip(1)
        .find(|r| r.get(package_col).map(String::as_str) == Some(package))
        .unwrap_or_else(|| panic!("no {package} row on Dependencies"))
        .get(header_col)
        .cloned()
        .unwrap_or_default()
}

#[test]
fn dependencies_sheet_has_a_scope_column_after_severity() {
    let grid = dependencies_grid(vec![
        advisory(
            "express@4.0.0",
            "high",
            "GHSA-1 affects express@4.0.0. Dependency scope: production.",
        ),
        advisory(
            "jest@29.0.0",
            "medium",
            "GHSA-2 affects jest@29.0.0. Dependency scope: development. Severity lowered from \
             high to medium: development-only package.",
        ),
        advisory("left-pad@1.0.0", "low", "GHSA-3 affects left-pad@1.0.0."),
    ]);
    let severity = header_at(&grid, vocabulary::H_SEVERITY);
    let scope = header_at(&grid, vocabulary::H_SCOPE);
    let why = header_at(&grid, vocabulary::H_SEVERITY_NOTE);
    let repo = header_at(&grid, vocabulary::H_REPO);
    assert!(
        severity < scope && scope < why && why < repo,
        "Severity, Scope, Why the severity changed and Repo must be in that order: {:?}",
        grid[0]
    );
    assert_eq!(
        cell(&grid, "express@4.0.0", vocabulary::H_SCOPE),
        "Production"
    );
    assert_eq!(
        cell(&grid, "jest@29.0.0", vocabulary::H_SCOPE),
        "Development"
    );
    assert_eq!(
        cell(&grid, "left-pad@1.0.0", vocabulary::H_SCOPE),
        "Unknown"
    );
}

#[test]
fn dependencies_sheet_has_a_why_the_severity_changed_column_after_scope() {
    let grid = dependencies_grid(vec![
        advisory(
            "jest@29.0.0",
            "medium",
            "GHSA-2 affects jest@29.0.0. Dependency scope: development. Severity lowered from \
             high to medium: development-only package.",
        ),
        advisory(
            "glob@7.1.0",
            "high",
            "GHSA-3 affects glob@7.1.0. Dependency scope: development. Not lowered: this repo's \
             lockfile doesn't record install scripts.",
        ),
        advisory(
            "express@4.0.0",
            "high",
            "GHSA-1 affects express@4.0.0. Dependency scope: production.",
        ),
    ]);
    let scope = header_at(&grid, vocabulary::H_SCOPE);
    let why = header_at(&grid, vocabulary::H_SEVERITY_NOTE);
    let repo = header_at(&grid, vocabulary::H_REPO);
    assert!(
        scope < why && why < repo,
        "Scope, Why the severity changed and Repo must be in that order: {:?}",
        grid[0]
    );
    assert_eq!(
        cell(&grid, "jest@29.0.0", vocabulary::H_SEVERITY_NOTE),
        "Severity lowered from high to medium: development-only package."
    );
    assert_eq!(cell(&grid, "glob@7.1.0", vocabulary::H_SEVERITY_NOTE), "");
    assert_eq!(
        cell(&grid, "express@4.0.0", vocabulary::H_SEVERITY_NOTE),
        ""
    );
}

fn dependencies_csv(findings: Vec<Finding>) -> Vec<Vec<String>> {
    let report = report_with(findings, vec![]);
    let exports = build_csv_exports(
        &crate::report_export::ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        None,
        &empty_opts(),
    )
    .expect("build_csv_exports must succeed");
    let bytes = exports
        .into_iter()
        .find(|(name, _)| name == "csv/dependencies.csv")
        .expect("csv/dependencies.csv")
        .1;
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    let mut rows: Vec<Vec<String>> = Vec::new();
    rows.push(
        reader
            .headers()
            .expect("a header")
            .iter()
            .map(String::from)
            .collect(),
    );
    for record in reader.records() {
        let record = record.expect("a readable row");
        rows.push(record.iter().map(String::from).collect());
    }
    rows
}

#[test]
fn dependencies_csv_keeps_the_old_columns_in_place_and_puts_the_new_ones_last() {
    let rows = dependencies_csv(vec![
        advisory(
            "express@4.0.0",
            "high",
            "GHSA-1 affects express@4.0.0. Dependency scope: production.",
        ),
        advisory(
            "jest@29.0.0",
            "medium",
            "GHSA-2 affects jest@29.0.0. Dependency scope: development. Severity lowered from \
             high to medium: development-only package.",
        ),
    ]);
    assert_eq!(
        rows[0],
        vec![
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
            "scope",
            "severity_adjustments",
        ],
        "the old columns keep their order and the two new ones come last"
    );
    let col = |header: &str| {
        rows[0]
            .iter()
            .position(|h| h == header)
            .unwrap_or_else(|| panic!("no {header:?} column: {:?}", rows[0]))
    };
    let package = col("package");
    let jest = rows
        .iter()
        .skip(1)
        .find(|r| r[package] == "jest@29.0.0")
        .expect("the jest row");
    assert_eq!(jest[col("scope")], "development");
    assert_eq!(
        jest[col("severity_adjustments")],
        "Severity lowered from high to medium: development-only package."
    );
}
