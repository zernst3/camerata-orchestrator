//! Slot for #371: A provider SDK or a provider host reachable from browser code.
//!
//! The rule shipped as a pattern checker that reads the code directly
//! ([`crate::ai_app::patterns::browser_provider`]), because the map has no call sites until
//! #458 and its `runtime` fact has no extractor yet: a check here would report nothing today.
//! The slot stays empty until the map is fed (wave 3 on #369); the rule then moves here with the
//! same runtime decision ([`crate::ai_app::patterns::runtime`]), and the pattern checker leaves
//! `patterns::checkers()` in the same change, so the rule is never reported twice.

use crate::ai_app::registry::AiMapCheck;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiMapCheck>> {
    None
}
