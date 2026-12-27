//! No surface calls a rule checked, clean or healthy that the ledger never shows as run, or calls
//! one clean that ran on only part of the code. Every "not fully checked" number of the package
//! is the number of rules its Not checked sheet names.
//!
//! A package names every SELECTED rule. Selecting a rule is not checking it: its tool may have
//! been missing, its pass may have failed or the spend limit may have stopped it. This check
//! reads the ledger's own entries, not the producer's result for the rule
//! (`report_export::rule_results`), so a mistake there is caught here.

use std::collections::{BTreeMap, BTreeSet};

use super::archive::sheet_grid;
use super::counts_check::column_of;
use super::reading::{json_of, Rows};
use super::Problem;
use crate::onboard::ScanReport;
use crate::report_export::AuditReportJson;
use crate::xlsx_export::vocabulary as v;
use camerata_api_types::package_paths::{
    json_path, ALL_FINDINGS_JSON, DS_COVERAGE, INSPECTION_JSON,
};

/// The selected rules no entry of the ledger shows as run or worked on by a model and no finding of the report carries.
/// Empty for a report whose ledger recorded no rule at all (one saved before the ledger existed).
fn never_ran(report: &ScanReport) -> BTreeSet<&str> {
    if report.ledger.rules().next().is_none() {
        return BTreeSet::new();
    }
    let ran: BTreeSet<&str> = report
        .ledger
        .rules()
        .filter(|e| e.ran || e.model_took_part == Some(true))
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

/// The rules with an entry that says its repo was not checked in full. No ruling on a finding
/// changes this, so none of them may read clean.
fn not_in_full(report: &ScanReport) -> BTreeSet<&str> {
    report
        .ledger
        .rules()
        .filter(|e| e.not_checked_in_full())
        .map(|e| e.rule_id.as_str())
        .collect()
}

/// The rules the workbook's Not checked sheet names as not run or checked in part.
fn rules_on_not_checked(xlsx: &[u8]) -> Result<BTreeSet<String>, String> {
    let grid = sheet_grid(xlsx, v::NOT_CHECKED)?;
    let (Some(id_at), Some(gap_at)) = (column_of(&grid, v::H_RULE_ID), column_of(&grid, v::H_GAP))
    else {
        return Err("the sheet has no Kind of gap or no Rule id column to check".to_string());
    };
    Ok(grid
        .iter()
        .skip(1)
        .filter(|row| {
            row.get(gap_at)
                .is_some_and(|g| v::GAPS_COUNTED.contains(&g.as_str()))
        })
        .filter_map(|row| row.get(id_at).cloned())
        .collect())
}

/// The rules with a problem and a check that could not be completed in one repo, read from the
/// rows of the package itself: found, and not checked in full.
fn found_and_not_completed(rows: &[serde_json::Value]) -> BTreeSet<&str> {
    let mut at: BTreeMap<(&str, &str), (bool, bool)> = BTreeMap::new();
    for row in rows {
        let of = |key: &str| row[key].as_str().unwrap_or_default();
        let (problem, unfinished) = at.entry((of("repo"), of("rule_id"))).or_default();
        match of("kind") {
            "not_assessed" => *unfinished = true,
            "convention_observed" | "no_convention" => {}
            _ => *problem = true,
        }
    }
    at.into_iter()
        .filter(|(_, (problem, unfinished))| *problem && *unfinished)
        .map(|((_, rule), _)| rule)
        .collect()
}

/// The claims of a package about rules that were not checked, one problem each: none when it
/// makes none.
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
    let rows_of = |file: &str| -> Rows {
        datasets
            .iter()
            .find(|(name, _)| *name == file)
            .and_then(|(_, bytes)| json_of(bytes).ok())
            .map(Rows::of)
            .unwrap_or_default()
    };
    let rows = rows_of(&coverage);
    let findings = rows_of(ALL_FINDINGS_JSON);
    let unfinished = found_and_not_completed(&findings);
    for row in rows.iter() {
        let id = row["rule_id"].as_str().unwrap_or_default();
        if unfinished.contains(id) && row["not_fully_checked"] != true {
            say(
                &coverage,
                id.to_string(),
                "the rule found a problem and could not be completed, and its row does not say \
                 that it was not checked in full"
                    .to_string(),
            );
        }
    }
    // One number: the rules the Not checked sheet names. The summary says "found no problems"
    // beside it, the scorecard splits it over the areas and the coverage file marks its rules.
    match rules_on_not_checked(xlsx) {
        Ok(named) => {
            let stated = report_json.counts.other.rules_with_gap;
            let by_area: usize = report_json
                .scorecard
                .rows
                .iter()
                .map(|r| r.rules_with_gap)
                .sum();
            for (file, place, said) in [
                (INSPECTION_JSON, "counts.other.rules_with_gap", stated),
                ("PDF data", "scorecard", by_area),
            ] {
                if said != named.len() {
                    say(
                        file,
                        place.to_string(),
                        format!(
                            "{said} rules are said not to be fully checked and the {} sheet names \
                             {}",
                            v::NOT_CHECKED,
                            named.len()
                        ),
                    );
                }
            }
            for row in rows.iter() {
                let id = row["rule_id"].as_str().unwrap_or_default();
                let marked = row["not_fully_checked"] == true;
                if marked != named.contains(id) {
                    say(
                        &coverage,
                        id.to_string(),
                        format!(
                            "not_fully_checked is {marked} and the {} sheet {} the rule",
                            v::NOT_CHECKED,
                            if marked { "does not name" } else { "names" }
                        ),
                    );
                }
            }
            for id in not_in_full(report) {
                if !named.contains(id) {
                    say(
                        xlsx_name,
                        format!("{} › {id}", v::NOT_CHECKED),
                        "the rule was not checked in full and the sheet does not name it"
                            .to_string(),
                    );
                }
            }
        }
        Err(e) => say(xlsx_name, v::NOT_CHECKED.to_string(), e),
    }
    let never_ran = never_ran(report);
    // The rest of the rules with a gap: the ones that never ran have messages of their own below.
    let ran_with_gap: BTreeSet<&str> = not_in_full(report)
        .difference(&never_ran)
        .copied()
        .collect();
    for rule in &report_json.whats_healthy.rules {
        if ran_with_gap.contains(rule.rule_id.as_str()) {
            say(
                INSPECTION_JSON,
                "what is healthy".to_string(),
                format!(
                    "{} is listed as healthy and was not checked in full",
                    rule.rule_id
                ),
            );
        }
    }
    for row in rows.iter() {
        let id = row["rule_id"].as_str().unwrap_or_default();
        if ran_with_gap.contains(id)
            && matches!(row["result"].as_str(), Some("clean" | "not_shown_clean"))
        {
            say(
                &coverage,
                id.to_string(),
                "the rule was not checked in full and its result reads as if it was".to_string(),
            );
        }
    }
    if never_ran.is_empty() && ran_with_gap.is_empty() {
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
    for row in rows.iter() {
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
    match sheet_grid(xlsx, v::RULES_CHECKED) {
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
                if (never_ran.contains(id) || ran_with_gap.contains(id))
                    && (result.is_empty() || result.starts_with("Clean"))
                {
                    say(
                        xlsx_name,
                        format!("{} › {id}", v::RULES_CHECKED),
                        format!("the rule was not checked in full and its Result is {result:?}"),
                    );
                }
            }
        }
        Err(e) => say(xlsx_name, v::RULES_CHECKED.to_string(), e),
    }
    out
}
