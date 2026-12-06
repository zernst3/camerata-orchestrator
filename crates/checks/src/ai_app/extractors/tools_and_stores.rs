//! Slot for #460: The tools each call gives a model, and the vector stores the code builds.
//!
//! Empty until #460 lands. Write the extractor in this file and return it from `register`;
//! see [`crate::ai_app::registry`].

use crate::ai_app::registry::AiExtractor;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiExtractor>> {
    None
}
