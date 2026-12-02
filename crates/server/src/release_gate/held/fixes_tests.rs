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

#[test]
fn the_gate_view_names_the_fix_of_each_held_rows_rule_group() {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![critical("src/a.rs", 3), critical("src/b.rs", 9)];
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let view = holds::gate_holds(&reviewed);
    assert!(
        !view.held.is_empty(),
        "critical rows with no decision are held"
    );
    let tree = sealed.tree.as_ref().expect("a sealed tree");
    let mut named = 0;
    for row in &view.held {
        let want = tree.fix_of(&row.node_id).map(|f| f.node_id());
        assert_eq!(view.fixes.get(&row.node_id).cloned(), want, "{row:?}");
        named += usize::from(want.is_some());
    }
    assert!(
        named > 0,
        "the sealed tree has Fixes, and the view names them: {view:?}"
    );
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
