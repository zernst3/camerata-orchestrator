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
use super::counts_tests::{
    edit_json, entries_of, messages, package_for, package_with_dispositions, xlsx_name,
};
use super::tests::{rewrite_xlsx_part, scan_report};
use super::*;
use crate::onboard::Finding;
use crate::xlsx_export::vocabulary as v;

const INSPECTION: &str = camerata_api_types::package_paths::INSPECTION_JSON;
const TICKETS: &str = camerata_api_types::package_paths::TICKETS_CSV;

pub(super) fn row(repo: &str, rule: &str, path: &str, line: usize, severity: &str) -> Finding {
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
pub(super) fn advisory(repo: &str, lockfile: &str, package: &str, severity: &str) -> Finding {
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
pub(super) fn every_rule_report() -> crate::onboard::ScanReport {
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

pub(super) fn inspection(entries: &BTreeMap<String, Vec<u8>>) -> Value {
    serde_json::from_slice(&entries[INSPECTION]).unwrap()
}

/// The tasks list of the inspection file, by kind.
pub(super) fn tasks_by_kind(entries: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, Vec<Value>> {
    let mut out: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for t in inspection(entries)["tasks"].as_array().unwrap() {
        out.entry(t["kind"].as_str().unwrap().to_string())
            .or_default()
            .push(t.clone());
    }
    out
}

pub(super) fn fix_ids(task: &Value) -> Vec<String> {
    task["fix_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap().to_string())
        .collect()
}

pub(super) fn tickets(entries: &BTreeMap<String, Vec<u8>>) -> Vec<BTreeMap<String, String>> {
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

pub(super) fn column(grid: &[Vec<String>], header: &str) -> Vec<String> {
    let at = grid[0]
        .iter()
        .position(|h| h == header)
        .unwrap_or_else(|| panic!("no {header:?} column in {:?}", grid[0]));
    grid.iter()
        .skip(1)
        .map(|r| r.get(at).cloned().unwrap_or_default())
        .collect()
}

pub(super) fn sheet(entries: &BTreeMap<String, Vec<u8>>, name: &str) -> Vec<Vec<String>> {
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

/// A new row's tool fix word is read in place of the fixed table, through the whole export: an
/// unlisted rule whose row says the tool offered a fix is tool-fixable, and a listed rule whose
/// row says the tool offered none is not. A row saved before the word was recorded keeps the
/// table.
#[test]
fn the_tool_fix_word_on_a_row_draws_rule_2_and_an_old_row_keeps_the_table() {
    let mut report = scan_report();
    report.repos = vec!["acme/web".to_string(), "acme/api".to_string()];
    let mut unlisted_fixable = lint("acme/web", "eslint", "SYN-UNLISTED-1", "src/a.js", 1);
    unlisted_fixable.tool_fixable = Some(true);
    let mut listed_unfixable = lint("acme/web", "eslint", "semi", "src/b.js", 2);
    listed_unfixable.tool_fixable = Some(false);
    let legacy_listed = lint("acme/api", "eslint", "semi", "src/c.js", 3);
    report.findings = vec![unlisted_fixable, listed_unfixable, legacy_listed];
    let (entries, _) = entries_of(package_for(report));
    let tasks = tasks_by_kind(&entries);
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
    let one = &tasks["one_fix"];
    assert_eq!(one.len(), 1, "{one:?}");
    let rows: Value =
        serde_json::from_slice(&entries[camerata_api_types::package_paths::ALL_FINDINGS_JSON])
            .unwrap();
    let listed_unfixable_fix = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["rule_id"] == "semi" && r["repo"] == "acme/web")
        .unwrap()["fix_id"]
        .as_str()
        .unwrap();
    assert_eq!(one[0]["id"], listed_unfixable_fix);
}

/// The owner's ruling of 2026-12-17: a linter's security check is never tool-fixable, even when
/// the tool offered a safe fix on a new row. A Ruff `S` rule with a safe fix stays out of the
/// auto-fix Task.
#[test]
fn a_ruff_security_rule_with_a_safe_fix_stays_out_of_the_auto_fix_task() {
    let findings = crate::scan_tools::parse_ruff_json(
        "acme/api",
        r#"[{"code":"S608","message":"possible SQL injection","filename":"src/q.py","location":{"row":2,"column":1},"fix":{"applicability":"safe","edits":[],"message":"Rewrite query"}}]"#,
    )
    .unwrap();
    let mut report = scan_report();
    report.repos = vec!["acme/api".to_string()];
    report.findings = findings;
    let (entries, _) = entries_of(package_for(report));
    let tasks = tasks_by_kind(&entries);
    assert!(
        !tasks.contains_key("tool_fixable_lint"),
        "a security rule stays out of the auto-fix Task: {tasks:?}"
    );
    assert_eq!(tasks["one_fix"].len(), 1, "{tasks:?}");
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
        description.contains("Repo: acme/api") && description.contains("Repo: acme/web"),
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
    // Each Fix's own instruction is on the ticket, under that Fix. The web Fix has two places, so
    // it says which one the text was written for.
    for (repo, place) in [
        ("acme/web", "Written for acme/web/src/a.rs:5: "),
        ("acme/api", ""),
    ] {
        assert!(
            description.contains(&format!("What to do: {place}Own instruction for {repo}.")),
            "{repo}: {description}"
        );
    }
    // A Fix is one change with one estimate, however many places it has: the web Fix is medium
    // (8 to 16 hours) at 2 places and the api Fix low (2 to 4) at 1 place.
    assert_eq!(
        ticket["Estimate"], "10 to 20 hours in total for 2 Fixes",
        "{}",
        ticket["Estimate"]
    );
}

#[test]
fn the_estimate_of_several_fixes_is_their_total_and_says_what_is_not_estimated() {
    use crate::report_export::estimate::Total;
    let total = |hours: &[Option<(u32, u32)>]| {
        v::task_estimate(&Total::of(hours.iter().map(|h| (String::new(), *h))))
    };
    assert_eq!(
        total(&[Some((2, 4)), Some((8, 16))]),
        "10 to 20 hours in total for 2 Fixes"
    );
    assert_eq!(
        total(&[Some((2, 4)), None, None]),
        "2 to 4 hours in total for 1 Fix; 2 more Fixes are not yet estimated"
    );
    assert_eq!(total(&[None, None, None]), "not yet estimated");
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
        // Every Task, a Task of one Fix included, is titled as its ticket is (#1024).
        assert_eq!(ticket["Title"], task["title"].as_str().unwrap());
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
pub(super) fn edit_ticket(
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

// ── Round 3 ──────────────────────────────────────────────────────────────────────────────

/// The entries of a package whose rows wait for a decision. The release gate refuses an unsure row
/// nobody has decided, so these packages are zipped without it: the checks under test are the
/// counts check's.
pub(super) fn ungated_entries_of(
    package: &ProductPackage,
) -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    let report = package.report_json.clone();
    let bytes = super::zip_package(package, b"%PDF-1.7 stand-in for the gate tests").unwrap();
    (read_zip_entries(&bytes).unwrap(), report)
}

/// Every surface draws its Tasks from the one list of Fixes of the plan. The Fix of acme/web holds
/// SYN-A-1 (high, its one place accepted) and SYN-B-1 (medium, open) at one place, and SYN-A-1 is
/// also found in acme/api. Counting the accepted rule group, the web Fix's main rule would be
/// SYN-A-1 and it would be one Task with the api Fix; the plan leaves the accepted group out, so its
/// main rule is SYN-B-1 and the two Fixes are two Tasks. The tickets, the counts and the PDF must all
/// say two, or the gate refuses the export.
#[test]
fn a_fix_with_an_accepted_rule_group_is_in_the_same_task_on_every_surface() {
    let mut report = scan_report();
    report.repos = vec!["acme/web".to_string(), "acme/api".to_string()];
    report.findings = vec![
        row("acme/web", "SYN-A-1", "src/a.rs", 5, "high"),
        row("acme/web", "SYN-B-1", "src/a.rs", 5, "medium"),
        row("acme/api", "SYN-A-1", "src/q.rs", 9, "medium"),
    ];
    let sealed = report.clone().seal();
    let mut dispositions = std::collections::HashMap::new();
    for f in sealed
        .findings
        .iter()
        .filter(|f| f.rule_id == "SYN-A-1" && f.repo == "acme/web")
    {
        dispositions.insert(
            crate::report_export::finding_key(f),
            crate::report_export::DispositionWire {
                state: "Ignored".to_string(),
                confirmed_by_client: true,
                reason: "we accept this one".to_string(),
                ..Default::default()
            },
        );
    }
    let (entries, report) = entries_of(package_with_dispositions(report, &dispositions));
    // Anti-vacuity: two Fixes to do.
    assert_eq!(report.counts.fixes.to_do, 2);
    let tasks = inspection(&entries)["tasks"].as_array().unwrap().clone();
    assert_eq!(tasks.len(), 2, "{tasks:?}");
    assert!(tasks.iter().all(|t| t["kind"] == "one_fix"), "{tasks:?}");
    // The tickets, the counts and the PDF section agree.
    assert_eq!(tickets(&entries).len(), 2);
    assert_eq!(report.counts.tasks.total, 2);
    assert_eq!(report.counts.tasks.of_several_fixes, 0);
    let lines: usize = report.tasks.groups.iter().map(|g| g.lines.len()).sum();
    let rolled: usize = report.tasks.rollup.iter().map(|r| r.tasks).sum();
    assert_eq!(lines + rolled, 2, "the PDF section holds both Tasks");
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

/// A Task that holds a Fix waiting for a decision never reads as work to start: its ticket says
/// so first, with the reason, and its Fix order is Needs a decision on the Tasks sheet, never
/// First.
#[test]
fn a_task_holding_a_fix_that_needs_a_decision_says_so_and_is_never_first() {
    let mut report = scan_report();
    report.repos = vec!["acme/web".to_string(), "acme/api".to_string()];
    let mut held = row("acme/api", "SYN-A-1", "src/q.rs", 9, "low");
    held.needs_review = true;
    report.findings = vec![row("acme/web", "SYN-A-1", "src/a.rs", 5, "high"), held];
    let (entries, report) = ungated_entries_of(&package_for(report));
    assert_eq!(
        report.counts.tasks.total, 1,
        "anti-vacuity: one Task of two Fixes"
    );
    assert_eq!(report.counts.problems.needs_decision, 1, "anti-vacuity");
    let ticket = &tickets(&entries)[0];
    assert!(
        ticket["Description"].starts_with("Needs a decision before work starts"),
        "the ticket opens with the decision line: {}",
        ticket["Description"]
    );
    let grid = sheet(&entries, v::TASKS);
    assert_eq!(
        column(&grid, v::H_FIX_ORDER),
        vec![v::FIX_CLASS_NEEDS_DECISION]
    );
    let line = &report.tasks.groups[0].lines[0];
    assert_eq!(line.fix_order, v::FIX_CLASS_NEEDS_DECISION);
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

/// The Tasks sheet's Severity is checked against the Fixes of each Task, and a sheet with no
/// Severity column is refused, never passed.
#[test]
fn the_gate_refuses_a_tasks_sheet_severity_that_is_not_its_fixes_or_is_missing() {
    let (entries, report) = released();
    let name = xlsx_name();
    let tasks_sheet = |p: &super::report::Problem| {
        p.file == name && p.location.starts_with(&format!("sheet \"{}\"", v::TASKS))
    };
    // Every High cell of the workbook reads Critical: the Tasks sheet is refused for it.
    let mut forged = entries.clone();
    forged.insert(
        name.clone(),
        rewrite_xlsx_part(&entries[&name], "xl/sharedStrings.xml", |xml| {
            assert!(xml.contains("<t>High</t>"), "anti-vacuity");
            xml.replace("<t>High</t>", "<t>Critical</t>")
        }),
    );
    let problems = counts_problems(&forged, &report);
    assert!(
        problems
            .iter()
            .any(|p| tasks_sheet(p) && p.message.contains("its Fixes give \"high\"")),
        "{}",
        messages(&problems)
    );
    // The Severity header is gone from every sheet: the Tasks sheet cannot be checked, so it is
    // refused.
    let mut headless = entries.clone();
    headless.insert(
        name.clone(),
        rewrite_xlsx_part(&entries[&name], "xl/sharedStrings.xml", |xml| {
            let header = format!("<t>{}</t>", v::H_SEVERITY);
            assert!(xml.contains(&header), "anti-vacuity");
            xml.replace(&header, "<t>Gravity</t>")
        }),
    );
    let problems = counts_problems(&headless, &report);
    assert!(
        problems
            .iter()
            .any(|p| tasks_sheet(p) && p.message.contains(v::H_SEVERITY)),
        "{}",
        messages(&problems)
    );
}

/// Two Fixes of one Task, one of which needs a decision: each such Fix keeps its own lead line and
/// reason, and the ticket opens with it.
#[test]
fn a_multi_fix_ticket_keeps_the_lead_line_and_the_reason_of_each_fix_that_needs_a_decision() {
    let mut report = scan_report();
    report.repos = vec!["acme/web".to_string(), "acme/api".to_string()];
    let mut held = row("acme/api", "SYN-A-1", "src/q.rs", 9, "low");
    held.needs_review = true;
    report.findings = vec![row("acme/web", "SYN-A-1", "src/a.rs", 5, "high"), held];
    let (entries, _) = ungated_entries_of(&package_for(report));
    let description = tickets(&entries)[0]["Description"].clone();
    let lead = description.split("\n\n").next().unwrap();
    assert!(
        lead.starts_with("Needs a decision before work starts: ")
            && lead.trim_end().ends_with(|c: char| c != ':' && c != ' '),
        "the lead line carries a reason: {lead}"
    );
    // The lead line names the Fix that waits, one of the Task's two Fixes.
    let ids = fix_ids(&inspection(&entries)["tasks"][0]);
    assert_eq!(ids.len(), 2, "anti-vacuity: one Task of two Fixes");
    assert_eq!(
        ids.iter().filter(|id| lead.contains(id.as_str())).count(),
        1,
        "{lead}"
    );
}

/// The PDF lists the most serious Tasks when the cap cuts: every critical before a high, kept in
/// plan order, and the line that says how many are on the sheet counts the rest.
#[test]
fn the_pdf_cap_cuts_the_less_severe_tasks_first() {
    use crate::report_export::{counts::ReportCounts, TaskLineJson, PDF_MAX_TASK_LINES};
    let line = |n: usize, severity: &str| TaskLineJson {
        task_id: format!("task-{n}"),
        title: format!("Task {n}"),
        severity: severity.to_string(),
        area: "Security".to_string(),
        fixes: 1,
        repos: vec!["acme/web".to_string()],
        covers: String::new(),
        fix_order: "First".to_string(),
    };
    // A high Task first in plan order, then a critical one after the cap's worth of highs.
    let mut lines: Vec<TaskLineJson> = (0..PDF_MAX_TASK_LINES).map(|n| line(n, "High")).collect();
    lines.push(line(PDF_MAX_TASK_LINES, "Critical"));
    let section = crate::report_export::tasks_section_of(lines, &ReportCounts::default());
    let shown: Vec<&TaskLineJson> = section.groups.iter().flat_map(|g| &g.lines).collect();
    assert_eq!(shown.len(), PDF_MAX_TASK_LINES);
    assert!(
        shown.iter().any(|l| l.severity == "Critical"),
        "the critical Task is not cut"
    );
    assert_eq!(
        shown[0].task_id, "task-0",
        "the Tasks kept stay in plan order"
    );
    assert_eq!(
        section.more_line,
        v::more_in_sheet(1, v::TASKS),
        "{}",
        section.more_line
    );
}

/// With no Task listed above it, the roll-up does not call its Tasks "other".
#[test]
fn the_roll_up_intro_says_other_only_when_tasks_are_listed_above_it() {
    assert!(v::rollup_intro(3, 2).starts_with("3 other Tasks are medium or low"));
    assert!(v::rollup_intro(3, 0).starts_with("3 Tasks are medium or low"));
    assert!(v::rollup_intro(1, 0).starts_with("1 Task is medium or low"));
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
         repos. Counted once, at its highest severity. A Task is one ticket in \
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

/// #616 and #696: a Task of one rule is named by the rule its Fixes count under. A Fix whose only
/// row in its repository was fitted to a library rule has the library rule as its main rule, so
/// the Task is of that rule, and the gate's check of the Task reads each row's counted rule, not
/// the made-up id the row keeps.
#[test]
fn a_task_of_one_rule_holds_a_fix_whose_row_was_fitted_to_that_rule() {
    use crate::rule_fit::{FitBy, FitOutcome, RuleFitBlock, RuleFitDecision};
    const RULE: &str = "ARCH-UNBOUNDED-QUERY-1";
    const MADE_UP: &str = "AI-PAGINATION-ABSENT";
    let mut report = scan_report();
    report.repos = vec!["acme/web".to_string(), "acme/api".to_string()];
    report.findings = vec![
        row("acme/web", RULE, "src/list.rs", 61, "medium"),
        row("acme/api", MADE_UP, "src/orders.rs", 40, "medium"),
    ];
    report.assign_site_keys();
    let mut block = RuleFitBlock::default();
    block.set(RuleFitDecision {
        invented_id: MADE_UP.to_string(),
        outcome: FitOutcome::Fit,
        rule_id: RULE.to_string(),
        proposed: String::new(),
        reason: "the finding is what the rule is about".to_string(),
        by: FitBy::Model,
        model: "claude-sonnet-5-5".to_string(),
        effort: "medium".to_string(),
    });
    crate::rule_fit::finish(&mut report, block, None);
    let (entries, released) = entries_of(package_for(report));
    let same = &tasks_by_kind(&entries)["same_rule"];
    assert_eq!(same.len(), 1, "{same:?}");
    assert_eq!(same[0]["rule_id"], RULE);
    assert_eq!(fix_ids(&same[0]).len(), 2);
    let problems = counts_problems(&entries, &released);
    assert!(
        !problems.iter().any(|p| p.message.contains("of one rule")),
        "{}",
        messages(&problems)
    );
}
