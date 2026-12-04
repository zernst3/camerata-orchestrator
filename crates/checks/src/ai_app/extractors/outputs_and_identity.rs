//! Slot for #724: Where each call's output goes, and which identity the call runs with.
//!
//! Empty until #724 lands. Write the extractor in this file and return it from `register`;
//! see [`crate::ai_app::registry`].

use crate::ai_app::registry::AiExtractor;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiExtractor>> {
    None
}
