//! The AI rules, one deterministic check over the map per file. Each file registers itself
//! through its slot in [`super::registry::CHECK_SLOTS`].

pub mod browser_provider;
pub mod endpoint_caller_check;
pub mod output_sinks;
pub mod personal_data_to_model;
pub mod privacy_notice;
pub mod unbounded_use;
pub mod unpinned_model;
pub mod untrusted_instructions;
