//! Every surface of one package says the same of a rule (#1772): how many places it was found in,
//! and what of its check ran.
//!
//! One report over two repos holds the cases that read differently before: a problem beside a
//! followed convention in the other repo and beside a repo with no single way, two problems on one line, a problem beside a file that
//! was not read, and the rules of an outside tool that is off, with and without a problem from the
//! model and one nobody read. The PDF's data, the workbook, the JSON, the CSV and the tickets come
//! from it as a client gets them, and the run's own code writes what the tool left behind.
//!
//! Synthetic code only.

use std::collections::{BTreeMap, HashMap, HashSet};

use camerata_api_types::audit::{ConventionObservedKind, FindingKind, NoConventionKind};
use serde_json::Value;

use super::client_reading_tests::{csv_rows, json_of, of_rule, rules_files_rows, sheet, Row};
use super::fix_heading_tests::{built, library, problem, report_of};
use super::tasks_tests::{inspection, tickets};
use super::*;
use crate::onboard::{CoverageNote, Finding, ScanReport, PRODUCED_TIER_CAPTURE};
use crate::scan_ledger::RuleTier;
use crate::xlsx_export::vocabulary as v;

const API: &str = "acme/api";
const WEB: &str = "acme/web";

/// One repo follows a way everywhere, the other has one problem.
const WAYS: &str = "SQL-PRIVILEGED-WRITE-AUDIT-1";
/// One repo has no single way, the other has one problem.
const NO_WAY: &str = "ARCH-API-VERSIONING-1";
/// Two problems on one line of one repo.
const ONE_LINE: &str = "ARCH-SERVER-AUTHZ-1";
/// A problem, and a file that was not read, in one repo.
const UNREAD: &str = "FIREBASE-RULES-OPEN-1";
/// Rules of ESLint, which is off: a model read the code for the first two.
const TOOL_FOUND: &str = "JAVASCRIPT-STRICT-EQUALITY-1";
const TOOL_NOTHING: &str = "JAVASCRIPT-NO-VAR-1";
const TOOL_UNREAD: &str = "JAVASCRIPT-CONST-DEFAULT-1";

const RULES: [&str; 7] = [
    WAYS,
    NO_WAY,
    ONE_LINE,
    UNREAD,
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
        by_the_model(WEB, NO_WAY, "src/v.ts", 5, "A route has no version"),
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

const OFF: &str = "The ESLint check did not run: it was turned off for this inspection.";
const MORE: &str = "The ESLint check did not run. The finding under this rule came from another \
                    check, so there may be more.";
const READ: &str = "A model read the code for this rule.";
const SEE: &str = "Not fully checked, see the Not checked sheet";

/// How many places each rule was found in.
const PLACES: [(&str, usize); 7] = [
    (WAYS, 1),
    (NO_WAY, 1),
    (ONE_LINE, 1),
    (UNREAD, 1),
    (TOOL_FOUND, 1),
    (TOOL_NOTHING, 0),
    (TOOL_UNREAD, 0),
];

#[tokio::test]
async fn every_surface_gives_the_same_number_of_places_for_a_rule() {
    let corpus = library().await;
    let (package, entries) = built(the_report(&corpus), Some(&corpus));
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
        let rows = problems.iter().filter(|r| r[v::H_RULE_IDS] == rule);
        hold("All problems", rule, rows.count(), want);
        let problem_kind = |kind: &str| {
            !matches!(
                kind,
                "convention_observed" | "no_convention" | "not_assessed"
            )
        };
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
    // The two rules the services differ on, in the PDF and on the sheet.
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
    ];
    want.sort();
    if lines != want {
        wrong.push(format!("the PDF's services: {lines:?}, not {want:?}"));
    }
    let services = sheet(&package, v::PATTERNS_ACROSS_SERVICES);
    for (rule, api, web) in [(WAYS, "Clean", "1 place"), (ONE_LINE, "1 place", "Clean")] {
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
    let all: usize = PLACES.iter().map(|(_, n)| n).sum();
    if of_tickets != all {
        wrong.push(format!("the tickets: {of_tickets} places, not {all}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The whole Result of every rule.
#[tokio::test]
async fn the_result_of_every_rule_reads_in_full() {
    let corpus = library().await;
    let (package, _) = built(the_report(&corpus), Some(&corpus));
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
    let (package, entries) = built(the_report(&corpus), Some(&corpus));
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
    let (package, entries) = built(the_report(&corpus), Some(&corpus));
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
    let (package, _) = built(the_report(&corpus), Some(&corpus));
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
