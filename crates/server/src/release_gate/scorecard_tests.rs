//! The word and the numbers of each area on the PDF's scorecard and on Start here (#1789): known
//! vulnerable packages count under Security, and no area reads "Clean" with a problem still open or
//! with nothing checked.

use std::collections::{BTreeMap, HashMap};

use camerata_api_types::areas::Area;

use super::archive::xlsx_sheet_grid;
use super::tests::{client_options, scan_report};
use super::*;
use crate::onboard::{Finding, ScanReport};
use crate::report_export::{finding_key, DispositionWire};
use crate::scan_ledger::RuleTier;
use crate::xlsx_export::vocabulary as v;

const REPO: &str = "acme/portal";
const CLEAN_SECURITY: &str = "ARCH-NO-SECRETS-IN-URL-1";
/// A client's own rule: no rule file of the library says its area.
const OWN: &str = "HOUSE-TWICE-7";

/// A rule of each area.
const RULES: [(Area, &str); 9] = [
    (Area::Security, CLEAN_SECURITY),
    (Area::SignIn, "ARCH-SERVER-AUTHZ-1"),
    (Area::Database, "SQL-DB-INDEX-1"),
    (Area::ApiServer, "ARCH-BOUNDED-LIST-READS-1"),
    (Area::Architecture, "ARCH-DEAD-CODE-1"),
    (Area::Ai, "AI-APP-DELETED-CONTENT-LEAVES-INDEX-1"),
    (Area::Interface, "UI-DOWNLOAD-NEEDED-CODE-1"),
    (Area::Tests, "TESTING-DETERMINISTIC-1"),
    (Area::Build, "ARCH-TRUNK-SYNC-1"),
];

fn finding(rule: &str, line: usize, severity: &str) -> Finding {
    Finding {
        rule_id: rule.to_string(),
        line,
        severity: severity.to_string(),
        path: "src/app.rs".to_string(),
        snippet: format!("let row{line} = load({line});"),
        detail: "the row is read twice".to_string(),
        ..scan_report().findings.remove(0)
    }
}

fn advisory(severity: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: "package.json".to_string(),
        line: 1,
        rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
        severity: severity.to_string(),
        snippet: "lodash@4.17.0".to_string(),
        detail: "GHSA-test: prototype pollution".to_string(),
        ..Finding::default()
    }
}

/// A report whose selected rules and dependency check all ran, with these findings.
fn report(rules: &[&str], findings: Vec<Finding>) -> ScanReport {
    let mut report = scan_report();
    report.provenance.audited_rule_ids = rules.iter().map(|r| r.to_string()).collect();
    report.provenance.osv_scanner_version = Some("2.4.0".to_string());
    for rule in rules {
        let found = findings.iter().filter(|f| f.rule_id == *rule).count();
        let ledger = &mut report.ledger;
        ledger.record_rule(REPO, *rule, RuleTier::Semantic, true, None, 10, found);
    }
    report.findings = findings;
    report
}

/// The numbers and the word of an area.
type Row = ([usize; 4], String);

/// The scorecard of the package with every finding decided as `state`: of the PDF's data, after it
/// was held to the one on Start here.
fn scorecard(report: ScanReport, state: &str) -> (ProductPackage, BTreeMap<String, Row>) {
    let sealed = report.seal();
    let decided = |f: &Finding| {
        let wire = DispositionWire {
            state: state.to_string(),
            confirmed_by_client: state == "Ignored",
            reason: "read it in person".to_string(),
            ..DispositionWire::default()
        };
        (finding_key(f), wire)
    };
    let dispositions: HashMap<_, _> = sealed.findings.iter().map(decided).collect();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &dispositions);
    let options = client_options();
    let json = crate::report_export::build_report_json(&reviewed, None, &options);
    let data = crate::report_export::render_data_json(&json).expect("data.json renders");
    let pdf = b"%PDF-1.7 stand-in for the gate tests".to_vec();
    let package = assemble_package(&reviewed, None, &options, "acme-portal", (json, data, pdf))
        .expect("the package assembles");

    let rows = package.report_json.scorecard.rows.iter();
    let in_pdf: BTreeMap<String, Row> = rows
        .map(|r| {
            let counts = [r.critical, r.high, r.medium, r.low];
            (r.category.clone(), (counts, r.status.clone()))
        })
        .collect();
    let start = start_here(&package);
    for (area, (counts, word)) in &in_pdf {
        let row = &start[area];
        assert_eq!(&row[..4], counts.map(|n| n.to_string()), "{area}");
        assert_eq!(row.get(5), Some(word), "{area} on Start here: {row:?}");
    }
    assert_eq!(in_pdf.len() + 1, start.len(), "the areas and Total");
    (package, in_pdf)
}

/// The cells after the first of each row of the scorecard on Start here, by the first.
fn start_here(package: &ProductPackage) -> BTreeMap<String, Vec<String>> {
    let grid = xlsx_sheet_grid(&package.xlsx, v::START_HERE).expect("Start here reads");
    let mut out = BTreeMap::new();
    let header = |r: &&Vec<String>| r.first().is_some_and(|c| c == v::H_AREA);
    for row in grid.iter().skip_while(|r| !header(r)).skip(1) {
        out.insert(row[0].clone(), row[1..].to_vec());
        if row[0] == "Total" {
            break;
        }
    }
    out
}

#[test]
fn a_vulnerable_package_counts_in_the_security_row() {
    let all = vec![advisory("critical"), finding(RULES[2].1, 5, "low")];
    let (package, rows) = scorecard(report(&[CLEAN_SECURITY, RULES[2].1], all), "Confirmed");
    assert_eq!(rows["Security"], ([1, 0, 0, 0], "Action-needed".into()));
    assert_eq!(rows["Database"], ([0, 0, 0, 1], "Attention".into()));
    let total = &start_here(&package)["Total"];
    assert_eq!(total[..5], ["1", "0", "0", "1", "2"], "{total:?}");
    assert!(
        package
            .report_json
            .scorecard
            .footnote
            .contains("every known vulnerability in a package you use"),
        "the line under the scorecard says what Security counts"
    );
}

#[test]
fn an_accepted_advisory_is_counted_and_asks_for_nothing() {
    let all = vec![advisory("medium")];
    let (_, rows) = scorecard(report(&[CLEAN_SECURITY], all), "Ignored");
    assert_eq!(rows["Security"], ([0, 0, 1, 0], "Clean".into()));
}

#[test]
fn no_area_reads_clean_with_a_problem_open_or_with_nothing_checked() {
    let ids: Vec<&str> = RULES.iter().map(|(_, rule)| *rule).collect();
    let areas: Vec<Area> = RULES.iter().map(|(area, _)| *area).collect();
    assert_eq!(areas, Area::ALL);
    let of_each = |severity: &str| -> Vec<Finding> {
        let each = ids.iter().enumerate();
        each.map(|(i, rule)| finding(rule, 10 * (i + 1), severity))
            .collect()
    };
    let mut never_ran = report(&[], Vec::new());
    never_ran.provenance.audited_rule_ids = ids.iter().map(|r| r.to_string()).collect();
    for rule in &ids {
        let ledger = &mut never_ran.ledger;
        ledger.record_rule(REPO, *rule, RuleTier::Semantic, false, None, 0, 0);
    }
    for (report, state, word) in [
        (report(&ids, of_each("high")), "Confirmed", "Action-needed"),
        (report(&ids, of_each("medium")), "Unresolved", "Attention"),
        (report(&ids, of_each("medium")), "Ignored", "Clean"),
        (report(&ids, Vec::new()), "Confirmed", "Clean"),
        (never_ran, "Confirmed", "Not checked"),
    ] {
        let (_, rows) = scorecard(report, state);
        let words: BTreeMap<&str, &str> = rows
            .iter()
            .map(|(area, (_, said))| (area.as_str(), said.as_str()))
            .collect();
        let expected = Area::ALL.map(|area| (area.label(), word));
        assert_eq!(words, BTreeMap::from(expected), "{state}");
    }
}

/// A client's own rule stands where its finding stands, so no area "Other" calls it clean.
#[test]
fn a_clients_own_rule_is_read_in_the_area_of_its_finding() {
    let mut found = finding(OWN, 5, "high");
    found.group_path = vec!["cat:sign-in".to_string()];
    let (package, rows) = scorecard(report(&[OWN], vec![found]), "Confirmed");
    let sign_in = Area::SignIn.label();
    assert_eq!(rows[sign_in], ([0, 1, 0, 0], "Action-needed".into()));
    assert_eq!(rows.len(), 1, "{rows:?}");
    let checked = xlsx_sheet_grid(&package.xlsx, v::RULES_CHECKED).expect("Rules checked reads");
    let row = checked.iter().find(|r| r.iter().any(|c| c == OWN));
    let row = row.expect("the rule's row");
    assert!(row.iter().any(|c| c == sign_in), "{row:?}");
}

/// The rule's only finding is listed under another rule of another area: its own area has no
/// problem to count, and still does not say that all is well.
#[test]
fn an_area_whose_rule_found_something_listed_elsewhere_is_not_clean() {
    let mut found = finding(RULES[4].1, 5, "medium");
    found.also_matches = vec![RULES[2].1.to_string()];
    let (_, rows) = scorecard(report(&[RULES[4].1, RULES[2].1], vec![found]), "Confirmed");
    assert_eq!(rows["Architecture"], ([0, 0, 1, 0], "Attention".into()));
    assert_eq!(rows["Database"], ([0, 0, 0, 0], "Attention".into()));
}

#[test]
fn security_is_not_clean_when_the_dependency_check_did_not_run() {
    let mut quiet = report(&[CLEAN_SECURITY, RULES[2].1], Vec::new());
    let stamp = crate::vuln_intel::VulnDataStamp::all_not_checked("it was turned off");
    quiet.provenance.vulnerability_data = Some(stamp);
    let (_, rows) = scorecard(quiet, "Confirmed");
    assert_eq!(rows["Security"].1, "Partly checked");
    assert_eq!(rows["Database"].1, "Clean");
}

/// An old inspection kept no word about a dependency check. Its Dependencies section cannot say that
/// no package is vulnerable, so its Security row does not say that all is well.
#[test]
fn security_is_not_clean_in_an_inspection_with_no_record_of_a_dependency_check() {
    let mut old = report(&[CLEAN_SECURITY, RULES[2].1], Vec::new());
    old.provenance.osv_scanner_version = None;
    assert!(old.provenance.vulnerability_data.is_none() && old.coverage_notes.is_empty());
    let (package, rows) = scorecard(old, "Confirmed");
    let dependencies = &package.report_json.dependency_snapshot.empty_line;
    assert!(dependencies.contains("not fully checked"), "{dependencies}");
    assert_eq!(rows["Security"].1, "Partly checked");
    assert_eq!(rows["Database"].1, "Clean");
}
