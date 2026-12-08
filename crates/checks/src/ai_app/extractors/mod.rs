//! The extractors that build the map, one per file. Each file registers itself through its
//! slot in [`super::registry::EXTRACTOR_SLOTS`].

pub mod call_context;
pub mod call_sites;
pub mod inputs;
pub mod outputs_and_identity;
pub mod prompts;
pub mod tools_and_stores;
