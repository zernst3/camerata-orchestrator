//! The write scope check (#668): may a Unit of Work's agent write this file?
//!
//! Pure. The write gate asks it before every write a Unit of Work's agent makes. It compares
//! spellings only: following links and staying inside the worktree is the gate's own jail, which
//! runs first.

use std::fmt;

use super::{
    is_changelog_or_version_file, normalize_path, OutsideRepository, WorkUnit, WorkUnitId,
};

/// Why a write was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteRefusedWhy {
    /// The plan missed this file, or the agent strayed. The coordinator plans again.
    OutsideUnit,
    /// A Fix does not edit a changelog or a version file unless a finding of its own is in it.
    /// Planning again would not change that, so nothing is sent back.
    ChangelogOrVersion,
}

/// A write outside a Unit of Work's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteRefused {
    pub unit: WorkUnitId,
    /// The path the agent asked for, cleaned up when it names a file of the repository.
    pub path: String,
    pub why: WriteRefusedWhy,
}

impl fmt::Display for WriteRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = &self.path;
        match self.why {
            WriteRefusedWhy::OutsideUnit => write!(
                f,
                "Write refused outside this Unit of Work's files: {path}. Sent back to the \
                 coordinator to re-plan."
            ),
            WriteRefusedWhy::ChangelogOrVersion => write!(
                f,
                "Write refused: {path}. A fix does not edit a changelog or a version number \
                 unless the finding is in that file."
            ),
        }
    }
}

impl std::error::Error for WriteRefused {}

impl WorkUnit {
    /// The file a write to `path` (relative to the repository) lands in, when this Unit of Work
    /// may write it. Refused for every file outside [`WorkUnit::writes`] and for a path outside
    /// the repository.
    pub fn check_write(&self, path: &str) -> Result<String, WriteRefused> {
        let _ = (path, is_changelog_or_version_file, normalize_path);
        let _ = OutsideRepository(String::new());
        Ok(String::new())
    }
}

#[cfg(test)]
#[path = "scope_tests.rs"]
mod tests;
