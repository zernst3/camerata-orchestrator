//! #613: the export gate view names the Fix of each held row's rule group, so the panel can list
//! held work Fix by Fix.

use std::collections::HashMap;

use camerata_api_types::audit::FindingKind;

use crate::onboard::{Finding, ScanReport};
use crate::release_gate::holds;

fn critical(path: &str, line: usize) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
        severity: "critical".to_string(),
        snippet: format!("db.query(\"select \" + input{line})"),
        detail: "The query is built from the caller's input.".to_string(),
        kind: Some(FindingKind::Defect),
        ..Finding::default()
    }
}

/// The Fix of each held row, by site key, from the one source the package reads
/// (`FixIndex::fix_id_of`). A rule group with rows in two repositories is in one Fix for each
/// (#612): each row is named under its own repository's Fix, never the first one.
#[test]
fn the_gate_view_names_each_held_rows_own_fix_even_when_its_rule_group_spans_repositories() {
    let repos = ["acme/app".to_string(), "acme/web".to_string()];
    let mut report = ScanReport::gated(&repos);
    report.gated = false;
    let mut web = critical("src/b.rs", 9);
    web.repo = "acme/web".to_string();
    report.findings = vec![critical("src/a.rs", 3), web];
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let view = holds::gate_holds(&reviewed);
    assert_eq!(view.held.len(), 2, "both critical rows are held: {view:?}");
    let index = crate::review_tree::FixIndex::new(sealed.tree.as_ref(), &sealed.findings);
    let mut fixes = Vec::new();
    for f in &sealed.findings {
        let want = format!("fix:{}", index.fix_id_of(f));
        assert_eq!(
            view.fixes.get(&f.site_key),
            Some(&want),
            "{}: the row's own Fix",
            f.repo
        );
        fixes.push(want);
    }
    assert_ne!(fixes[0], fixes[1], "one Fix per repository (#612)");
}

/// #696: the gate view names the library rule a held row was fitted to (the counted rule, read
/// from the one source `rule_fit::fitted_rule`), by site key, so the panel names the row by it.
#[test]
fn the_gate_view_names_the_counted_rule_of_a_fitted_held_row() {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    let mut fitted = critical("src/a.rs", 3);
    fitted.rule_id = "AI-0042".to_string();
    fitted.captures.insert(
        crate::rule_fit::RULE_FIT_CAPTURE.to_string(),
        "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
    );
    report.findings = vec![fitted, critical("src/b.rs", 9)];
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let view = holds::gate_holds(&reviewed);
    let ai = sealed
        .findings
        .iter()
        .find(|f| f.rule_id == "AI-0042")
        .expect("the fitted row")
        .site_key
        .clone();
    assert!(
        view.held.iter().any(|h| h.key == ai),
        "it is held: {view:?}"
    );
    assert_eq!(
        view.fitted_rules.get(&ai).map(String::as_str),
        Some("SEC-NO-RAW-SQL-CONCAT-1")
    );
    assert_eq!(
        view.fitted_rules.len(),
        1,
        "a row with no fit is not listed"
    );
}

/// #582: a run that did not complete is refused as a client package whatever its rows; the gate
/// view carries why, so the panel can say so in one line. A complete run carries nothing.
#[test]
fn the_gate_view_says_why_a_run_did_not_complete() {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![critical("src/a.rs", 3)];
    let complete = report.clone().seal();
    let view = holds::gate_holds(&crate::report_export::ReviewedReport::unreviewed(
        &complete,
        &HashMap::new(),
    ));
    assert!(view.incomplete_run.is_empty(), "{:?}", view.incomplete_run);
    report.ai_error = Some("the provider stopped answering".to_string());
    let stopped = report.seal();
    let view = holds::gate_holds(&crate::report_export::ReviewedReport::unreviewed(
        &stopped,
        &HashMap::new(),
    ));
    assert!(
        view.incomplete_run
            .iter()
            .any(|r| r.contains("the provider stopped answering")),
        "{:?}",
        view.incomplete_run
    );
}
