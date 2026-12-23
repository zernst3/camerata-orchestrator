//! Who found a row and what checked a rule, from what ran in this inspection (#1772).
//!
//! Neither is read from the rule. A rule's tier says how it could be checked and its citation says
//! which standard it follows; about 30 rules carry a tier that promises a check by code although
//! only the model reads the code for them, and most rules the model judges cite a standard. The
//! row's own producer and the run ledger say what happened.

use std::collections::{BTreeSet, HashMap};

use crate::onboard::{Finding, ScanReport, ARCH_PREVIEW_TOOL, PRODUCED_TIER_CAPTURE};
use crate::scan_ledger::{RuleTier, ScanLedger};
use crate::xlsx_export::vocabulary as v;

/// The `provenance` values of a row in the machine files.
pub(crate) const DETERMINISTIC: &str = "Deterministic";
pub(crate) const MODEL: &str = "AI-advisory";
pub(crate) const TOOL_PREFIX: &str = "Preview: ";
/// A row the reviewer wrote.
pub(crate) const REVIEWER: &str = "Reviewer";

/// One way a rule was checked, in the order the package names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    Code,
    Tool,
    Model,
}

/// What checked each rule in this run, by the ledger. An entry that did not run says nothing, but
/// for what a model did decide before the check stopped.
pub(crate) struct WaysChecked {
    by_rule: HashMap<String, BTreeSet<Way>>,
    /// Rules whose candidates a model judges, from a ledger that did not keep whether it did.
    not_recorded: BTreeSet<String>,
    /// Rules code or a tool checked in a run saved before the ledger kept whether a model took
    /// part, with the model review on: it may have read the code for them too.
    maybe_a_model_too: BTreeSet<String>,
    /// The ledger recorded no rule: a report saved before it existed, or one built by hand.
    no_ledger: bool,
}

impl WaysChecked {
    pub(crate) fn of(ledger: &ScanLedger) -> Self {
        let mut by_rule: HashMap<String, BTreeSet<Way>> = HashMap::new();
        let mut not_recorded = BTreeSet::new();
        let mut maybe_a_model_too = BTreeSet::new();
        let review_ran = ledger
            .rules()
            .any(|e| e.ran && e.tier == RuleTier::Semantic);
        for e in ledger.rules() {
            if e.model_took_part == Some(true) {
                by_rule
                    .entry(e.rule_id.clone())
                    .or_default()
                    .insert(Way::Model);
                // The candidates the model decided on are our own code's, also when it did not get
                // to all of them.
                if e.tier == RuleTier::Architectural && !ledger.deterministic_deselected() {
                    by_rule
                        .entry(e.rule_id.clone())
                        .or_default()
                        .insert(Way::Code);
                }
            }
            if !e.ran {
                continue;
            }
            // Only an old ledger says nothing of the model for one of these rules. Which rules
            // they are is all that is left to go by.
            if e.tier == RuleTier::Architectural
                && e.model_took_part.is_none()
                && camerata_checks::clone_rules::RULE_IDS.contains(&e.rule_id.as_str())
            {
                not_recorded.insert(e.rule_id.clone());
                continue;
            }
            let way = match e.tier {
                // The entry keeps the tier it was first recorded under. With the checks by code
                // turned off, a rule of theirs that ran was read by the model.
                RuleTier::Deterministic | RuleTier::Architectural
                    if ledger.deterministic_deselected() =>
                {
                    Way::Model
                }
                RuleTier::Deterministic | RuleTier::Architectural => Way::Code,
                RuleTier::ExternalTool => Way::Tool,
                RuleTier::Semantic => Way::Model,
                RuleTier::Unloaded => continue,
            };
            if review_ran && way != Way::Model && e.model_took_part.is_none() {
                maybe_a_model_too.insert(e.rule_id.clone());
            }
            by_rule.entry(e.rule_id.clone()).or_default().insert(way);
        }
        Self {
            by_rule,
            not_recorded,
            maybe_a_model_too,
            no_ledger: ledger.rules().next().is_none(),
        }
    }

    fn checked_by_code(&self, rule_id: &str) -> bool {
        if self.no_ledger {
            // Only the rules our own code answers can have come from it.
            return crate::onboard::AUDIT_RULES.contains(&rule_id)
                || camerata_checks::arch_checker::all_checker_rule_ids().contains(rule_id);
        }
        self.by_rule
            .get(rule_id)
            .is_some_and(|ways| ways.contains(&Way::Code))
    }

    /// Who found `f`: the outside tool, the reviewer, our own code or the model. A row nothing
    /// identifies is the model's: it is never called deterministic on a guess.
    pub(crate) fn provenance(&self, f: &Finding) -> String {
        use crate::report_export::overlay::{PROVENANCE_CAPTURE, REVIEWER_PROVENANCE};
        // Our own code found the candidate and a model decided that it is real.
        if crate::onboard::clone_advisory::redo::is_clone_row(f)
            && !matches!(
                f.kind,
                Some(camerata_api_types::audit::FindingKind::NotAssessed(_))
            )
        {
            return MODEL.to_string();
        }
        if let Some(tool) = f.preview_tool.as_deref() {
            return format!("{TOOL_PREFIX}{tool}");
        }
        if f.captures
            .get(PROVENANCE_CAPTURE)
            .is_some_and(|p| p == REVIEWER_PROVENANCE)
        {
            return REVIEWER.to_string();
        }
        // A row of a run saved before the producer was recorded: only the model's rows were rated.
        let rated = f.confidence.as_deref().is_some_and(|c| c != "needs-review");
        let by_code = match f.captures.get(PRODUCED_TIER_CAPTURE).map(String::as_str) {
            Some(producer) => producer == "deterministic",
            None => {
                crate::onboard::evidence_check::is_structurally_deterministic(f)
                    || (!rated
                        && !crate::onboard::evidence_check::is_marked_model_written(f)
                        && self.checked_by_code(&f.rule_id))
            }
        };
        if by_code { DETERMINISTIC } else { MODEL }.to_string()
    }

    /// How `rule_id` was checked, in the words of the workbook: what the ledger shows as run and
    /// who found the rows under it (`provenances`). The model can find a problem of a rule our
    /// own code checks too.
    pub(crate) fn label<'a>(
        &self,
        rule_id: &str,
        provenances: impl IntoIterator<Item = &'a str>,
    ) -> String {
        let mut ways = self.by_rule.get(rule_id).cloned().unwrap_or_default();
        let mut from_rows = provenances.into_iter().peekable();
        if from_rows.peek().is_none()
            && self.maybe_a_model_too.contains(rule_id)
            && !ways.contains(&Way::Model)
        {
            return v::HOW_NOT_RECORDED.to_string();
        }
        ways.extend(from_rows.filter_map(|p| match p {
            DETERMINISTIC => Some(Way::Code),
            MODEL => Some(Way::Model),
            p => match p.strip_prefix(TOOL_PREFIX)? {
                ARCH_PREVIEW_TOOL => Some(Way::Code),
                _ => Some(Way::Tool),
            },
        }));
        let not_recorded = self.not_recorded.contains(rule_id);
        if not_recorded && !ways.is_empty() {
            ways.insert(Way::Code);
        }
        if ways.is_empty() {
            // Without a ledger the rule can read clean, so "Not checked" would contradict it.
            return if self.no_ledger || not_recorded {
                v::HOW_NOT_RECORDED
            } else {
                v::HOW_NOT_CHECKED
            }
            .to_string();
        }
        ways.into_iter()
            .map(|w| match w {
                Way::Code => v::SOURCE_DETERMINISTIC,
                Way::Tool => v::SOURCE_TOOL,
                Way::Model => v::SOURCE_MODEL_REVIEWED,
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// [`WaysChecked::of`] the ledger of `report`.
pub(crate) fn ways_checked(report: &ScanReport) -> WaysChecked {
    WaysChecked::of(&report.ledger)
}
