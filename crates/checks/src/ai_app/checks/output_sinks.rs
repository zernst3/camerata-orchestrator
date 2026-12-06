//! Slot for #374: Model output reaching HTML, raw SQL, eval or shell, a file path or a permission decision.
//!
//! Empty until #374 lands. Write the check in this file and return it from `register`; see
//! [`crate::ai_app::registry`].

use crate::ai_app::registry::AiMapCheck;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiMapCheck>> {
    None
}
