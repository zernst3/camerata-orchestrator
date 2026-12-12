//! Slot for #382: A model call with no output cap or timeout, and an agent run with no step limit.
//!
//! With #726: an endpoint that checks no caller is #726's to report, so this rule reports an
//! endpoint's missing per-caller limit only where
//! [`super::endpoint_caller_check::leaves_caller_unchecked`] is false (one report per endpoint
//! and call; see that module's doc).
//!
//! Empty until #382 lands. Write the check in this file and return it from `register`; see
//! [`crate::ai_app::registry`].

use crate::ai_app::registry::AiMapCheck;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiMapCheck>> {
    None
}
