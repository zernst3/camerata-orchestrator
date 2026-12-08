//! Slot for #786: where each call runs, what reaches it and the limits it runs under.

use crate::ai_app::inventory::AiInventory;
use crate::ai_app::registry::AiExtractor;
use crate::arch_checker::RepoView;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiExtractor>> {
    None
}

/// Fill each call site's runtime.
pub fn fill_context(repo: &RepoView<'_>, map: &mut AiInventory) {
    let _ = (repo, map);
}

#[cfg(test)]
mod tests;
