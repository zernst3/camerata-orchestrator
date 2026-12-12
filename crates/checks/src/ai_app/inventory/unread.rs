//! The unread files channel (#835): source files an extractor could not read, each with the
//! reason, so a call site there is never silently missing from the map.
//!
//! An extractor adds them to [`super::Found::unread`] while it locates; [`super::AiInventory`]
//! keeps them, sorted, in [`super::AiInventory::unread`], and the coverage statement (#725)
//! names them as not read. The channel is one list of `{ file, reason }` and nothing else, so a
//! reader needs no other type.
//!
//! ```text
//! "unread": [ { "file": "src/deep.ts", "reason": "the file is nested too deeply ..." } ]
//! ```
//!
//! The key is `#[serde(default)]` on the map, so a map written before the channel existed (schema
//! version 3 or 4) reads as having no unread file. Adding it still bumped the schema to version 5
//! (owner ruling on PR 1044): the default, an empty list, reads as "every file was read", so a
//! version 4 reader would drop the key and read a map with unread files as complete. It refuses
//! a version 5 map instead (`MapReadError::NewerSchema`).

use serde::{Deserialize, Serialize};

use super::fact::Reason;

/// A source file an extractor could not read, with the reason.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UnreadFile {
    /// The file's path as the inspection handed it over (repository-relative in an inspection).
    /// Kept as text, not a `RepoPath`: one reason a file goes unread is that its path cannot be
    /// made repository-relative.
    pub file: String,
    pub reason: Reason,
}
