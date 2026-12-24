//! The fix of a row is the one of the option its own repository was inspected with (#1772, #1796):
//! also where a second rule answers the heading, and where the text was written for another place.
//!
//! The library's rules with made-up options, and synthetic rows only.

use std::collections::HashMap;

use camerata_rules::{RuleOption, RuleSet};
use serde_json::Value;

use super::fix_heading_tests::{library, problem, report_of};
use super::tasks_tests::inspection;
use super::tests::{client_options, package_of};
use super::*;
use crate::ai_audit::RuleRecommendation;
use crate::onboard::{Finding, ScanReport};
use crate::run_options::{for_report, RunOption};

const CHOSE: &str = "acme/chose";
const DEFAULT: &str = "acme/default";

/// The rule the rows stand under.
const OWN: &str = "SQL-PRIVILEGED-WRITE-AUDIT-1";
/// The rule the heading is about.
const OTHER: &str = "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1";
const HEADING: &str = "The database function confirm_booking has no authorization check";

const CHOSEN_FIX: &str =
    "Let the shared gatekeeper make the authorization check of the database function.";
const SETTLING_FIX: &str = "Give the database function confirm_booking its authorization check.";
const OWN_TEXT: &str = "Insert a row into audit_log in the same transaction.";

/// The library, with one more option for the rule of the heading and three for the rows' rule.
async fn library_with_options() -> RuleSet {
    let option = |id: &str, fix: Option<&str>, heading: Option<&str>| RuleOption {
        id: id.to_string(),
        label: id.to_string(),
        directive: "Do it this way.".to_string(),
        why: "It can be done this way.".to_string(),
        remediation: fix.map(str::to_string),
        finding_headline: heading.map(str::to_string),
        finding_detail: heading.map(str::to_string),
        escalation: None,
        effort: None,
        violates: false,
    };
    let mut set = RuleSet::default();
    for rule in library().await.iter() {
        let mut rule = rule.clone();
        match rule.id.0.as_str() {
            OTHER => rule.options.push(option("chosen", Some(CHOSEN_FIX), None)),
            OWN => rule.options.extend([
                option("settling", Some(SETTLING_FIX), None),
                option("no-fix", None, None),
                option("own-heading", Some(OWN_TEXT), Some("No record is kept")),
            ]),
            _ => {}
        }
        set.push(rule);
    }
    set
}

fn row(repo: &str, fix: Option<&str>) -> Finding {
    let mut f = problem(OWN, "db/booking.sql", 40, "high", HEADING, fix);
    f.repo = repo.to_string();
    f.also_matches = vec![OTHER.to_string()];
    f
}

/// A report over `repos`, each with `rows`, and a record of what each ran with: `rule` with
/// `option` in the first and nothing but defaults in the others.
fn ran(repos: &[&str], fix: Option<&str>, chosen: Option<(&str, &str)>) -> ScanReport {
    let mut report = report_of(repos.iter().map(|repo| row(repo, fix)).collect());
    report.repos = repos.iter().map(ToString::to_string).collect();
    let chosen = chosen.map(|(rule, option)| RunOption {
        repo: repos[0].to_string(),
        rule_id: rule.to_string(),
        option_id: option.to_string(),
    });
    report
        .ledger
        .record_rule_options(chosen.into_iter().collect());
    report
}

/// (`fix`, `fix_specific`) of the row of each repo in `json/inspection.json`, exported with the
/// options the export itself reads from the report.
fn fixes(
    report: ScanReport,
    corpus: &RuleSet,
    saved: &HashMap<String, String>,
) -> HashMap<String, (String, String)> {
    let options = ReportOptions {
        chosen_options: for_report(&report, saved),
        ..client_options()
    };
    let package = package_of(report, Some(corpus), &options);
    let bytes = zip_package(&package, b"%PDF-1.7 stand-in for the gate tests").expect("the zip");
    let doc = inspection(&read_zip_entries(&bytes).expect("the zip reads"));
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    doc["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                text(&r["repo"]),
                (text(&r["fix"]), text(&r["fix_specific"])),
            )
        })
        .collect()
}

/// Words of the fix the default option of `rule` has in these tests.
fn default_fix(corpus: &RuleSet, rule: &str) -> &'static str {
    let words = if rule == OTHER {
        "Add a server-side authorization check as the FIRST statement in the function body"
    } else {
        "insert a row into an append-only audit-log table"
    };
    let rule = corpus.get_by_id(rule).unwrap();
    let text = rule.resolved_option(None).unwrap().remediation.as_deref();
    let text = text.unwrap().split_whitespace().collect::<Vec<_>>();
    assert!(
        text.join(" ").contains(words),
        "the text of the tests changed"
    );
    words
}

/// The fix of the heading's rule, beside a text of the row's own and beside the rule's.
#[tokio::test]
async fn each_repository_gets_the_fix_of_its_own_option() {
    let corpus = library_with_options().await;
    let default = default_fix(&corpus, OTHER);
    for own in [Some(OWN_TEXT), None] {
        let report = ran(&[CHOSE, DEFAULT], own, Some((OTHER, "chosen")));
        let fixes = fixes(report, &corpus, &HashMap::new());
        for (repo, want, not) in [(CHOSE, CHOSEN_FIX, default), (DEFAULT, default, CHOSEN_FIX)] {
            let (fix, specific) = &fixes[repo];
            let texts = if own.is_some() {
                vec![fix, specific]
            } else {
                vec![fix]
            };
            for text in texts {
                assert!(text.contains(want), "{repo} is told: {text}");
                assert!(!text.contains(not), "{repo} is told: {text}");
            }
        }
    }
}

/// One repository, whose recommendation was accepted after the run.
#[tokio::test]
async fn an_accepted_recommendation_changes_the_fix_of_the_headings_rule() {
    let corpus = library_with_options().await;
    let default = default_fix(&corpus, OTHER);
    let mut report = ran(&[CHOSE], Some(OWN_TEXT), None);
    report.recommendations_by_repo = vec![RuleRecommendation {
        repo: CHOSE.to_string(),
        rule_id: OTHER.to_string(),
        recommended_option_id: "chosen".to_string(),
        ..RuleRecommendation::default()
    }];
    let accepted = HashMap::from([(OTHER.to_string(), "chosen".to_string())]);
    for (saved, want, not) in [
        (HashMap::new(), default, CHOSEN_FIX),
        (accepted, CHOSEN_FIX, default),
    ] {
        let fixes = fixes(report.clone(), &corpus, &saved);
        let (fix, specific) = &fixes[CHOSE];
        for text in [fix, specific] {
            assert!(text.contains(want), "{text}");
            assert!(!text.contains(not), "{text}");
        }
    }
}

/// The option of the row's own rule decides whether its fix answers the heading by itself.
#[tokio::test]
async fn the_own_option_of_a_repository_settles_its_heading() {
    let corpus = library_with_options().await;
    for option in ["settling", "own-heading"] {
        let report = ran(&[CHOSE, DEFAULT], None, Some((OWN, option)));
        let fixes = fixes(report, &corpus, &HashMap::new());
        let want = if option == "settling" {
            SETTLING_FIX
        } else {
            OWN_TEXT
        };
        assert_eq!(
            fixes[CHOSE].0, want,
            "{option}: one fix answers the heading"
        );
        let (other, _) = &fixes[DEFAULT];
        assert!(other.contains("Also flagged as "), "{option}: {other}");
    }
}

/// A text written for another place stays where the repository's option has no fix of its own.
#[tokio::test]
async fn a_text_for_another_place_stays_where_the_option_has_no_fix() {
    let corpus = library_with_options().await;
    let mut report = ran(&[CHOSE, DEFAULT], Some(OWN_TEXT), Some((OWN, "no-fix")));
    for f in &mut report.findings {
        f.detail = f.detail.replace(HEADING, "The booking leaves no record");
        f.also_matches.clear();
        f.captures.insert(
            crate::report_export::heading_fix::WRITTEN_FOR_CAPTURE.to_string(),
            "db/other.sql:9".to_string(),
        );
    }
    let fixes = fixes(report, &corpus, &HashMap::new());
    let written = format!("Written for db/other.sql:9: {OWN_TEXT}");
    assert_eq!(fixes[CHOSE], (String::new(), written));
    let (fix, specific) = &fixes[DEFAULT];
    assert!(fix.contains(default_fix(&corpus, OWN)), "{fix}");
    assert_eq!(specific, "");
}
