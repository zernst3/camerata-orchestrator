//! Slot for #729: An unpinned model alias (item 1 of #729).
//!
//! Empty until #729 lands. Write the check in this file and return it from `register`; see
//! [`crate::ai_app::registry`].

use crate::ai_app::registry::AiMapCheck;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiMapCheck>> {
    None
}
