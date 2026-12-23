//! How many places depart from a convention once the reviewer has ruled (#1772).
//!
//! The run writes one number on every departure of a rule in a repository, counted before anybody
//! read them. A departure the reviewer rules out is no departure, so every number of the package
//! (the Departures sheet and its note, the PDF's lines, the machine files) is worked out here from
//! the rows as they stand: the distinct places that are still open, as Rules checked counts them,
//! and the places the run counted without listing them.

use std::collections::{HashMap, HashSet};

use camerata_api_types::audit::{FindingKind, PlaceStatus};

use crate::conventions::{is_finder_row, stands_for};
use crate::onboard::patterns_matrix::is_other_rules_place;
use crate::onboard::{Finding, ScanReport, SitePlace};

/// What the rows say of one rule in one repository.
#[derive(Default)]
struct Departing {
    /// The run's number.
    declared: usize,
    /// How much of it the rows of the report account for.
    accounted: usize,
    open: HashSet<SitePlace>,
    /// The places open rows stand for beyond their own ("6 more places").
    more: usize,
}

fn key(repo: &str, rule_id: &str) -> (String, String) {
    (repo.to_string(), rule_id.to_ascii_uppercase())
}

/// Whether the run counted `f` as a departure from the convention of its own rule. A finder row
/// that departs from nothing stays the finder's own problem.
fn was_counted(report: &ScanReport, f: &Finding) -> bool {
    match f.kind {
        Some(FindingKind::Deviation(_)) => true,
        Some(FindingKind::ConventionObserved(_) | FindingKind::NoConvention(_)) => false,
        _ if !is_finder_row(f) => true,
        _ => report
            .conventions
            .iter()
            .filter(|c| c.repo == f.repo && c.rule_id.eq_ignore_ascii_case(&f.rule_id))
            .flat_map(|c| &c.finder_rows)
            .any(|r| r.site_key == f.site_key && r.status == PlaceStatus::Departs),
    }
}

/// Put the number of places that still depart on every departure of `report`. `ruled_out` says
/// whether the reviewer ruled a row out.
pub(crate) fn count_the_open_ones(report: &mut ScanReport, ruled_out: impl Fn(&Finding) -> bool) {
    let mut rules: HashMap<(String, String), Departing> = HashMap::new();
    for f in &report.findings {
        if let Some(FindingKind::Deviation(d)) = &f.kind {
            let rule = rules.entry(key(&f.repo, &f.rule_id)).or_default();
            rule.declared = rule.declared.max(d.deviating_sites);
        }
    }
    if rules.is_empty() {
        return;
    }
    for f in &report.findings {
        let ruled = ruled_out(f);
        let problem = !f.kind.as_ref().is_some_and(FindingKind::is_informational);
        if let Some(rule) = rules.get_mut(&key(&f.repo, &f.rule_id)) {
            if was_counted(report, f) {
                rule.accounted += stands_for(f);
                if problem && !ruled {
                    rule.open.insert(f.place());
                    rule.more += stands_for(f).saturating_sub(1);
                }
            }
        }
        for l in &f.also_locations {
            let Some(rule) = rules.get_mut(&key(&f.repo, &l.rule_id)) else {
                continue;
            };
            rule.accounted += 1;
            // A ruling on the row answers for the places of its own rule, not for another rule's.
            if problem && (!ruled || is_other_rules_place(f, &l.repo, &l.rule_id)) {
                rule.open.insert(l.place());
            }
        }
    }
    for f in &mut report.findings {
        if let Some(FindingKind::Deviation(d)) = &mut f.kind {
            let rule = &rules[&key(&f.repo, &f.rule_id)];
            let unlisted = rule.declared.saturating_sub(rule.accounted);
            d.deviating_sites = rule.open.len() + rule.more + unlisted;
        }
    }
}

#[cfg(test)]
#[path = "departures_tests.rs"]
mod tests;
