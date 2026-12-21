//! The per-repo rule selection an inspection ran with (#1602).
//!
//! # Why this exists
//!
//! An inspection used to keep only the union of the rule ids it audited
//! (`report.provenance.audited_rule_ids`) and a fingerprint of its selection
//! (`rules_fingerprint`), never the selection itself: which rule ran on which repo, under which
//! directive. Opening a saved inspection therefore could not show what was inspected, and the
//! owner could not re-apply it without rerunning the inspection. Every inspection now keeps the
//! selection on its entry ([`super::InspectionEntry::selected_rules`]): one row per (rule, repo)
//! with the directive it was audited under.
//!
//! # Recorded or rebuilt
//!
//! A new inspection writes the list from the selection its scan actually ran (the same list its
//! rule fingerprint was computed from), marked [`SelectionSource::Recorded`]. An inspection saved
//! before the field existed has it rebuilt from its own record ([`reconstruct_selected_rules`]):
//! - the pairs come from the report's ledger (one entry per rule and repo the scan recorded),
//!   for the ids the report says it audited, leaving out an entry whose skip reason says the
//!   rule was not armed for the repo, and grouped by the repo binding the scan noted for each
//!   rule (`ledger.rule_scopes`);
//! - each rule's content hash comes from the inspection's own copy of its rules (its
//!   `rule_digest` snapshot), or from the live rule library when it kept none (said so);
//! - the fingerprint is computed again exactly as the scan computed it
//!   ([`crate::scan_cache::rules_fingerprint_with_content`]) and compared with the stored one.
//!   Equal: `fingerprint_verified: true`, the rebuilt list is what ran. Not equal: the list is
//!   kept, marked not verified with the reason, and the parts that could differ are logged.
//!
//! The directive of each (rule, repo) is the run's own request when its folder still holds it,
//! else the rule's default option text (the directive a rule nobody chose an option for is
//! audited under).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::InspectionEntry;

/// Where an inspection's selection came from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SelectionSource {
    /// Written by the inspection itself from the selection its scan ran.
    Recorded,
    /// Rebuilt from an older inspection's record ([`reconstruct_selected_rules`]).
    Reconstructed {
        /// Whether the rebuilt selection fingerprints to the inspection's stored
        /// `rules_fingerprint`: true means it is exactly what ran.
        fingerprint_verified: bool,
        /// Why it could not be verified, in words for the operator. `None` when verified.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

/// One rule an inspection ran on one repo, with the directive it was audited under.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SelectedRule {
    pub id: String,
    pub repo: String,
    pub directive: String,
    pub source: SelectionSource,
}

/// The rules a rebuild reads each rule's content hash (and default directive) from.
#[derive(Clone, Copy)]
pub enum RuleSource<'a> {
    /// The inspection's own copy of the rules its run ran with (its `rule_digest` snapshot).
    InspectionCopy(&'a camerata_rules::RuleSet),
    /// The live rule library: the inspection kept no copy of its own.
    LiveLibrary(&'a camerata_rules::RuleSet),
    /// No rules at all could be read.
    None,
}

impl<'a> RuleSource<'a> {
    fn rules(self) -> Option<&'a camerata_rules::RuleSet> {
        match self {
            Self::InspectionCopy(r) | Self::LiveLibrary(r) => Some(r),
            Self::None => None,
        }
    }
}

/// What [`reconstruct_selected_rules`] made: the rows (each marked with the same source) and
/// the verification outcome, kept apart for the caller's log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reconstruction {
    pub rules: Vec<SelectedRule>,
    pub fingerprint_verified: bool,
    pub reason: Option<String>,
    /// The fingerprint the rebuild computed (the grouped form), for the log.
    pub recomputed_fingerprint: String,
}

/// The selection a scan ran ([`crate::onboard::SelectedRule`], as its fingerprint was computed
/// from), one row per (rule, repo), marked [`SelectionSource::Recorded`]. A project-level rule
/// (no repos) is a row for every repo in `repos` (the inspection's audited repos).
pub fn recorded_selection(
    ran: &[crate::onboard::SelectedRule],
    repos: &[String],
) -> Vec<SelectedRule> {
    let mut out = Vec::new();
    for rule in ran {
        let bound: &[String] = if rule.repos.is_empty() {
            repos
        } else {
            &rule.repos
        };
        for repo in bound {
            out.push(SelectedRule {
                id: rule.id.clone(),
                repo: repo.clone(),
                directive: rule.directive.clone(),
                source: SelectionSource::Recorded,
            });
        }
    }
    out
}

/// Whether a ledger skip reason says the rule was not armed for the repo: such an entry is not
/// part of the selection.
fn not_armed(skip_reason: Option<&str>) -> bool {
    skip_reason.is_some_and(|r| r.trim_start().to_ascii_lowercase().starts_with("not armed"))
}

/// The fingerprint of `parts` (rule id and its repo binding) as the scan computed it.
fn fingerprint_of<'a>(
    parts: impl Iterator<Item = (&'a str, &'a [String])>,
    rules: Option<&camerata_rules::RuleSet>,
) -> String {
    crate::scan_cache::rules_fingerprint_with_content(parts.map(|(id, repos)| {
        (
            id,
            repos,
            rules
                .and_then(|c| c.get_by_id(id))
                .map(camerata_rules::Rule::content_hash),
        )
    }))
}

/// Rebuild the selection an older inspection ran with from its own record, and check it against
/// the stored rule fingerprint. See the module docs for the method.
///
/// `request` is the selection the run's request named (its `run.json`), when the run's folder
/// still holds it: it is tried first, exactly as the scan would have reduced it (the rules a
/// scan never assesses dropped), and wins when it fingerprints to the stored value.
pub fn reconstruct_selected_rules(
    entry: &InspectionEntry,
    source: RuleSource<'_>,
    request: Option<&[crate::onboard::SelectedRule]>,
) -> Reconstruction {
    let rules = source.rules();
    let stored = entry.rules_fingerprint.as_str();
    let audited_repos: Vec<String> = entry.repos.iter().map(|r| r.repo.clone()).collect();

    // 1. The run's own request, reduced the way the scan reduced it.
    if let Some(request) = request {
        let ran = crate::onboard::inspectable_rules_for_scan(request, rules);
        let fp = fingerprint_of(
            ran.iter().map(|r| (r.id.as_str(), r.repos.as_slice())),
            rules,
        );
        if !ran.is_empty() && fp == stored {
            let rows = recorded_selection(&ran, &audited_repos)
                .into_iter()
                .map(|mut r| {
                    r.source = SelectionSource::Reconstructed {
                        fingerprint_verified: true,
                        reason: None,
                    };
                    r
                })
                .collect();
            return Reconstruction {
                rules: rows,
                fingerprint_verified: true,
                reason: None,
                recomputed_fingerprint: fp,
            };
        }
    }

    // 2. The ledger.
    let ledger = &entry.report.ledger;
    let mut audited: Vec<String> = Vec::new();
    for id in &entry.report.provenance.audited_rule_ids {
        if !audited.iter().any(|a| a == id) {
            audited.push(id.clone());
        }
    }
    let audited_set: BTreeSet<&str> = audited.iter().map(String::as_str).collect();
    // The app's per-repo tables send one selected entry per (rule, repo), so the scan audited an
    // id once per repo and noted only the last entry's binding: the ledger's pairs are the
    // record then, not the noted bindings.
    let per_repo_shape = entry.report.provenance.audited_rule_ids.len() > audited.len();
    // Every armed (rule, repo) pair the ledger recorded for an audited rule.
    let mut ledger_repos: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for e in ledger.rules() {
        if e.repo.is_empty()
            || !audited_set.contains(e.rule_id.as_str())
            || not_armed(e.skip_reason.as_deref())
            || (!per_repo_shape && !ledger.rule_applies_to_repo(&e.rule_id, &e.repo))
        {
            continue;
        }
        let list = ledger_repos.entry(e.rule_id.as_str()).or_default();
        if !list.contains(&e.repo) {
            list.push(e.repo.clone());
        }
    }
    // Grouped as the scan grouped them: each rule with the repo binding it noted, else the
    // repos the ledger recorded it on.
    let mut grouped: Vec<(String, Vec<String>)> = Vec::with_capacity(audited.len());
    let mut without_scope = 0usize;
    for id in &audited {
        let scope = ledger.rule_scope(id).filter(|_| !per_repo_shape);
        let repos = match scope {
            Some(scope) => scope.to_vec(),
            None => {
                if !per_repo_shape {
                    without_scope += 1;
                }
                ledger_repos.get(id.as_str()).cloned().unwrap_or_default()
            }
        };
        grouped.push((id.clone(), repos));
    }
    let grouped_fp = fingerprint_of(
        grouped.iter().map(|(id, r)| (id.as_str(), r.as_slice())),
        rules,
    );
    // The same pairs one entry per (rule, repo), the shape the app's per-repo tables send.
    let pairs: Vec<(String, Vec<String>)> = grouped
        .iter()
        .flat_map(|(id, repos)| {
            let bound: Vec<String> = if repos.is_empty() {
                audited_repos.clone()
            } else {
                repos.clone()
            };
            bound.into_iter().map(move |repo| (id.clone(), vec![repo]))
        })
        .collect();
    let per_pair_fp = fingerprint_of(
        pairs.iter().map(|(id, r)| (id.as_str(), r.as_slice())),
        rules,
    );
    let verified = !stored.is_empty() && (grouped_fp == stored || per_pair_fp == stored);
    let reason = if verified {
        None
    } else {
        let missing_hash = audited
            .iter()
            .filter(|id| rules.and_then(|c| c.get_by_id(id)).is_none())
            .count();
        let reason =
            not_verified_reason(stored, source, missing_hash, without_scope, audited.len());
        tracing::warn!(
            inspection = %entry.id,
            stored = stored,
            recomputed_grouped = %grouped_fp,
            recomputed_per_pair = %per_pair_fp,
            audited_rules = audited.len(),
            pairs = pairs.len(),
            rules_without_content_hash = missing_hash,
            rules_without_recorded_binding = without_scope,
            rule_source = source_name(source),
            "the rebuilt rule selection does not match the inspection's rule fingerprint"
        );
        Some(reason)
    };
    let directive_of = |id: &str, repo: &str| -> String {
        request
            .and_then(|req| {
                req.iter()
                    .find(|r| {
                        r.id == id && (r.repos.is_empty() || r.repos.iter().any(|x| x == repo))
                    })
                    .map(|r| r.directive.clone())
            })
            .or_else(|| {
                rules
                    .and_then(|c| c.get_by_id(id))
                    .map(crate::onboard::selection::library_default_directive)
            })
            .unwrap_or_else(|| id.to_string())
    };
    let source_mark = SelectionSource::Reconstructed {
        fingerprint_verified: verified,
        reason: reason.clone(),
    };
    let rows = pairs
        .iter()
        .map(|(id, repo)| {
            let repo = repo.first().cloned().unwrap_or_default();
            SelectedRule {
                directive: directive_of(id, &repo),
                id: id.clone(),
                repo,
                source: source_mark.clone(),
            }
        })
        .collect();
    Reconstruction {
        rules: rows,
        fingerprint_verified: verified,
        reason,
        recomputed_fingerprint: grouped_fp,
    }
}

fn source_name(source: RuleSource<'_>) -> &'static str {
    match source {
        RuleSource::InspectionCopy(_) => "inspection copy",
        RuleSource::LiveLibrary(_) => "live library",
        RuleSource::None => "none",
    }
}

/// The reason a rebuilt selection is not verified, in words for the line above the rules table.
fn not_verified_reason(
    stored: &str,
    source: RuleSource<'_>,
    missing_hash: usize,
    without_scope: usize,
    audited: usize,
) -> String {
    if stored.is_empty() {
        return "the inspection stored no rule fingerprint to check against".to_string();
    }
    if audited == 0 {
        return "the inspection recorded no audited rules".to_string();
    }
    let mut why = "its rule fingerprint does not match".to_string();
    match source {
        RuleSource::LiveLibrary(_) => {
            why.push_str("; the inspection kept no copy of its rules, so the current rule library was used and may have changed since");
        }
        RuleSource::None => {
            why.push_str("; no rules could be read to check it against");
        }
        RuleSource::InspectionCopy(_) => {}
    }
    if missing_hash > 0 {
        why.push_str(&format!(
            "; {missing_hash} of its {audited} rules are not in the rules it was checked against"
        ));
    }
    if without_scope > 0 {
        why.push_str(&format!(
            "; {without_scope} rules have no recorded repo binding"
        ));
    }
    why
}

/// The line above the rules table for a selection, when it was rebuilt: `None` for a recorded
/// one (or none).
pub fn rebuilt_line(rules: &[SelectedRule]) -> Option<String> {
    match rules.first().map(|r| &r.source) {
        Some(SelectionSource::Reconstructed {
            fingerprint_verified: true,
            ..
        }) => Some("Rules this inspection ran, rebuilt from its record (verified)".to_string()),
        Some(SelectionSource::Reconstructed {
            fingerprint_verified: false,
            reason,
        }) => Some(format!(
            "Rules this inspection ran, rebuilt from its record (not verified: {})",
            reason
                .as_deref()
                .unwrap_or("its rule fingerprint does not match")
        )),
        _ => None,
    }
}

#[cfg(test)]
#[path = "selected_rules_tests.rs"]
mod tests;
