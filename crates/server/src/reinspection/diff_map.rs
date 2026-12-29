//! Where each line and each file of one commit went in a later commit (#427).
//!
//! A problem's line number shifts whenever code is added above it, and its file can be renamed or
//! removed. To say "this is the same problem" or "this place was fixed" across two commits (the
//! end-of-Fix check, #394, is the first caller; #428 and #429 closed as not planned), the engine
//! first has to know where the original place went. [`DiffMap`] answers that from the comparison
//! of the two commits.
//!
//! The one function that reads the repository is [`diff_map_between`] (`repo.rs`). It compares
//! the commits in process through gitoxide (#896): no system git is started. Each changed file
//! goes through one builder, with renames paired and its runs of changed lines (hunks) in the
//! numbering `git diff --unified=0` prints. Every question asked of the map is pure. A case the
//! map does not handle (a copy, the same path twice, a submodule that changed) is an error, never
//! an empty map: an empty map says nothing changed, and a re-inspection built on it would report
//! every problem as still open at its old place.
//!
//! Before #896 the map was made from four texts the system git printed. Their reader
//! (`DiffMap::from_git_text`, in `text.rs` with `parse.rs`, `numstat.rs` and `raw.rs`) is now
//! compiled for tests only: it is the reference the parity tests hold the gitoxide map to, and
//! the tests of the map's questions on literal diff text build their maps with it.
//!
//! Paths are read the way the rest of the engine reads them: a name that is not UTF-8 is decoded
//! lossily (as the inspection's file list does), so a finding's path finds its entry. Two
//! different names in the diff that decode to the same text are an error. A name the diff does not
//! list cannot be checked that way: if it decodes like a listed one, it is read as that one, as the
//! inspection's own file list already does.
//!
//! Every question takes a path written from the top of the repository, as git and the
//! inspection's file list write it. A path the diff does not name is an unchanged file only when it
//! is written so; anything else (absolute, climbing out with `..`, `./` in front) is refused
//! ([`LineError::NotARepositoryPath`]) rather than mapped to itself.
//!
//! The map follows lines, not content. A block moved within a file or to another file reads as
//! deleted at its old place and added at its new one, and a file renamed with more than half of it
//! rewritten reads as removed plus a new file. So "deleted" and "removed" do not mean "gone":
//! a caller (#394 first) must not report those problems as fixed. Matching moved code by its
//! content is not built (it was #428's, closed as not planned).
//!
//! Line numbers are 1-based. A [`Hunk`] keeps git's numbering for `--unified=0`: a side with no
//! lines names the line before the change (`@@ -39,0 +40,10 @@` inserts ten lines after old
//! line 39).

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::limits::{LimitKey, SETTINGS_PLACE};

#[cfg(test)]
mod numstat;
#[cfg(test)]
mod parse;
#[cfg(test)]
mod raw;
mod repo;
#[cfg(test)]
mod text;

pub use repo::diff_map_between;
#[cfg(test)]
use text::GitTexts;

/// A run of changed lines, in the numbering of `git diff --unified=0` hunk headers: `old_len`
/// lines from `old_start` were replaced by `new_len` lines from `new_start`. A side with no lines
/// names the line before the change on that side (0 at the top of the file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: usize,
    pub old_len: usize,
    pub new_start: usize,
    pub new_len: usize,
}

/// Lines of the later commit: `len` lines from `start`. When `len` is 0 the span is the gap
/// between lines `start` and `start + 1` (where deleted lines used to be).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineSpan {
    pub start: usize,
    pub len: usize,
}

/// Where one line of the earlier commit went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineFate {
    /// The line survived, unchanged, at `line` of `path` (its file's path in the later commit).
    Kept { path: String, line: usize },
    /// The line was deleted or rewritten; `replaced_by` names the lines that took its place
    /// (possibly none) in `path`.
    Deleted { path: String, replaced_by: LineSpan },
    /// The whole file is gone from the later commit (a type change, such as a link that became a
    /// file, also removes the old file).
    FileRemoved,
}

/// Where one file of the earlier commit went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathFate {
    /// The file is at the same path (its content may have changed).
    Same,
    /// The file was renamed (its content may have changed too).
    RenamedTo(String),
    /// The file is gone.
    Removed,
}

/// A file of the later commit that changed, with its path in the earlier one (`None` when that
/// one did not have it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangedFile<'a> {
    pub path: &'a str,
    pub was: Option<&'a str>,
}

/// Why a diff could not be turned into a map. Each reads as a plain sentence.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiffMapError {
    /// Malformed git diff text (the text reader, tests only since #896).
    #[error("The diff text is malformed at line {line}: {why}.")]
    Malformed { line: usize, why: String },
    /// A malformed git name list, blob list or line counts (the text reader, tests only).
    #[error("The changed-file list is malformed: {why}.")]
    NameList { why: String },
    /// git texts that disagree with each other (the text reader, tests only).
    #[error("The diff and the changed-file list disagree: {why}.")]
    Disagrees { why: String },
    /// A case the map does not handle: a copy, the same path twice, two names that read the same,
    /// a submodule that changed, hunks out of order.
    #[error("The diff cannot be mapped: {why}.")]
    Unsupported { why: String },
    #[error("{given:?} is not a full commit sha, so the commits were not compared.")]
    NotACommit { given: String },
    /// The repository could not be read or compared (no repository, a missing commit or file
    /// content), through gitoxide.
    #[error("git could not compare the two commits: {why}.")]
    Git { why: String },
    /// The search for renamed files was skipped: more were removed and added than the Rename
    /// limit setting allows. A moved file would read as removed and every problem in it as fixed.
    #[error("{}", renames_skipped(*.limit))]
    RenamesSkipped { limit: u64 },
}

/// Why one line or one file could not be followed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LineError {
    #[error("{path:?} is not a path from the top of the repository, so it cannot be followed.")]
    NotARepositoryPath { path: String },
    #[error("Line numbers start at 1.")]
    NotALine,
    #[error("{path} is a binary file that changed, so its lines cannot be followed.")]
    BinaryChanged { path: String },
}

/// What happened to the lines of a file that is still there.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Lines {
    /// The changed runs, in order (none when only the path or the mode changed).
    Hunks(Vec<Hunk>),
    /// A binary file whose content changed.
    BinaryChanged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum OldEntry {
    Kept { new_path: String, lines: Lines },
    Removed,
}

/// The map from the earlier commit to the later one. A repository path the diff does not name is
/// unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffMap {
    /// Every file of the earlier commit the diff names.
    old: BTreeMap<String, OldEntry>,
    /// Files of the later commit that were not in the earlier one.
    added: BTreeSet<String>,
}

/// The refusal when git skipped rename detection: it names the setting, its value and what to do.
fn renames_skipped(limit: u64) -> String {
    let setting = LimitKey::RenameLimit.spec().label;
    format!(
        "git stopped looking for renamed files because more files were removed and added than \
         the {setting} setting allows ({limit}), so a moved file would look removed and every \
         problem in it fixed. Compare closer commits, or raise {setting} in {SETTINGS_PLACE}."
    )
}

/// A path the diff does not name is answered as an unchanged file only when it is written the
/// way git and the inspection's file list write a path: from the top of the repository, parts
/// joined by `/`, none of them empty, `.` or `..`. Anything else (absolute, a drive letter,
/// climbing out, `./` in front, a doubled or trailing `/`) is refused: read as unchanged, it
/// would map every line to itself and report every problem in it as still open, unchanged.
fn unnamed_path(path: &str) -> Result<(), LineError> {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes.get(2), None | Some(b'/') | Some(b'\\'));
    let climbs = path
        .split(['/', '\\'])
        .any(|part| part == "." || part == "..");
    let hollow = path.split('/').any(str::is_empty);
    if drive || climbs || hollow || path.starts_with('\\') {
        return Err(LineError::NotARepositoryPath {
            path: path.to_string(),
        });
    }
    Ok(())
}

fn text(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}

/// Builds the map one file change at a time, from either reader. It refuses what the map does not
/// handle: the same old path twice, two files ending at one path, two different names that read
/// the same once decoded and runs of changed lines out of order or that disagree about where the
/// lines moved.
#[derive(Debug, Default)]
struct Builder {
    map: DiffMap,
    /// Every path of the later commit a change ends at.
    new_paths: BTreeSet<String>,
    /// Each name as text, and the bytes it came from: two names that read the same are refused.
    raw_of: BTreeMap<String, Vec<u8>>,
}

impl Builder {
    /// A name as text, read lossily as the rest of the engine reads paths.
    fn name(&mut self, raw: &[u8]) -> Result<String, DiffMapError> {
        let name = text(raw);
        match self.raw_of.get(&name) {
            Some(seen) if seen.as_slice() != raw => Err(DiffMapError::Unsupported {
                why: format!("two different file names both read as {name}"),
            }),
            Some(_) => Ok(name),
            None => {
                self.raw_of.insert(name.clone(), raw.to_vec());
                Ok(name)
            }
        }
    }

    /// One file: added (no old path), removed (no new path) or kept at the same or a new path with
    /// `lines` (ignored for an added or removed file).
    fn add(
        &mut self,
        old: Option<&[u8]>,
        new: Option<&[u8]>,
        lines: Lines,
    ) -> Result<(), DiffMapError> {
        if let Some(new) = new {
            let new = self.name(new)?;
            if !self.new_paths.insert(new.clone()) {
                return Err(DiffMapError::Unsupported {
                    why: format!("two files of the diff end at {new}"),
                });
            }
        }
        let Some(old_raw) = old else {
            let added = self.name(new.unwrap_or_default())?;
            self.map.added.insert(added);
            return Ok(());
        };
        let old = self.name(old_raw)?;
        let entry = match new {
            None => OldEntry::Removed,
            Some(new) => {
                if let Lines::Hunks(hunks) = &lines {
                    check_hunks(hunks, Some(old_raw))?;
                }
                OldEntry::Kept {
                    new_path: self.name(new)?,
                    lines,
                }
            }
        };
        if self.map.old.insert(old.clone(), entry).is_some() {
            return Err(DiffMapError::Unsupported {
                why: format!("the diff names {old} twice"),
            });
        }
        Ok(())
    }

    fn finish(self) -> DiffMap {
        self.map
    }
}

impl DiffMap {
    /// Where the file at `old_path` in the earlier commit is in the later one.
    pub fn path_fate(&self, old_path: &str) -> Result<PathFate, LineError> {
        Ok(match self.old.get(old_path) {
            None => {
                unnamed_path(old_path)?;
                PathFate::Same
            }
            Some(OldEntry::Removed) => PathFate::Removed,
            Some(OldEntry::Kept { new_path, .. }) if new_path == old_path => PathFate::Same,
            Some(OldEntry::Kept { new_path, .. }) => PathFate::RenamedTo(new_path.clone()),
        })
    }

    /// Whether `new_path` is a file of the later commit that the earlier one did not have.
    pub fn is_added(&self, new_path: &str) -> Result<bool, LineError> {
        if self.added.contains(new_path) {
            return Ok(true);
        }
        // Named by the diff as a file of both commits, or else it must read as a repository path.
        if !self
            .old
            .values()
            .any(|e| matches!(e, OldEntry::Kept { new_path: n, .. } if n == new_path))
        {
            unnamed_path(new_path)?;
        }
        Ok(false)
    }

    /// Every added file of the later commit, in order.
    pub fn added_paths(&self) -> impl Iterator<Item = &str> {
        self.added.iter().map(String::as_str)
    }

    /// Every file of the later commit whose content the comparison names: added files, and files
    /// of both commits that changed. A file that was only renamed is not one of them.
    #[must_use]
    pub fn changed_paths(&self) -> BTreeSet<&str> {
        let changed = self.old.values().filter_map(|entry| match entry {
            OldEntry::Kept { new_path, lines } if *lines != Lines::Hunks(Vec::new()) => {
                Some(new_path.as_str())
            }
            OldEntry::Kept { .. } | OldEntry::Removed => None,
        });
        self.added_paths().chain(changed).collect()
    }

    /// Every file of the later commit whose path or content is not what it was, in no set order.
    /// A change of the file's mode alone is none.
    pub fn changed_files(&self) -> impl Iterator<Item = ChangedFile<'_>> {
        let kept = self.old.iter().filter_map(|(old, entry)| match entry {
            OldEntry::Kept { new_path, lines } => {
                let same = matches!(lines, Lines::Hunks(hunks) if hunks.is_empty());
                (!same || new_path != old).then_some(ChangedFile {
                    path: new_path,
                    was: Some(old),
                })
            }
            OldEntry::Removed => None,
        });
        let added = self.added.iter().map(|path| ChangedFile {
            path,
            was: self.old.get_key_value(path).map(|(old, _)| old.as_str()),
        });
        kept.chain(added)
    }

    /// Every path of the earlier commit that the later one does not have, in order.
    pub fn removed_paths(&self) -> impl Iterator<Item = &str> {
        self.old
            .iter()
            .filter(|(path, entry)| **entry == OldEntry::Removed && !self.added.contains(*path))
            .map(|(path, _)| path.as_str())
    }

    /// Where line `old_line` (1-based) of `old_path` in the earlier commit is in the later one.
    pub fn map_line(&self, old_path: &str, old_line: usize) -> Result<LineFate, LineError> {
        if old_line == 0 {
            return Err(LineError::NotALine);
        }
        let (path, hunks) = match self.old.get(old_path) {
            None => {
                unnamed_path(old_path)?;
                return Ok(LineFate::Kept {
                    path: old_path.to_string(),
                    line: old_line,
                });
            }
            Some(OldEntry::Removed) => return Ok(LineFate::FileRemoved),
            Some(OldEntry::Kept {
                new_path,
                lines: Lines::BinaryChanged,
            }) => {
                return Err(LineError::BinaryChanged {
                    path: new_path.clone(),
                })
            }
            Some(OldEntry::Kept {
                new_path,
                lines: Lines::Hunks(hunks),
            }) => (new_path, hunks),
        };
        // How far the lines before `old_line` moved it: what every earlier hunk added minus what
        // it removed. Hunks are in order and do not overlap (checked when the map was built).
        let mut added: usize = 0;
        let mut removed: usize = 0;
        for h in hunks {
            let before = if h.old_len == 0 {
                // An insertion after old line `old_start`.
                h.old_start < old_line
            } else if h.old_start + h.old_len <= old_line {
                true
            } else if h.old_start <= old_line {
                return Ok(LineFate::Deleted {
                    path: path.clone(),
                    replaced_by: LineSpan {
                        start: h.new_start,
                        len: h.new_len,
                    },
                });
            } else {
                false
            };
            if !before {
                break;
            }
            added += h.new_len;
            removed += h.old_len;
        }
        // `removed` counts only lines before `old_line`, so it is smaller; a line number near
        // the top of `usize` saturates rather than wraps.
        Ok(LineFate::Kept {
            path: path.clone(),
            line: old_line.saturating_add(added) - removed,
        })
    }

    /// Whether any line within `radius` of `old_line` in `old_path` was touched: deleted or
    /// rewritten or new lines inserted inside the window or right at its edge. A removed file
    /// and a binary file that changed are always changed; a file the diff does not name, a pure
    /// rename and a mode-only change never are. The "code did not change" guard (first called by
    /// #394) errs toward "changed".
    pub fn place_changed(
        &self,
        old_path: &str,
        old_line: usize,
        radius: usize,
    ) -> Result<bool, LineError> {
        let hunks = match self.old.get(old_path) {
            None => {
                unnamed_path(old_path)?;
                return Ok(false);
            }
            Some(OldEntry::Removed)
            | Some(OldEntry::Kept {
                lines: Lines::BinaryChanged,
                ..
            }) => return Ok(true),
            Some(OldEntry::Kept {
                lines: Lines::Hunks(hunks),
                ..
            }) => hunks,
        };
        let lo = old_line.saturating_sub(radius).max(1);
        let hi = old_line.saturating_add(radius);
        Ok(hunks.iter().any(|h| {
            if h.old_len == 0 {
                // The gap between old lines `old_start` and `old_start + 1` touches the window
                // when it is inside it or right at either edge.
                h.old_start.saturating_add(1) >= lo && h.old_start <= hi
            } else {
                h.old_start <= hi && h.old_start + h.old_len > lo
            }
        }))
    }
}

#[cfg(test)]
impl DiffMap {
    /// A map for tests of the code that reads one: files of both commits (old path, new path,
    /// changed runs), removed files and added files.
    pub(crate) fn for_tests(
        kept: &[(String, String, Vec<Hunk>)],
        removed: &[String],
        added: &[String],
    ) -> Self {
        let kept = kept.iter().map(|(old, new_path, hunks)| {
            let lines = Lines::Hunks(hunks.clone());
            let new_path = new_path.clone();
            (old.clone(), OldEntry::Kept { new_path, lines })
        });
        let removed = removed.iter().map(|old| (old.clone(), OldEntry::Removed));
        Self {
            old: kept.chain(removed).collect(),
            added: added.iter().cloned().collect(),
        }
    }
}

/// The hunks of one file must be in order and apart, and each one's new start must be
/// where its old start lands after the hunks before it. git always prints them so; anything else
/// is a malformed or tampered diff, and would map lines to the wrong place.
fn check_hunks(hunks: &[Hunk], path: Option<&[u8]>) -> Result<(), DiffMapError> {
    let bad = |why: &str| DiffMapError::Unsupported {
        why: format!("the hunks of {} {why}", text(path.unwrap_or_default())),
    };
    // Each hunk on a doubled number line: deleted lines `s..=e` cover `2s..=2e`, an insertion
    // after line `a` sits at `2a + 1`. In order and apart means strictly increasing.
    let mut last_end: Option<usize> = None;
    let mut shift: i128 = 0;
    for h in hunks {
        let (lo, hi) = if h.old_len == 0 {
            (2 * h.old_start + 1, 2 * h.old_start + 1)
        } else {
            (2 * h.old_start, 2 * (h.old_start + h.old_len - 1))
        };
        if last_end.is_some_and(|end| lo <= end) {
            return Err(bad("are out of order or overlap"));
        }
        last_end = Some(hi);
        // Where the change starts on the old side, as the line before it (git's numbering for
        // an empty side), moved by the hunks before it.
        let old_before = if h.old_len == 0 {
            h.old_start
        } else {
            h.old_start - 1
        };
        let new_before = if h.new_len == 0 {
            h.new_start
        } else {
            h.new_start - 1
        };
        if old_before as i128 + shift != new_before as i128 {
            return Err(bad("disagree about where the lines moved"));
        }
        shift += h.new_len as i128 - h.old_len as i128;
    }
    Ok(())
}

#[cfg(test)]
#[path = "diff_map_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "diff_map_cut_tests.rs"]
mod cut_tests;

#[cfg(test)]
#[path = "diff_map_path_tests.rs"]
mod path_tests;

#[cfg(test)]
#[path = "diff_map_property_tests.rs"]
mod property_tests;

#[cfg(test)]
#[path = "diff_map_git_tests.rs"]
mod git_tests;

#[cfg(test)]
#[path = "diff_map_repo_tests.rs"]
mod repo_tests;

#[cfg(test)]
#[path = "diff_map_parity_tests.rs"]
mod parity_tests;

#[cfg(test)]
#[path = "diff_map_settings_tests.rs"]
mod settings_tests;
