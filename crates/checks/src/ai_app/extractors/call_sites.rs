//! Slot for #458: Model call sites and model ids. Runs first: the other extractors enrich the call sites it finds.
//!
//! Empty until #458 lands. Write the extractor in this file and return it from `register`;
//! see [`crate::ai_app::registry`].

use crate::ai_app::registry::AiExtractor;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiExtractor>> {
    None
}
