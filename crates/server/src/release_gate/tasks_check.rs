//! The gate's check of the Tasks (#690): the top level of the package and the Fixes beneath it
//! are one list on every surface, and every Fix to do is in exactly one Task.
//!
//! [`counts_problems_with`](super::counts_check::counts_problems_with) calls it after the recount.
//! Like the recount, it reads the archive's own files with its own small tally and never calls the
//! code that drew the Tasks (`xlsx_export::tasks`): a check that calls the code it checks proves
//! nothing.
//!
//! Checks:
//!
//! 1. `csv/tickets.csv` has one ticket for each Task of the counts, and its tickets are the
//!    `tasks` list of `json/inspection.json`, id for id and Fix for Fix.
//! 2. Every Fix to do (a row of the Fix plan sheet) is on exactly one ticket, and no ticket names a
//!    Fix that is not to do. So the Fix count is unchanged by the Tasks.
//! 3. The Tasks sheet has the same rows as the tickets, and the Fix plan's Task id column names,
//!    for each Fix, the ticket that lists it.
//! 4. A Task is what its kind says, from the rows: a Task of dependency upgrades holds every
//!    upgrade Fix of one repository and nothing else, a Task of one rule holds several Fixes that
//!    all have rows of that rule, a Task of tool-fixable lint holds only rows that one tool found
//!    in one repository, and a Task of one Fix has that Fix's id.
//! 5. A Task is as severe as its worst Fix, from the rows: the Severity of its row on the Tasks
//!    sheet, the Priority of its ticket and the severity of its line in the PDF all say so.
//! 6. The PDF's Tasks section: its sentence is the one rebuilt from the counts, it lists the
//!    critical and high Tasks (each a ticket, at the severity and the order its Fixes give) and
//!    its roll-up counts the medium and low Tasks, all of them.
//! 7. The lead lines of each ticket (#742): a ticket opens with one "Needs a decision" line for
//!    each of its Fixes that waits for a decision (the gate's own reading of the Fix's places)
//!    and has none for a Fix that does not. A ticket of several Fixes names the Fix in each.
//! 8. A Task has one title on every surface, its ticket's (#1024): the `tasks` list of
//!    `json/inspection.json`, the Tasks sheet, the Fix plan's Task column and the PDF's line all
//!    state the title of the ticket with the same Task id, and no title reads "All" or nothing.

use camerata_api_types::package_paths::{
    ALL_FINDINGS_JSON, DEPENDENCIES_JSON, INSPECTION_JSON, TICKETS_CSV,
};
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::counts_check::{
    array_of, column_of, expected_fix_ranks, is_suppressed_row, problem, text, word_rank,
    ORDER_WORDS,
};
use super::report::Problem;
use crate::report_export::{AuditReportJson, ReportCounts, PDF_MAX_TASK_LINES};
use crate::xlsx_export::vocabulary as v;

type Entries = BTreeMap<String, Vec<u8>>;

const TASKS: &str = "tasks";

/// One Task as a surface states it: its id and the Fix ids it covers, in order.
type Listed = Vec<(String, Vec<String>)>;

fn ids_of(cell: &str) -> Vec<String> {
    cell.lines()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect()
}

/// The tickets' Fix ids in the form the Tasks sheet's cell holds them, which is cut when long.
fn as_the_sheet_prints(tickets: &Listed) -> Listed {
    tickets
        .iter()
        .map(|(id, fixes)| {
            let cell = crate::xlsx_export::listed_cell(fixes, "\n", "Fix ids");
            (id.clone(), ids_of(&cell))
        })
        .collect()
}

/// The severity names by rank, and the Priority a ticket prints for each.
const SEVERITIES: [&str; 4] = ["critical", "high", "medium", "low"];
const PRIORITIES: [&str; 4] = ["Highest", "High", "Medium", "Low"];

/// The header of the tickets' title column.
const TICKET_TITLE: &str = "Title";

/// The Priority of each ticket, in the file's order.
fn ticket_priorities(bytes: &[u8]) -> Result<Vec<String>, String> {
    ticket_column(bytes, "Priority")
}

/// The cells of the tickets' column `name`, in the file's order.
fn ticket_column(bytes: &[u8], name: &str) -> Result<Vec<String>, String> {
    let mut reader = csv::ReaderBuilder::new().from_reader(bytes);
    let headers = reader.headers().map_err(|e| e.to_string())?.clone();
    let col = headers
        .iter()
        .position(|h| h == name)
        .ok_or_else(|| format!("the tickets file has no {name:?} column"))?;
    reader
        .records()
        .map(|r| {
            r.map(|r| r.get(col).unwrap_or("").to_string())
                .map_err(|e| e.to_string())
        })
        .collect()
}

/// The tickets: the Task id and the Fix ids of each row.
fn tickets_of(bytes: &[u8]) -> Result<Listed, String> {
    let mut reader = csv::ReaderBuilder::new().from_reader(bytes);
    let headers = reader.headers().map_err(|e| e.to_string())?.clone();
    let col = |name: &str| {
        headers
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| format!("the tickets file has no {name:?} column"))
    };
    let (task, fixes) = (col(v::H_TASK_ID)?, col(v::H_FIX_IDS)?);
    let mut out = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|e| e.to_string())?;
        out.push((
            record.get(task).unwrap_or("").to_string(),
            ids_of(record.get(fixes).unwrap_or("")),
        ));
    }
    Ok(out)
}

/// The Description of each ticket, in the file's order.
fn ticket_descriptions(bytes: &[u8]) -> Result<Vec<String>, String> {
    let mut reader = csv::ReaderBuilder::new().from_reader(bytes);
    let headers = reader.headers().map_err(|e| e.to_string())?.clone();
    let col = headers
        .iter()
        .position(|h| h == "Description")
        .ok_or_else(|| "the tickets file has no \"Description\" column".to_string())?;
    reader
        .records()
        .map(|r| {
            r.map(|r| r.get(col).unwrap_or("").to_string())
                .map_err(|e| e.to_string())
        })
        .collect()
}

/// Check 7 for one ticket: its lead lines are exactly those of its Fixes that wait for a decision
/// (rank 3 in `ranks`, the gate's own reading of their places), at the top of its Description.
fn lead_line_problems(
    id: &str,
    fixes: &[String],
    description: &str,
    ranks: &BTreeMap<String, usize>,
) -> Vec<Problem> {
    let lead = v::NEEDS_A_DECISION_LEAD;
    let words = lead.trim();
    let at = format!("ticket {id}");
    let mut out = Vec::new();
    let waiting: Vec<&String> = fixes.iter().filter(|f| ranks.get(*f) == Some(&3)).collect();
    let paragraphs: Vec<&str> = description.split("\n\n").collect();
    let leads: Vec<&str> = paragraphs
        .iter()
        .take_while(|p| p.starts_with(lead))
        .copied()
        .collect();
    if paragraphs
        .iter()
        .skip(leads.len())
        .any(|p| p.contains(words))
    {
        out.push(problem(
            TICKETS_CSV,
            &at,
            format!("a line \"{words}\" is below the top of the ticket, where its lead lines are"),
        ));
    }
    if let [fix] = fixes {
        let want = usize::from(!waiting.is_empty());
        if leads.len() != want {
            let state = if want == 1 {
                "waits for a decision"
            } else {
                "does not wait for a decision"
            };
            out.push(problem(
                TICKETS_CSV,
                &at,
                format!(
                    "the ticket opens with {} lead lines \"{words}\" and its Fix {fix} {state}",
                    leads.len()
                ),
            ));
        }
        return out;
    }
    // A ticket of several Fixes names the Fix in each lead line.
    let named = |line: &str, fix: &str| line.contains(&format!("({fix}): "));
    for fix in &waiting {
        let n = leads.iter().filter(|l| named(l, fix)).count();
        if n != 1 {
            out.push(problem(
                TICKETS_CSV,
                &at,
                format!(
                    "the Fix {fix} waits for a decision and {n} lead lines \"{words}\" name it; it needs one"
                ),
            ));
        }
    }
    for line in &leads {
        let of_ticket: Vec<&String> = fixes.iter().filter(|f| named(line, f)).collect();
        match of_ticket.as_slice() {
            [fix] if waiting.contains(fix) => {}
            [fix] => out.push(problem(
                TICKETS_CSV,
                &at,
                format!("a lead line \"{words}\" names the Fix {fix}, which does not wait for a decision"),
            )),
            _ => out.push(problem(
                TICKETS_CSV,
                &at,
                format!("a lead line \"{words}\" names no one Fix of the ticket"),
            )),
        }
    }
    out
}

/// The rows of a sheet as `(first column's cell, second column's cell)`, for the rows whose first
/// column is filled.
fn two_columns(
    xlsx: &[u8],
    sheet: &str,
    a: &str,
    b: &str,
) -> Result<Vec<(String, String)>, String> {
    let grid = super::archive::xlsx_sheet_grid(xlsx, sheet)?;
    let col = |name: &str| {
        column_of(&grid, name).ok_or_else(|| format!("the {sheet} sheet has no {name:?} column"))
    };
    let (a, b) = (col(a)?, col(b)?);
    Ok(grid
        .iter()
        .skip(1)
        .filter(|row| row.get(a).is_some_and(|c| !c.is_empty()))
        .map(|row| (row[a].clone(), row.get(b).cloned().unwrap_or_default()))
        .collect())
}

pub(super) fn problems(
    entries: &Entries,
    report: &AuditReportJson,
    want: &ReportCounts,
) -> Vec<Problem> {
    let mut out = Vec::new();

    // 1. The tickets are the Tasks of the counts and of the inspection file.
    let Some(csv) = entries.get(TICKETS_CSV) else {
        return vec![problem(
            TICKETS_CSV,
            "rows",
            "the tickets file is missing, so its rows cannot be counted",
        )];
    };
    let tickets = match tickets_of(csv) {
        Ok(t) => t,
        Err(e) => return vec![problem(TICKETS_CSV, "rows", e)],
    };
    if tickets.len() != want.tasks.total {
        out.push(problem(
            TICKETS_CSV,
            "rows",
            format!(
                "the file lists {} tickets and the counts give {} {}",
                tickets.len(),
                want.tasks.total,
                v::TASKS
            ),
        ));
    }
    let inspection: Value = entries
        .get(INSPECTION_JSON)
        .and_then(|b| serde_json::from_slice(b).ok())
        .unwrap_or(Value::Null);
    let listed = inspection
        .get(TASKS)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let from_json: Listed = listed
        .iter()
        .map(|t| {
            (
                text(t, "id"),
                t.get("fix_ids")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect(),
            )
        })
        .collect();
    if from_json != tickets {
        out.push(problem(
            TICKETS_CSV,
            TASKS,
            format!(
                "the tickets and the tasks list of {INSPECTION_JSON} are not the same {} with the same Fixes",
                v::TASKS
            ),
        ));
    }
    let mut seen_tasks = BTreeSet::new();
    for (id, fixes) in &tickets {
        if id.is_empty() || !seen_tasks.insert(id.as_str()) {
            out.push(problem(
                TICKETS_CSV,
                TASKS,
                format!(
                    "a ticket has no {} or one another ticket has: {id:?}",
                    v::H_TASK_ID
                ),
            ));
        }
        if fixes.is_empty() {
            out.push(problem(
                TICKETS_CSV,
                &format!("ticket {id}"),
                "the ticket names no Fix",
            ));
        }
    }

    // 8. One title for each Task, its ticket's. Read before the rows, so a package whose rows the
    // recount refuses still has its titles checked.
    out.extend(title_problems(entries, report, csv, &listed));

    // 2. Every Fix to do is on exactly one ticket. The Fixes to do are the gate's own reading of
    // the rows: a problem row not accepted, or an advisory not suppressed.
    let (Ok(live), Ok(deps)) = (
        array_of(entries, ALL_FINDINGS_JSON),
        array_of(entries, DEPENDENCIES_JSON),
    ) else {
        // The recount has already refused a package it cannot read.
        return out;
    };
    let is_to_do = |r: &&Value| {
        crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS.contains(&text(r, "kind").as_str())
            && !matches!(
                text(r, "disposition_kind").as_str(),
                "Ignored" | "BaselineAccepted" | "WaivedInline"
            )
    };
    let to_do_rows: Vec<&Value> = live.iter().filter(is_to_do).collect();
    let to_do_deps: Vec<&Value> = deps.iter().filter(|d| !is_suppressed_row(d)).collect();
    let to_do: BTreeSet<String> = to_do_rows
        .iter()
        .chain(to_do_deps.iter())
        .map(|r| text(r, "fix_id"))
        .filter(|id| !id.is_empty())
        .collect();
    let mut ticket_of_fix: BTreeMap<&str, &str> = BTreeMap::new();
    for (task, fixes) in &tickets {
        for fix in fixes {
            if let Some(other) = ticket_of_fix.insert(fix.as_str(), task.as_str()) {
                out.push(problem(
                    TICKETS_CSV,
                    &format!("Fix {fix}"),
                    format!(
                        "the Fix is on two tickets ({other} and {task}): every Fix is in exactly one {}",
                        v::TASK
                    ),
                ));
            }
            if !to_do.contains(fix) {
                out.push(problem(
                    TICKETS_CSV,
                    &format!("ticket {task}"),
                    format!("the ticket names the Fix {fix}, which has nothing left to do in the package"),
                ));
            }
        }
    }
    for fix in &to_do {
        if !ticket_of_fix.contains_key(fix.as_str()) {
            out.push(problem(
                TICKETS_CSV,
                &format!("Fix {fix}"),
                format!(
                    "the Fix is to do and is on no ticket: every Fix is in exactly one {}",
                    v::TASK
                ),
            ));
        }
    }

    // 3. The workbook: the Tasks sheet is the tickets, and each Fix plan row names its ticket.
    if let Some(stem) = super::consistency::package_stem(entries) {
        let xlsx_name = camerata_api_types::package_paths::workbook_name(&stem);
        if let Some(xlsx) = entries.get(&xlsx_name) {
            match two_columns(xlsx, v::TASKS, v::H_TASK_ID, v::H_FIX_IDS) {
                Ok(rows) => {
                    let sheet: Listed = rows
                        .into_iter()
                        .map(|(id, fixes)| (id, ids_of(&fixes)))
                        .collect();
                    if sheet != as_the_sheet_prints(&tickets) {
                        out.push(problem(
                            &xlsx_name,
                            &format!("sheet \"{}\"", v::TASKS),
                            "the rows of the sheet and the tickets are not the same list with the same Fixes",
                        ));
                    }
                }
                Err(e) => out.push(problem(
                    &xlsx_name,
                    &format!("sheet \"{}\"", v::TASKS),
                    format!("the sheet cannot be read to check it against the tickets: {e}"),
                )),
            }
            match two_columns(xlsx, v::FIX_PLAN, v::H_FIX_ID, v::H_TASK_ID) {
                Ok(rows) => {
                    for (fix, task) in rows {
                        if ticket_of_fix.get(fix.as_str()).copied() != Some(task.as_str()) {
                            out.push(problem(
                                &xlsx_name,
                                &format!("sheet \"{}\", fix {fix}", v::FIX_PLAN),
                                format!(
                                    "the row names the {} {task:?} and the tickets put the Fix on {:?}",
                                    v::TASK,
                                    ticket_of_fix.get(fix.as_str()).copied().unwrap_or_default()
                                ),
                            ));
                        }
                    }
                }
                Err(e) => out.push(problem(
                    &xlsx_name,
                    &format!("sheet \"{}\"", v::FIX_PLAN),
                    format!(
                        "the sheet cannot be read to check each Fix's {}: {e}",
                        v::TASK
                    ),
                )),
            }
        }
    }

    // 5. A Task is as severe as its worst Fix. The rank of a Fix is the gate's own reading of its
    // rows still to change (0 critical to 3 low); a Task's is the worst among its Fixes.
    let mut rank_of_fix: BTreeMap<String, usize> = BTreeMap::new();
    for r in to_do_rows.iter().chain(to_do_deps.iter()) {
        let rank = SEVERITIES
            .iter()
            .position(|s| *s == text(r, "severity").to_ascii_lowercase())
            .unwrap_or(3);
        let slot = rank_of_fix.entry(text(r, "fix_id")).or_insert(rank);
        *slot = (*slot).min(rank);
    }
    let rank_of_task: BTreeMap<&str, usize> = tickets
        .iter()
        .map(|(id, fixes)| {
            (
                id.as_str(),
                fixes
                    .iter()
                    .map(|f| rank_of_fix.get(f).copied().unwrap_or(3))
                    .min()
                    .unwrap_or(3),
            )
        })
        .collect();
    match ticket_priorities(csv) {
        Ok(priorities) => {
            for ((id, _), said) in tickets.iter().zip(&priorities) {
                let expected = PRIORITIES[rank_of_task[id.as_str()]];
                if said != expected {
                    out.push(problem(
                        TICKETS_CSV,
                        &format!("ticket {id}"),
                        format!(
                            "the ticket's Priority is {said:?} and its Fixes give {expected:?}"
                        ),
                    ));
                }
            }
        }
        Err(e) => out.push(problem(TICKETS_CSV, "rows", e)),
    }
    if let Some(stem) = super::consistency::package_stem(entries) {
        let xlsx_name = camerata_api_types::package_paths::workbook_name(&stem);
        // A workbook that cannot be read, or has no Severity column on the Tasks sheet, cannot be
        // checked, so it is refused and never passed.
        match entries
            .get(&xlsx_name)
            .map(|xlsx| two_columns(xlsx, v::TASKS, v::H_TASK_ID, v::H_SEVERITY))
        {
            Some(Ok(rows)) => {
                for (id, said) in rows {
                    let expected = rank_of_task.get(id.as_str()).map(|r| SEVERITIES[*r]);
                    if Some(said.to_ascii_lowercase().as_str()) != expected {
                        out.push(problem(
                            &xlsx_name,
                            &format!("sheet \"{}\", {id}", v::TASKS),
                            format!(
                                "the row's {} is {said:?} and its Fixes give {:?}",
                                v::H_SEVERITY,
                                expected.unwrap_or_default()
                            ),
                        ));
                    }
                }
            }
            Some(Err(e)) => out.push(problem(&xlsx_name, &format!("sheet \"{}\"", v::TASKS), e)),
            None => {}
        }
    }

    // 4. A Task is what its kind says, from the rows.
    let dependency_fixes: BTreeMap<String, String> = to_do_deps
        .iter()
        .map(|d| (text(d, "fix_id"), text(d, "repo")))
        .filter(|(id, _)| !id.is_empty())
        .collect();
    let mut rows_of_fix: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for r in &to_do_rows {
        rows_of_fix.entry(text(r, "fix_id")).or_default().push(r);
    }
    let mut dependency_task_of_repo: BTreeMap<String, String> = BTreeMap::new();
    for t in &listed {
        let (id, kind) = (text(t, "id"), text(t, "kind"));
        let fixes: Vec<String> = t
            .get("fix_ids")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        let mut refuse = |message: String| {
            out.push(problem(INSPECTION_JSON, &format!("tasks, {id}"), message));
        };
        match kind.as_str() {
            "dependency_upgrades" => {
                let repos: BTreeSet<&str> = fixes
                    .iter()
                    .filter_map(|f| dependency_fixes.get(f).map(String::as_str))
                    .collect();
                if fixes.iter().any(|f| !dependency_fixes.contains_key(f)) || repos.len() != 1 {
                    refuse(format!(
                        "a {} of dependency upgrades must hold only upgrade Fixes, all in one repository",
                        v::TASK
                    ));
                }
                for repo in repos {
                    if dependency_task_of_repo
                        .insert(repo.to_string(), id.clone())
                        .is_some()
                    {
                        refuse(format!(
                            "the repository {repo} has two {} of dependency upgrades",
                            v::TASKS
                        ));
                    }
                }
            }
            "same_rule" => {
                // The rule a Fix counts under, so a row fitted to a library rule has that rule (#696).
                let counted_rule = |r: &Value| match text(r, "fitted_rule_id") {
                    fitted if !fitted.is_empty() => fitted,
                    _ => text(r, "rule_id"),
                };
                let rule = text(t, "rule_id");
                let all_have_it = fixes.iter().all(|f| {
                    rows_of_fix
                        .get(f)
                        .is_some_and(|rows| rows.iter().any(|r| counted_rule(r) == rule))
                });
                if fixes.len() < 2 || rule.is_empty() || !all_have_it {
                    refuse(format!(
                        "a {} of one rule must hold several Fixes that each have a row of the rule {rule:?}",
                        v::TASK
                    ));
                }
            }
            "tool_fixable_lint" => {
                let tool = text(t, "tool");
                let found_by = format!("Preview: {tool}");
                let mut repos = BTreeSet::new();
                let mut all_by_tool = !tool.is_empty();
                for f in &fixes {
                    match rows_of_fix.get(f) {
                        Some(rows) => {
                            for r in rows {
                                repos.insert(text(r, "repo"));
                                all_by_tool &= text(r, "provenance") == found_by;
                            }
                        }
                        None => all_by_tool = false,
                    }
                }
                if !all_by_tool || repos.len() != 1 {
                    refuse(format!(
                        "a {} of tool-fixable lint must hold only rows that {tool:?} found, in one repository",
                        v::TASK
                    ));
                }
            }
            "one_fix" => {
                if fixes.len() != 1 || fixes[0] != id {
                    refuse(format!(
                        "a {} of one Fix must name that Fix alone and have its id",
                        v::TASK
                    ));
                }
            }
            other => refuse(format!("the kind {other:?} is no kind of {}", v::TASK)),
        }
    }
    // Rule 1 leaves no upgrade Fix outside the Task of its repository.
    for (fix, repo) in &dependency_fixes {
        let home = dependency_task_of_repo.get(repo).map(String::as_str);
        if home.is_none() || ticket_of_fix.get(fix.as_str()).copied() != home {
            out.push(problem(
                INSPECTION_JSON,
                &format!("tasks, Fix {fix}"),
                format!(
                    "the upgrade Fix is not in the {} of dependency upgrades of {repo}",
                    v::TASK
                ),
            ));
        }
    }

    // 6. The PDF's Tasks section.
    let section = &report.tasks;
    let expected_cover = if want.tasks.total == 0 {
        String::new()
    } else {
        v::tasks_cover_fixes(want.tasks.total, want.fixes.to_do)
    };
    if section.cover_line != expected_cover {
        out.push(problem(
            "PDF data",
            "tasks.cover_line",
            format!(
                "the PDF data reads {:?} and the counts give {expected_cover:?}",
                section.cover_line
            ),
        ));
    }
    let lines: Vec<_> = section.groups.iter().flat_map(|g| &g.lines).collect();
    let by = &want.tasks.by_severity;
    let listed_want = (by.critical + by.high).min(PDF_MAX_TASK_LINES);
    if lines.len() != listed_want || section.shown != lines.len() {
        out.push(problem(
            "PDF data",
            "tasks.groups",
            format!(
                "the section lists {} {} (it says {}) and the counts give {listed_want} critical or high to list",
                lines.len(),
                v::TASKS,
                section.shown
            ),
        ));
    }
    // The cap cuts by severity first: every critical Task is listed before a high one, and the
    // line that says how many are on the sheet only gives the rest.
    let listed_critical = lines
        .iter()
        .filter(|l| l.severity.eq_ignore_ascii_case("critical"))
        .count();
    if listed_critical != by.critical.min(PDF_MAX_TASK_LINES) {
        out.push(problem(
            "PDF data",
            "tasks.groups",
            format!(
                "the section lists {listed_critical} critical {} and the counts give {} (the most serious are cut last)",
                v::TASKS,
                by.critical.min(PDF_MAX_TASK_LINES)
            ),
        ));
    }
    // Each line is a ticket, at the severity and the order its Fixes give.
    let ranks = expected_fix_ranks(&live, &deps);
    let fixes_of_ticket: BTreeMap<&str, &Vec<String>> =
        tickets.iter().map(|(id, f)| (id.as_str(), f)).collect();
    for line in &lines {
        let at = format!("tasks, {}", line.task_id);
        let Some(fixes) = fixes_of_ticket.get(line.task_id.as_str()) else {
            out.push(problem(
                "PDF data",
                &at,
                format!("the line names a {} that is no ticket", v::TASK),
            ));
            continue;
        };
        // The line states the severity the Task's Fixes give, and only a critical or high Task
        // has a line.
        let expected = rank_of_task
            .get(line.task_id.as_str())
            .map(|r| SEVERITIES[*r])
            .unwrap_or_default();
        if line.severity.to_ascii_lowercase() != expected
            || !matches!(expected, "critical" | "high")
        {
            out.push(problem(
                "PDF data",
                &at,
                format!(
                    "the line is {:?} and its Fixes give {expected:?}; only critical and high are listed",
                    line.severity
                ),
            ));
        }
        if line.fixes != fixes.len() {
            out.push(problem(
                "PDF data",
                &at,
                format!(
                    "the line says {} Fixes and its ticket lists {}",
                    line.fixes,
                    fixes.len()
                ),
            ));
        }
        // The earliest order of its Fixes, except that a Task holding a Fix that needs a decision
        // reads as needing one (rank 3), never as First.
        let fix_ranks: Vec<usize> = fixes.iter().filter_map(|f| ranks.get(f)).copied().collect();
        let rank = if fix_ranks.contains(&3) {
            Some(3)
        } else {
            fix_ranks.iter().min().copied()
        };
        if rank.is_none() || word_rank(&line.fix_order) != rank {
            out.push(problem(
                "PDF data",
                &at,
                format!(
                    "the line says {:?} and the places of its Fixes give {:?}",
                    line.fix_order,
                    rank.map(|r| ORDER_WORDS[r]).unwrap_or_default()
                ),
            ));
        }
    }
    // The roll-up counts every medium and low Task, once.
    let (mut medium, mut low, mut by_repo) = (0, 0, 0);
    for repo in &section.rollup {
        by_repo += repo.tasks;
        let own: usize = repo.areas.iter().map(|a| a.medium + a.low).sum();
        if own != repo.tasks {
            out.push(problem(
                "PDF data",
                &format!("tasks.rollup, {}", repo.repo),
                format!(
                    "the areas add up to {own} and the repo states {}",
                    repo.tasks
                ),
            ));
        }
        for area in &repo.areas {
            medium += area.medium;
            low += area.low;
            let expected = v::rollup_area_line(&area.area, area.medium, area.low);
            if area.line != expected {
                out.push(problem(
                    "PDF data",
                    &format!("tasks.rollup, {}", repo.repo),
                    format!(
                        "the line reads {:?} and its counts give {expected:?}",
                        area.line
                    ),
                ));
            }
        }
    }
    if (medium, low) != (by.medium, by.low)
        || section.rolled_up != by.medium + by.low
        || by_repo != section.rolled_up
    {
        out.push(problem(
            "PDF data",
            "tasks.rollup",
            format!(
                "the roll-up counts {medium} medium and {low} low (it says {} in all) and the counts give {} medium and {} low",
                section.rolled_up, by.medium, by.low
            ),
        ));
    }
    let expected_intro = if section.rolled_up == 0 {
        String::new()
    } else {
        v::rollup_intro(section.rolled_up, lines.len())
    };
    if section.rollup_intro != expected_intro {
        out.push(problem(
            "PDF data",
            "tasks.rollup_intro",
            format!(
                "the PDF data reads {:?} and the counts give {expected_intro:?}",
                section.rollup_intro
            ),
        ));
    }

    // 7. The lead lines of each ticket.
    match ticket_descriptions(csv) {
        Ok(descriptions) => {
            for ((id, fixes), description) in tickets.iter().zip(&descriptions) {
                out.extend(lead_line_problems(id, fixes, description, &ranks));
            }
        }
        Err(e) => out.push(problem(TICKETS_CSV, "rows", e)),
    }
    out
}

/// The titles a Task can never carry: they name nothing a developer can act on. A group reviewer
/// can label a sub-group that holds every place "All" (#1024), and a Task of one Fix once took
/// that label as its title.
const NAMES_NOTHING: [&str; 1] = ["All"];

/// Whether `title` names nothing: empty, or one of [`NAMES_NOTHING`] in any case.
fn names_nothing(title: &str) -> bool {
    let title = title.trim();
    title.is_empty() || NAMES_NOTHING.iter().any(|n| title.eq_ignore_ascii_case(n))
}

/// One title a surface states: the file, where in it, the Task id and the title.
struct Stated {
    file: String,
    at: String,
    id: String,
    title: String,
}

/// Check 8: a Task has one title on every surface, the one its ticket carries, and that title names
/// what the Task fixes (#1024). `json/inspection.json`, the Tasks sheet, the Fix plan's Task
/// column and the PDF's line each state the title of the ticket with the same Task id (the
/// ticket's cell is the title with a formula leader neutralized, `csv_cell`). A title that reads
/// "All", or nothing, is refused wherever it appears, even where every surface agrees. A sheet
/// whose titles cannot be read cannot be checked, so it is refused, never passed.
fn title_problems(
    entries: &Entries,
    report: &AuditReportJson,
    csv: &[u8],
    listed: &[Value],
) -> Vec<Problem> {
    let (ids, titles) = match (
        ticket_column(csv, v::H_TASK_ID),
        ticket_column(csv, TICKET_TITLE),
    ) {
        (Ok(ids), Ok(titles)) => (ids, titles),
        (Err(e), _) | (_, Err(e)) => return vec![problem(TICKETS_CSV, "rows", e)],
    };
    let mut out = Vec::new();
    let mut ticket_title: BTreeMap<&str, &str> = BTreeMap::new();
    for (id, title) in ids.iter().zip(&titles) {
        if names_nothing(title) {
            out.push(problem(
                TICKETS_CSV,
                &format!("ticket {id}"),
                format!(
                    "the ticket's title is {title:?}, which names nothing: a {} is titled by what it fixes",
                    v::TASK
                ),
            ));
        }
        ticket_title.insert(id.as_str(), title.as_str());
    }

    let mut stated: Vec<Stated> = listed
        .iter()
        .map(|t| Stated {
            file: INSPECTION_JSON.to_string(),
            at: format!("tasks, {}", text(t, "id")),
            id: text(t, "id"),
            title: text(t, "title"),
        })
        .collect();
    if let Some(stem) = super::consistency::package_stem(entries) {
        let xlsx_name = camerata_api_types::package_paths::workbook_name(&stem);
        if let Some(xlsx) = entries.get(&xlsx_name) {
            for sheet in [v::TASKS, v::FIX_PLAN] {
                match two_columns(xlsx, sheet, v::H_TASK_ID, v::H_TASK) {
                    Ok(rows) => stated.extend(rows.into_iter().map(|(id, title)| Stated {
                        file: xlsx_name.clone(),
                        at: format!("sheet \"{sheet}\", {id}"),
                        id,
                        title,
                    })),
                    Err(e) => out.push(problem(
                        &xlsx_name,
                        &format!("sheet \"{sheet}\""),
                        format!(
                            "the sheet cannot be read to check each {} title against its ticket: {e}",
                            v::TASK
                        ),
                    )),
                }
            }
        }
    }
    stated.extend(
        report
            .tasks
            .groups
            .iter()
            .flat_map(|g| &g.lines)
            .map(|line| Stated {
                file: "PDF data".to_string(),
                at: format!("tasks, {}", line.task_id),
                id: line.task_id.clone(),
                title: line.title.clone(),
            }),
    );

    for s in stated {
        if names_nothing(&s.title) {
            out.push(problem(
                &s.file,
                &s.at,
                format!(
                    "the {} title is {:?}, which names nothing: a {} is titled by what it fixes, as its ticket is",
                    v::TASK,
                    s.title,
                    v::TASK
                ),
            ));
        }
        // A Task with no ticket is refused by checks 1 and 3; here only the title is compared.
        if let Some(ticket) = ticket_title.get(s.id.as_str()) {
            if crate::csv_cell::neutralize(&s.title) != *ticket {
                out.push(problem(
                    &s.file,
                    &s.at,
                    format!(
                        "the {} title reads {:?} and its ticket's title is {ticket:?}: a {} has one title on every surface",
                        v::TASK,
                        s.title,
                        v::TASK
                    ),
                ));
            }
        }
    }
    out
}
