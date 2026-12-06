//! Slot for #382: A model call with no output cap or timeout, and an agent run with no step limit.
//!
//! Empty until #382 lands. Write the check in this file and return it from `register`; see
//! [`crate::ai_app::registry`].

use crate::ai_app::registry::AiMapCheck;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiMapCheck>> {
    None
}
