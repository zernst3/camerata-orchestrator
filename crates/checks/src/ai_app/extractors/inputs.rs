//! Slot for #461: The data each call sends to a model.
//!
//! Empty until #461 lands. Write the extractor in this file and return it from `register`;
//! see [`crate::ai_app::registry`].

use crate::ai_app::registry::AiExtractor;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiExtractor>> {
    None
}
