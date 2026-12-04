//! Slot for #727: A privacy notice that names no model provider and no AI use while personal data reaches a model.
//!
//! Empty until #727 lands. Write the check in this file and return it from `register`; see
//! [`crate::ai_app::registry`].

use crate::ai_app::registry::AiMapCheck;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiMapCheck>> {
    None
}
