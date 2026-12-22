//! The `ai-app` domain: the AI built into a client's own product code (epic #369).
//!
//! Separate from the `agentic` domain, which governs how a team builds with AI. Everything here
//! is deterministic (owner clarification on #369, 2026-12-02):
//!
//! 1. **The map.** Extractors read the repository and build the AI surface map
//!    ([`inventory::AiInventory`]): every model call site with the facts the code shows about
//!    it. Wherever the code does not settle a question, the map says "not determined" with a
//!    reason.
//! 2. **The checks.** Each AI rule is a deterministic check over the map. It reports a finding
//!    only on facts in the map, with the lines cited. Where the map says "not determined", the
//!    check reports a coverage note for the coverage statement (#725), never a guessed finding.
//! 3. **The model** judges only the trust-boundary paths the map flags as possible (#728). Not
//!    in this module yet.
//!
//! # Where new work goes
//!
//! Each extractor and each check lives in its own file and registers itself through a slot in
//! [`registry`] (see that module). The slot files for the thin slice already exist, so a story
//! edits only its own file. The map's sections each have their own file under [`inventory`] for
//! the same reason.
//!
//! # Pattern rules
//!
//! A rule the code settles on its own, without the map (a named switch, a call shape), is a
//! pattern checker in [`patterns`]: an ordinary `ArchChecker` the inspection runs today. That
//! module also holds what the extractors reuse: code tokens without comments and strings, and
//! which runtime a file runs in.
//!
//! The keyed sample app for this domain is `crates/checks/tests/fixtures/acme-ai-sample/`.
//!
//! The map is built through the registry behind the `ai-app` domain gate, by
//! [`crate::model_calls::model_call_inventory`] (#835), with every file an extractor could not
//! read in its `unread` list. The inspection runs the checks on the map through one checker
//! ([`map_checker`], #382), which builds the map from the files it is handed. The run record and
//! the package read the map itself once the coverage statement (#725) and the package sections
//! land.

pub mod checks;
// Crate-private (#835): the map is built through `model_calls::model_call_inventory`.
pub(crate) mod extractors;
pub mod inventory;
pub mod map_checker;
pub mod patterns;
pub mod registry;

#[cfg(test)]
pub(crate) mod sample_tests;
