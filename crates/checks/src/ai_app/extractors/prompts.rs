//! Slot for #459: Where each call's prompts live (never the prompt text).
//!
//! Empty until #459 lands. Write the extractor in this file and return it from `register`;
//! see [`crate::ai_app::registry`].

use crate::ai_app::registry::AiExtractor;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiExtractor>> {
    None
}
