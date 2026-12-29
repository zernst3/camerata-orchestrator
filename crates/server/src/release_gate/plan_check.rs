//! One order and one estimate in the whole package.
//!
//! The Fix plan sheet is the reference: the order of its rows and the hours each row states. Held
//! to it are the three things and the most serious problems of the PDF, the Tasks sheet, the
//! tickets and the `est_hours` of each problem in `json/inspection.json`. The totals of all
//! critical work and of everything marked First are added up again from its rows, and the first
//! paragraph says of critical work what goes first by the Tasks sheet, for the critical rows that are
//! First.
//!
//! The Tasks and the tickets are held to the order of the plan by [`super::tasks_check`].

use std::collections::{BTreeMap, HashMap, HashSet};

use super::counts_check::{problem, text};
use super::report::Problem;
use crate::report_export::estimate::{hours_of_words, WorkEstimate};
use crate::report_export::{counts_prose, AuditReportJson};
use crate::xlsx_export::vocabulary as v;
use camerata_api_types::package_paths::INSPECTION_JSON;

/// One row of the Fix plan.
struct Planned {
    id: String,
    hours: String,
    first: bool,
    critical: bool,
    dependency: bool,
}

type Entries = BTreeMap<String, Vec<u8>>;

/// The cells of the columns `names` of each row of `grid` that has the first of them.
fn columns(grid: &[Vec<String>], names: &[&str]) -> Result<Vec<Vec<String>>, String> {
    let header = grid.first().ok_or("the sheet is empty")?;
    let at = names
        .iter()
        .map(|name| {
            header
                .iter()
                .position(|h| h == name)
                .ok_or_else(|| format!("the sheet has no {name:?} column"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let cell = |row: &Vec<String>, i: usize| row.get(i).cloned().unwrap_or_default();
    Ok(grid
        .iter()
        .skip(1)
        .map(|row| at.iter().map(|i| cell(row, *i)).collect::<Vec<_>>())
        .filter(|row| !row[0].is_empty())
        .collect())
}

pub(super) fn sheet(xlsx: &[u8], name: &str, headers: &[&str]) -> Result<Vec<Vec<String>>, String> {
    columns(&super::archive::sheet_grid(xlsx, name)?, headers)
}

fn plan_of(xlsx: &[u8], upgrades: &HashMap<String, bool>) -> Result<Vec<Planned>, String> {
    let headers = [
        v::H_FIX_ID,
        v::H_ESTIMATED_HOURS,
        v::H_FIX_ORDER,
        v::H_SEVERITY,
    ];
    Ok(sheet(xlsx, v::FIX_PLAN, &headers)?
        .into_iter()
        .map(|row| Planned {
            first: row[2] == v::FIX_ORDER_FIRST,
            critical: row[3].eq_ignore_ascii_case("critical"),
            dependency: upgrades.contains_key(&row[0]),
            id: row[0].clone(),
            hours: row[1].clone(),
        })
        .collect())
}

/// What the estimate of a Task is by the estimates of its Fixes.
fn task_estimate(fix_ids: &[&str], hours_of: &HashMap<&str, &str>) -> Option<String> {
    let hours = fix_ids
        .iter()
        .map(|id| hours_of.get(id).copied())
        .collect::<Option<Vec<&str>>>()?;
    if let [one] = hours.as_slice() {
        return Some(one.to_string());
    }
    let total = crate::report_export::estimate::Total::of(
        hours
            .iter()
            .map(|words| (String::new(), hours_of_words(words))),
    );
    Some(v::task_estimate(&total))
}

/// Every place of the package where the order or an estimate differs from the Fix plan's.
pub(super) fn plan_problems(entries: &Entries, report: &AuditReportJson) -> Vec<Problem> {
    let Some(stem) = super::consistency::package_stem(entries) else {
        return Vec::new();
    };
    let xlsx_name = camerata_api_types::package_paths::workbook_name(&stem);
    let Some(xlsx) = entries.get(&xlsx_name) else {
        return Vec::new();
    };
    let inspection: serde_json::Value = entries
        .get(INSPECTION_JSON)
        .and_then(|bytes| serde_json::from_slice(bytes).ok())
        .unwrap_or_default();
    let rows = |key: &str| inspection[key].as_array().cloned().unwrap_or_default();
    let upgrades: HashMap<String, bool> = rows("tasks")
        .iter()
        .filter(|t| text(t, "kind") == "dependency_upgrades")
        .flat_map(|t| t["fix_ids"].as_array().cloned().unwrap_or_default())
        .filter_map(|id| Some((id.as_str()?.to_string(), true)))
        .collect();
    let plan = match plan_of(xlsx, &upgrades) {
        Ok(plan) => plan,
        Err(e) => return vec![problem(&xlsx_name, "sheet \"Fix plan\"", e)],
    };
    let mut out = Vec::new();
    let hours_of: HashMap<&str, &str> = plan
        .iter()
        .map(|p| (p.id.as_str(), p.hours.as_str()))
        .collect();
    let place_of: HashMap<&str, usize> = plan
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect();
    let mut same_hours = |file: &str, location: String, fix: &str, said: &str| {
        if let Some(planned) = hours_of.get(fix).filter(|planned| **planned != said) {
            out.push(problem(
                file,
                &location,
                format!("the estimate reads {said:?} and the Fix plan says {planned:?} for {fix}"),
            ));
        }
    };

    for row in rows("findings") {
        same_hours(
            INSPECTION_JSON,
            format!("findings, {}", text(&row, "path")),
            &text(&row, "fix_id"),
            &text(&row, "est_hours"),
        );
    }
    let things = &report.three_things;
    for item in &things.items {
        same_hours(
            "PDF data",
            "three_things".to_string(),
            &item.fix_id,
            &item.hours_label,
        );
    }
    for item in &report.escalations.items {
        let said = item.estimate_line.split_once(": ").map_or("", |(_, h)| h);
        same_hours("PDF data", "escalations".to_string(), &item.fix_id, said);
    }

    // The order. The box holds fixes of the code, the plan the upgrades too.
    let position = |fix: &str| place_of.get(fix).copied();
    let mut goes_back = |location: &str, places: Vec<usize>| {
        if places.windows(2).any(|w| w[0] > w[1]) {
            out.push(problem(
                "PDF data",
                location,
                "the entries are not in the order of the Fix plan",
            ));
        }
    };
    let box_places: Vec<usize> = things
        .items
        .iter()
        .filter_map(|i| position(&i.fix_id))
        .collect();
    let leads = plan.iter().position(|p| p.first && !p.dependency);
    let box_leads = box_places.first().copied();
    goes_back("three_things", box_places);
    for severity in ["Critical", "High", "Medium", "Low"] {
        let of_severity = report
            .escalations
            .items
            .iter()
            .filter(|i| i.severity == severity)
            .filter_map(|i| position(&i.fix_id))
            .collect();
        goes_back("escalations", of_severity);
    }
    if let (Some(plan_leads), Some(box_leads)) = (leads, box_leads) {
        if plan_leads != box_leads {
            out.push(problem(
                "PDF data",
                "three_things",
                format!(
                    "the first of the three is fix {} and the Fix plan starts with {}",
                    plan[box_leads].id, plan[plan_leads].id
                ),
            ));
        }
    }

    // The critical Tasks marked First, for a critical Fix of theirs. The inspection file has the
    // ids of all their Fixes; the cell of the sheet is cut.
    let goes_first: HashSet<&str> = (plan.iter())
        .filter(|p| p.critical && p.first)
        .map(|p| p.id.as_str())
        .collect();
    let holds_one: HashSet<String> = rows("tasks")
        .iter()
        .filter(|t| {
            let fixes = t["fix_ids"].as_array().into_iter().flatten();
            (fixes.filter_map(|id| id.as_str())).any(|id| goes_first.contains(id))
        })
        .map(|t| text(t, "id"))
        .collect();
    match sheet(
        xlsx,
        v::TASKS,
        &[v::H_TASK_ID, v::H_FIX_ORDER, v::H_SEVERITY],
    ) {
        Ok(rows) => {
            let critical_first = (rows.iter())
                .filter(|r| r[1] == v::FIX_ORDER_FIRST && r[2].eq_ignore_ascii_case("critical"))
                .filter(|r| holds_one.contains(&r[0]))
                .count();
            let said = report.executive_summary.critical_first;
            if said != critical_first {
                out.push(problem(
                    "PDF data",
                    "executive_summary.critical_first",
                    format!("it says {said} and the Tasks sheet has {critical_first}"),
                ));
            }
        }
        Err(e) => out.push(problem(&xlsx_name, "sheet \"Tasks\"", e)),
    }

    // The Tasks and their tickets.
    let ids = |cell: &str| cell.lines().map(str::to_string).collect::<Vec<_>>();
    let mut tasks: Vec<(&str, String, Vec<String>)> = Vec::new();
    match sheet(xlsx, v::TASKS, &[v::H_TASK_ID, v::H_ESTIMATE, v::H_FIX_IDS]) {
        Ok(rows) => tasks.extend(
            rows.iter()
                .map(|r| (xlsx_name.as_str(), r[1].clone(), ids(&r[2]))),
        ),
        Err(e) => out.push(problem(&xlsx_name, "sheet \"Tasks\"", e)),
    }
    let tickets = crate::xlsx_export::tickets::TICKETS_CSV;
    if let Some(bytes) = entries.get(tickets) {
        let mut reader = csv::ReaderBuilder::new()
            .flexible(true)
            .from_reader(&bytes[..]);
        let grid: Vec<Vec<String>> = std::iter::once(reader.headers().cloned())
            .chain(reader.records())
            .filter_map(Result::ok)
            .map(|r| r.iter().map(str::to_string).collect())
            .collect();
        match columns(&grid, &[v::H_TASK_ID, v::H_ESTIMATE, v::H_FIX_IDS]) {
            Ok(rows) => tasks.extend(rows.iter().map(|r| (tickets, r[1].clone(), ids(&r[2])))),
            Err(e) => out.push(problem(tickets, "the columns", e)),
        }
    }
    for (file, said, fixes) in tasks {
        let ids: Vec<&str> = fixes.iter().map(String::as_str).collect();
        // A long list of ids is cut in the sheet's cell; the ticket has them all.
        if let Some(wanted) = task_estimate(&ids, &hours_of).filter(|w| *w != said) {
            out.push(problem(
                file,
                &format!("the estimate of the task of fix {}", ids[0]),
                format!("it reads {said:?} and its fixes give {wanted:?}"),
            ));
        }
    }

    // The two totals.
    let fixes: Vec<_> = plan
        .iter()
        .map(|p| (p.critical, p.first, String::new(), hours_of_words(&p.hours)))
        .collect();
    let recount = WorkEstimate::of(&fixes);
    for (name, wanted, said) in [
        ("critical work", &recount.critical, &things.work.critical),
        ("everything First", &recount.first, &things.work.first),
    ] {
        let numbers = |t: &crate::report_export::estimate::Total| {
            (
                t.hours_min,
                t.hours_max,
                t.fixes_estimated,
                t.not_estimated.len(),
            )
        };
        if numbers(wanted) != numbers(said) {
            out.push(problem(
                "PDF data",
                "three_things.work",
                format!(
                    "the total of {name} is {:?} (from, to, fixes, not estimated) and the Fix \
                     plan gives {:?}",
                    numbers(said),
                    numbers(wanted)
                ),
            ));
        }
    }
    if things.work_lines != things.work.lines() {
        out.push(problem(
            "PDF data",
            "three_things.work_lines",
            "the sentences do not say the totals",
        ));
    }
    let upgrades_first = match box_places_end(things, &position) {
        Some(end) => plan[..end].iter().filter(|p| p.dependency).count(),
        None => 0,
    };
    if things.dependency_line != v::upgrades_among_the_three(upgrades_first) {
        out.push(problem(
            "PDF data",
            "three_things.dependency_line",
            format!(
                "it does not name the {} the Fix plan puts before the last of the three",
                counts_prose::noun(upgrades_first, "dependency upgrade", "dependency upgrades")
            ),
        ));
    }
    out
}

/// The place in the plan of the last of the three.
fn box_places_end(
    things: &crate::report_export::ThreeThingsJson,
    position: &impl Fn(&str) -> Option<usize>,
) -> Option<usize> {
    things
        .items
        .iter()
        .filter_map(|i| position(&i.fix_id))
        .max()
}
