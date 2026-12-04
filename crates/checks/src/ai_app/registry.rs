//! Registration slots for the AI map's extractors and checks.
//!
//! # How a story registers its work
//!
//! Every extractor and every check has its own file, under [`super::extractors`] or
//! [`super::checks`], with one function:
//!
//! ```text
//! pub fn register() -> Option<Box<dyn AiMapCheck>> {   // or AiExtractor
//!     None
//! }
//! ```
//!
//! The file and its slot line below already exist for each thin slice story, with `register`
//! returning `None`. A story writes its extractor or check in that file and changes `None` to
//! `Some(Box::new(...))`. It does not edit this file, so stories built in parallel never meet
//! here.
//!
//! A story with no slot yet adds its file, one `mod` line in the folder's `mod.rs` and one slot
//! line below. A merge conflict there is one line. A test fails when a file in either folder
//! has no slot, or a slot has no file.
//!
//! # Order
//!
//! Extractors run in slot order. Locating runs first for every extractor, then the map is built
//! (ids assigned), then enriching runs for every extractor. Checks run in slot order; their
//! results are sorted afterwards, so check order never reaches the output.

use super::checks;
use super::extractors;
use super::inventory::{AiInventory, EntryId, Found, Reason};
use crate::arch_checker::{ArchViolation, RepoView};

/// One extractor: finds things in the repository and records them in the map.
pub trait AiExtractor: Send + Sync {
    /// Find call sites and stores, before ids exist. The default finds nothing.
    fn locate(&self, repo: &RepoView<'_>, found: &mut Found) {
        let _ = (repo, found);
    }

    /// Fill sections of entries already in the map. Cannot add or remove entries, or change an
    /// id. The default fills nothing.
    fn enrich(&self, repo: &RepoView<'_>, map: &mut AiInventory) {
        let _ = (repo, map);
    }
}

/// One AI rule, as a deterministic check over the map.
pub trait AiMapCheck: Send + Sync {
    /// The corpus rule ids this check answers.
    fn rule_ids(&self) -> &'static [&'static str];

    /// Run over the map. `repo` is there for facts outside the map a rule needs (a privacy
    /// notice, #727). Must never panic.
    fn check(&self, map: &AiInventory, repo: &RepoView<'_>) -> AiCheckReport;
}

/// What a check reports: findings on facts in the map, and coverage notes where the map says
/// "not determined". A not-determined fact is never a finding.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AiCheckReport {
    pub violations: Vec<ArchViolation>,
    pub coverage_notes: Vec<CoverageNote>,
}

/// A question a rule could not answer because the map does not settle it. Goes to the coverage
/// statement (#725).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CoverageNote {
    pub rule_id: String,
    /// The entry the question is about, when there is one.
    pub entry: Option<EntryId>,
    pub reason: Reason,
}

/// A registration slot for an extractor.
pub struct ExtractorSlot {
    /// The file under `extractors/`, without `.rs`.
    pub file: &'static str,
    /// The GitHub issue that fills the slot.
    pub issue: u32,
    pub register: fn() -> Option<Box<dyn AiExtractor>>,
}

/// A registration slot for a check.
pub struct CheckSlot {
    /// The file under `checks/`, without `.rs`.
    pub file: &'static str,
    /// The GitHub issue that fills the slot.
    pub issue: u32,
    pub register: fn() -> Option<Box<dyn AiMapCheck>>,
}

/// The extractor slots, in run order. The call-site extractor comes first: the others enrich
/// the call sites it finds.
pub const EXTRACTOR_SLOTS: &[ExtractorSlot] = &[
    ExtractorSlot {
        file: "call_sites",
        issue: 458,
        register: extractors::call_sites::register,
    },
    ExtractorSlot {
        file: "prompts",
        issue: 459,
        register: extractors::prompts::register,
    },
    ExtractorSlot {
        file: "tools_and_stores",
        issue: 460,
        register: extractors::tools_and_stores::register,
    },
    ExtractorSlot {
        file: "inputs",
        issue: 461,
        register: extractors::inputs::register,
    },
    ExtractorSlot {
        file: "outputs_and_identity",
        issue: 724,
        register: extractors::outputs_and_identity::register,
    },
];

/// The check slots.
pub const CHECK_SLOTS: &[CheckSlot] = &[
    CheckSlot {
        file: "browser_provider",
        issue: 371,
        register: checks::browser_provider::register,
    },
    CheckSlot {
        file: "output_sinks",
        issue: 374,
        register: checks::output_sinks::register,
    },
    CheckSlot {
        file: "untrusted_instructions",
        issue: 375,
        register: checks::untrusted_instructions::register,
    },
    CheckSlot {
        file: "personal_data_to_model",
        issue: 381,
        register: checks::personal_data_to_model::register,
    },
    CheckSlot {
        file: "unbounded_use",
        issue: 382,
        register: checks::unbounded_use::register,
    },
    CheckSlot {
        file: "endpoint_caller_check",
        issue: 726,
        register: checks::endpoint_caller_check::register,
    },
    CheckSlot {
        file: "privacy_notice",
        issue: 727,
        register: checks::privacy_notice::register,
    },
    CheckSlot {
        file: "unpinned_model",
        issue: 729,
        register: checks::unpinned_model::register,
    },
];

/// The extractors registered in `slots`, in slot order.
pub fn collect_extractors(slots: &[ExtractorSlot]) -> Vec<Box<dyn AiExtractor>> {
    slots.iter().filter_map(|slot| (slot.register)()).collect()
}

/// The checks registered in `slots`, in slot order.
pub fn collect_checks(slots: &[CheckSlot]) -> Vec<Box<dyn AiMapCheck>> {
    slots.iter().filter_map(|slot| (slot.register)()).collect()
}

/// Every extractor this build ships.
pub fn registered_extractors() -> Vec<Box<dyn AiExtractor>> {
    collect_extractors(EXTRACTOR_SLOTS)
}

/// Every check this build ships.
pub fn registered_checks() -> Vec<Box<dyn AiMapCheck>> {
    collect_checks(CHECK_SLOTS)
}

/// Build the map of one repository with `extractors`: locate, build (ids), enrich, normalize.
pub fn build_map(repo: &RepoView<'_>, extractors: &[Box<dyn AiExtractor>]) -> AiInventory {
    let mut found = Found::default();
    for extractor in extractors {
        extractor.locate(repo, &mut found);
    }
    let mut map = AiInventory::build(found);
    for extractor in extractors {
        extractor.enrich(repo, &mut map);
    }
    map.normalize();
    map
}

/// Run `checks` over the map and merge their reports in a fixed order.
pub fn run_checks(
    map: &AiInventory,
    repo: &RepoView<'_>,
    checks: &[Box<dyn AiMapCheck>],
) -> AiCheckReport {
    let mut report = AiCheckReport::default();
    for check in checks {
        let one = check.check(map, repo);
        report.violations.extend(one.violations);
        report.coverage_notes.extend(one.coverage_notes);
    }
    report.violations.sort_by(|a, b| {
        (&a.rule_id, &a.file, a.line, &a.object, &a.message)
            .cmp(&(&b.rule_id, &b.file, b.line, &b.object, &b.message))
    });
    report.coverage_notes.sort();
    report
}

#[cfg(test)]
mod tests;
