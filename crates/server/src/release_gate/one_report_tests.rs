//! Every surface of one package says the same of a rule (#1772): how many places it was found in,
//! and what of its check ran.
//!
//! One report over two repos holds the cases that read differently before: a problem beside a
//! followed convention in the other repo and beside a repo with no single way, two problems of one
//! rule on one line, two rules on one line, three departures of which the reviewer ruled one out,
//! a problem beside a file that was not read, and the rules of an outside tool that is off, with
//! and without a problem from the model and one nobody read. The PDF's data, the workbook, the
//! JSON, the CSV and the tickets come from it as a client gets them, and the run's own code writes
//! what the tool left behind.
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
/// Three departures in one repo, of which the reviewer ruled one out.
const DEPARTS: &str = "ARCH-TYPED-PATH-PARAMS-1";
/// Rules of ESLint, which is off: a model read the code for the first two.
const TOOL_FOUND: &str = "JAVASCRIPT-STRICT-EQUALITY-1";
const TOOL_NOTHING: &str = "JAVASCRIPT-NO-VAR-1";
const TOOL_UNREAD: &str = "JAVASCRIPT-CONST-DEFAULT-1";

const RULES: [&str; 8] = [
    WAYS,
    NO_WAY,
    ONE_LINE,
    UNREAD,
    DEPARTS,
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

fn the_report(corpus: &camerata_rules::RuleSet) -> ScanReport {
    let mut followed = by_the_model(API, WAYS, "db/a.sql", 4, "Role changes are recorded");
    followed.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
        convention_option_id: "one".to_string(),
        convention_label: "One way".to_string(),
        standard_source: None,
        differs_from_default: None,
    }));
    let mut no_way = by_the_model(API, NO_WAY, "", 0, "Several ways are in use");
    no_way.severity = "info".to_string();
    no_way.fix_specific = None;
    no_way.kind = Some(FindingKind::NoConvention(NoConventionKind {
        observed_options: Vec::new(),
        left_to_client: true,
    }));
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
    l.record_rule(API, DEPARTS, semantic, true, None, 7, 3);
    l.record_rule(WEB, DEPARTS, semantic, true, None, 7, 0);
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
    report
}

/// The package of the report with the one ruling, and its files as the zip holds them.
fn the_package(corpus: &camerata_rules::RuleSet) -> (ProductPackage, BTreeMap<String, Vec<u8>>) {
    let report = the_report(corpus);
    let ruled = DispositionWire {
        state: "FalsePositive".to_string(),
        reason: "The framework parses this one".to_string(),
        ..DispositionWire::default()
    };
    let ruled = HashMap::from([(finding_key(&departure(RULED_OUT_LINE)), ruled)]);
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

const OFF: &str = "The ESLint check did not run: it was turned off for this inspection.";
const MORE: &str = "The ESLint check did not run. The finding under this rule came from another \
                    check, so there may be more.";
const READ: &str = "A model read the code for this rule.";
const SEE: &str = "Not fully checked, see the Not checked sheet";

/// How many places each rule was found in.
const PLACES: [(&str, usize); 8] = [
    (WAYS, 1),
    (NO_WAY, 1),
    (ONE_LINE, 1),
    (UNREAD, 1),
    (DEPARTS, 2),
    (TOOL_FOUND, 1),
    (TOOL_NOTHING, 0),
    (TOOL_UNREAD, 0),
];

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
    let doc = inspection(&entries);
    let all_csv = csv_rows(&entries, "csv/all-findings.csv");
    for (rule, want) in PLACES {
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
        // The rows the client can count.
        let rows = problems
            .iter()
            .filter(|r| r[v::H_RULE_IDS].split(", ").any(|id| id == rule));
        hold("All problems", rule, rows.count(), want);
        let places: HashSet<String> = doc["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["rule_id"] == rule && problem_kind(r["kind"].as_str().unwrap_or("")))
            .map(|r| format!("{} {} {}", r["repo"], r["path"], r["line"]))
            .collect();
        hold("inspection.json", rule, places.len(), want);
        let places: HashSet<String> = all_csv
            .iter()
            .filter(|r| r["rule_id"] == rule && problem_kind(&r["kind"]))
            .map(|r| format!("{} {} {}", r["repo"], r["path"], r["line"]))
            .collect();
        hold("all-findings.csv", rule, places.len(), want);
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
        format!("{}: acme/api 2 places; acme/web clean", title(DEPARTS)),
    ];
    want.sort();
    if lines != want {
        wrong.push(format!("the PDF's services: {lines:?}, not {want:?}"));
    }
    let services = sheet(&package, v::PATTERNS_ACROSS_SERVICES);
    for (rule, api, web) in [
        (WAYS, "Clean", "1 place"),
        (ONE_LINE, "1 place", "Clean"),
        (DEPARTS, "2 places", "Clean"),
    ] {
        let row = of_rule(&services, v::H_RULE_ID, rule);
        if (row[API].as_str(), row[WEB].as_str()) != (api, web) {
            wrong.push(format!("Patterns across services, {rule}: {row:?}"));
        }
    }
    // The tickets: each place once.
    let of_tickets: usize = tickets(&entries)
        .iter()
        .map(|t| t["Places"].parse::<usize>().unwrap())
        .sum();
    // Two rules share one line.
    let all = PLACES.iter().map(|(_, n)| n).sum::<usize>() - 1;
    if of_tickets != all {
        wrong.push(format!("the tickets: {of_tickets} places, not {all}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// How problems were grouped: every area, rule, rule group and fix has as many places as the open
/// problems under it stand at, and a fix as many as the Fix plan says.
#[tokio::test]
async fn the_grouping_sheet_counts_the_places_of_the_open_problems() {
    let corpus = library().await;
    let (package, entries) = the_package(&corpus);
    let grouped = sheet(&package, v::HOW_PROBLEMS_WERE_GROUPED);
    let of = |id: &str| -> &Row { of_rule(&grouped, v::H_GROUP_ID, id) };
    let mut wrong = Vec::new();
    for (rule, want) in PLACES.into_iter().filter(|(_, n)| *n > 0) {
        let row = of(&format!("rule:{rule}"));
        let ruled = usize::from(rule == DEPARTS).to_string();
        let said = (&row[v::H_PLACES], &row[v::H_RULED_OUT_COUNT]);
        if said != (&want.to_string(), &ruled) {
            wrong.push(format!(
                "{rule}: {said:?}, not {want} and {ruled} ruled out"
            ));
        }
    }
    // Every node against the rows a client can count in the JSON.
    let doc = inspection(&entries);
    let nodes = doc["tree"]["nodes"].as_array().unwrap();
    let parent: HashMap<&str, &str> = nodes
        .iter()
        .map(|n| (n["id"].as_str().unwrap(), n["parent"].as_str().unwrap()))
        .collect();
    let mut under: HashMap<&str, HashSet<String>> = HashMap::new();
    let mut rules_of_fix: HashMap<&str, HashSet<&str>> = HashMap::new();
    for r in doc["findings"].as_array().unwrap() {
        if !problem_kind(r["kind"].as_str().unwrap_or("")) {
            continue;
        }
        let place = format!("{} {} {}", r["repo"], r["path"], r["line"]);
        let mut at = r["group"].as_str().unwrap();
        while !at.is_empty() {
            under.entry(at).or_default().insert(place.clone());
            at = parent[at];
        }
        let fix = r["fix_id"].as_str().unwrap();
        let rule = r["rule_id"].as_str().unwrap();
        rules_of_fix.entry(fix).or_default().insert(rule);
        under.entry(fix).or_default().insert(place);
    }
    for n in nodes {
        let id = n["id"].as_str().unwrap();
        let want = under.get(id).map_or(0, HashSet::len);
        let said = &of(id)[v::H_PLACES];
        if *said != want.to_string() {
            wrong.push(format!("{id}: {said}, not {want}"));
        }
    }
    // The Fix plan, with the fix that answers two rules on one line.
    let plan = sheet(&package, v::FIX_PLAN);
    for fix in plan.iter().filter(|r| !r[v::H_FIX_ID].is_empty()) {
        let row = of(&fix[v::H_FIX_ID]);
        if row[v::H_PLACES] != fix[v::H_PLACES] {
            wrong.push(format!(
                "{}: {} places, {} in the Fix plan",
                fix[v::H_FIX_ID],
                row[v::H_PLACES],
                fix[v::H_PLACES]
            ));
        }
    }
    let two_rules = rules_of_fix.values().filter(|rules| rules.len() == 2);
    assert_eq!(
        two_rules.count(),
        1,
        "one fix answers two rules on one line"
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Three departures, one of them ruled out: two are left, wherever the number is printed.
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
            if r["rule_id"] == DEPARTS {
                said.push((name, r["deviating_sites"].clone()));
                want.push((name, "2"));
            }
        }
    }
    assert_eq!(said.len(), 11, "two open rows and the one ruled out");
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
