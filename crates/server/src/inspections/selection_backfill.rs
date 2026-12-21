//! Keeping and rebuilding an inspection's rule selection through the app state (#1602), and the
//! rules a saved inspection opens with on the Inspection screen.
//!
//! The method itself is pure ([`super::selected_rules`]); this file reads what it needs: the
//! inspection's own copy of its rules (or the live library), the run's request when its folder
//! still holds it, and writes the result through the inspection store once.

use super::selected_rules::{self, RuleSource, SelectedRule};
use super::InspectionEntry;

/// The rules a saved inspection opens with: the proposal its rule table shows (the whole rule
/// library for the report's stacks, as a fresh scan proposes) and the selection it ran.
#[derive(Debug, Clone, Default)]
pub struct OpeningRules {
    pub proposed: Vec<crate::onboard::ProposedRule>,
    pub selected: Vec<SelectedRule>,
}

/// One rule of a run's saved request (`run.json` `args.rules`), as the app's audit start reads
/// it.
#[derive(serde::Deserialize)]
struct RequestRule {
    #[serde(default)]
    id: String,
    #[serde(default)]
    directive: String,
    #[serde(default)]
    repos: Vec<String>,
}

/// The rule selection the run `run_id` was started with, read from its saved request, when its
/// folder still exists and the request names its rules. `None` otherwise (a command line run's
/// arguments name no rules; a deleted source removed the folder).
fn run_request_selection(run_id: &str) -> Option<Vec<crate::onboard::SelectedRule>> {
    let record = crate::run_store::read_record(run_id).ok()?;
    let rules: Vec<RequestRule> = serde_json::from_value(record.args.get("rules")?.clone()).ok()?;
    let rules: Vec<crate::onboard::SelectedRule> = rules
        .into_iter()
        .filter(|r| !r.id.trim().is_empty())
        .map(|r| crate::onboard::SelectedRule {
            id: r.id,
            directive: r.directive,
            repos: r.repos,
        })
        .collect();
    (!rules.is_empty()).then_some(rules)
}

impl crate::AppState {
    /// The inspection's own copy of the rules its run ran with, verified against its digest.
    /// `None` when it kept none or the copy does not verify.
    pub(crate) fn inspection_rule_copy(
        &self,
        entry: &InspectionEntry,
    ) -> Option<camerata_rules::RuleSet> {
        let digest = entry.rule_digest.as_deref()?;
        let bytes = match self.inspections.rule_snapshot_bytes(digest) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return None,
            Err(e) => {
                tracing::warn!(inspection = %entry.id, error = %e, "the inspection's copy of its rules could not be read");
                return None;
            }
        };
        match crate::run_store::rule_snapshot::decode(&bytes, digest) {
            Ok(rules) => Some(rules),
            Err(kind) => {
                tracing::warn!(inspection = %entry.id, reason = ?kind, "the inspection's copy of its rules does not verify");
                None
            }
        }
    }

    /// The selection a newly recorded inspection keeps: the one its scan ran when the report
    /// came straight from a scan in this process, else (an imported run) a rebuild from the
    /// inspection's own copy of its rules. `None` when neither is possible yet: it is rebuilt
    /// when the inspection is opened.
    pub(crate) fn selection_for_new_entry(
        &self,
        report: &crate::onboard::ScanReport,
        entry: &InspectionEntry,
    ) -> Option<Vec<SelectedRule>> {
        let ran = report.ledger.ran_selection();
        if !ran.is_empty() {
            let repos: Vec<String> = entry.repos.iter().map(|r| r.repo.clone()).collect();
            return Some(selected_rules::recorded_selection(ran, &repos));
        }
        let copy = self.inspection_rule_copy(entry)?;
        let request = report.run_id.as_deref().and_then(run_request_selection);
        let rebuilt = selected_rules::reconstruct_selected_rules(
            entry,
            RuleSource::InspectionCopy(&copy),
            request.as_deref(),
        );
        Some(rebuilt.rules)
    }

    /// The rules a rebuild reads from: the inspection's own copy, else the live library (said
    /// in the log), else none.
    async fn rules_for_rebuild(
        &self,
        entry: &InspectionEntry,
    ) -> (Option<camerata_rules::RuleSet>, bool) {
        if let Some(copy) = self.inspection_rule_copy(entry) {
            return (Some(copy), true);
        }
        let path = camerata_rules::corpus_path();
        if !path.exists() {
            return (None, false);
        }
        let (set, errs) = camerata_rules::load_corpus_lenient(&path).await;
        crate::log_corpus_load_errors("inspection rule selection rebuild", &errs);
        tracing::info!(
            inspection = %entry.id,
            "the inspection kept no copy of its rules; its selection is rebuilt against the current rule library"
        );
        (Some(set), false)
    }

    /// The rules the saved inspection `entry` of `project_id` opens with ([`OpeningRules`]). An
    /// inspection with no selection yet has it rebuilt ([`selected_rules::reconstruct_selected_rules`])
    /// and saved once through the store, so the second opening reads it back.
    pub(crate) async fn opening_rules(
        &self,
        project_id: &str,
        entry: &InspectionEntry,
    ) -> OpeningRules {
        let (rules, is_copy) = self.rules_for_rebuild(entry).await;
        let selected = match &entry.selected_rules {
            Some(selected) => selected.clone(),
            None => {
                let source = match (&rules, is_copy) {
                    (Some(r), true) => RuleSource::InspectionCopy(r),
                    (Some(r), false) => RuleSource::LiveLibrary(r),
                    (None, _) => RuleSource::None,
                };
                let request = entry
                    .report
                    .run_id
                    .as_deref()
                    .and_then(run_request_selection);
                let rebuilt =
                    selected_rules::reconstruct_selected_rules(entry, source, request.as_deref());
                tracing::info!(
                    inspection = %entry.id,
                    pairs = rebuilt.rules.len(),
                    fingerprint_verified = rebuilt.fingerprint_verified,
                    "rebuilt the rule selection of an inspection saved without one"
                );
                match self.inspections.set_selected_rules(
                    project_id,
                    &entry.id,
                    rebuilt.rules.clone(),
                ) {
                    Ok(_) => {}
                    Err(e) => tracing::warn!(
                        inspection = %entry.id,
                        error = %e,
                        "could not save the rebuilt rule selection; it is rebuilt again next time"
                    ),
                }
                rebuilt.rules
            }
        };
        let proposed = match &rules {
            Some(rules) => {
                let repo_domains: Vec<(String, Vec<String>)> = entry
                    .report
                    .stacks
                    .iter()
                    .map(|s| {
                        (
                            s.repo.clone(),
                            crate::onboard::propose::domains_for_stack(s),
                        )
                    })
                    .collect();
                crate::onboard::propose_rules_from_library(rules, &repo_domains)
            }
            // No rules could be read at all: the report's own proposal is all there is.
            None => entry.report.proposed_rules.clone(),
        };
        OpeningRules { proposed, selected }
    }
}
