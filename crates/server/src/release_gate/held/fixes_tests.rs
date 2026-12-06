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

/// The Fix index (for an older stored tree, a merge over every row) is built for a gate read only
/// when something is held: a report with nothing held, the common case of the shell's reads on a
/// finished review, builds none.
#[test]
fn a_gate_read_with_nothing_held_builds_no_fix_index() {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    let mut medium = critical("src/a.rs", 3);
    medium.severity = "medium".to_string();
    report.findings = vec![medium];
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let builds = || holds::FIX_INDEX_BUILDS.with(std::cell::Cell::get);
    let before = builds();
    let view = holds::gate_holds(&reviewed);
    assert!(view.held.is_empty(), "nothing is held: {view:?}");
    assert_eq!(builds(), before, "no Fix index was built");
}

/// The Area a Fix is listed under is the Area of its FIRST place among all its places (repository,
/// then file, then line), held or not, so the panel's Fix stays put as its rows are ruled.
#[test]
fn the_gate_view_names_each_fixs_home_area_from_its_first_place_held_or_not() {
    use camerata_api_types::decisions::{Decision, DecisionState, Scope};
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![critical("src/a.rs", 3), critical("src/b.rs", 9)];
    let sealed = report.seal();
    let first = sealed
        .findings
        .iter()
        .find(|f| f.path == "src/a.rs")
        .unwrap();
    // The first place is decided, so only src/b.rs is still held.
    let decided = Decision {
        ruling_scope: None,
        id: "dec-000001".to_string(),
        key: first.site_key.clone(),
        state: DecisionState::Confirmed,
        reason: "real".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "auditor".to_string(),
        decided_at: "2026-12-02T09:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    };
    let reviewed = crate::report_export::apply_overlay(&sealed, &[decided], &[], &[]);
    let view = holds::gate_holds(&reviewed);
    assert_eq!(view.held.len(), 1, "{view:?}");
    let fix = view
        .fixes
        .values()
        .next()
        .expect("the held row's Fix")
        .clone();
    assert_eq!(
        view.fix_homes.get(&fix),
        first.group_path.first(),
        "the Area of the Fix's first place, though that place is no longer held"
    );
}
