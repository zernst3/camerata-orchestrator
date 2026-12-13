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
use super::inventory::{AiInventory, EntryId, Found, Location, Reason};
use crate::arch_checker::{ArchViolation, RepoView};

/// One extractor: finds things in the repository and records them in the map.
pub trait AiExtractor: Send + Sync {
    /// Find call sites and stores, before ids exist. A file the extractor could not read goes
    /// to `found.unread` with the reason, never dropped (#835). The default finds nothing.
    fn locate(&self, repo: &RepoView<'_>, found: &mut Found) {
        let _ = (repo, found);
    }

    /// Fill sections of entries already in the map. The slice cannot grow or shrink, and
    /// [`build_map`] refuses the map if an extractor replaces or reorders entries, so an id or
    /// a location never changes here. The default fills nothing.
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
pub(crate) const EXTRACTOR_SLOTS: &[ExtractorSlot] = &[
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
    ExtractorSlot {
        file: "call_context",
        issue: 786,
        register: extractors::call_context::register,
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
pub(crate) fn collect_extractors(slots: &[ExtractorSlot]) -> Vec<Box<dyn AiExtractor>> {
    slots.iter().filter_map(|slot| (slot.register)()).collect()
}

/// The checks registered in `slots`, in slot order.
pub fn collect_checks(slots: &[CheckSlot]) -> Vec<Box<dyn AiMapCheck>> {
    slots.iter().filter_map(|slot| (slot.register)()).collect()
}

/// Every extractor this build ships. Crate-private (#835): outside the crate the map is built
/// through `model_calls::model_call_inventory`, which runs these behind the `ai-app` domain gate,
/// so a map with call sites never exists for a repository the domain is not armed on.
pub(crate) fn registered_extractors() -> Vec<Box<dyn AiExtractor>> {
    collect_extractors(EXTRACTOR_SLOTS)
}

/// Every check this build ships.
pub fn registered_checks() -> Vec<Box<dyn AiMapCheck>> {
    collect_checks(CHECK_SLOTS)
}

/// Why [`build_map`] refused to return a map.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MapBuildError {
    /// An extractor replaced or reordered entries while enriching. The ids are the key a later
    /// inspection matches on, so the map is refused rather than returned with wrong ids.
    #[error(
        "extractor {extractor} (0-based, in run order) replaced or reordered map entries while \
         enriching; enrich may only fill sections"
    )]
    EntriesChanged { extractor: usize },
}

/// Build the map of one repository with `extractors`: locate, build (ids), enrich, normalize.
///
/// After each extractor's `enrich`, every entry must still be where it was, with the same id
/// and location. `enrich` gets the entries as a mutable slice, so the type alone cannot stop
/// an extractor replacing an entry (which would also leave a "pending" id) or swapping two;
/// this check does, and refuses the map with [`MapBuildError::EntriesChanged`].
pub fn build_map(
    repo: &RepoView<'_>,
    extractors: &[Box<dyn AiExtractor>],
) -> Result<AiInventory, MapBuildError> {
    let mut found = Found::default();
    for extractor in extractors {
        extractor.locate(repo, &mut found);
    }
    let mut map = AiInventory::build(found);
    let before = entry_keys(&map);
    for (position, extractor) in extractors.iter().enumerate() {
        extractor.enrich(repo, &mut map);
        if entry_keys(&map) != before {
            return Err(MapBuildError::EntriesChanged {
                extractor: position,
            });
        }
    }
    map.normalize();
    Ok(map)
}

/// The id and location of every entry, call sites then stores, in map order.
fn entry_keys(map: &AiInventory) -> Vec<(EntryId, Location)> {
    let calls = map
        .call_sites()
        .iter()
        .map(|s| (s.id().clone(), s.location().clone()));
    let stores = map
        .vector_stores()
        .iter()
        .map(|s| (s.id().clone(), s.location().clone()));
    calls.chain(stores).collect()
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
