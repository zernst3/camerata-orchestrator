//! The call context extractor (#786): where each model call runs, which endpoints reach it and
//! the limits it runs under. Deterministic, like the call-site extractor (#458): every fact is
//! set from the code, or set not determined with a plain reason.
//!
//! # What it fills today (part 1 of #786)
//!
//! - **runtime** (`CallContext::runtime`): the runtime of the call's file, from the one decision
//!   the browser rule (#371) also reports on ([`crate::ai_app::patterns::runtime`]). JavaScript
//!   and TypeScript files read their directive, a queue worker signal, their path inside their
//!   package and their importers; Python files are server code or a queue worker.
//!
//! - **limits** (`CallSite::limits`, #382): the output limit, the time limit and the step limit
//!   each call runs under, and what the library does when the code sets none ([`limits`]).
//!
//! The entrypoints stay "not extracted" until the next part of #786 fills them.
//!
//! # How it runs
//!
//! The registry slot runs [`fill_context`] as an enriching extractor, after the call sites. Since
//! the wire-up (#835), [`crate::model_calls::model_call_inventory`] is the registry run behind the
//! domain gate, so it gives the runtime with the call sites, built once.

use crate::ai_app::inventory::AiInventory;
use crate::ai_app::patterns::runtime::RepoRuntimes;
use crate::ai_app::registry::AiExtractor;
use crate::arch_checker::RepoView;

pub(crate) mod limits;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiExtractor>> {
    Some(Box::new(CallContextExtractor))
}

/// The extractor in the registry's shape: it only enriches call sites another extractor found.
#[derive(Debug, Clone, Copy, Default)]
pub struct CallContextExtractor;

impl AiExtractor for CallContextExtractor {
    fn enrich(&self, repo: &RepoView<'_>, map: &mut AiInventory) {
        fill_context(repo, map);
    }
}

/// Fill the runtime and the limits of every call site in `map` from the files of `repo`. A map
/// with no call site reads nothing.
pub fn fill_context(repo: &RepoView<'_>, map: &mut AiInventory) {
    if map.call_sites().is_empty() {
        return;
    }
    let runtimes = RepoRuntimes::new(repo.files);
    for site in map.call_sites_mut() {
        site.context.runtime = runtimes.runtime_of(site.location().file.as_str());
    }
    limits::fill(repo, map);
}

#[cfg(test)]
mod tests;
