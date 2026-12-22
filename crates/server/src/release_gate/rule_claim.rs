//! No surface calls a rule checked, clean or healthy that the ledger never shows as run.
//!
//! A package names every SELECTED rule. Selecting a rule is not checking it: its tool may have
//! been missing, its pass may have failed or the spend limit may have stopped it. This check
//! reads the ledger's own `ran` flags, not the producer's result for the rule
//! (`report_export::rule_results`), so a mistake there is caught here.

use std::collections::BTreeSet;

use super::archive::xlsx_sheet_grid;
use super::counts_check::column_of;
use super::Problem;
use crate::onboard::ScanReport;
use crate::report_export::AuditReportJson;
use crate::xlsx_export::vocabulary as v;
use camerata_api_types::package_paths::{json_path, DS_COVERAGE, INSPECTION_JSON};

/// The selected rules no entry of the ledger shows as run and no finding of the report carries.
/// Empty for a report whose ledger recorded no rule at all (one saved before the ledger existed).
fn never_ran(report: &ScanReport) -> BTreeSet<&str> {
    if report.ledger.rules().next().is_none() {
        return BTreeSet::new();
    }
    let ran: BTreeSet<&str> = report
        .ledger
        .rules()
        .filter(|e| e.ran)
        .map(|e| e.rule_id.as_str())
        .collect();
    let mut found: BTreeSet<&str> = BTreeSet::new();
    for f in &report.findings {
        found.insert(f.rule_id.as_str());
        found.extend(crate::rule_fit::fitted_rule(f));
        found.extend(f.also_matches.iter().map(String::as_str));
        found.extend(f.also_locations.iter().map(|l| l.rule_id.as_str()));
        found.extend(f.flagged_by.iter().map(|b| b.rule_id.as_str()));
    }
    report
        .provenance
        .audited_rule_ids
        .iter()
        .map(String::as_str)
        .filter(|id| !ran.contains(id) && !found.contains(id))
        .collect()
}

/// The claims of a package about rules that never ran, one problem each: none when it makes none.
pub fn problems(
    report: &ScanReport,
    report_json: &AuditReportJson,
    datasets: &[(String, Vec<u8>)],
    xlsx: &[u8],
    xlsx_name: &str,
) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut say = |file: &str, place: String, message: String| {
        out.push(Problem::new(file, place, message, None));
    };
    let coverage = json_path(DS_COVERAGE);
    let rows: Vec<serde_json::Value> = datasets
        .iter()
        .find(|(name, _)| *name == coverage)
        .and_then(|(_, bytes)| serde_json::from_slice(bytes).ok())
        .unwrap_or_default();
    // The summary says "found no problems" beside this number, so it is never lower than the rules
    // the coverage file itself says have a gap.
    let gaps = rows
        .iter()
        .filter(|r| matches!(r["result"].as_str(), Some("not_checked" | "partly_checked")))
        .filter_map(|r| r["rule_id"].as_str())
        .collect::<BTreeSet<_>>()
        .len();
    let stated = report_json.counts.other.rules_with_gap;
    if stated < gaps {
        say(
            INSPECTION_JSON,
            "counts.other.rules_with_gap".to_string(),
            format!(
                "the counts say {stated} rules were not fully checked and {coverage} has {gaps}"
            ),
        );
    }
    let never_ran = never_ran(report);
    if never_ran.is_empty() {
        return out;
    }
    for rule in &report_json.whats_healthy.rules {
        if never_ran.contains(rule.rule_id.as_str()) {
            say(
                INSPECTION_JSON,
                "what is healthy".to_string(),
                format!("{} is listed as healthy and never ran", rule.rule_id),
            );
        }
    }
    // The totals cannot be higher than the rules that ran, plus the ids the finder made up.
    let selected: BTreeSet<&str> = report
        .provenance
        .audited_rule_ids
        .iter()
        .map(String::as_str)
        .collect();
    let most = selected.len() - never_ran.len();
    let clean: usize = report_json
        .scorecard
        .rows
        .iter()
        .map(|r| r.clean_rules)
        .sum();
    if clean > most {
        say(
            "PDF data",
            "scorecard".to_string(),
            format!("the scorecard calls {clean} rules clean and only {most} ran"),
        );
    }
    let counted = report_json.counts.other.rules_checked;
    if counted > most {
        say(
            INSPECTION_JSON,
            "counts.other.rules_checked".to_string(),
            format!("the counts say {counted} rules were checked and only {most} ran"),
        );
    }
    for row in &rows {
        let id = row["rule_id"].as_str().unwrap_or_default();
        let result = row["result"].as_str().unwrap_or_default();
        if never_ran.contains(id) && !matches!(result, "not_checked" | "nothing_to_check") {
            say(
                &coverage,
                id.to_string(),
                format!("the rule never ran and its result is {result:?}"),
            );
        }
    }
    match xlsx_sheet_grid(xlsx, v::RULES_CHECKED) {
        Ok(grid) => {
            let (id_at, result_at) = (
                column_of(&grid, v::H_RULE_ID),
                column_of(&grid, v::H_RESULT),
            );
            let (Some(id_at), Some(result_at)) = (id_at, result_at) else {
                say(
                    xlsx_name,
                    v::RULES_CHECKED.to_string(),
                    "the sheet has no Result or no Rule id column to check".to_string(),
                );
                return out;
            };
            for row in grid.iter().skip(1) {
                let id = row.get(id_at).map(String::as_str).unwrap_or_default();
                let result = row.get(result_at).map(String::as_str).unwrap_or_default();
                if never_ran.contains(id) && (result.is_empty() || result.starts_with("Clean")) {
                    say(
                        xlsx_name,
                        format!("{} › {id}", v::RULES_CHECKED),
                        format!("the rule never ran and its Result is {result:?}"),
                    );
                }
            }
        }
        Err(e) => say(xlsx_name, v::RULES_CHECKED.to_string(), e),
    }
    out
}
