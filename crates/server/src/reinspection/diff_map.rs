//! Where each line and each file of one commit went in a later commit (#427).
//!
//! A problem's line number shifts whenever code is added above it, and its file can be renamed or
//! removed. To say "this is the same problem" or "this place was fixed" across two commits
//! (#428, #429), the engine first has to know where the original place went. [`DiffMap`] answers
//! that from four texts git prints for the pair of commits:
//!
//! - `git diff -M --unified=0 <from> <to>`: each changed file's runs of changed lines (hunks),
//!   with renames paired;
//! - `git diff --name-status -z -M <from> <to>`: every path the diff touches, NUL-separated so no
//!   name is quoted. It is read by [`parse_name_status_z`], the delta rescan's reader, and must
//!   name exactly the paths the first text names: a diff cut short between two files would
//!   otherwise look like a smaller change;
//! - `git diff --raw -z -M --no-abbrev <from> <to>`: each file's old and new blob ids. A block
//!   must show changed lines exactly when its content changed, so a diff cut inside a file's
//!   header (which can leave a block that reads as a pure rename or a mode change only) is caught,
//!   binary files included;
//! - `git diff --numstat -z -M <from> <to>`: how many lines each file gained and lost. The hunks
//!   of each file must add up to them, so a diff cut between two hunks of the last file is caught.
//!
//! [`DiffMap::from_git_text`] and every question asked of the map are pure. The one function that
//! runs git is [`diff_map_between`]. Text that is malformed or cut short, or that names a case the
//! map does not handle (a copy, the same path twice) is an error, never an empty map: an empty map
//! says nothing changed, and a re-inspection built on it would report every problem as still
//! open at its old place.
//!
//! Paths are read the way the rest of the engine reads them: a name that is not UTF-8 is decoded
//! lossily (as `parse_name_status_z` and the inspection's file list do), so a finding's path finds
//! its entry. Two different names in the diff that decode to the same text are an error. A name
//! the diff does not list cannot be checked that way: if it decodes like a listed one, it is read
//! as that one, as the inspection's own file list already does.
//!
//! Every question takes a path written from the top of the repository, as git and the
//! inspection's file list write it. A path the diff does not name is an unchanged file only when it
//! is written so; anything else (absolute, climbing out with `..`, `./` in front) is refused
//! ([`LineError::NotARepositoryPath`]) rather than mapped to itself.
//!
//! The map follows lines, not content. A block moved within a file or to another file reads as
//! deleted at its old place and added at its new one, and a file renamed with more than half of it
//! rewritten reads as removed plus a new file. So "deleted" and "removed" do not mean "gone":
//! matching moved code by its content is #428's job, which must not report those problems as fixed.
//!
//! Line numbers are 1-based. A [`Hunk`] keeps git's numbering for `--unified=0`: a side with no
//! lines names the line before the change (`@@ -39,0 +40,10 @@` inserts ten lines after old
//! line 39).

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::limits::{LimitKey, SETTINGS_PLACE};

use crate::client_source::rescan::parse_name_status_z;

mod git;
mod numstat;
mod parse;
mod raw;

pub use git::diff_map_between;

use numstat::Counts;
use parse::{Body, FileDiff};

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

/// Why a diff could not be turned into a map. Each reads as a plain sentence.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiffMapError {
    #[error("The diff text is malformed at line {line}: {why}.")]
    Malformed { line: usize, why: String },
    #[error("The changed-file list is malformed: {why}.")]
    NameList { why: String },
    #[error("The diff and the changed-file list disagree: {why}.")]
    Disagrees { why: String },
    #[error("The diff cannot be mapped: {why}.")]
    Unsupported { why: String },
    #[error("{given:?} is not a full commit sha, so the commits were not compared.")]
    NotACommit { given: String },
    #[error("git could not compare the two commits: {why}.")]
    Git { why: String },
    /// git gave up looking for renamed files: more were removed and added than the Rename limit
    /// setting allows. A moved file would read as removed and every problem in it as fixed.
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

impl DiffMap {
    /// Build the map from the four texts git prints for the same two commits. All four empty is
    /// "nothing changed".
    pub fn from_git_text(texts: &GitTexts<'_>) -> Result<Self, DiffMapError> {
        let GitTexts {
            patch,
            name_status,
            numstat,
            raw,
        } = *texts;
        let files = parse::parse_patch(patch)?;
        let counted = numstat::parse_numstat_z(numstat)?;
        let expected = raw::expected_blocks(raw)?;
        if !name_status.is_empty() && !name_status.ends_with(b"\0") {
            return Err(DiffMapError::NameList {
                why: "it ends in the middle of a name".into(),
            });
        }
        let listed = parse_name_status_z(name_status);
        let mut map = DiffMap::default();
        let mut new_paths = BTreeSet::new();
        let mut named = std::collections::HashSet::new();
        // Each name as text, and the bytes it came from: two names that read the same are refused.
        let mut raw_of: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut as_text = |raw: &[u8]| -> Result<String, DiffMapError> {
            let name = text(raw);
            match raw_of.get(&name) {
                Some(seen) if seen.as_slice() != raw => Err(DiffMapError::Unsupported {
                    why: format!("two different file names both read as {name}"),
                }),
                Some(_) => Ok(name),
                None => {
                    raw_of.insert(name.clone(), raw.to_vec());
                    Ok(name)
                }
            }
        };
        // What the hunks add up to for each path, keyed as the line counts are, and whether every
        // block of that path had no body at all.
        let mut summed: BTreeMap<String, Counts> = BTreeMap::new();
        let mut bodiless: BTreeMap<String, bool> = BTreeMap::new();
        // Each block, by its old and new path, and whether it shows changes.
        let mut blocks: BTreeMap<(Option<String>, Option<String>), bool> = BTreeMap::new();
        for FileDiff {
            old_path,
            new_path,
            body,
        } in files
        {
            let hunks = match &body {
                Body::Text(hunks) => {
                    check_hunks(hunks, old_path.as_deref().or(new_path.as_deref()))?;
                    Some(hunks)
                }
                Body::Binary => None,
            };
            let has_body = hunks.is_none_or(|h| !h.is_empty());
            let old_text = old_path.as_deref().map(&mut as_text).transpose()?;
            let new_text = new_path.as_deref().map(&mut as_text).transpose()?;
            blocks.insert((old_text, new_text), has_body);
            let key = as_text(
                new_path
                    .as_deref()
                    .or(old_path.as_deref())
                    .unwrap_or_default(),
            )?;
            *bodiless.entry(key.clone()).or_insert(true) &= !has_body;
            let counts = match hunks {
                Some(h) => Counts::Lines {
                    added: h.iter().map(|h| h.new_len).sum(),
                    removed: h.iter().map(|h| h.old_len).sum(),
                },
                None => Counts::Binary,
            };
            let merged = match summed.get(&key) {
                Some(before) => counts.plus(*before),
                None => counts,
            };
            summed.insert(key, merged);
            if let Some(new) = &new_path {
                let new = as_text(new)?;
                named.insert(new.clone());
                if !new_paths.insert(new.clone()) {
                    return Err(DiffMapError::Unsupported {
                        why: format!("two files of the diff end at {new}"),
                    });
                }
            }
            let Some(old) = old_path else {
                map.added.insert(as_text(&new_path.unwrap_or_default())?);
                continue;
            };
            let old = as_text(&old)?;
            named.insert(old.clone());
            let entry = match new_path {
                None => OldEntry::Removed,
                Some(new) => OldEntry::Kept {
                    new_path: as_text(&new)?,
                    lines: match hunks {
                        Some(h) => Lines::Hunks(h.clone()),
                        None => Lines::BinaryChanged,
                    },
                },
            };
            if map.old.insert(old.clone(), entry).is_some() {
                return Err(DiffMapError::Unsupported {
                    why: format!("the diff names {old} twice"),
                });
            }
        }
        if named != listed {
            let mut missing: Vec<&String> = listed.symmetric_difference(&named).collect();
            missing.sort();
            let shown: Vec<&str> = missing.iter().take(5).map(|s| s.as_str()).collect();
            return Err(DiffMapError::Disagrees {
                why: format!(
                    "{} path(s) are named by only one of them, among them {}",
                    missing.len(),
                    shown.join(", ")
                ),
            });
        }
        // Every block the blob list calls for is there, shows changes exactly when the content
        // changed, and nothing else is there.
        for want in expected {
            let name = want
                .new_path
                .clone()
                .or_else(|| want.old_path.clone())
                .unwrap_or_default();
            match blocks.remove(&(want.old_path, want.new_path)) {
                None => {
                    return Err(DiffMapError::Disagrees {
                        why: format!("the diff has no block for {name}, so it was cut short"),
                    })
                }
                Some(shown) if shown != want.changed => {
                    return Err(DiffMapError::Disagrees {
                        why: if want.changed {
                            format!(
                                "the content of {name} changed but the diff shows no change, so \
                                 it was cut short"
                            )
                        } else {
                            format!(
                                "the diff shows changes in {name}, whose content did not change"
                            )
                        },
                    })
                }
                Some(_) => {}
            }
        }
        if let Some((old, new)) = blocks.into_keys().next() {
            return Err(DiffMapError::Disagrees {
                why: format!(
                    "the diff has a block for {} that the blob list does not name",
                    new.or(old).unwrap_or_default()
                ),
            });
        }
        // A binary file whose content did not change (moved, or its mode changed) has no body and
        // is counted `-`; the blob list has already vouched that nothing in it changed.
        let agrees = |k: &String| {
            summed.get(k) == counted.get(k)
                || (bodiless.get(k) == Some(&true) && counted.get(k) == Some(&Counts::Binary))
        };
        if !summed.keys().chain(counted.keys()).all(agrees) {
            let differ: Vec<&str> = summed
                .keys()
                .chain(counted.keys())
                .filter(|k| !agrees(k))
                .map(String::as_str)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .take(5)
                .collect();
            return Err(DiffMapError::Disagrees {
                why: format!(
                    "the changed lines of {} do not add up to git's line counts, so the diff \
                     was cut short or changed",
                    differ.join(", ")
                ),
            });
        }
        Ok(map)
    }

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
    /// rename and a mode-only change never are. The "code did not change" guard of #429 errs
    /// toward "changed".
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

/// The four texts git prints for one pair of commits, all with renames found (`-M`).
#[derive(Debug, Clone, Copy, Default)]
pub struct GitTexts<'a> {
    /// `git diff --unified=0`.
    pub patch: &'a [u8],
    /// `git diff --name-status -z`.
    pub name_status: &'a [u8],
    /// `git diff --numstat -z`.
    pub numstat: &'a [u8],
    /// `git diff --raw -z --no-abbrev`.
    pub raw: &'a [u8],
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
