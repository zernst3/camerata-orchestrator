//! What **Rescan changes** says about the rules (#1635).
//!
//! The rescan compares code. When a rule was corrected and the code was not touched, "Nothing
//! changed" was true of the code and wrong about the inspection, whose findings rest on the old
//! text. So the rules the inspection ran with ([`crate::export_rules::rules_for_run`], its own
//! verified record) are compared with the library as it is now, by id and content
//! ([`camerata_rules::Rule::content_hash`], which leaves out the version number and the review
//! date). Only the rules the inspection used count: the ones it was asked to check and the ones a
//! finding names, since the checks that always run report under rules nobody selected. A record
//! that cannot be read is said, never passed over: nothing was compared then.
//!
//! This only reads. It removes no finding and starts nothing.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::rescan::{ChangedRule, RescanRules, MOST_LISTED};
use camerata_rules::RuleSet;

use crate::onboard::{Finding, ScanReport};
use crate::run_store::rule_snapshot::{RefusalKind, SnapshotRefusal};

/// Whether the code is the same as the inspection's, which decides what the sentence offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Code {
    /// Nothing starts: the sentence offers a full inspection.
    Same,
    /// The rescan starts, and the sentence says what it does with the files that did not change.
    Changed(UnchangedFiles),
}

/// What the rescan that starts does with the files that did not change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UnchangedFiles {
    /// The engine reads every file again: a rule it was asked to check changed, or the model, the
    /// prompt or a setting did.
    ReadAgain,
    /// The engine keeps its AI reviewer's findings there. A rule nobody selected that the checks
    /// that always run report under can change without changing this.
    Kept,
    /// The AI review cannot run at all, which the inspection itself says: nothing is claimed.
    NoReview,
}

impl UnchangedFiles {
    fn sentence(self) -> &'static str {
        match self {
            Self::ReadAgain => " Every file is inspected again.",
            Self::Kept => {
                " Only the files of this rescan are read again: the AI reviewer's findings in the \
                 other files stay as they are. Run a full inspection to have every file read again."
            }
            Self::NoReview => "",
        }
    }
}

/// What to say about the rules of the inspection behind `report`; `None` when every rule it used
/// reads today as it did then. `ran_with` is the inspection's own record of its rules and `today`
/// the library as it is now.
pub(super) fn compare(
    report: &ScanReport,
    ran_with: Result<RuleSet, SnapshotRefusal>,
    today: &RuleSet,
    code: Code,
) -> Option<RescanRules> {
    let ran_with = match ran_with {
        Ok(rules) if !rules.is_empty() => rules,
        Ok(_) => return Some(not_compared("the saved copy holds no rules", code)),
        Err(refusal) => return Some(not_compared(why_not(&refusal.kind), code)),
    };
    let findings = findings_by_rule(report);
    let used: BTreeSet<&str> = report
        .provenance
        .audited_rule_ids
        .iter()
        .chain(findings.keys())
        .map(String::as_str)
        .collect();
    // An id the record does not hold is not a library rule (a name the model made up, a tool's
    // own rule): the library cannot have changed it.
    let changed: Vec<_> = used
        .into_iter()
        .filter_map(|id| ran_with.get_by_id(id))
        .filter(|then| {
            today
                .get_by_id(&then.id.0)
                .is_none_or(|now| now.content_hash() != then.content_hash())
        })
        .collect();
    if changed.is_empty() {
        return None;
    }
    let mut with_findings: Vec<ChangedRule> = changed
        .iter()
        .filter_map(|rule| {
            findings.get(&rule.id.0).map(|count| ChangedRule {
                rule_id: rule.id.0.clone(),
                title: rule.title.clone(),
                findings: *count,
            })
        })
        .collect();
    with_findings
        .sort_by(|a, b| (b.findings, a.rule_id.as_str()).cmp(&(a.findings, b.rule_id.as_str())));
    let more_with_findings = with_findings.len().saturating_sub(MOST_LISTED);
    with_findings.truncate(MOST_LISTED);
    Some(RescanRules {
        compared: true,
        changed: changed.len(),
        with_findings,
        more_with_findings,
        message: changed_message(changed.len(), code),
    })
}

fn changed_message(changed: usize, code: Code) -> String {
    let (count, have, them) = if changed == 1 {
        ("1 rule".to_string(), "has", "it")
    } else {
        (format!("{changed} rules"), "have", "them")
    };
    match code {
        Code::Same => format!(
            "The code hasn't changed since the last inspection, but {count} {have}. Run a full \
             inspection to use {them}."
        ),
        Code::Changed(files) => format!(
            "{count} {have} also changed since the last inspection.{}",
            files.sentence()
        ),
    }
}

/// The answer when the rules the inspection ran with could not be read, for the reason `why`.
fn not_compared(why: &str, code: Code) -> RescanRules {
    let message = match code {
        Code::Same => format!(
            "The code hasn't changed since the last inspection, but the rules it ran with can't \
             be compared with today's: {why}. Run a full inspection to use today's rules."
        ),
        Code::Changed(files) => format!(
            "The rules the last inspection ran with can't be compared with today's: {why}.{}",
            files.sentence()
        ),
    };
    RescanRules {
        compared: false,
        changed: 0,
        with_findings: Vec::new(),
        more_with_findings: 0,
        message,
    }
}

/// Why the record cannot be used, in a few words. The refusal's own text is about exporting.
fn why_not(kind: &RefusalKind) -> &'static str {
    match kind {
        RefusalKind::NoRun => "it has no saved run",
        RefusalKind::NoPin | RefusalKind::NoRules | RefusalKind::Missing => {
            "they were not saved with it"
        }
        RefusalKind::RunUnreadable(_) => "its saved run can't be read",
        RefusalKind::Unreadable(_)
        | RefusalKind::Dropped { .. }
        | RefusalKind::DigestMismatch { .. } => "the saved copy can't be read",
        RefusalKind::NotLoaded { .. } => "some of its rules did not load when it started",
    }
}

/// How many of the report's findings name each rule. A finding counts once under each rule it
/// names (its own, one merged into it and the rule of a source folded into it), and a name the
/// model made up counts under the library rule it was fitted to. A finding a comment or a baseline
/// record sets aside is not counted. A saved report has no folded places left to read
/// (`ScanReport::normalize_loaded` makes each a finding of its own).
fn findings_by_rule(report: &ScanReport) -> BTreeMap<String, usize> {
    let fits = crate::rule_fit::fits_of(report.ledger.rule_fit());
    let library = |id: &str| fits.get(id).map_or(id, |fit| *fit).to_string();
    let named = |f: &Finding| -> BTreeSet<String> {
        std::iter::once(crate::rule_fit::grouping_rule_id(f).to_string())
            .chain(f.also_matches.iter().map(|id| library(id)))
            .chain(f.flagged_by.iter().map(|b| library(&b.rule_id)))
            .collect()
    };
    let mut counts = BTreeMap::new();
    for finding in &report.findings {
        if crate::finding_status::is_suppressed(&finding.status) {
            continue;
        }
        for rule in named(finding) {
            *counts.entry(rule).or_insert(0) += 1;
        }
    }
    counts
}
