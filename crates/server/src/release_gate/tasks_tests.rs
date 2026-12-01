//! The Task (#690): one thing a developer needs to do, the top level of the client package.
//!
//! A real package is built through `assemble_package` around a stand-in PDF, like the gate's other
//! tests. Synthetic rows only, in acme-* repositories.
//!
//! What these hold:
//!
//! * the four rules draw the Tasks, in order, and every Fix lands in exactly one;
//! * the Fix count is unchanged by the Tasks;
//! * every Fix is in the workbook, and each Task opens to its Fixes there;
//! * the tickets, the Tasks sheet, the inspection file, Start here and the PDF data agree, and the
//!   counts check refuses a package where they do not.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::consistency::counts_problems;
use super::counts_tests::{edit_json, entries_of, messages, package_for, xlsx_name};
use super::tests::scan_report;
use super::*;
use crate::onboard::Finding;
use crate::xlsx_export::vocabulary as v;

const INSPECTION: &str = camerata_api_types::package_paths::INSPECTION_JSON;
const TICKETS: &str = camerata_api_types::package_paths::TICKETS_CSV;

fn row(repo: &str, rule: &str, path: &str, line: usize, severity: &str) -> Finding {
    Finding {
        repo: repo.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("let x{line} = \"{repo}\";"),
        detail: format!("detail {rule}"),
        ..Finding::default()
    }
}

/// A row a linter found.
fn lint(repo: &str, tool: &str, rule: &str, path: &str, line: usize) -> Finding {
    Finding {
        preview: true,
        preview_tool: Some(tool.to_string()),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..row(repo, rule, path, line, "low")
    }
}

/// An advisory row of the dependency check.
fn advisory(repo: &str, lockfile: &str, package: &str, severity: &str) -> Finding {
    Finding {
        snippet: format!("{package}@1.0.0"),
        detail: format!("GHSA-{package}: a published vulnerability"),
        ..row(
            repo,
            crate::dep_audit::DEP_AUDIT_RULE_ID,
            lockfile,
            0,
            severity,
        )
    }
}

/// Two repositories with something for every rule:
///
/// * rule 1: two advisories in acme/web and one in acme/api;
/// * rule 2: three eslint rules its auto-fix rewrites in acme/web, and one ruff rule in acme/api;
/// * rule 3: SYN-A-1 in both repositories (one Fix for each, #612);
/// * rule 4: SYN-Z-1 in acme/api alone, and an eslint rule its auto-fix does not rewrite.
fn every_rule_report() -> crate::onboard::ScanReport {
    let mut report = scan_report();
    report.repos = vec!["acme/web".to_string(), "acme/api".to_string()];
    report.findings = vec![
        advisory("acme/web", "package-lock.json", "lodash", "high"),
        advisory("acme/web", "package-lock.json", "qs", "medium"),
        advisory("acme/api", "package-lock.json", "minimist", "medium"),
        row("acme/web", "SYN-A-1", "src/a.rs", 5, "high"),
        row("acme/web", "SYN-A-1", "src/b.rs", 9, "medium"),
        row("acme/api", "SYN-A-1", "src/a.rs", 5, "medium"),
        lint("acme/web", "eslint", "semi", "src/a.js", 1),
        lint("acme/web", "eslint", "semi", "src/b.js", 2),
        lint("acme/web", "eslint", "quotes", "src/a.js", 3),
        lint("acme/web", "eslint", "prefer-const", "src/c.js", 4),
        lint("acme/api", "ruff", "W291", "app/main.py", 7),
        row("acme/api", "SYN-Z-1", "src/z.rs", 1, "medium"),
        lint("acme/web", "eslint", "no-eval", "src/d.js", 8),
    ];
    report
}

fn released() -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    entries_of(package_for(every_rule_report()))
}

fn inspection(entries: &BTreeMap<String, Vec<u8>>) -> Value {
    serde_json::from_slice(&entries[INSPECTION]).unwrap()
}

/// The tasks list of the inspection file, by kind.
fn tasks_by_kind(entries: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, Vec<Value>> {
    let mut out: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for t in inspection(entries)["tasks"].as_array().unwrap() {
        out.entry(t["kind"].as_str().unwrap().to_string())
            .or_default()
            .push(t.clone());
    }
    out
}

fn fix_ids(task: &Value) -> Vec<String> {
    task["fix_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap().to_string())
        .collect()
}

fn tickets(entries: &BTreeMap<String, Vec<u8>>) -> Vec<BTreeMap<String, String>> {
    let mut reader = csv::Reader::from_reader(entries[TICKETS].as_slice());
    let headers = reader.headers().unwrap().clone();
    reader
        .records()
        .map(|r| {
            let r = r.unwrap();
            headers
                .iter()
                .zip(r.iter())
                .map(|(h, c)| (h.to_string(), c.to_string()))
                .collect()
        })
        .collect()
}

fn column(grid: &[Vec<String>], header: &str) -> Vec<String> {
    let at = grid[0]
        .iter()
        .position(|h| h == header)
        .unwrap_or_else(|| panic!("no {header:?} column in {:?}", grid[0]));
    grid.iter()
        .skip(1)
        .map(|r| r.get(at).cloned().unwrap_or_default())
        .collect()
}

fn sheet(entries: &BTreeMap<String, Vec<u8>>, name: &str) -> Vec<Vec<String>> {
    super::archive::xlsx_sheet_grid(&entries[&xlsx_name()], name).unwrap()
}

// ── The rules ────────────────────────────────────────────────────────────────────────────

#[test]
fn rule_1_the_dependency_upgrades_of_a_repository_are_one_task() {
    let (entries, _) = released();
    let tasks = tasks_by_kind(&entries);
    let upgrades = &tasks["dependency_upgrades"];
    let titles: BTreeSet<&str> = upgrades
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        BTreeSet::from([
            "Upgrade dependencies in acme/api",
            "Upgrade dependencies in acme/web"
        ])
    );
    // Every advisory of the repository is beneath its Task, at the worst severity it holds.
    let web = upgrades
        .iter()
        .find(|t| t["title"] == "Upgrade dependencies in acme/web")
        .unwrap();
    assert_eq!(web["severity"], "high", "the worst of its two advisories");
    let deps: Value =
        serde_json::from_slice(&entries[camerata_api_types::package_paths::DEPENDENCIES_JSON])
            .unwrap();
    let web_fixes: BTreeSet<String> = deps
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["repo"] == "acme/web")
        .map(|d| d["fix_id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(fix_ids(web).into_iter().collect::<BTreeSet<_>>(), web_fixes);
    assert_eq!(
        deps.as_array().unwrap().len(),
        3,
        "every advisory stays a row of the dependencies file"
    );
}

#[test]
fn rule_3_the_same_rule_in_several_repositories_is_one_task_with_each_fix_beneath_it() {
    let (entries, _) = released();
    let tasks = tasks_by_kind(&entries);
    let same = &tasks["same_rule"];
    assert_eq!(same.len(), 1, "{same:?}");
    assert_eq!(same[0]["rule_id"], "SYN-A-1");
    assert_eq!(same[0]["severity"], "high", "counted once, at its highest");
    assert_eq!(
        same[0]["repos"],
        serde_json::json!(["acme/api", "acme/web"])
    );
    let ids = fix_ids(&same[0]);
    assert_eq!(ids.len(), 2, "one Fix for each repository stays one Fix");
    // The Tasks sheet opens the Task to each repository's Fix.
    let grid = sheet(&entries, v::TASKS);
    let at = column(&grid, v::H_TASK_ID)
        .iter()
        .position(|id| *id == same[0]["id"].as_str().unwrap())
        .expect("the Task is a row of the Tasks sheet");
    let list = &column(&grid, v::H_FIX_LIST)[at];
    assert!(
        list.contains("acme/web: ") && list.contains("acme/api: "),
        "{list}"
    );
    for id in &ids {
        assert!(list.contains(id.as_str()), "{list}");
    }
}

#[test]
fn rule_2_tool_fixable_lint_is_one_task_for_each_repository_and_tool() {
    let (entries, _) = released();
    let tasks = tasks_by_kind(&entries);
    let lint = &tasks["tool_fixable_lint"];
    let titles: BTreeSet<&str> = lint.iter().map(|t| t["title"].as_str().unwrap()).collect();
    assert_eq!(
        titles,
        BTreeSet::from([
            "Apply the eslint configuration with auto-fix in acme/web",
            "Apply the ruff configuration with auto-fix in acme/api"
        ])
    );
    let eslint = lint.iter().find(|t| t["tool"] == "eslint").unwrap();
    assert_eq!(
        fix_ids(eslint).len(),
        3,
        "semi, quotes and prefer-const are three Fixes of one Task"
    );
}

#[test]
fn rule_4_anything_else_is_one_task_for_each_fix() {
    let (entries, _) = released();
    let tasks = tasks_by_kind(&entries);
    let one = &tasks["one_fix"];
    // SYN-Z-1, and the eslint rule its auto-fix does not rewrite.
    assert_eq!(one.len(), 2, "{one:?}");
    for t in one {
        assert_eq!(fix_ids(t), vec![t["id"].as_str().unwrap().to_string()]);
    }
    let rows: Value =
        serde_json::from_slice(&entries[camerata_api_types::package_paths::ALL_FINDINGS_JSON])
            .unwrap();
    let no_eval = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["rule_id"] == "no-eval")
        .unwrap()["fix_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        one.iter().any(|t| t["id"] == no_eval.as_str()),
        "a lint rule the tool does not rewrite by itself keeps its own Task"
    );
}

/// The owner's ruling of 2026-11-30: tool-fixable lint is drawn before the same rule. `semi` is
/// found by eslint in both repos, so it is two Tasks, one for each repo, and never one Task of
/// the rule across the two.
#[test]
fn a_tool_fixable_lint_rule_in_two_repos_is_two_tasks() {
    let mut report = scan_report();
    report.repos = vec!["acme/web".to_string(), "acme/api".to_string()];
    report.findings = vec![
        lint("acme/web", "eslint", "semi", "src/a.js", 1),
        lint("acme/api", "eslint", "semi", "src/a.js", 1),
        lint("acme/api", "eslint", "quotes", "src/b.js", 2),
    ];
    let (entries, report) = entries_of(package_for(report));
    let tasks = tasks_by_kind(&entries);
    assert!(!tasks.contains_key("same_rule"), "{tasks:?}");
    let lint_tasks = &tasks["tool_fixable_lint"];
    let titles: BTreeSet<&str> = lint_tasks
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        BTreeSet::from([
            "Apply the eslint configuration with auto-fix in acme/api",
            "Apply the eslint configuration with auto-fix in acme/web"
        ])
    );
    assert_eq!(report.counts.tasks.total, 2);
    assert_eq!(report.counts.fixes.to_do, 3, "the Fix count is unchanged");
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

/// A Task of one rule speaks for the rule, never with one Fix's instruction: its ticket says what
/// the rule asks, how many Fixes and which repos, then lists each Fix with that Fix's own text.
/// Its Estimate is the total over its Fixes.
#[test]
fn a_ticket_of_one_rule_names_every_repo_and_lists_each_fixs_own_text() {
    let mut report = every_rule_report();
    for f in report
        .findings
        .iter_mut()
        .filter(|f| f.rule_id == "SYN-A-1")
    {
        f.fix_specific = Some(format!("Own instruction for {}.", f.repo));
        f.effort = Some(
            if f.repo == "acme/web" {
                "medium"
            } else {
                "low"
            }
            .to_string(),
        );
    }
    let (entries, _) = entries_of(package_for(report));
    let same = tasks_by_kind(&entries)["same_rule"][0].clone();
    let ticket = tickets(&entries)
        .into_iter()
        .find(|t| t[v::H_TASK_ID] == same["id"].as_str().unwrap())
        .expect("the ticket of the rule's Task");
    let description = &ticket["Description"];
    let first = description.split("\n\n").next().unwrap();
    assert!(
        first.contains("Bring the code in line with this rule"),
        "the Task's own wording is the rule's: {first}"
    );
    assert!(first.contains("2 Fixes"), "{first}");
    assert!(
        first.contains("acme/api") && first.contains("acme/web"),
        "every repo is named: {first}"
    );
    assert!(
        !first.contains("Own instruction"),
        "one Fix's instruction is never the Task's: {first}"
    );
    for id in fix_ids(&same) {
        assert!(description.contains(&id), "{id}: {description}");
    }
    assert!(
        description.contains("Repository: acme/api")
            && description.contains("Repository: acme/web"),
        "{description}"
    );
    // The same wording is the Task's What to do on the Tasks sheet, and its repos are listed.
    let grid = sheet(&entries, v::TASKS);
    let at = column(&grid, v::H_TASK_ID)
        .iter()
        .position(|id| *id == same["id"].as_str().unwrap())
        .unwrap();
    assert_eq!(
        &column(&grid, v::H_WHAT_TO_DO)[at],
        first.trim_start_matches("What to do: ")
    );
    let repos = &column(&grid, v::H_REPO)[at];
    assert!(
        repos.contains("acme/api") && repos.contains("acme/web"),
        "{repos}"
    );
    // The Estimate is a total over the Fixes, never the largest alone.
    assert!(
        ticket["Estimate"].contains("hours in total for"),
        "{}",
        ticket["Estimate"]
    );
}

#[test]
fn the_estimate_of_several_fixes_is_their_total_and_says_what_is_not_estimated() {
    // Low is 2 to 4 hours and medium 8 to 16: two Fixes are 10 to 20 in total.
    assert_eq!(
        v::task_estimate(Some((10, 20)), 2, 0),
        "10 to 20 hours in total for 2 Fixes"
    );
    assert_eq!(
        v::task_estimate(Some((2, 4)), 1, 2),
        "2 to 4 hours in total for 1 Fix; 2 more Fixes are not estimated this run"
    );
    assert_eq!(v::task_estimate(None, 0, 3), "not estimated this run");
}

#[test]
fn the_pdf_line_of_a_task_names_every_repo_it_touches() {
    let (_, report) = released();
    let lines: Vec<_> = report.tasks.groups.iter().flat_map(|g| &g.lines).collect();
    let same = lines
        .iter()
        .find(|l| l.repos.len() == 2)
        .expect("the Task of the rule found in both repos is high, so it has a line");
    assert!(
        same.covers.contains("in 2 repos (acme/api; acme/web)"),
        "{}",
        same.covers
    );
    let upgrades = lines.iter().find(|l| l.repos.len() == 1).unwrap();
    assert!(
        upgrades.covers.ends_with("in acme/web"),
        "{}",
        upgrades.covers
    );
}

/// The manifest's schema versions moved with the layout: the inspection file gained the tasks
/// list (1.1) and the tickets file changed its columns (2.0).
#[test]
fn the_manifest_states_the_new_schema_versions() {
    let (entries, _) = released();
    let manifest: Value = serde_json::from_slice(&entries["manifest.json"]).unwrap();
    let version = |path: &str| {
        manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"] == path)
            .unwrap_or_else(|| panic!("no {path} in the manifest"))["schema_version"]
            .clone()
    };
    assert_eq!(version(INSPECTION), "inspection/1.1");
    assert_eq!(version(TICKETS), "tickets/2.0");
    assert_eq!(
        version(camerata_api_types::package_paths::ALL_FINDINGS_JSON),
        "all-findings/1.0"
    );
}

// ── The levels tie ───────────────────────────────────────────────────────────────────────

#[test]
fn the_fix_count_is_unchanged_and_every_fix_is_in_exactly_one_task() {
    let (entries, report) = released();
    let json = inspection(&entries);
    let all_fixes = json["fixes"].as_array().unwrap().len();
    assert_eq!(report.counts.fixes.total, all_fixes);
    assert_eq!(report.counts.fixes.to_do, all_fixes, "every Fix is to do");
    assert!(all_fixes >= 10, "anti-vacuity: {all_fixes} Fixes");
    // Fewer Tasks than Fixes, and the Fixes of the Tasks are the Fixes, each once.
    let tasks = json["tasks"].as_array().unwrap();
    assert_eq!(report.counts.tasks.total, tasks.len());
    assert_eq!(
        tasks.len(),
        7,
        "2 upgrades, 1 same rule, 2 lint, 2 of one Fix"
    );
    let mut seen = BTreeSet::new();
    for id in tasks.iter().flat_map(fix_ids) {
        assert!(seen.insert(id.clone()), "the Fix {id} is in two Tasks");
    }
    let fix_list: BTreeSet<String> = json["fixes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(seen, fix_list);
    // The identity that ties the two counts.
    let t = &report.counts.tasks;
    assert_eq!(
        report.counts.fixes.to_do,
        t.total - t.of_several_fixes + t.fixes_in_those
    );
    assert_eq!(t.by_severity.sum(), t.total);
    assert_eq!(report.counts.identity_failures(), Vec::<&str>::new());
}

#[test]
fn every_fix_is_in_the_workbook_and_each_task_opens_to_its_fixes() {
    let (entries, report) = released();
    let json = inspection(&entries);
    let plan = sheet(&entries, v::FIX_PLAN);
    let plan_ids: BTreeSet<String> = column(&plan, v::H_FIX_ID).into_iter().collect();
    let fix_list: BTreeSet<String> = json["fixes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(plan_ids, fix_list, "every Fix is a row of the Fix plan");
    assert_eq!(plan.len() - 1, report.counts.fixes.to_do);
    // Each Fix names its Task, and the Tasks sheet lists the same Fixes under that Task.
    let tasks = sheet(&entries, v::TASKS);
    assert_eq!(tasks.len() - 1, report.counts.tasks.total);
    let under: BTreeMap<String, BTreeSet<String>> = column(&tasks, v::H_TASK_ID)
        .into_iter()
        .zip(column(&tasks, v::H_FIX_IDS))
        .map(|(task, fixes)| (task, fixes.lines().map(str::to_string).collect()))
        .collect();
    for (fix, task) in column(&plan, v::H_FIX_ID)
        .into_iter()
        .zip(column(&plan, v::H_TASK_ID))
    {
        assert!(
            under.get(&task).is_some_and(|fixes| fixes.contains(&fix)),
            "the Fix {fix} names the Task {task}, which does not list it"
        );
    }
    // Every advisory is a row of the Dependencies sheet, and every problem a row of All problems
    // with its Fix: nothing is hidden beneath a Task.
    assert_eq!(sheet(&entries, v::DEPENDENCIES).len() - 1, 3);
    let problem_fixes: BTreeSet<String> = column(&sheet(&entries, v::ALL_PROBLEMS), v::H_FIX_ID)
        .into_iter()
        .collect();
    let dependency_fixes: BTreeSet<String> = column(&sheet(&entries, v::DEPENDENCIES), v::H_FIX_ID)
        .into_iter()
        .collect();
    assert_eq!(
        problem_fixes
            .union(&dependency_fixes)
            .cloned()
            .collect::<BTreeSet<_>>(),
        fix_list
    );
}

#[test]
fn the_tickets_are_one_for_each_task_and_list_the_fix_ids() {
    let (entries, report) = released();
    let tickets = tickets(&entries);
    assert_eq!(tickets.len(), report.counts.tasks.total);
    let tasks = inspection(&entries)["tasks"].as_array().unwrap().clone();
    for (ticket, task) in tickets.iter().zip(&tasks) {
        assert_eq!(ticket[v::H_TASK_ID], task["id"].as_str().unwrap());
        // A Task of one Fix is that Fix's own ticket, titled with its rule and its name.
        let title = task["title"].as_str().unwrap();
        if task["kind"] == "one_fix" {
            assert!(ticket["Title"].ends_with(title), "{}", ticket["Title"]);
        } else {
            assert_eq!(ticket["Title"], title);
        }
        assert_eq!(
            ticket[v::H_FIX_IDS]
                .lines()
                .map(str::to_string)
                .collect::<Vec<_>>(),
            fix_ids(task)
        );
    }
    // A ticket of several Fixes says what to do once and names each Fix.
    let eslint = tickets
        .iter()
        .find(|t| t["Title"].starts_with("Apply the eslint configuration"))
        .unwrap();
    assert!(
        eslint["Description"].contains("eslint --fix"),
        "{}",
        eslint["Description"]
    );
    for id in eslint[v::H_FIX_IDS].lines() {
        assert!(
            eslint["Description"].contains(id),
            "{}",
            eslint["Description"]
        );
    }
    assert_eq!(eslint["Places"], "4");
    assert_eq!(eslint["Place list"].lines().count(), 4);
}

#[test]
fn the_top_level_states_tasks_by_severity_then_lists_and_rolls_up() {
    let (entries, report) = released();
    let by = &report.counts.tasks.by_severity;
    // The upgrades of acme/web and the same-rule Task are high; the rest are medium or low.
    assert_eq!((by.critical, by.high), (0, 2));
    assert_eq!(by.medium + by.low, 5);
    // The cover and the narrative state Tasks.
    let stats = &report.cover.stats;
    assert_eq!(
        (stats.critical, stats.high, stats.medium, stats.low),
        (by.critical, by.high, by.medium, by.low)
    );
    assert!(
        report
            .cover
            .strip
            .starts_with("7 Tasks: 0 critical · 2 high"),
        "{}",
        report.cover.strip
    );
    assert!(
        report
            .executive_summary
            .narrative
            .contains("The work is 7 Tasks"),
        "{}",
        report.executive_summary.narrative
    );
    // The PDF's section: the critical and high Tasks one by one, the rest rolled up by repo and
    // area.
    let section = &report.tasks;
    let lines: Vec<_> = section.groups.iter().flat_map(|g| &g.lines).collect();
    assert_eq!(lines.len(), 2);
    assert!(lines
        .iter()
        .all(|l| matches!(l.severity.as_str(), "Critical" | "High")));
    assert_eq!(section.rolled_up, 5);
    assert_eq!(
        section.rollup.iter().map(|r| r.tasks).sum::<usize>(),
        section.rolled_up
    );
    let repos: Vec<&str> = section.rollup.iter().map(|r| r.repo.as_str()).collect();
    assert_eq!(repos, vec!["acme/api", "acme/web"]);
    assert!(
        section.cover_line.starts_with("The 7 Tasks cover the "),
        "{}",
        section.cover_line
    );
    // Start here: the Tasks row is the headline.
    let start = sheet(&entries, v::START_HERE);
    let row = start
        .iter()
        .skip_while(|r| r.first().is_none_or(|c| c != v::TASKS_BY_SEVERITY))
        .find(|r| r.first().is_some_and(|c| c == v::TASKS_ROW))
        .expect("a Tasks row under Tasks by severity");
    assert_eq!(row[5].parse::<f64>().unwrap() as usize, 7);
}

// ── The counts check ─────────────────────────────────────────────────────────────────────

#[test]
fn the_counts_check_balances_and_covers_the_tasks() {
    let (entries, report) = released();
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

/// The tickets file with one cell of one row changed.
fn edit_ticket(
    entries: &mut BTreeMap<String, Vec<u8>>,
    pick: impl Fn(&csv::StringRecord, &csv::StringRecord) -> bool,
    header: &str,
    change: impl Fn(&str) -> String,
) {
    let mut reader = csv::Reader::from_reader(entries[TICKETS].as_slice());
    let headers = reader.headers().unwrap().clone();
    let at = headers.iter().position(|h| h == header).unwrap();
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(&headers).unwrap();
    let mut changed = 0;
    for record in reader.records() {
        let record = record.unwrap();
        if pick(&headers, &record) {
            changed += 1;
            let cells: Vec<String> = record
                .iter()
                .enumerate()
                .map(|(i, c)| if i == at { change(c) } else { c.to_string() })
                .collect();
            writer.write_record(&cells).unwrap();
        } else {
            writer.write_record(&record).unwrap();
        }
    }
    assert_eq!(changed, 1, "anti-vacuity: one ticket is changed");
    entries.insert(TICKETS.to_string(), writer.into_inner().unwrap());
}

fn is_eslint_ticket(headers: &csv::StringRecord, record: &csv::StringRecord) -> bool {
    let title = headers.iter().position(|h| h == "Title").unwrap();
    record[title].starts_with("Apply the eslint configuration")
}

#[test]
fn the_gate_refuses_a_fix_that_is_on_no_ticket() {
    let (mut entries, report) = released();
    // The eslint ticket loses its last Fix.
    edit_ticket(&mut entries, is_eslint_ticket, v::H_FIX_IDS, |ids| {
        let mut lines: Vec<&str> = ids.lines().collect();
        lines.pop();
        lines.join("\n")
    });
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == TICKETS && p.message.contains("is on no ticket")),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_fix_that_is_on_two_tickets() {
    let (mut entries, report) = released();
    let other = tickets(&entries)
        .into_iter()
        .find(|t| t["Title"].starts_with("Apply the ruff configuration"))
        .unwrap()[v::H_FIX_IDS]
        .clone();
    edit_ticket(&mut entries, is_eslint_ticket, v::H_FIX_IDS, |ids| {
        format!("{ids}\n{other}")
    });
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == TICKETS && p.message.contains("is on two tickets")),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_count_of_tasks_that_is_not_the_tickets() {
    let (mut entries, mut report) = released();
    edit_json(&mut entries, INSPECTION, |v| {
        v["counts"]["tasks"]["total"] = serde_json::json!(6);
    });
    report.counts.tasks.total = 6;
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == INSPECTION && p.location == "counts.tasks.total"),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_task_stated_worse_or_better_than_its_fixes() {
    let (mut entries, mut report) = released();
    // The counts claim a critical Task where the rows give a high one.
    edit_json(&mut entries, INSPECTION, |v| {
        v["counts"]["tasks"]["by_severity"]["critical"] = serde_json::json!(1);
        v["counts"]["tasks"]["by_severity"]["high"] = serde_json::json!(1);
    });
    report.counts.tasks.by_severity.critical = 1;
    report.counts.tasks.by_severity.high = 1;
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.location == "counts.tasks.by_severity.critical"),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_ticket_priority_that_is_not_its_fixes_severity() {
    let (mut entries, report) = released();
    edit_ticket(&mut entries, is_eslint_ticket, "Priority", |p| {
        assert_eq!(p, "Low", "anti-vacuity");
        "Highest".to_string()
    });
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == TICKETS && p.message.contains("Priority")),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_pdf_task_line_stated_worse_than_its_fixes() {
    let (entries, mut report) = released();
    let line = &mut report.tasks.groups[0].lines[0];
    assert_eq!(line.severity, "High", "anti-vacuity");
    line.severity = "Critical".to_string();
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == "PDF data" && p.message.contains("its Fixes give \"high\"")),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_lint_task_that_holds_a_row_no_tool_found() {
    let (mut entries, report) = released();
    // The Fix of SYN-Z-1 is moved under the ruff Task, in the list, the tickets and the sheet
    // would follow; the list alone is enough for the gate to refuse the Task.
    edit_json(&mut entries, INSPECTION, |v| {
        let tasks = v["tasks"].as_array_mut().unwrap();
        let moved = tasks
            .iter()
            .position(|t| t["kind"] == "one_fix" && t["repos"] == serde_json::json!(["acme/api"]))
            .unwrap();
        let fix = tasks.remove(moved)["id"].clone();
        let ruff = tasks.iter_mut().find(|t| t["tool"] == "ruff").unwrap();
        ruff["fix_ids"].as_array_mut().unwrap().push(fix);
    });
    let problems = counts_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| p
            .message
            .contains("of tool-fixable lint must hold only rows")),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_pdf_roll_up_that_drops_a_task() {
    let (entries, mut report) = released();
    let repo = report.tasks.rollup.last_mut().unwrap();
    repo.tasks -= 1;
    let area = repo.areas.last_mut().unwrap();
    if area.low > 0 {
        area.low -= 1;
    } else {
        area.medium -= 1;
    }
    area.line = v::rollup_area_line(&area.area, area.medium, area.low);
    report.tasks.rolled_up -= 1;
    let problems = counts_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| p.location == "tasks.rollup"),
        "{}",
        messages(&problems)
    );
}

// ── Saved runs ───────────────────────────────────────────────────────────────────────────

#[test]
fn a_report_with_no_review_tree_still_exports_with_no_task() {
    // An older saved run, stored before the review tree existed, has no Fix and so no Task.
    let mut report = scan_report();
    report.tree = None;
    let sealed = report.seal();
    let mut bare = sealed.into_inner();
    bare.tree = None;
    let (entries, report) = entries_of(package_for(bare));
    let _ = &entries;
    assert_eq!(report.counts.identity_failures(), Vec::<&str>::new());
    assert_eq!(
        report.counts.fixes.to_do,
        report.counts.tasks.total - report.counts.tasks.of_several_fixes
            + report.counts.tasks.fixes_in_those
    );
}

#[test]
fn counts_written_before_tasks_existed_still_read() {
    // The counts object of a package exported before #690 has no `tasks` key.
    let old = serde_json::json!({
        "rows": crate::report_export::counts::RowCounts::default(),
        "problems": crate::report_export::counts::ProblemCounts::default(),
        "fixes": crate::report_export::counts::FixCounts::default(),
        "other": crate::report_export::counts::OtherCounts::default(),
    });
    let read: crate::report_export::ReportCounts = serde_json::from_value(old).unwrap();
    assert_eq!(read.tasks.total, 0);
}

// ── The word ─────────────────────────────────────────────────────────────────────────────

#[test]
fn the_glossary_defines_the_four_words_with_the_owners_meaning_of_a_task() {
    let entry = |term: &str| {
        v::GLOSSARY_ENTRIES
            .iter()
            .find(|e| e.term == term)
            .unwrap_or_else(|| panic!("no Glossary entry for {term}"))
    };
    for term in ["Place", "Problem", "Fix", v::TASK] {
        assert!(!entry(term).meaning.is_empty());
    }
    assert_eq!(
        entry(v::TASK).meaning,
        "One thing a developer needs to do. It covers one or more Fixes, sometimes in several \
         repositories. Counted once, at its highest severity. A Task is one ticket in \
         csv/tickets.csv."
    );
}

#[test]
fn the_word_is_written_once_and_every_surface_is_built_from_it() {
    // The headers, the sheet name and the sentences all hold the one constant, so a rename is a
    // change of the two macros in the vocabulary.
    assert_eq!(v::H_TASK, v::TASK);
    assert_eq!(v::H_TASK_ID, format!("{} id", v::TASK));
    assert_eq!(v::TASKS_BY_SEVERITY, format!("{} by severity", v::TASKS));
    assert!(v::tasks_count(2).ends_with(v::TASKS));
    assert!(v::tasks_count(1).ends_with(v::TASK));
    assert!(v::SHEETS.iter().any(|s| s.name == v::TASKS));
    assert!(v::PDF_SECTIONS.contains(&v::TASKS));
    assert!(crate::xlsx_export::tickets::TICKET_HEADERS.contains(&v::H_TASK_ID));
    // No Rust source outside the vocabulary spells a header or a sheet name of the word itself.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in [
        "xlsx_export/sheets.rs",
        "xlsx_export/tickets.rs",
        "xlsx_export/tasks.rs",
        "report_export.rs",
        "report_export/counts_prose.rs",
        "release_gate/tasks_check.rs",
    ] {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        // The file's own tests may spell the word in what they assert; the code above them may not.
        for (n, line) in text
            .lines()
            .enumerate()
            .take_while(|(_, line)| !line.starts_with("#[cfg(test)]"))
        {
            let code = line.split("//").next().unwrap_or_default();
            assert!(
                !code.contains("\"Task") && !code.contains("Task\"") && !code.contains(" Task "),
                "{file}:{}: the word is spelled outside the vocabulary: {line}",
                n + 1
            );
        }
    }
    let template = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("templates/audit_report.typ"),
    )
    .unwrap();
    for (n, line) in template.lines().enumerate() {
        let code = line.split("//").next().unwrap_or_default();
        assert!(
            !code.contains("Task"),
            "audit_report.typ:{}: the template spells the word: {line}",
            n + 1
        );
    }
}
