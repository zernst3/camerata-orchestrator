//! The counts object (single counts, work order A): the place rule, the four identities and the
//! scale fixture. Synthetic rows only.

use std::collections::{HashMap, HashSet};

use camerata_api_types::audit::{
    ConventionObservedKind, FindingKind, NotAssessedKind, NotAssessedReason,
};

use super::counts::{counts_of, FixCounts, OtherCounts, ProblemCounts, ReportCounts};
use super::tests::{empty_opts, finding, report_with};
use super::*;
use crate::xlsx_export::{CountKind, CountRow, CountingView};

fn counts_for(findings: Vec<crate::onboard::Finding>) -> ReportCounts {
    let sealed = report_with(findings, vec!["SYN-A-1", "SYN-B-1"]).seal();
    report_counts(
        &ReviewedReport::unreviewed(&sealed, &HashMap::new()),
        None,
        &empty_opts(),
    )
}

fn held(mut f: crate::onboard::Finding) -> crate::onboard::Finding {
    f.needs_review = true;
    f
}

#[test]
fn a_place_with_a_held_row_needs_a_decision_whatever_heads_it() {
    // One row to act on and one held row, of equal severity, at one place. Whichever comes first
    // (and so heads the place on a tie), the place needs a decision.
    for held_first in [false, true] {
        let acting = finding("SYN-A-1", "src/a.rs", 5, "medium");
        let doubtful = held(finding("SYN-B-1", "src/a.rs", 5, "medium"));
        let rows = if held_first {
            vec![doubtful, acting]
        } else {
            vec![acting, doubtful]
        };
        let c = counts_for(rows);
        assert_eq!(c.problems.total, 1, "one place, held_first={held_first}");
        assert_eq!(c.problems.needs_decision, 1, "held_first={held_first}");
        assert_eq!(c.problems.for_action, 0, "held_first={held_first}");
        assert_eq!(c.rows.problem, 2);
        assert_eq!(c.rows.folded, 1);
    }
    // Anti-vacuity: the same acting row alone is for action.
    let alone = counts_for(vec![finding("SYN-A-1", "src/a.rs", 5, "medium")]);
    assert_eq!(alone.problems.for_action, 1);
    assert_eq!(alone.problems.needs_decision, 0);
}

#[test]
fn convention_rows_never_count_as_problems_needing_a_decision() {
    let mut conv = held(finding("SYN-A-1", "src/c.rs", 1, "info"));
    conv.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
        convention_option_id: "x".to_string(),
        convention_label: "A convention".to_string(),
        standard_source: None,
        differs_from_default: None,
        other_places: 0,
        open_places: 0,
        checked_places: None,
    }));
    let c = counts_for(vec![conv]);
    assert_eq!(c.rows.convention, 1);
    assert_eq!(c.rows.problem, 0);
    assert_eq!(c.problems.total, 0);
    assert_eq!(c.problems.needs_decision, 0);
}

#[test]
fn problems_plus_dependency_advisories_reconcile_to_source_rows() {
    let mut conv = finding("SYN-A-1", "src/c.rs", 1, "info");
    conv.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
        convention_option_id: "x".to_string(),
        convention_label: "A convention".to_string(),
        standard_source: None,
        differs_from_default: None,
        other_places: 0,
        open_places: 0,
        checked_places: None,
    }));
    let mut unchecked = finding("SYN-B-1", "src/u.rs", 0, "info");
    unchecked.kind = Some(FindingKind::NotAssessed(NotAssessedKind {
        reason: NotAssessedReason::NoFilesMatched,
        reason_detail: "none".to_string(),
    }));
    let dep = finding(crate::dep_audit::DEP_AUDIT_RULE_ID, "Cargo.lock", 0, "high");
    let c = counts_for(vec![
        finding("SYN-A-1", "src/a.rs", 5, "high"),
        finding("SYN-B-1", "src/a.rs", 5, "low"),
        finding("SYN-A-1", "src/b.rs", 9, "medium"),
        conv,
        unchecked,
        dep,
    ]);
    // Two places, three problem rows (one folded), one dependency advisory, one convention row
    // and one row for a rule that could not be completed: six source rows.
    assert_eq!(c.rows.total, 6);
    assert_eq!(c.rows.dependency, 1);
    assert_eq!(c.rows.problem, 3);
    assert_eq!(c.rows.folded, 1);
    assert_eq!(c.rows.convention, 1);
    assert_eq!(c.rows.not_checked, 1);
    assert_eq!(c.rows.ruled_out, 0);
    assert_eq!(c.problems.total, 2);
    assert_eq!(c.problems.by_severity.high, 1);
    assert_eq!(c.problems.by_severity.medium, 1);
    assert_eq!(
        c.problems.by_severity.low, 0,
        "a place counts at its worst row"
    );
    assert_eq!(c.identity_failures(), Vec::<&str>::new());
}

#[test]
fn the_identity_check_names_each_identity_that_does_not_hold() {
    let ok = counts_for(vec![finding("SYN-A-1", "src/a.rs", 5, "high")]);
    assert!(ok.identity_failures().is_empty());
    let mut bad = ok.clone();
    bad.rows.total += 1;
    assert_eq!(bad.identity_failures().len(), 1, "identity 1");
    let mut bad = ok.clone();
    bad.problems.accepted += 1;
    assert_eq!(bad.identity_failures().len(), 1, "identity 2");
    let mut bad = ok.clone();
    bad.rows.folded += 1;
    assert_eq!(bad.identity_failures().len(), 1, "identity 3");
    let mut bad = ok.clone();
    bad.problems.first += 1;
    assert_eq!(bad.identity_failures().len(), 1, "identity 4");
    // Identity 5: the severities add to the total.
    let mut bad = ok.clone();
    bad.problems.by_severity.low += 1;
    assert_eq!(bad.identity_failures().len(), 1, "identity 5");
    let mut bad = ok;
    bad.problems.by_severity.high -= 1;
    assert_eq!(
        bad.identity_failures().len(),
        1,
        "identity 5, a severity short"
    );
}

#[test]
fn the_counts_ride_in_the_pdf_data_and_in_findings_json_whole() {
    let sealed = report_with(
        vec![finding("SYN-A-1", "src/a.rs", 5, "high")],
        vec!["SYN-A-1"],
    )
    .seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed, None, &empty_opts());
    assert_eq!(json.counts.problems.total, 1, "anti-vacuity");
    let data: serde_json::Value = serde_json::from_str(&render_data_json(&json).unwrap()).unwrap();
    assert_eq!(data["counts"], serde_json::to_value(&json.counts).unwrap());
    let export = crate::xlsx_export::build_findings_export(
        &reviewed,
        None,
        &json,
        &empty_opts().chosen_options,
    );
    let findings = serde_json::to_value(&export).unwrap();
    assert_eq!(findings["counts"], data["counts"]);
}

// ── A place a ruled-out row carries ───────────────────────────────────────────────────────

/// The counts of `findings` with the row of `host_rule` at src/a.rs ruled out by a reviewer;
/// `unfold` picks the normal path (the overlay splits each carried place into its own problem)
/// or the backstop path (a reviewed report the overlay did not unfold).
fn counts_with_host_ruled_out_via(
    findings: Vec<crate::onboard::Finding>,
    unfold: bool,
) -> ReportCounts {
    let sealed = report_with(findings, vec!["SYN-A-1", "SYN-B-1"]).seal();
    let host = sealed
        .findings
        .iter()
        .find(|f| f.rule_id == "SYN-A-1" && f.path == "src/a.rs")
        .expect("the host row");
    let mut dispositions = HashMap::new();
    dispositions.insert(
        finding_key(host),
        DispositionWire {
            state: "FalsePositive".to_string(),
            reason: "the value is a constant".to_string(),
            ..Default::default()
        },
    );
    let reviewed = if unfold {
        ReviewedReport::unreviewed(&sealed, &dispositions)
    } else {
        ReviewedReport::unreviewed_without_unfold(&sealed, &dispositions)
    };
    report_counts(&reviewed, None, &empty_opts())
}

/// The backstop path: the carried place stays on the ruled-out row.
fn counts_with_host_ruled_out(findings: Vec<crate::onboard::Finding>) -> ReportCounts {
    counts_with_host_ruled_out_via(findings, false)
}

fn host_also_matching_b() -> crate::onboard::Finding {
    let mut host = finding("SYN-A-1", "src/a.rs", 5, "medium");
    host.also_matches = vec!["SYN-B-1".to_string()];
    host
}

#[test]
fn an_open_problem_carried_by_a_ruled_out_row_is_a_problem_that_needs_a_decision() {
    let c = counts_with_host_ruled_out(vec![host_also_matching_b()]);
    assert_eq!(c.rows.ruled_out, 1, "anti-vacuity: the host is ruled out");
    assert_eq!(c.rows.problem, 0);
    assert_eq!(c.problems.total, 1);
    assert_eq!(c.problems.needs_decision, 1);
    assert_eq!(c.problems.beside_ruled_out, 1);
    assert_eq!(c.problems.for_action, 0);
    assert_eq!(c.identity_failures(), Vec::<&str>::new());
}

#[test]
fn on_the_normal_path_a_carried_place_is_counted_once_as_its_own_split_out_problem() {
    let c = counts_with_host_ruled_out_via(vec![host_also_matching_b()], true);
    assert_eq!(c.rows.ruled_out, 1, "anti-vacuity: the host is ruled out");
    assert_eq!(c.rows.problem, 1, "the place is a row of its own");
    assert_eq!(c.problems.total, 1, "counted exactly once");
    assert_eq!(c.problems.beside_ruled_out, 0);
    assert_eq!(c.identity_failures(), Vec::<&str>::new());
}

#[test]
fn a_carried_place_counts_at_the_severity_of_the_ruled_out_host_not_the_lowest() {
    let mut host = finding("SYN-A-1", "src/a.rs", 5, "critical");
    host.also_matches = vec!["SYN-B-1".to_string()];
    let c = counts_with_host_ruled_out(vec![host]);
    assert_eq!(
        c.problems.beside_ruled_out, 1,
        "anti-vacuity: a carried place"
    );
    assert_eq!(c.problems.by_severity.critical, 1);
    assert_eq!(c.problems.by_severity.low, 0);
    assert_eq!(c.identity_failures(), Vec::<&str>::new());
}

#[test]
fn a_ruled_out_host_whose_carried_place_was_split_into_its_own_problem_counts_one_problem() {
    // After the unfold, the carried place is a row of its own in the reviewed report and the host
    // no longer carries it.
    let host = finding("SYN-A-1", "src/a.rs", 5, "medium");
    let split_out = finding("SYN-B-1", "src/a.rs", 5, "medium");
    let c = counts_with_host_ruled_out(vec![host, split_out]);
    assert_eq!(c.rows.ruled_out, 1, "anti-vacuity: the host is ruled out");
    assert_eq!(c.rows.problem, 1);
    assert_eq!(c.problems.total, 1, "one problem, not two");
    assert_eq!(c.problems.beside_ruled_out, 0);
    assert_eq!(c.problems.for_action, 1);
    assert_eq!(c.problems.needs_decision, 0);
    // Both at once (the host still carries the place AND the split row exists): still one.
    let both = counts_with_host_ruled_out(vec![
        host_also_matching_b(),
        finding("SYN-B-1", "src/a.rs", 5, "medium"),
    ]);
    assert_eq!(both.problems.total, 1);
    assert_eq!(both.problems.beside_ruled_out, 0);
    assert_eq!(both.identity_failures(), Vec::<&str>::new());
}

// ── Whole-file places per rule ───────────────────────────────────────────────────────────

#[test]
fn whole_file_problems_of_different_rules_in_one_file_are_separate_places() {
    let three = counts_for(vec![
        finding("SYN-A-1", "src/whole.rs", 0, "medium"),
        finding("SYN-B-1", "src/whole.rs", 0, "medium"),
        finding("SYN-A-2", "src/whole.rs", 0, "medium"),
    ]);
    assert_eq!(three.problems.total, 3);
    assert_eq!(three.rows.folded, 0);
    let same = counts_for(vec![
        finding("SYN-A-1", "src/whole.rs", 0, "medium"),
        finding("SYN-A-1", "src/whole.rs", 0, "high"),
    ]);
    assert_eq!(same.problems.total, 1);
    assert_eq!(same.rows.folded, 1);
}

// ── The scale fixture (test 13) ───────────────────────────────────────────────────────────

const TOTAL_PLACES: usize = 5_264;
const NEEDS: usize = 406;
const INFO: usize = 137;
// First (222) and Next (38) are INVENTED values: the design leaves them "to be recounted", so
// these two stand in for the real split of the 4,721 places for action. Only their sum with
// Later is a fact of the run.
const FIRST: usize = 222;
const NEXT: usize = 38;
/// Needs-a-decision places whose HEAD row is Later and whose second row is held, so the fixture
/// tells "any row held" from "the head row held" (the old rule counted these 40 as for action).
const LATER_HEAD_HELD_SECOND: usize = 40;
const FOLDED: usize = 327;
const DEPS: usize = 2_276;
const CONVENTIONS: usize = 108;
const NOT_CHECKED: usize = 6;
const TOOL_ROWS: usize = 3_018;

fn row(i: usize, bucket: &'static str, severity: &str, kind: CountKind) -> CountRow {
    CountRow {
        repo: "acme/portal".to_string(),
        path: format!("src/f{i}.rs"),
        line: i + 1,
        place_subject: String::new(),
        severity: severity.to_string(),
        bucket,
        ruled_out: false,
        kind,
        tool_preview: false,
        open_check: false,
        escalated: false,
        reviewed_in_person: false,
        undecided: false,
        waits_for_the_client: false,
        edited: false,
        unsure: false,
        rule_id: format!("SYN-{}", i % 161),
        fitted_rule_id: String::new(),
    }
}

/// A view at the size of a large real run: 5,264 places over 5,591 problem rows, where the
/// number of DEFECT ROWS equals the number of PLACES by coincidence of the old counting (5,264
/// rows of one kind), so a unit mix cannot hide.
fn scale_view() -> CountingView {
    let mut rows = Vec::new();
    for i in 0..TOTAL_PLACES {
        let bucket = if i < NEEDS {
            "held"
        } else if i < NEEDS + INFO {
            "informational"
        } else if i < NEEDS + INFO + FIRST {
            "do_now"
        } else if i < NEEDS + INFO + FIRST + NEXT {
            "do_next"
        } else {
            "plan"
        };
        // Severity runs the other way round, so class and severity are independent.
        let j = TOTAL_PLACES - 1 - i;
        // The 40 Later-head places take a medium head (the held row beside it is low), and 40
        // medium places turn low in exchange, so the severity totals do not move.
        let severity = if i < LATER_HEAD_HELD_SECOND {
            "medium"
        } else if (173 + 117..173 + 117 + LATER_HEAD_HELD_SECOND).contains(&j) {
            "low"
        } else if j < 173 {
            "critical"
        } else if j < 173 + 117 {
            "high"
        } else if j < 173 + 117 + 3_597 {
            "medium"
        } else {
            "low"
        };
        if i < LATER_HEAD_HELD_SECOND {
            // The head is a Later row; the second row at the place is held and less severe, so
            // it never heads the place.
            rows.push(row(i, "plan", severity, CountKind::Problem));
            let mut held_row = row(i, "held", "low", CountKind::Problem);
            held_row.rule_id = "SYN-HELD".to_string();
            rows.push(held_row);
            continue;
        }
        rows.push(row(i, bucket, severity, CountKind::Problem));
        if i < FOLDED {
            // A second row at the place, same severity and bucket.
            let mut again = row(i, bucket, severity, CountKind::Problem);
            again.rule_id = "SYN-FOLDED".to_string();
            rows.push(again);
        }
    }
    for r in rows.iter_mut().take(TOOL_ROWS) {
        r.tool_preview = true;
    }
    for i in 0..CONVENTIONS {
        rows.push(row(
            10_000 + i,
            "informational",
            "info",
            CountKind::Convention,
        ));
    }
    for i in 0..NOT_CHECKED {
        rows.push(row(
            20_000 + i,
            "informational",
            "info",
            CountKind::NotChecked,
        ));
    }
    CountingView {
        rows,
        dependency_rows: DEPS,
        dependencies_undecided: 0,
        dependencies_waiting_for_the_client: 0,
        dependencies_edited: 0,
        open_beside_ruled_out: Vec::new(),
        fix_ids_to_do: HashSet::new(),
        fix_severities_to_do: vec![2; 618],
        fixes_accepted: 0,
        // Every Fix its own Task (#690).
        tasks: vec![(1, 2); 618],
    }
}

#[test]
fn the_counts_at_the_size_of_the_scale_run_hold_the_identities() {
    let c = counts_of(
        &scale_view(),
        FixCounts {
            total: 651,
            to_do: 618,
            ..FixCounts::default()
        },
        OtherCounts::default(),
    );
    assert_eq!(c.rows.total, 7_981);
    assert_eq!(c.rows.dependency, 2_276);
    assert_eq!(c.rows.problem, 5_591);
    assert_eq!(c.rows.folded, 327);
    assert_eq!(c.rows.convention, 108);
    assert_eq!(c.rows.not_checked, 6);
    assert_eq!(c.rows.ruled_out, 0);
    assert_eq!(c.rows.tool_preview, 3_018);
    let p: &ProblemCounts = &c.problems;
    assert_eq!(p.total, 5_264);
    assert_eq!(
        (
            p.by_severity.critical,
            p.by_severity.high,
            p.by_severity.medium,
            p.by_severity.low
        ),
        (173, 117, 3_597, 1_377)
    );
    assert_eq!(p.needs_decision, 406);
    assert_eq!(p.information_only, 137);
    assert_eq!(p.accepted, 0);
    assert_eq!(p.for_action, 4_721);
    assert_eq!((p.first, p.next, p.later), (222, 38, 4_461));
    // The two readings that were mixed: problem rows are NOT problems.
    assert_ne!(c.rows.problem, p.total);
    assert_eq!(c.fixes.to_do, 618);
    assert_eq!(c.identity_failures(), Vec::<&str>::new());
}

#[test]
fn a_problem_row_in_no_fix_is_a_problem_and_in_no_fix_count() {
    // A report with no review tree has no Fix: its one problem row is a problem and is on no plan
    // row, so it is in no Fix count (#626).
    let view = CountingView {
        rows: vec![row(0, "do_now", "critical", CountKind::Problem)],
        dependency_rows: 0,
        dependencies_undecided: 0,
        dependencies_waiting_for_the_client: 0,
        dependencies_edited: 0,
        open_beside_ruled_out: Vec::new(),
        fix_ids_to_do: HashSet::new(),
        fix_severities_to_do: Vec::new(),
        fixes_accepted: 0,
        tasks: Vec::new(),
    };
    let c = counts_of(&view, FixCounts::default(), OtherCounts::default());
    assert_eq!(c.problems.total, 1);
    assert_eq!(c.problems.by_severity.critical, 1);
    assert_eq!(c.fixes.by_severity.sum(), 0);
    assert_eq!(c.fixes.to_do, 0);
    assert_eq!(c.identity_failures(), Vec::<&str>::new());
}

#[test]
fn the_fix_severities_to_do_are_the_fixes_by_severity() {
    let view = CountingView {
        rows: Vec::new(),
        dependency_rows: 0,
        dependencies_undecided: 0,
        dependencies_waiting_for_the_client: 0,
        dependencies_edited: 0,
        open_beside_ruled_out: Vec::new(),
        fix_ids_to_do: HashSet::new(),
        fix_severities_to_do: vec![0, 1, 1, 3],
        fixes_accepted: 2,
        tasks: vec![(1, 0), (1, 1), (1, 1), (1, 3)],
    };
    let c = counts_of(
        &view,
        FixCounts {
            to_do: 4,
            total: 7,
            ..FixCounts::default()
        },
        OtherCounts::default(),
    );
    let by = &c.fixes.by_severity;
    assert_eq!((by.critical, by.high, by.medium, by.low), (1, 2, 0, 1));
    assert_eq!(c.fixes.accepted, 2);
    assert_eq!(c.identity_failures(), Vec::<&str>::new());
}

/// #690: the Tasks are a layer over the Fixes to do. Seven Fixes in four Tasks (one of three
/// Fixes, one of two, two of one) are still seven Fixes, and the identity ties the two counts.
#[test]
fn the_tasks_partition_the_fixes_to_do_and_change_no_fix_count() {
    let view = CountingView {
        rows: Vec::new(),
        dependency_rows: 0,
        dependencies_undecided: 0,
        dependencies_waiting_for_the_client: 0,
        dependencies_edited: 0,
        open_beside_ruled_out: Vec::new(),
        fix_ids_to_do: HashSet::new(),
        fix_severities_to_do: vec![3; 7],
        fixes_accepted: 0,
        // (Fixes, severity rank): one high Task of three Fixes, three low Tasks.
        tasks: vec![(3, 1), (1, 3), (2, 3), (1, 3)],
    };
    let c = counts_of(
        &view,
        FixCounts {
            to_do: 7,
            total: 7,
            ..FixCounts::default()
        },
        OtherCounts::default(),
    );
    assert_eq!(c.fixes.to_do, 7, "the Fix count is unchanged");
    assert_eq!(c.fixes.by_severity.sum(), 7);
    assert_eq!(c.tasks.total, 4);
    assert_eq!(c.tasks.of_several_fixes, 2);
    assert_eq!(c.tasks.fixes_in_those, 5);
    // A Task counts once, at its highest severity.
    let by = &c.tasks.by_severity;
    assert_eq!((by.critical, by.high, by.medium, by.low), (0, 1, 0, 3));
    assert_eq!(c.identity_failures(), Vec::<&str>::new());
}

/// #690: a count of Tasks that leaves a Fix out, or holds one twice, breaks the identity.
#[test]
fn a_fix_in_no_task_or_in_two_breaks_the_identity() {
    let mut c = ReportCounts::default();
    c.fixes.to_do = 3;
    c.fixes.by_severity.low = 3;
    c.tasks.total = 2;
    c.tasks.by_severity.low = 2;
    assert_eq!(
        c.identity_failures(),
        vec!["the Fixes to do are not each in exactly one Task"]
    );
    c.tasks.total = 3;
    c.tasks.by_severity.low = 3;
    assert_eq!(c.identity_failures(), Vec::<&str>::new());
    // Two Tasks, one of them of two Fixes: three Fixes.
    c.tasks.total = 2;
    c.tasks.by_severity.low = 2;
    c.tasks.of_several_fixes = 1;
    c.tasks.fixes_in_those = 2;
    assert_eq!(c.identity_failures(), Vec::<&str>::new());
    c.tasks.fixes_in_those = 3;
    assert_eq!(
        c.identity_failures(),
        vec!["the Fixes to do are not each in exactly one Task"]
    );
}

/// #690: the PDF's Tasks section lists at most `PDF_MAX_TASK_LINES` critical or high Tasks and
/// counts the rest in a line that points at the Tasks sheet. Medium and low Tasks are never
/// listed: they are counted in the roll-up.
#[test]
fn the_tasks_section_caps_its_lines_and_counts_the_rest() {
    use crate::xlsx_export::vocabulary as v;
    let line = |i: usize, severity: &str| TaskLineJson {
        task_id: format!("task-{i:04}"),
        title: format!("Title {i}"),
        severity: severity.to_string(),
        area: format!("Area {}", i % 3),
        fixes: 1,
        repos: vec!["acme/web".to_string()],
        covers: v::task_covers(1, 1, &["acme/web".to_string()]),
        fix_order: v::FIX_ORDER_FIRST.to_string(),
    };
    let over = 7;
    let mut tasks: Vec<TaskLineJson> = (0..PDF_MAX_TASK_LINES + over)
        .map(|i| line(i, if i % 2 == 0 { "Critical" } else { "High" }))
        .collect();
    tasks.extend((0..5).map(|i| line(10_000 + i, if i < 2 { "Medium" } else { "Low" })));
    let mut counts = ReportCounts::default();
    counts.tasks.total = tasks.len();
    counts.fixes.to_do = tasks.len();
    let section = super::tasks_section_of(tasks, &counts);
    let printed: usize = section.groups.iter().map(|g| g.lines.len()).sum();
    assert_eq!(printed, PDF_MAX_TASK_LINES);
    assert_eq!(section.shown, PDF_MAX_TASK_LINES);
    assert_eq!(section.more_line, v::more_in_sheet(over, v::TASKS));
    assert!(
        section.more_line.starts_with("and 7 more in the "),
        "{}",
        section.more_line
    );
    // The first Tasks of the plan are the ones printed, in order.
    assert_eq!(section.groups[0].lines[0].task_id, "task-0000");
    // The medium and low Tasks are counted, never listed.
    assert_eq!(section.rolled_up, 5);
    assert_eq!(section.rollup.len(), 1);
    let (medium, low): (usize, usize) = section.rollup[0]
        .areas
        .iter()
        .fold((0, 0), |(m, l), a| (m + a.medium, l + a.low));
    assert_eq!((medium, low), (2, 3));
    // At the cap exactly, nothing is left to count.
    let exact: Vec<TaskLineJson> = (0..PDF_MAX_TASK_LINES).map(|i| line(i, "High")).collect();
    let section = super::tasks_section_of(exact, &counts);
    assert_eq!(section.shown, PDF_MAX_TASK_LINES);
    assert_eq!(section.more_line, "");
}
