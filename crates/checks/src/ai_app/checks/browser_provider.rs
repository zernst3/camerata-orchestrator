//! Slot for #371: A provider SDK or a provider host reachable from browser code.
//!
//! Empty until #371 lands. Write the check in this file and return it from `register`; see
//! [`crate::ai_app::registry`].

use crate::ai_app::registry::AiMapCheck;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiMapCheck>> {
    None
}
