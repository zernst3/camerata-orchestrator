//! Every surface of one package says the same of a rule (#1772): how many places it was found in,
//! and what of its check ran.
//!
//! One report over two repos holds the cases that read differently before: a problem beside a
//! followed convention in the other repo and beside a repo with no single way, two problems of one
//! rule on one line, two rules on one line, three departures of which the reviewer ruled one out
//! beside a problem that a fixed check found, two places of one fix of which one is an accepted
//! risk, a problem that an outside tool cites on a line nearby, two advisories of one package in one
//! lockfile, a problem beside a file that was not read, and the rules of an outside tool that is off, with and without a problem from the
//! model and one nobody read. The PDF's data, the workbook, the
//! JSON, the CSV and the tickets come from it as a client gets them, and the run's own code writes
//! what the tool left behind.
//!
//! Every number of places is compared with the length of the list a client can count from the rows
//! of `json/inspection.json` and `json/dependencies.json` ([`Listed`]): the places found, or the places to do.
//!
//! Synthetic code only.

use std::collections::{BTreeMap, HashMap, HashSet};

use camerata_api_types::audit::{
    ConventionObservedKind, DeviationKind, FindingKind, NoConventionKind,
};
use serde_json::Value;

use super::client_reading_tests::{csv_rows, json_of, of_rule, rules_files_rows, sheet, Row};
use super::fix_heading_tests::{library, problem, report_of};
use super::tasks_tests::{inspection, tickets};
use super::tests::client_options;
use super::*;
use crate::dep_audit::DEP_AUDIT_RULE_ID;
use crate::onboard::{CoverageNote, Finding, ScanReport, PRODUCED_TIER_CAPTURE};
use crate::report_export::{
    build_report_json, finding_key, render_data_json, DispositionWire, ReviewedReport,
};
use crate::scan_ledger::RuleTier;
use crate::xlsx_export::vocabulary as v;

const API: &str = "acme/api";
const WEB: &str = "acme/web";

/// One repo follows a way everywhere, the other has one problem.
const WAYS: &str = "SQL-PRIVILEGED-WRITE-AUDIT-1";
/// One repo has no single way, the other has one problem, on the line of the problem of [`WAYS`].
const NO_WAY: &str = "ARCH-API-VERSIONING-1";
/// Two problems on one line of one repo.
const ONE_LINE: &str = "ARCH-SERVER-AUTHZ-1";
/// A problem, and a file that was not read, in one repo.
const UNREAD: &str = "FIREBASE-RULES-OPEN-1";
/// Three departures in one repo, of which the reviewer ruled one out, and a problem that a fixed
/// check found, which departs from nothing.
const DEPARTS: &str = "ARCH-TYPED-PATH-PARAMS-1";
/// One fix with two places in one repo, of which the reviewer accepted one as a risk.
const ACCEPTED: &str = "ARCH-BOUNDED-LIST-READS-1";
/// Our own check on line 10, and an outside tool that cites line 12, in one row.
const NEARBY: &str = "SEC-NO-RAW-SQL-CONCAT-1";
/// Rules of ESLint, which is off: a model read the code for the first two.
const TOOL_FOUND: &str = "JAVASCRIPT-STRICT-EQUALITY-1";
const TOOL_NOTHING: &str = "JAVASCRIPT-NO-VAR-1";
const TOOL_UNREAD: &str = "JAVASCRIPT-CONST-DEFAULT-1";

const RULES: [&str; 10] = [
    WAYS,
    NO_WAY,
    ONE_LINE,
    UNREAD,
    DEPARTS,
    ACCEPTED,
    NEARBY,
    TOOL_FOUND,
    TOOL_NOTHING,
    TOOL_UNREAD,
];

fn by_the_model(repo: &str, rule: &str, path: &str, line: usize, heading: &str) -> Finding {
    let mut f = problem(rule, path, line, "medium", heading, Some("Put it right."));
    f.repo = repo.to_string();
    f.snippet = heading.to_string();
    f.captures
        .insert(PRODUCED_TIER_CAPTURE.to_string(), "semantic".to_string());
    f
}

const HABIT: &str = "Typed values at the boundary";

/// One of the three departures of [`DEPARTS`], as the run counted them.
fn departure(line: usize) -> Finding {
    let mut f = by_the_model(API, DEPARTS, "src/d.ts", line, "The handler parses the id");
    f.snippet = format!("parse(id_{line})");
    f.kind = Some(FindingKind::Deviation(DeviationKind {
        deviating_sites: 3,
        assessed_sites: Some(9),
        convention_option_id: Some("typed-extraction".to_string()),
        convention_label: HABIT.to_string(),
        standard_source: None,
        differs_from_default: None,
        following_sites: Some(6),
    }));
    f
}

/// The line of the departure the reviewer ruled out.
const RULED_OUT_LINE: usize = 30;

/// One of the two places of [`ACCEPTED`].
fn unbounded(line: usize) -> Finding {
    let mut f = by_the_model(API, ACCEPTED, "src/e.ts", line, "The list has no limit");
    f.snippet = format!("list(page_{line})");
    f
}

/// The line of the place whose risk the reviewer accepted.
const ACCEPTED_LINE: usize = 60;

/// A problem of `rule` that a fixed check found in [`API`].
fn by_a_check(rule: &str, path: &str, line: usize, heading: &str) -> Finding {
    let mut f = problem(rule, path, line, "medium", heading, Some("Put it right."));
    f.repo = API.to_string();
    f
}

/// One of the two advisories of one package in the lockfile of [`API`]: two rows, one place.
fn advisory(id: &str) -> Finding {
    let mut f = Finding {
        repo: API.to_string(),
        path: "package-lock.json".to_string(),
        rule_id: DEP_AUDIT_RULE_ID.to_string(),
        severity: "high".to_string(),
        snippet: "acme-parser@1.0.0".to_string(),
        detail: format!("{id} affects acme-parser@1.0.0"),
        status: "active".to_string(),
        kind: Some(FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.captures.insert("advisory".to_string(), id.to_string());
    let fixed = ("osv_fixed_version".to_string(), "2.0.0".to_string());
    f.captures.extend([fixed]);
    f
}

fn the_report(corpus: &camerata_rules::RuleSet) -> ScanReport {
    let mut followed = by_the_model(API, WAYS, "db/a.sql", 4, "Role changes are recorded");
    followed.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
        convention_option_id: "one".to_string(),
        convention_label: "One way".to_string(),
        standard_source: None,
        differs_from_default: None,
        other_places: 0,
        open_places: 0,
        checked_places: None,
    }));
    let mut no_way = by_the_model(API, NO_WAY, "", 0, "Several ways are in use");
    no_way.severity = "info".to_string();
    no_way.fix_specific = None;
    no_way.kind = Some(FindingKind::NoConvention(NoConventionKind {
        observed_options: Vec::new(),
        left_to_client: true,
    }));
    let mut nearby = by_a_check(NEARBY, "src/f.ts", 10, "A value is put into the SQL text");
    nearby.flagged_by.push(crate::review_tree::FlaggedBy {
        rule_id: NEARBY.to_string(),
        tool: Some("semgrep".to_string()),
        site_key: "acme/api:src/f.ts:12".to_string(),
        path: "src/f.ts".to_string(),
        line: 12,
    });
    let mut findings = vec![
        followed,
        no_way,
        by_the_model(WEB, NO_WAY, "db/roles.sql", 12, "A route has no version"),
        by_the_model(
            WEB,
            WAYS,
            "db/roles.sql",
            12,
            "A role change is not recorded",
        ),
        by_the_model(API, ONE_LINE, "src/a.ts", 3, "Orders are open"),
        by_the_model(API, ONE_LINE, "src/a.ts", 3, "The export is open too"),
        by_the_model(API, TOOL_FOUND, "src/b.ts", 7, "Two types are compared"),
        departure(10),
        departure(20),
        departure(RULED_OUT_LINE),
        by_a_check(DEPARTS, "src/d.ts", 40, "The id is not checked"),
        unbounded(50),
        unbounded(ACCEPTED_LINE),
        nearby,
        advisory("GHSA-0001"),
        advisory("GHSA-0002"),
    ];
    let unread = rules_files_rows();
    assert_eq!(unread.len(), 2, "one problem, one unread file");
    findings.extend(unread.into_iter().map(|f| Finding {
        repo: API.to_string(),
        ..f
    }));
    let mut report = report_of(findings);
    report.repos = vec![API.to_string(), WEB.to_string()];
    report.provenance.audited_rule_ids = RULES.map(str::to_string).to_vec();
    let l = &mut report.ledger;
    let semantic = RuleTier::Semantic;
    l.record_rule(API, WAYS, semantic, true, None, 7, 1);
    l.record_rule(WEB, WAYS, semantic, true, None, 7, 1);
    l.record_rule(API, NO_WAY, semantic, true, None, 7, 1);
    l.record_rule(WEB, NO_WAY, semantic, true, None, 7, 1);
    l.record_rule(API, ONE_LINE, semantic, true, None, 7, 2);
    l.record_rule(WEB, ONE_LINE, semantic, true, None, 7, 0);
    l.record_rule(API, DEPARTS, semantic, true, None, 7, 4);
    l.record_rule(WEB, DEPARTS, semantic, true, None, 7, 0);
    l.record_rule(API, ACCEPTED, semantic, true, None, 7, 2);
    l.record_rule(WEB, ACCEPTED, semantic, true, None, 7, 0);
    l.record_rule(API, NEARBY, RuleTier::Deterministic, true, None, 7, 1);
    l.record_rule(WEB, NEARBY, RuleTier::Deterministic, true, None, 7, 0);
    l.record_rule(API, UNREAD, RuleTier::Architectural, true, None, 7, 2);
    let no_file = "no file in this inspection's file set is one this rule applies to";
    l.record_rule(
        WEB,
        UNREAD,
        RuleTier::Architectural,
        false,
        Some(no_file.to_string()),
        0,
        0,
    );
    for repo in [API, WEB] {
        for rule in [TOOL_FOUND, TOOL_NOTHING, TOOL_UNREAD] {
            l.record_rule(repo, rule, RuleTier::ExternalTool, true, None, 7, 0);
        }
        l.record_rule(repo, TOOL_NOTHING, semantic, true, None, 7, 0);
        let found = usize::from(repo == API);
        l.record_rule(repo, TOOL_FOUND, semantic, true, None, 7, found);
        report.coverage_notes.push(CoverageNote {
            tool: "eslint".to_string(),
            message: "disabled via the project's settings".to_string(),
            repo: Some(repo.to_string()),
            tool_failed: false,
        });
    }
    let started: HashMap<String, HashSet<&'static str>> = HashMap::new();
    crate::reconcile_external_tool_ledger(&mut report, &started, Some(corpus));
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    report
}

/// The package of the report with the two rulings, and its files as the zip holds them.
fn the_package(corpus: &camerata_rules::RuleSet) -> (ProductPackage, BTreeMap<String, Vec<u8>>) {
    let report = the_report(corpus);
    let ruled = DispositionWire {
        state: "FalsePositive".to_string(),
        reason: "The framework parses this one".to_string(),
        ..DispositionWire::default()
    };
    let accepted = DispositionWire {
        state: "Ignored".to_string(),
        confirmed_by_client: true,
        reason: "The list never grows".to_string(),
        ..DispositionWire::default()
    };
    let ruled = HashMap::from([
        (finding_key(&departure(RULED_OUT_LINE)), ruled),
        (finding_key(&unbounded(ACCEPTED_LINE)), accepted),
    ]);
    let reviewed = ReviewedReport::unreviewed(&report.seal(), &ruled);
    let options = client_options();
    let pdf = b"%PDF-1.7 stand-in for the gate tests".to_vec();
    let json = build_report_json(&reviewed, Some(corpus), &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed,
        Some(corpus),
        &options,
        "acme",
        (json, data, pdf.clone()),
    )
    .expect("the package assembles");
    let bytes = zip_package(&package, &pdf).expect("the zip");
    let entries = read_zip_entries(&bytes).expect("the zip reads");
    (package, entries)
}

/// Whether a row of the machine files names a problem at a place.
fn problem_kind(kind: &str) -> bool {
    !matches!(
        kind,
        "convention_observed" | "no_convention" | "not_assessed"
    )
}

/// One problem of `json/inspection.json` with the places its row names, read from the file as a
/// client can: the row's own and those of the sources that cite another line.
struct Listed {
    rule: String,
    fix: String,
    /// The rule group of the row, and what it is under.
    groups: Vec<String>,
    accepted: bool,
    places: Vec<String>,
}

fn listed(entries: &BTreeMap<String, Vec<u8>>) -> Vec<Listed> {
    let doc = inspection(entries);
    let deps: Value = serde_json::from_slice(&entries["json/dependencies.json"]).unwrap();
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let parent: HashMap<String, String> = doc["tree"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (text(&n["id"]), text(&n["parent"])))
        .collect();
    let problems = doc["findings"].as_array().unwrap().iter();
    let problems = problems.chain(deps.as_array().unwrap());
    problems
        .filter(|r| problem_kind(&text(&r["kind"])))
        .map(|r| {
            // An advisory has no line: its place is its package in the lockfile.
            let at = |of: &Value| {
                let line = [&of["line"], &of["package"]].map(Value::to_string);
                format!(
                    "{} {} {}",
                    text(&r["repo"]),
                    text(&of["path"]),
                    line.concat()
                )
            };
            let sources = r["flagged_by"].as_array().into_iter().flatten();
            let mut groups = vec![text(&r["group"])];
            while let Some(up) = parent.get(groups.last().unwrap()).filter(|p| !p.is_empty()) {
                groups.push(up.clone());
            }
            Listed {
                rule: text(&r["rule_id"]),
                fix: text(&r["fix_id"]),
                groups,
                accepted: r["disposition_kind"] == "Ignored",
                places: std::iter::once(at(r)).chain(sources.map(at)).collect(),
            }
        })
        .collect()
}

/// The list "found": each place of the problems `of` picks once, accepted risks included.
fn found(rows: &[Listed], of: impl Fn(&Listed) -> bool) -> HashSet<&str> {
    rows.iter()
        .filter(|r| of(r))
        .flat_map(|r| r.places.iter().map(String::as_str))
        .collect()
}

/// The list "to do": the same without the accepted risks.
fn to_do(rows: &[Listed], of: impl Fn(&Listed) -> bool) -> HashSet<&str> {
    found(rows, |r| !r.accepted && of(r))
}

const OFF: &str = "The ESLint check did not run: it was turned off for this inspection.";
const MORE: &str = "The ESLint check did not run. The finding under this rule came from another \
                    check, so there may be more.";
const READ: &str = "A model read the code for this rule.";
const SEE: &str = "Not fully checked, see the Not checked sheet";

/// How many places each rule was found in, and how many are still to do.
const PLACES: [(&str, usize, usize); 10] = [
    (WAYS, 1, 1),
    (NO_WAY, 1, 1),
    (ONE_LINE, 1, 1),
    (UNREAD, 1, 1),
    (DEPARTS, 3, 3),
    (ACCEPTED, 2, 1),
    (NEARBY, 2, 2),
    (TOOL_FOUND, 1, 1),
    (TOOL_NOTHING, 0, 0),
    (TOOL_UNREAD, 0, 0),
];

/// The two lists of every rule are as long as [`PLACES`] says.
#[tokio::test]
async fn the_rows_of_the_package_list_the_places_of_every_rule() {
    let corpus = library().await;
    let (_, entries) = the_package(&corpus);
    let rows = listed(&entries);
    let said = PLACES.map(|(rule, ..)| {
        let of = |r: &Listed| r.rule == rule;
        (rule, found(&rows, of).len(), to_do(&rows, of).len())
    });
    assert_eq!(said, PLACES);
}

#[tokio::test]
async fn every_surface_gives_the_same_number_of_places_for_a_rule() {
    let corpus = library().await;
    let (package, entries) = the_package(&corpus);
    let mut wrong = Vec::new();
    let mut hold = |surface: &str, rule: &str, got: usize, want: usize| {
        if got != want {
            wrong.push(format!("{surface}, {rule}: {got}, not {want}"));
        }
    };
    let checked = sheet(&package, v::RULES_CHECKED);
    let problems = sheet(&package, v::ALL_PROBLEMS);
    let coverage: Value = serde_json::from_slice(&entries["json/coverage.json"]).unwrap();
    let coverage_csv = csv_rows(&entries, "csv/coverage.csv");
    let rows = listed(&entries);
    let all_csv = csv_rows(&entries, "csv/all-findings.csv");
    for rule in RULES {
        let want = found(&rows, |r| r.rule == rule).len();
        // The headline of Rules checked, and the lines of its repos added up.
        let result = &of_rule(&checked, v::H_RULE_ID, rule)[v::H_RESULT];
        let number = |line: &str| -> usize {
            let words: Vec<&str> = line.split([' ', ',']).collect();
            words
                .windows(2)
                .find(|w| w[1].starts_with("place"))
                .map_or(0, |w| w[0].parse().unwrap())
        };
        let mut lines = result.lines();
        hold("Rules checked", rule, number(lines.next().unwrap()), want);
        hold(
            "Rules checked, its repos",
            rule,
            lines.map(number).sum(),
            want,
        );
        // The coverage files.
        let row = json_of(&coverage, rule);
        let count = row["findings_count"].as_u64().unwrap() as usize;
        hold("coverage.json", rule, count, want);
        let count = of_rule(&coverage_csv, "rule_id", rule)["findings_count"].parse();
        hold("coverage.csv", rule, count.unwrap(), want);
        // The Places column, over the rows of the rule.
        let places = problems
            .iter()
            .filter(|r| r[v::H_RULE_IDS].split(", ").any(|id| id == rule))
            .map(|r| r[v::H_PLACES].parse::<usize>().unwrap());
        hold("All problems", rule, places.sum(), want);
        let places: HashMap<String, usize> = all_csv
            .iter()
            .filter(|r| r["rule_id"] == rule && problem_kind(&r["kind"]))
            .map(|r| {
                let at = format!("{} {} {}", r["repo"], r["path"], r["line"]);
                (at, r["site_count"].parse().unwrap())
            })
            .collect();
        hold("all-findings.csv", rule, places.values().sum(), want);
    }
    // The rules the services differ on, in the PDF and on the sheet.
    let title = |rule: &str| corpus.get_by_id(rule).unwrap().title.clone();
    let patterns = package
        .report_json
        .patterns_across_services
        .as_ref()
        .unwrap();
    let mut lines = patterns.summary_lines.clone();
    lines.sort();
    let mut want = [
        format!("{}: acme/api 1 place; acme/web clean", title(ONE_LINE)),
        format!("{}: acme/api clean; acme/web 1 place", title(WAYS)),
        format!("{}: acme/api 3 places; acme/web clean", title(DEPARTS)),
        format!("{}: acme/api 2 places; acme/web clean", title(ACCEPTED)),
        format!("{}: acme/api 2 places; acme/web clean", title(NEARBY)),
    ];
    want.sort();
    if lines != want {
        wrong.push(format!("the PDF's services: {lines:?}, not {want:?}"));
    }
    let services = sheet(&package, v::PATTERNS_ACROSS_SERVICES);
    for (rule, api, web) in [
        (WAYS, "Clean", "1 place"),
        (ONE_LINE, "1 place", "Clean"),
        (DEPARTS, "3 places", "Clean"),
        (ACCEPTED, "2 places", "Clean"),
        (NEARBY, "2 places", "Clean"),
    ] {
        let row = of_rule(&services, v::H_RULE_ID, rule);
        if (row[API].as_str(), row[WEB].as_str()) != (api, web) {
            wrong.push(format!("Patterns across services, {rule}: {row:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The Fix plan, the Tasks, the tickets and the task list of the JSON: every fix and every task has
/// as many places as its list "to do" is long.
#[tokio::test]
async fn every_fix_and_every_task_has_the_places_that_are_to_do() {
    let corpus = library().await;
    let (package, entries) = the_package(&corpus);
    let doc = inspection(&entries);
    let rows = listed(&entries);
    assert!(
        rows.iter()
            .any(|r| r.places[0].contains("package-lock.json")),
        "the advisories are listed"
    );
    let of_fixes = |ids: &str| to_do(&rows, |r| ids.split_whitespace().any(|id| id == r.fix)).len();
    let mut said: Vec<(String, String, usize)> = Vec::new();
    for (name, ids, table) in [
        (v::FIX_PLAN, v::H_FIX_ID, sheet(&package, v::FIX_PLAN)),
        (v::TASKS, v::H_FIX_IDS, sheet(&package, v::TASKS)),
        ("the tickets", v::H_FIX_IDS, tickets(&entries)),
    ] {
        for row in table.iter().filter(|r| !r[ids].is_empty()) {
            said.push((
                format!("{name}, {}", row[ids]),
                row[v::H_PLACES].clone(),
                of_fixes(&row[ids]),
            ));
        }
    }
    for t in doc["tasks"].as_array().unwrap() {
        let ids: Vec<&str> = t["fix_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap())
            .collect();
        let ids = ids.join(" ");
        let want = of_fixes(&ids);
        said.push((format!("the JSON, {ids}"), t["places"].to_string(), want));
    }
    assert!(said.len() > 4 * 6, "{}", said.len());
    let wrong: Vec<String> = said
        .iter()
        .filter(|(_, said, want)| *said != want.to_string())
        .map(|(at, said, want)| format!("{at}: {said}, not {want}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Folders on the Fix plan: the places to do of the fix, by folder. Two advisories of one package in
/// one lockfile are one place at the top level, and a line that a second source cites is one more.
#[tokio::test]
async fn the_folders_of_a_fix_hold_the_places_that_are_to_do() {
    let corpus = library().await;
    let (package, entries) = the_package(&corpus);
    let rows = listed(&entries);
    let mut said = Vec::new();
    let mut want = Vec::new();
    for row in sheet(&package, v::FIX_PLAN) {
        let mut folders: BTreeMap<String, usize> = BTreeMap::new();
        for at in to_do(&rows, |r| r.fix == row[v::H_FIX_ID]) {
            let (repo, at) = at.split_once(' ').unwrap();
            let folder = at.split_once('/').map_or("(top level)", |(dir, _)| dir);
            *folders.entry(format!("{repo}/{folder}")).or_default() += 1;
        }
        let folders: Vec<String> = folders.iter().map(|(f, n)| format!("{f} ({n})")).collect();
        want.push(folders.join("\n"));
        said.push(row[v::H_FOLDERS].clone());
    }
    assert!(want.contains(&"acme/api/(top level) (1)".to_string()));
    assert!(want.contains(&"acme/api/src (2)".to_string()));
    assert_eq!(said, want);
}

/// How problems were grouped: every area, rule, rule group and fix has as many places as its list
/// "to do" is long, so a fix has as many as the Fix plan and its ticket say.
#[tokio::test]
async fn the_grouping_sheet_counts_the_places_that_are_to_do() {
    let corpus = library().await;
    let (package, entries) = the_package(&corpus);
    let grouped = sheet(&package, v::HOW_PROBLEMS_WERE_GROUPED);
    let doc = inspection(&entries);
    let rows = listed(&entries);
    let mut wrong = Vec::new();
    for n in doc["tree"]["nodes"].as_array().unwrap() {
        let id = n["id"].as_str().unwrap();
        let want = to_do(&rows, |r| r.fix == id || r.groups.iter().any(|g| g == id)).len();
        let said = &of_rule(&grouped, v::H_GROUP_ID, id)[v::H_PLACES];
        if *said != want.to_string() {
            wrong.push(format!("{id}: {said}, not {want}"));
        }
    }
    for (rule, _, to_do) in PLACES.into_iter().filter(|(_, n, _)| *n > 0) {
        let row = of_rule(&grouped, v::H_GROUP_ID, &format!("rule:{rule}"));
        let ruled = usize::from(rule == DEPARTS).to_string();
        let said = (&row[v::H_PLACES], &row[v::H_RULED_OUT_COUNT]);
        if said != (&to_do.to_string(), &ruled) {
            wrong.push(format!(
                "{rule}: {said:?}, not {to_do} and {ruled} ruled out"
            ));
        }
    }
    let mut rules_of_fix: HashMap<&str, HashSet<&str>> = HashMap::new();
    for r in &rows {
        rules_of_fix.entry(&r.fix).or_default().insert(&r.rule);
    }
    let two_rules = rules_of_fix.values().filter(|rules| rules.len() == 2);
    assert_eq!(
        two_rules.count(),
        1,
        "one fix answers two rules on one line"
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Three departures, one of them ruled out, beside a problem of a fixed check that departs from
/// nothing: two are left, as many as stand under "Where", wherever the number is printed.
#[tokio::test]
async fn a_departure_the_reviewer_ruled_out_is_counted_nowhere() {
    let corpus = library().await;
    let (package, entries) = the_package(&corpus);
    let departures = sheet(&package, v::DEPARTURES);
    let row = of_rule(&departures, v::H_RULE_ID, DEPARTS);
    let coverage: Value = serde_json::from_slice(&entries["json/deviations.json"]).unwrap();
    let pdf = &package.report_json.conventions;
    let mut said = vec![
        ("the sheet", row[v::H_PLACES_DEPARTING].clone()),
        ("places checked", row[v::H_PLACES_CHECKED].clone()),
        ("its note", row[v::H_CONVENTION_SOURCE].clone()),
        ("where", row[v::H_WHERE].clone()),
        (
            "deviations.json",
            json_of(&coverage, DEPARTS)["deviating_sites"].to_string(),
        ),
        (
            "deviations.csv",
            of_rule(
                &csv_rows(&entries, "csv/deviations.csv"),
                "rule_id",
                DEPARTS,
            )["deviating_sites"]
                .clone(),
        ),
        ("the PDF's line", pdf.departures.join("|")),
        ("the PDF's sum", pdf.departures_line.clone()),
    ];
    let area = &row[v::H_AREA];
    let line = format!("{area}: {HABIT} (2 of 9 places)");
    let mut want = vec![
        ("the sheet", "2"),
        ("places checked", "9"),
        (
            "its note",
            "Observed in your code: 6 of 9 places follow it. 2 places depart.",
        ),
        ("where", "acme/api/src/d.ts:10\nacme/api/src/d.ts:20"),
        ("deviations.json", "2"),
        ("deviations.csv", "2"),
        ("the PDF's line", line.as_str()),
        (
            "the PDF's sum",
            "1 departure from a convention your code mostly follows, in 1 area (2 places).",
        ),
    ];
    // The rows of the machine files repeat the number.
    for name in ["csv/all-findings.csv", "csv/false-positives.csv"] {
        for r in csv_rows(&entries, name) {
            if r["rule_id"] == DEPARTS && r["kind"] == "deviation" {
                said.push((name, r["deviating_sites"].clone()));
                want.push((name, "2"));
            }
        }
    }
    assert_eq!(said.len(), 11, "two open rows and the one ruled out");
    assert_eq!(row[v::H_WHERE].lines().count(), 2, "the list");
    let said: Vec<(&str, &str)> = said.iter().map(|(at, t)| (*at, t.as_str())).collect();
    assert_eq!(said, want);
}

/// The whole Result of every rule.
#[tokio::test]
async fn the_result_of_every_rule_reads_in_full() {
    let corpus = library().await;
    let (package, _) = the_package(&corpus);
    let off_here = "Not fully checked: a model read the code for this rule. The ESLint check did \
                    not run: it was turned off for this inspection.";
    let nobody = "Not reviewed: the ESLint check did not run: it was turned off for this \
                  inspection.";
    let want: BTreeMap<&str, String> = [
        (
            WAYS,
            "Found 1 place\nacme/api: Clean\nacme/web: 1 place".to_string(),
        ),
        (
            NO_WAY,
            "Found 1 place\nacme/api: No single way\nacme/web: 1 place".to_string(),
        ),
        (
            ONE_LINE,
            "Found 1 place\nacme/api: 1 place\nacme/web: Clean".to_string(),
        ),
        (
            DEPARTS,
            "Found 3 places\nacme/api: 3 places\nacme/web: Clean".to_string(),
        ),
        (
            ACCEPTED,
            "Found 2 places\nacme/api: 2 places\nacme/web: Clean".to_string(),
        ),
        (
            NEARBY,
            "Found 2 places\nacme/api: 2 places\nacme/web: Clean".to_string(),
        ),
        (
            UNREAD,
            format!(
                "Found 1 place\n{SEE}\nacme/api: 1 place, not fully checked\nacme/web: Not \
                 applicable: no file in this inspection's file set is one this rule applies to"
            ),
        ),
        (
            TOOL_FOUND,
            format!(
                "Found 1 place\n{SEE}\nacme/api: 1 place, not fully checked\nacme/web: {off_here}"
            ),
        ),
        (
            TOOL_NOTHING,
            format!("{SEE}\nacme/api: {off_here}\nacme/web: {off_here}"),
        ),
        (
            TOOL_UNREAD,
            format!("{SEE}\nacme/api: {nobody}\nacme/web: {nobody}"),
        ),
    ]
    .into();
    let checked = sheet(&package, v::RULES_CHECKED);
    let said: BTreeMap<&str, String> = RULES
        .into_iter()
        .map(|rule| {
            let row = of_rule(&checked, v::H_RULE_ID, rule);
            (rule, row[v::H_RESULT].clone())
        })
        .collect();
    assert_eq!(said, want);
}

/// What of a rule's check ran, on every surface that says it: the Not checked sheet's rows of the
/// rules and of the tool, the PDF's two lists, the machine files.
#[tokio::test]
async fn every_surface_says_the_same_of_a_tool_that_is_off() {
    let corpus = library().await;
    let (package, entries) = the_package(&corpus);
    let want_of_rules = [
        (TOOL_FOUND, "Rule checked in part", format!("{READ} {MORE}")),
        (
            TOOL_NOTHING,
            "Rule checked in part",
            format!("{READ} {OFF}"),
        ),
        (TOOL_UNREAD, "Rule not run", OFF.to_string()),
    ];
    let rows = sheet(&package, v::NOT_CHECKED);
    let how = sheet(&package, v::RULES_CHECKED);
    let coverage: Value = serde_json::from_slice(&entries["json/coverage.json"]).unwrap();
    for (rule, gap, why) in &want_of_rules {
        let row = of_rule(&rows, v::H_RULE_ID, rule);
        assert_eq!((&row[v::H_GAP], &row[v::H_WHY]), (&gap.to_string(), why));
        let of_pdf: Vec<&str> = package
            .report_json
            .rules_not_run
            .iter()
            .filter(|r| r.rule_id == *rule)
            .map(|r| r.reason.as_str())
            .collect();
        assert_eq!(of_pdf, [why.as_str()]);
        let by_model = *gap == "Rule checked in part";
        let how = &of_rule(&how, v::H_RULE_ID, rule)[v::H_HOW_WE_CHECKED];
        let want = if by_model {
            "Model-reviewed"
        } else {
            "Not checked"
        };
        assert_eq!(how, want, "{rule}");
        assert_eq!(json_of(&coverage, rule)["how_checked"], want);
    }

    // The tool's own lines: the same list in the PDF's summary, its method part and the sheet.
    let mut want_of_tool = [
        format!("The ESLint check on acme/api, {TOOL_FOUND}: {READ} {MORE}"),
        format!(
            "The ESLint check did not run on acme/api: it was turned off for this inspection. It \
             covers 2 rules: {TOOL_UNREAD} and {TOOL_NOTHING}. A model read the code for \
             {TOOL_NOTHING}."
        ),
        format!(
            "The ESLint check did not run on acme/web: it was turned off for this inspection. It \
             covers 3 rules: {TOOL_UNREAD}, {TOOL_NOTHING} and {TOOL_FOUND}. A model read the \
             code for {TOOL_NOTHING} and {TOOL_FOUND}."
        ),
    ];
    want_of_tool.sort();
    let of_eslint = |lines: Vec<&String>| -> Vec<String> {
        let mut lines: Vec<String> = lines
            .into_iter()
            .filter(|l| l.contains("ESLint"))
            .cloned()
            .collect();
        lines.sort();
        lines
    };
    let json = &package.report_json;
    let of_sheet: Vec<&String> = rows
        .iter()
        .filter(|r| r[v::H_GAP] == v::GAP_TOOL_NOTE)
        .map(|r| &r[v::H_WHAT])
        .collect();
    for (surface, lines) in [
        (
            "the PDF's summary",
            json.executive_summary.failed_passes.iter().collect(),
        ),
        (
            "the PDF's method part",
            json.methodology.failed_passes.iter().collect(),
        ),
        ("the Not checked sheet", of_sheet),
    ] {
        assert_eq!(of_eslint(lines), want_of_tool, "{surface}");
    }
}

/// Every text of the package that names a rule a model read, wherever it stands: none says that the
/// rule was not reviewed or did not run.
#[tokio::test]
async fn no_text_of_the_package_calls_a_rule_a_model_read_not_reviewed() {
    let corpus = library().await;
    let (package, entries) = the_package(&corpus);
    let titles: Vec<String> = [TOOL_FOUND, TOOL_NOTHING]
        .iter()
        .map(|r| corpus.get_by_id(r).unwrap().title.clone())
        .collect();
    let names_one = |text: &str| {
        text.contains(TOOL_FOUND)
            || text.contains(TOOL_NOTHING)
            || titles.iter().any(|t| text.contains(t))
    };
    let mut said: Vec<(String, String)> = Vec::new();
    // A row of a table is read as a whole.
    let grid = |name: &str, rows: Vec<Row>, said: &mut Vec<(String, String)>| {
        for row in rows {
            let text: Vec<String> = row.into_values().collect();
            said.push((name.to_string(), text.join(" | ")));
        }
    };
    for name in [
        v::START_HERE,
        v::RULES_CHECKED,
        v::NOT_CHECKED,
        v::PATTERNS_ACROSS_SERVICES,
        v::ALL_PROBLEMS,
    ] {
        grid(name, sheet(&package, name), &mut said);
    }
    for name in entries.keys().filter(|n| n.ends_with(".csv")) {
        grid(name, csv_rows(&entries, name), &mut said);
    }
    // In JSON the smallest object that names the rule, and every single text.
    fn objects(name: &str, v: &Value, said: &mut Vec<(String, String)>) {
        match v {
            Value::Array(items) => items.iter().for_each(|i| objects(name, i, said)),
            Value::Object(map) => {
                if map.contains_key("rule_id") {
                    said.push((name.to_string(), v.to_string()));
                }
                map.values().for_each(|i| objects(name, i, said));
            }
            Value::String(s) => said.push((name.to_string(), s.clone())),
            _ => {}
        }
    }
    let data: Value = serde_json::from_str(&package.data_json).unwrap();
    objects("the PDF's data", &data, &mut said);
    for (name, bytes) in entries.iter().filter(|(n, _)| n.ends_with(".json")) {
        let doc: Value = serde_json::from_slice(bytes).unwrap();
        objects(name, &doc, &mut said);
    }
    assert!(said.iter().filter(|(_, t)| names_one(t)).count() > 20);
    let wrong: Vec<String> = said
        .iter()
        .filter(|(_, text)| names_one(text))
        .filter(|(_, text)| {
            // "The ESLint check did not run: ..." is said of the tool, and is true.
            let text = text.to_lowercase().replace("check did not run:", "");
            [
                "not reviewed",
                "rule not run",
                "not run:",
                "not run for",
                "not checked\"",
            ]
            .iter()
            .any(|w| text.contains(w))
        })
        .map(|(name, text)| format!("{name}: {text}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The gate finds nothing in it that contradicts itself.
#[tokio::test]
async fn the_gate_releases_the_one_report() {
    let corpus = library().await;
    let (package, _) = the_package(&corpus);
    if let Err(ReleaseError::Blocked(failure)) = release(package) {
        let found: Vec<String> = failure
            .report
            .problems()
            .map(|(_, p)| format!("{} | {} | {}", p.file, p.location, p.message))
            .filter(|m| !m.contains("no reviewer decision is recorded for it"))
            .collect();
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
}
