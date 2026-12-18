//! #936: the Tasks the review table groups its rows by are the client package's own.

use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use camerata_api_types::review_view::ReviewTasksView;

use super::test_support::{compose_with, row, sealed, Stores, RUN};
use crate::report_export::{apply_overlay, ReviewedReport};

/// One rule at two places in two files (one Task of the rule, #690 rule 3) and two other rules.
fn sealed_report() -> crate::onboard::SealedReport {
    sealed_report_with(|_| {})
}

/// [`sealed_report`], with `edit` applied to the tree after its Fixes are stored.
fn sealed_report_with(
    edit: impl FnOnce(&mut crate::review_tree::ReviewTree),
) -> crate::onboard::SealedReport {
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
                edit(t);
            }
        },
    )
}

fn tasks_of(reviewed: &ReviewedReport) -> ReviewTasksView {
    compose_with(reviewed, &Stores::default(), None, |c| {
        c.tasks_in(&super::TasksCache::new()).as_ref().clone()
    })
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

/// The Task `key` is in, as its position in the list, and how many lists it is in.
pub(super) fn task_at(view: &ReviewTasksView, key: &str) -> (Option<usize>, usize) {
    let mut lists = view
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.rows.iter().any(|r| r == key))
        .map(|(at, _)| at);
    let first = lists.next();
    (first, first.map_or(0, |_| 1 + lists.count()))
}

/// Every row in some Task.
fn placed(view: &ReviewTasksView) -> usize {
    view.tasks.iter().map(|t| t.rows.len()).sum()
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
        let (at, lists) = task_at(&view, &f.site_key);
        assert!(
            at.is_some() && lists == 1,
            "{} {}: {view:?}",
            f.rule_id,
            f.path
        );
    }
    for t in 0..view.tasks.len() {
        assert!(!view.tasks[t].rows.is_empty(), "Task {t} holds no row");
    }
    // The rule at two places is one Task, at the highest severity among its Fixes.
    let at = |rule: &str, path: &str| {
        task_at(&view, &key_of(&reviewed, rule, path))
            .0
            .expect("in a Task")
    };
    let a = at("SEC-NO-RAW-SQL-CONCAT-1", "src/a.rs");
    let b = at("SEC-NO-RAW-SQL-CONCAT-1", "src/b.rs");
    assert_eq!(a, b, "one Task of the rule");
    assert_eq!(view.tasks[a].severity, "critical");
    assert!(!view.tasks[a].title.is_empty());
    assert!(!view.tasks[a].id.is_empty());
    let h = at("SEC-AUTHZ-4", "src/h.rs");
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
    assert!(placed(&view) > 0, "anti-vacuity: {view:?}");
    assert_eq!(task_at(&view, &c), (None, 0), "{view:?}");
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

/// Drawing the Tasks walks the whole report, so a second read of the same report is a hit, and
/// a decision (which can move a row out of its Task) is a miss.
#[test]
fn a_second_read_of_the_tasks_hits_the_cache_and_a_decision_misses_it() {
    let sealed = sealed_report();
    let cache = super::TasksCache::new();
    let read = |r: &ReviewedReport| {
        compose_with(r, &Stores::default(), None, |c| {
            c.tasks_in(&cache).as_ref().clone()
        })
    };
    let open = apply_overlay(&sealed, &[], &[], &[]);
    let first = read(&open);
    assert!(placed(&first) > 0, "anti-vacuity: {first:?}");
    assert_eq!(cache.walks(), 1, "the first read walks the report");
    assert_eq!(read(&open), first);
    assert_eq!(cache.walks(), 1, "the second read is a hit");
    let c = key_of(&open, "SEC-RULE-C", "src/c.rs");
    let ruled = apply_overlay(&sealed, &[false_positive(&c)], &[], &[]);
    let after = read(&ruled);
    assert_eq!(cache.walks(), 2, "a decision is a miss");
    assert_eq!(task_at(&after, &c), (None, 0), "{after:?}");
    assert_eq!(after, tasks_of(&ruled), "the kept answer is the walk's");
}

/// The title of a Task of one Fix is its Fix's ticket title, "rule: cause", read from the tree's
/// sub-group. A recheck can rewrite that text with every row, decision and Fix unchanged (a
/// dependency group's label and cause are rewritten from its members' captures), so the kept
/// answer is keyed on the tree's text too: a new cause is a miss and the new title is read.
#[test]
fn a_new_cause_on_the_same_rows_is_a_miss_and_reads_the_new_title() {
    let cache = super::TasksCache::new();
    let read = |r: &ReviewedReport| {
        compose_with(r, &Stores::default(), None, |c| {
            c.tasks_in(&cache).as_ref().clone()
        })
    };
    let before = apply_overlay(&sealed_report(), &[], &[], &[]);
    let first = read(&before);
    assert_eq!(cache.walks(), 1);
    let h = key_of(&before, "SEC-AUTHZ-4", "src/h.rs");
    let sub = before
        .report()
        .findings
        .iter()
        .find(|f| f.site_key == h)
        .and_then(|f| f.group_path.last().cloned())
        .expect("the row's sub-group");
    let cause = "the handler skips the role check";
    let after = apply_overlay(
        &sealed_report_with(|t| {
            let node = t
                .nodes
                .iter_mut()
                .find(|n| n.id == sub)
                .expect("the sub-group node");
            node.cause = Some(cause.to_string());
        }),
        &[],
        &[],
        &[],
    );
    let at = task_at(&first, &h).0.expect("in a Task");
    assert!(
        !first.tasks[at].title.contains(cause),
        "anti-vacuity: {:?}",
        first.tasks[at]
    );
    let second = read(&after);
    assert_eq!(cache.walks(), 2, "a new cause is a miss");
    let at = task_at(&second, &h).0.expect("in a Task");
    assert!(
        second.tasks[at].title.ends_with(cause),
        "the new title: {:?}",
        second.tasks[at]
    );
    assert_eq!(second, tasks_of(&after), "the kept answer is the walk's");
}
