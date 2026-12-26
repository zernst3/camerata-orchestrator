//! Re-inspection: comparing an inspection with a later commit of the same code (epic #264).
//!
//! A problem's line number shifts whenever code is added above it. Before the engine can say
//! "this is the same problem" or "this place was fixed" across two commits, it has to know where
//! the original place went. [`diff_map`] answers that from the git diff between the two commits.
//! [`importers`] finds the files that import a changed file, which a Govern re-inspection reads
//! too when its setting is ticked (#791). [`changed`] picks the files an inspection of changed code
//! reads (#421).

pub mod changed;
pub mod diff_map;
pub mod importers;
