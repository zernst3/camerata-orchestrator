//! #936: the Tasks the review table groups its rows by are the client package's own.

use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use camerata_api_types::review_view::ReviewTasksView;

use super::test_support::{compose_with, row, sealed, Stores, RUN};
use crate::report_export::{apply_overlay, ReviewedReport};

/// One rule at two places in two files (one Task of the rule, #690 rule 3) and two other rules.
fn sealed_report() -> crate::onboard::SealedReport {
    sealed(
        vec![
            row("SEC-NO-RAW-SQL-CONCAT-1", "src/a.rs", 5, "critical"),
            row("SEC-NO-RAW-SQL-CONCAT-1", "src/b.rs", 6, "medium"),
            row("SEC-AUTHZ-4", "src/h.rs", 9, "high"),
            row("SEC-RULE-C", "src/c.rs", 7, "low"),
        ],
        |r| {
            let findings = r.findings.clone();
            if let Some(t) = r.tree.as_mut() {
                t.refresh_fixes(&findings);
            }
        },
    )
}

fn tasks_of(reviewed: &ReviewedReport) -> ReviewTasksView {
    compose_with(reviewed, &Stores::default(), None, |c| c.tasks())
}

fn key_of(reviewed: &ReviewedReport, rule: &str, path: &str) -> String {
    reviewed
        .report()
        .findings
        .iter()
        .find(|f| f.rule_id == rule && f.path == path)
        .expect("the row")
        .site_key
        .clone()
}

fn false_positive(key: &str) -> Decision {
    Decision {
        ruling_scope: None,
        id: "d-1".to_string(),
        key: key.to_string(),
        state: DecisionState::FalsePositive,
        reason: "the input is a constant".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "auditor".to_string(),
        decided_at: "2026-12-10T09:00:00Z".to_string(),
        run_id: RUN.to_string(),
        engine_version: "0.0.0".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

#[test]
fn every_open_row_is_in_the_task_the_client_package_draws() {
    let reviewed = apply_overlay(&sealed_report(), &[], &[], &[]);
    let counts = crate::report_export::report_counts(
        &reviewed,
        None,
        &crate::report_export::ReportOptions::default(),
    );
    let view = tasks_of(&reviewed);
    assert!(counts.tasks.total > 0, "anti-vacuity: {counts:?}");
    // The Tasks are the ones the headline counts, and the package's own list (by its rules).
    assert_eq!(view.tasks.len(), counts.tasks.total, "{view:?}");
    // Every open row is in a Task, and every Task holds a row.
    for f in &reviewed.report().findings {
        let at = view.rows.get(&f.site_key);
        assert!(
            at.is_some_and(|t| *t < view.tasks.len()),
            "{} {}: {view:?}",
            f.rule_id,
            f.path
        );
    }
    for t in 0..view.tasks.len() {
        assert!(view.rows.values().any(|v| *v == t), "Task {t} holds no row");
    }
    // The rule at two places is one Task, at the highest severity among its Fixes.
    let a = view.rows[&key_of(&reviewed, "SEC-NO-RAW-SQL-CONCAT-1", "src/a.rs")];
    let b = view.rows[&key_of(&reviewed, "SEC-NO-RAW-SQL-CONCAT-1", "src/b.rs")];
    assert_eq!(a, b, "one Task of the rule");
    assert_eq!(view.tasks[a].severity, "critical");
    assert!(!view.tasks[a].title.is_empty());
    assert!(!view.tasks[a].id.is_empty());
    let h = view.rows[&key_of(&reviewed, "SEC-AUTHZ-4", "src/h.rs")];
    assert_ne!(a, h);
    assert_eq!(view.tasks[h].severity, "high");
}

#[test]
fn a_row_ruled_out_is_in_no_task() {
    let sealed = sealed_report();
    let open = apply_overlay(&sealed, &[], &[], &[]);
    let c = key_of(&open, "SEC-RULE-C", "src/c.rs");
    let reviewed = apply_overlay(&sealed, &[false_positive(&c)], &[], &[]);
    let view = tasks_of(&reviewed);
    assert!(!view.rows.is_empty(), "anti-vacuity: {view:?}");
    assert!(!view.rows.contains_key(&c), "{view:?}");
    assert_eq!(view.tasks.len(), tasks_of(&open).tasks.len() - 1);
}

/// The Tasks are the tickets: the same list, in the same order, under the titles the tickets
/// print (a Task of one Fix carries its Fix's ticket title, the rule and the cause).
#[test]
fn the_tasks_are_the_tickets_in_order_and_by_title() {
    let reviewed = apply_overlay(&sealed_report(), &[], &[], &[]);
    let csv = crate::xlsx_export::tickets::tickets_csv(
        &reviewed,
        None,
        &std::collections::HashMap::new(),
    )
    .expect("the tickets");
    let mut reader = csv::Reader::from_reader(csv.as_slice());
    let tickets: Vec<(String, String)> = reader
        .records()
        .map(|r| {
            let r = r.expect("a ticket");
            (r[0].to_string(), r[5].to_string())
        })
        .collect();
    assert!(!tickets.is_empty(), "anti-vacuity");
    let view = tasks_of(&reviewed);
    let ours: Vec<(String, String)> = view
        .tasks
        .iter()
        .map(|t| (t.title.clone(), t.id.clone()))
        .collect();
    assert_eq!(ours, tickets);
}
