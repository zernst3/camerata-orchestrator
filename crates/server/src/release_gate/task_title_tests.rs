//! #1024: a Task has one title on every surface of the package, the title its ticket carries.
//!
//! The group reviewer (the stand-in of `group_review::stand_in_reply`, and a live one too) can
//! label a sub-group "All". A Task of one Fix used to take that label as its title, so the Tasks
//! sheet, the Fix plan's Task column, the PDF and `json/inspection.json` said "All" while the
//! Fix's ticket said what the Fix is. These tests hold every surface to the ticket's title and
//! the release gate to refusing a package where any surface differs from it or reads "All".
//!
//! Synthetic rows only, in acme-* repositories.

use std::collections::BTreeMap;

use serde_json::Value;

use super::consistency::counts_problems;
use super::counts_tests::{edit_json, entries_of, messages, package_for, xlsx_name};
use super::report::Problem;
use super::tasks_tests::{column, edit_ticket, every_rule_report, sheet, tasks_by_kind, tickets};
use super::tests::rewrite_xlsx_part;
use super::*;
use crate::xlsx_export::vocabulary as v;

const INSPECTION: &str = camerata_api_types::package_paths::INSPECTION_JSON;
const TICKETS: &str = camerata_api_types::package_paths::TICKETS_CSV;

/// The rule whose one Fix is a Task of one Fix.
const ONE_FIX_RULE: &str = "SYN-Z-1";

/// Every rule of the Tasks, with the SYN-Z-1 sub-group labelled "All" as the stand-in group
/// reviewer labels it, with its cause. SYN-Z-1 is high, so its Task is a line of the PDF too.
fn report_named_all() -> crate::onboard::ScanReport {
    let mut report = every_rule_report();
    for f in report
        .findings
        .iter_mut()
        .filter(|f| f.rule_id == ONE_FIX_RULE)
    {
        f.severity = "high".to_string();
    }
    let mut report = report.seal().into_inner();
    report.attach_tree();
    let node = report
        .tree
        .as_mut()
        .expect("the tree is attached")
        .nodes
        .iter_mut()
        .find(|n| n.id == format!("sub:{ONE_FIX_RULE}/0"))
        .expect("the SYN-Z-1 sub-group");
    node.label = "All".to_string();
    node.cause = Some("one shared cause".to_string());
    report
}

fn released_named_all() -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    entries_of(package_for(report_named_all()))
}

/// The Task of one Fix drawn for SYN-Z-1, as the inspection file lists it.
fn one_fix_task(entries: &BTreeMap<String, Vec<u8>>) -> Value {
    let rows: Value =
        serde_json::from_slice(&entries[camerata_api_types::package_paths::ALL_FINDINGS_JSON])
            .unwrap();
    let fix = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["rule_id"] == ONE_FIX_RULE)
        .expect("a SYN-Z-1 row")["fix_id"]
        .as_str()
        .unwrap()
        .to_string();
    tasks_by_kind(entries)["one_fix"]
        .iter()
        .find(|t| t["id"] == fix.as_str())
        .expect("the SYN-Z-1 Fix is a Task of one Fix")
        .clone()
}

/// The ticket title of each Task, by Task id.
fn ticket_titles(entries: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, String> {
    tickets(entries)
        .into_iter()
        .map(|t| (t[v::H_TASK_ID].clone(), t["Title"].clone()))
        .collect()
}

/// The title of each Task as one sheet's Task column states it, by Task id: one entry for each
/// row that names a Task.
fn sheet_titles(entries: &BTreeMap<String, Vec<u8>>, name: &str) -> Vec<(String, String)> {
    let grid = sheet(entries, name);
    column(&grid, v::H_TASK_ID)
        .into_iter()
        .zip(column(&grid, v::H_TASK))
        .filter(|(id, _)| !id.is_empty())
        .collect()
}

// ── Every surface names a Task as its ticket does ─────────────────────────────────────────

#[test]
fn a_one_fix_task_is_titled_as_its_ticket_on_every_surface_never_all() {
    let (entries, report) = released_named_all();
    let task = one_fix_task(&entries);
    let id = task["id"].as_str().unwrap().to_string();
    let ticket = ticket_titles(&entries)[&id].clone();
    assert!(
        ticket.ends_with(": one shared cause"),
        "anti-vacuity: the ticket names the Fix by its rule and cause: {ticket}"
    );
    // json/inspection.json
    assert_eq!(task["title"], ticket.as_str(), "{INSPECTION}");
    // The Tasks sheet and the Fix plan's Task column.
    for name in [v::TASKS, v::FIX_PLAN] {
        let rows: Vec<String> = sheet_titles(&entries, name)
            .into_iter()
            .filter(|(at, _)| *at == id)
            .map(|(_, title)| title)
            .collect();
        assert!(
            !rows.is_empty(),
            "anti-vacuity: the {name} sheet names the Task"
        );
        for title in rows {
            assert_eq!(title, ticket, "the {name} sheet");
        }
    }
    // The PDF's line for the Task.
    let line = report
        .tasks
        .groups
        .iter()
        .flat_map(|g| &g.lines)
        .find(|l| l.task_id == id)
        .expect("the high Task of one Fix is a line of the PDF");
    assert_eq!(line.title, ticket, "the PDF");
}

#[test]
fn every_task_of_every_kind_is_titled_as_its_ticket_on_every_surface() {
    let (entries, report) = released_named_all();
    let tickets = ticket_titles(&entries);
    assert_eq!(tickets.len(), report.counts.tasks.total);
    let mut stated: Vec<(String, String, String)> = Vec::new();
    for t in super::tasks_tests::inspection(&entries)["tasks"]
        .as_array()
        .unwrap()
    {
        stated.push((
            INSPECTION.to_string(),
            t["id"].as_str().unwrap().to_string(),
            t["title"].as_str().unwrap().to_string(),
        ));
    }
    for name in [v::TASKS, v::FIX_PLAN] {
        for (id, title) in sheet_titles(&entries, name) {
            stated.push((name.to_string(), id, title));
        }
    }
    for line in report.tasks.groups.iter().flat_map(|g| &g.lines) {
        stated.push(("PDF".to_string(), line.task_id.clone(), line.title.clone()));
    }
    for (surface, id, title) in &stated {
        assert_eq!(Some(title), tickets.get(id), "{surface}, Task {id}");
        assert!(!title.trim().eq_ignore_ascii_case("all"), "{surface}, {id}");
    }
    let kinds = tasks_by_kind(&entries);
    assert_eq!(
        kinds.len(),
        4,
        "anti-vacuity: a Task of every kind: {kinds:?}"
    );
}

// ── The release gate ─────────────────────────────────────────────────────────────────────

fn is_title_problem(p: &Problem, id: &str) -> bool {
    p.location.contains(id) && p.message.contains("title")
}

#[test]
fn the_gate_clears_a_package_whose_task_titles_are_their_tickets() {
    let (entries, report) = released_named_all();
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn the_gate_refuses_an_inspection_task_title_that_is_not_its_tickets() {
    let (mut entries, report) = released_named_all();
    let id = one_fix_task(&entries)["id"].as_str().unwrap().to_string();
    edit_json(&mut entries, INSPECTION, |doc| {
        let tasks = doc["tasks"].as_array_mut().unwrap();
        let task = tasks.iter_mut().find(|t| t["id"] == id.as_str()).unwrap();
        task["title"] = Value::String("Some other title".to_string());
    });
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == INSPECTION && is_title_problem(p, &id)),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_ticket_title_that_is_not_the_tasks() {
    let (mut entries, report) = released_named_all();
    let id = one_fix_task(&entries)["id"].as_str().unwrap().to_string();
    edit_ticket(
        &mut entries,
        |h, r| r[h.iter().position(|x| x == v::H_TASK_ID).unwrap()] == *id,
        "Title",
        |_| "A title no other surface states".to_string(),
    );
    let problems = counts_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| is_title_problem(p, &id)),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_sheet_task_title_that_is_not_its_tickets() {
    let (entries, report) = released_named_all();
    let id = one_fix_task(&entries)["id"].as_str().unwrap().to_string();
    let ticket = ticket_titles(&entries)[&id].clone();
    let name = xlsx_name();
    let mut forged = entries.clone();
    forged.insert(
        name.clone(),
        rewrite_xlsx_part(&entries[&name], "xl/sharedStrings.xml", |xml| {
            let cell = format!("<t>{ticket}</t>");
            assert!(xml.contains(&cell), "anti-vacuity: {ticket}");
            xml.replace(&cell, "<t>Some other title</t>")
        }),
    );
    let problems = counts_problems(&forged, &report);
    for sheet in [v::TASKS, v::FIX_PLAN] {
        assert!(
            problems.iter().any(|p| p.file == name
                && p.location.contains(&format!("sheet \"{sheet}\""))
                && is_title_problem(p, &id)),
            "{sheet}: {}",
            messages(&problems)
        );
    }
}

#[test]
fn the_gate_refuses_a_pdf_task_line_title_that_is_not_its_tickets() {
    let (entries, mut report) = released_named_all();
    let id = one_fix_task(&entries)["id"].as_str().unwrap().to_string();
    let line = report
        .tasks
        .groups
        .iter_mut()
        .flat_map(|g| g.lines.iter_mut())
        .find(|l| l.task_id == id)
        .expect("anti-vacuity: the Task is a line of the PDF");
    line.title = "Some other title".to_string();
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == "PDF data" && is_title_problem(p, &id)),
        "{}",
        messages(&problems)
    );
}

/// The released package with the SYN-Z-1 Task retitled `title` on every surface: the ticket's
/// cell is `ticket_cell` (the file neutralizes a formula leader), every other surface `title`.
/// Returns the Task id and the workbook's name.
fn retitled_everywhere(
    entries: &mut BTreeMap<String, Vec<u8>>,
    report: &mut AuditReportJson,
    ticket_cell: &str,
    title: &str,
) -> (String, String) {
    let id = one_fix_task(entries)["id"].as_str().unwrap().to_string();
    let ticket = ticket_titles(entries)[&id].clone();
    edit_ticket(
        entries,
        |h, r| r[h.iter().position(|x| x == v::H_TASK_ID).unwrap()] == *id,
        "Title",
        |_| ticket_cell.to_string(),
    );
    edit_json(entries, INSPECTION, |doc| {
        let tasks = doc["tasks"].as_array_mut().unwrap();
        let task = tasks.iter_mut().find(|t| t["id"] == id.as_str()).unwrap();
        task["title"] = Value::String(title.to_string());
    });
    let name = xlsx_name();
    let xlsx = rewrite_xlsx_part(&entries[&name], "xl/sharedStrings.xml", |xml| {
        let cell = format!("<t>{ticket}</t>");
        assert!(xml.contains(&cell), "anti-vacuity: {ticket}");
        xml.replace(&cell, &format!("<t>{title}</t>"))
    });
    entries.insert(name.clone(), xlsx);
    let mut lines = 0;
    for line in report
        .tasks
        .groups
        .iter_mut()
        .flat_map(|g| g.lines.iter_mut())
        .filter(|l| l.task_id == id)
    {
        line.title = title.to_string();
        lines += 1;
    }
    assert_eq!(lines, 1, "anti-vacuity: the Task is a line of the PDF");
    (id, name)
}

/// The package of the bug, with the ticket brought into line: every surface, the ticket included,
/// reads "All". They agree, and the gate still refuses it, because "All" names nothing.
#[test]
fn the_gate_refuses_a_task_titled_all_even_when_every_surface_agrees() {
    let (mut entries, mut report) = released_named_all();
    let (id, name) = retitled_everywhere(&mut entries, &mut report, "All", "All");
    let problems = counts_problems(&entries, &report);
    let all: Vec<&Problem> = problems
        .iter()
        .filter(|p| is_title_problem(p, &id) && p.message.contains("\"All\""))
        .collect();
    for file in [TICKETS, INSPECTION, name.as_str(), "PDF data"] {
        assert!(
            all.iter().any(|p| p.file == file),
            "{file}: {}",
            messages(&problems)
        );
    }
}

/// A title that begins with a formula leader is neutralized in the tickets file only (`csv_cell`),
/// so the ticket's cell is the title with an apostrophe before it. That is the same title, and the
/// gate clears it.
#[test]
fn a_title_the_tickets_file_neutralizes_is_still_the_same_title() {
    let (mut entries, mut report) = released_named_all();
    let title = "=Syn z: one shared cause";
    let cell = crate::csv_cell::neutralize(title).into_owned();
    assert_ne!(cell, title, "anti-vacuity: the tickets file neutralizes it");
    let (id, _) = retitled_everywhere(&mut entries, &mut report, &cell, title);
    let problems: Vec<Problem> = counts_problems(&entries, &report)
        .into_iter()
        .filter(|p| is_title_problem(p, &id))
        .collect();
    assert!(problems.is_empty(), "{}", messages(&problems));
}

/// A workbook whose Task column cannot be found cannot have its titles checked: it is refused,
/// never passed.
#[test]
fn the_gate_refuses_a_workbook_whose_task_titles_cannot_be_read() {
    let (entries, report) = released_named_all();
    let name = xlsx_name();
    let mut headless = entries.clone();
    headless.insert(
        name.clone(),
        rewrite_xlsx_part(&entries[&name], "xl/sharedStrings.xml", |xml| {
            let header = format!("<t>{}</t>", v::H_TASK);
            assert!(xml.contains(&header), "anti-vacuity");
            xml.replace(&header, "<t>Job</t>")
        }),
    );
    let problems = counts_problems(&headless, &report);
    for sheet in [v::TASKS, v::FIX_PLAN] {
        assert!(
            problems.iter().any(|p| p.file == name
                && p.location == format!("sheet \"{sheet}\"")
                && p.message.contains("title")),
            "{sheet}: {}",
            messages(&problems)
        );
    }
}
