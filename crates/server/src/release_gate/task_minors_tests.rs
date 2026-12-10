//! #742, the Fix and Task minors split from #614 (from the PR 701 round 3 confirmation).
//!
//! * The counts read the Fixes of the plan from one fold: the Fix plan, the tickets and Fixes by
//!   severity are one list.
//! * The gate checks the lead line of every ticket: a ticket opens with one "Needs a decision"
//!   line for each of its Fixes that waits for a decision, and with none for a Fix that does not.
//!
//! A real package is built through `assemble_package` around a stand-in PDF. Synthetic rows
//! only, in acme-* repositories.

use std::collections::BTreeMap;

use super::consistency::counts_problems;
use super::counts_tests::{messages, package_for};
use super::tasks_tests::{fix_ids, inspection, row, tickets, ungated_entries_of};
use super::tests::scan_report;
use crate::xlsx_export::vocabulary as v;

const TICKETS: &str = camerata_api_types::package_paths::TICKETS_CSV;

/// One rule found in two repositories, so one Task of two Fixes (one for each repository), and
/// the place in acme/api marked unsure, so its Fix waits for a decision and the other does not.
fn one_task_of_a_waiting_fix_and_a_ready_one() -> crate::onboard::ScanReport {
    let mut report = scan_report();
    report.repos = vec!["acme/web".to_string(), "acme/api".to_string()];
    let mut held = row("acme/api", "SYN-A-1", "src/q.rs", 9, "low");
    held.needs_review = true;
    report.findings = vec![row("acme/web", "SYN-A-1", "src/a.rs", 5, "high"), held];
    report
}

/// The tickets file with the Description of each ticket rewritten by `edit` (given the Task id
/// and the Description).
fn with_descriptions(
    entries: &BTreeMap<String, Vec<u8>>,
    edit: impl Fn(&str, &str) -> String,
) -> BTreeMap<String, Vec<u8>> {
    let mut reader = csv::Reader::from_reader(entries[TICKETS].as_slice());
    let headers = reader.headers().unwrap().clone();
    let at = |name: &str| {
        headers
            .iter()
            .position(|h| h == name)
            .unwrap_or_else(|| panic!("no {name:?} column in {headers:?}"))
    };
    let (id_col, description_col) = (at(v::H_TASK_ID), at("Description"));
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(&headers).unwrap();
    for record in reader.records() {
        let record = record.unwrap();
        let cells: Vec<String> = record
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if i == description_col {
                    edit(&record[id_col], c)
                } else {
                    c.to_string()
                }
            })
            .collect();
        writer.write_record(&cells).unwrap();
    }
    let mut out = entries.clone();
    out.insert(TICKETS.to_string(), writer.into_inner().unwrap());
    out
}

/// The gate's refusals about a ticket's lead lines.
fn lead_problems(problems: &[super::report::Problem]) -> Vec<String> {
    problems
        .iter()
        .filter(|p| p.file == TICKETS && p.message.contains(v::NEEDS_A_DECISION_LEAD.trim()))
        .map(|p| format!("{} | {}", p.location, p.message))
        .collect()
}

/// #742 item 2: the lead lines of a ticket of several Fixes are the gate's to check, not only a
/// unit test's. The honest package passes; a ticket that drops the lead line of the Fix that
/// waits, names the wrong Fix in it, or gives the ready Fix one of its own is refused.
#[test]
fn the_gate_checks_the_lead_lines_of_a_ticket_of_several_fixes() {
    let (entries, report) =
        ungated_entries_of(&package_for(one_task_of_a_waiting_fix_and_a_ready_one()));
    let ids = fix_ids(&inspection(&entries)["tasks"][0]);
    assert_eq!(ids.len(), 2, "anti-vacuity: one Task of two Fixes");
    let description = tickets(&entries)[0]["Description"].clone();
    let (lead, rest) = description
        .split_once("\n\n")
        .expect("a lead line, then the rest");
    assert!(lead.starts_with(v::NEEDS_A_DECISION_LEAD), "{lead}");
    let waiting = ids
        .iter()
        .find(|id| lead.contains(&format!("({id}): ")))
        .expect("the lead line names the Fix that waits")
        .clone();
    let ready = ids.iter().find(|id| **id != waiting).unwrap().clone();
    let honest = counts_problems(&entries, &report);
    assert!(lead_problems(&honest).is_empty(), "{}", messages(&honest));

    // The lead line is gone.
    let dropped = with_descriptions(&entries, |_, _| rest.to_string());
    let problems = lead_problems(&counts_problems(&dropped, &report));
    assert!(
        problems.iter().any(|p| p.contains(&waiting)),
        "a ticket without the lead line of its waiting Fix is refused: {problems:?}"
    );

    // The lead line names the ready Fix instead.
    let swapped = with_descriptions(&entries, |_, d| {
        d.replace(&format!("({waiting}): "), &format!("({ready}): "))
    });
    let problems = lead_problems(&counts_problems(&swapped, &report));
    assert!(
        problems.iter().any(|p| p.contains(&ready)),
        "a lead line for a Fix that does not wait is refused: {problems:?}"
    );

    // A second lead line, for the ready Fix, beside the honest one.
    let extra = with_descriptions(&entries, |_, d| {
        format!(
            "{}\n\n{d}",
            v::needs_a_decision_fix_line("Another Fix", &ready, "")
        )
    });
    let problems = lead_problems(&counts_problems(&extra, &report));
    assert!(
        problems.iter().any(|p| p.contains(&ready)),
        "an extra lead line is refused: {problems:?}"
    );
}

/// #742 item 2, one Fix: a ticket of one Fix that waits opens with the lead line, and one that
/// does not wait has none. The gate refuses either way round.
#[test]
fn the_gate_checks_the_lead_line_of_a_ticket_of_one_fix() {
    let mut report = scan_report();
    report.repos = vec!["acme/web".to_string()];
    let mut held = row("acme/web", "SYN-B-1", "src/q.rs", 9, "low");
    held.needs_review = true;
    report.findings = vec![row("acme/web", "SYN-A-1", "src/a.rs", 5, "high"), held];
    let (entries, report) = ungated_entries_of(&package_for(report));
    let listed = tickets(&entries);
    assert_eq!(listed.len(), 2, "anti-vacuity: two Tasks of one Fix each");
    let waits =
        |t: &BTreeMap<String, String>| t["Description"].starts_with(v::NEEDS_A_DECISION_LEAD);
    assert_eq!(listed.iter().filter(|t| waits(t)).count(), 1, "{listed:?}");
    let honest = counts_problems(&entries, &report);
    assert!(lead_problems(&honest).is_empty(), "{}", messages(&honest));

    // The lead line moves from the waiting Fix's ticket to the ready one's.
    let moved = with_descriptions(&entries, |_, d| match d.split_once("\n\n") {
        Some((lead, rest)) if lead.starts_with(v::NEEDS_A_DECISION_LEAD) => rest.to_string(),
        _ => format!("{}\n\n{d}", v::needs_a_decision_line("")),
    });
    let problems = lead_problems(&counts_problems(&moved, &report));
    assert_eq!(problems.len(), 2, "both tickets are refused: {problems:?}");
}

/// #742 item 1: the counts fold the Fixes once. The Fixes to do, their severities and the Tasks
/// are all read from the one list of Fixes of the plan, the list the Fix plan and the tickets
/// print, so no second fold can give a Fix another severity or another main rule.
#[test]
fn the_counts_fold_the_fixes_of_the_plan_once() {
    let report = one_task_of_a_waiting_fix_and_a_ready_one();
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(
        &sealed,
        &std::collections::HashMap::new(),
    );
    crate::xlsx_export::reset_fix_folds();
    let view = crate::xlsx_export::counting_view(
        &reviewed,
        None,
        &std::collections::HashMap::new(),
        false,
    );
    assert_eq!(
        crate::xlsx_export::fix_folds(),
        1,
        "one fold of the Fixes serves the counts"
    );
    // The severities counted are the plan's, Fix for Fix.
    let plan = crate::xlsx_export::plan_severity_ranks(&reviewed, None);
    let mut counted = view.fix_severities_to_do.clone();
    counted.sort_unstable();
    let mut printed: Vec<usize> = plan.values().copied().collect();
    printed.sort_unstable();
    assert_eq!(counted, printed);
    assert_eq!(
        view.fix_ids_to_do,
        plan.keys().cloned().collect(),
        "the Fixes to do are the plan's"
    );
}
