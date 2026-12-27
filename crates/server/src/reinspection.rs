//! Re-inspection: comparing an inspection with a later commit of the same code (epic #264).
//!
//! A problem's line number shifts whenever code is added above it. Before the engine can say
//! "this is the same problem" or "this place was fixed" across two commits, it has to know where
//! the original place went. [`diff_map`] answers that from the git diff between the two commits.
//! [`importers`] finds the files that import a changed file, which a Govern re-inspection reads
//! too when its setting is ticked (#791). [`earlier`] is the record that links an inspection to the
//! delivered one it continues from and [`delivered`] the frozen copy of what was delivered (#416,
//! #417). [`changed`] picks the files an inspection of changed code reads (#421), as described in
//! `docs/design/inspect-changed-code.md`.

pub mod after_fixes;
pub mod changed;
pub mod delivered;
pub mod diff_map;
pub mod earlier;
pub mod importers;
#[cfg(test)]
mod record_tests;
