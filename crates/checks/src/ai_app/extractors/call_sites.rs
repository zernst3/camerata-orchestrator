//! Slot for #458: Model call sites and model ids. Runs first: the other extractors enrich the call sites it finds.
//!
//! The extractor itself lives in its own module, [`crate::model_calls`] (#458), and is wired here
//! by #835. It adds every call site it finds to `Found::call_sites` and every file it could not
//! read to `Found::unread`, so the registry keeps both. The public way to build the map is
//! [`crate::model_calls::model_call_inventory`], which runs the registry behind the `ai-app`
//! domain gate.

use crate::ai_app::registry::AiExtractor;
use crate::model_calls::ModelCallExtractor;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiExtractor>> {
    Some(Box::new(ModelCallExtractor))
}
