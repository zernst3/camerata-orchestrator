//! The one function that reads the repository for the diff map: [`diff_map_between`] (#896).
//!
//! It compares the two commits in process through gitoxide, as the delta rescan's
//! `changed_paths` does: no system git is started, so a machine without git (or a Mac without the
//! Command Line Tools) compares as any other. It follows what `git diff -M --unified=0` gave the
//! map before (#427), which the parity tests pin against the real git:
//!
//! - **Renames** are found as git finds them: exact renames first, then files whose unique name
//!   survived a move at a stricter similarity, then every remaining removed file against every
//!   remaining added one at 50% similarity, scored on byte spans as git scores them. Copies are not
//!   looked for, and empty files are never paired.
//! - **The Rename limit** setting bounds that last search the way `diff.renameLimit` bounds git's:
//!   when the removed files times the added files left exceed the setting squared, the search is
//!   skipped, and the comparison refuses ([`DiffMapError::RenamesSkipped`]) rather than read a
//!   moved file as removed. The repository's own `diff.renames` and `diff.renameLimit` play no
//!   part.
//! - **Changed lines** come from git's default line diff (Myers, then git's indent heuristic to
//!   place a change that could sit in more than one place), on each blob as stored: no text
//!   conversion, no external diff command and no `diff.algorithm`, driver algorithm or
//!   `diff.indentHeuristic` from the repository. A file is binary as git decides without its text
//!   conversion: its attributes say so (`-diff`, `binary`, a driver with `binary = true`), it is
//!   above `core.bigFileThreshold` or, when nothing says, its first 8,000 bytes hold a NUL. For a
//!   file under a driver with a `textconv`, gitoxide answers "text", so `TextconvDrivers` puts
//!   git's rule back. One known difference fails closed: a file whose `diff` attribute is set (no
//!   driver named) and that holds a NUL is text for git and binary here, so its lines are refused.
//! - **Kinds**: a mode change alone shows no lines; a link whose target changed is a one-line
//!   change; a type change (a link that became a file) removes the old file and adds the new one;
//!   folders are not files and are skipped. A submodule that was added, removed, pointed at
//!   another commit or moved is refused: the files under it are not in the diff and would read as
//!   unchanged.
//!
//! Each sha must name a commit (an annotated tag is peeled to its commit, as `<sha>^{commit}`
//! does); a tree or a blob is refused. What gitoxide cannot read (no repository, a missing commit
//! or file content) is refused in a plain sentence, never an empty map.

use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use camerata_api_types::limits::Limits;
use gix::bstr::BStr;
use gix::diff::blob::platform::prepare_diff::{Operation, TextChange};
use gix::diff::blob::{Algorithm, Diff, InternedInput, ResourceKind};
use gix::diff::tree_with_rewrites::Change;
use gix::objs::tree::EntryMode;

use super::{Builder, DiffMap, DiffMapError, Hunk, Lines};
use crate::client_source::git;

/// THE thin repository reader: map the commit `from` to the commit `to` in the repository at
/// `dir`. Both must be full shas. Runs off the async runtime; a dropped future stops it at its
/// next check.
pub async fn diff_map_between(
    dir: &Path,
    from: &str,
    to: &str,
    limits: &Limits,
) -> Result<DiffMap, DiffMapError> {
    for given in [from, to] {
        if !git::is_full_sha(given) {
            return Err(DiffMapError::NotACommit {
                given: given.to_string(),
            });
        }
    }
    let limit = limits.rename_limit();
    let (dir, from, to) = (dir.to_path_buf(), from.to_string(), to.to_string());
    git::blocking_until_dropped(move |stop| compare(&dir, &from, &to, limit, stop))
        .await
        .unwrap_or_else(|why| Err(failed(format!("the comparison stopped ({why})"))))
}

/// The refusal when the repository cannot be read or compared.
fn failed(why: impl Into<String>) -> DiffMapError {
    DiffMapError::Git { why: why.into() }
}

fn stopped(stop: &AtomicBool) -> Result<(), DiffMapError> {
    if stop.load(Ordering::Relaxed) {
        return Err(failed("the comparison stopped"));
    }
    Ok(())
}

/// The tree of the commit `sha` names (a tag peeled to its commit); a tree or blob is refused.
fn tree_of<'r>(repo: &'r gix::Repository, sha: &str) -> Result<gix::Tree<'r>, DiffMapError> {
    let not_a_commit = || DiffMapError::NotACommit {
        given: sha.to_string(),
    };
    let id = gix::ObjectId::from_hex(sha.as_bytes()).map_err(|_| not_a_commit())?;
    let object = repo
        .try_find_object(id)
        .map_err(|e| failed(format!("{sha} could not be read ({e})")))?
        .ok_or_else(|| failed(format!("{sha} is not in the repository")))?;
    match object.kind {
        gix::objs::Kind::Commit | gix::objs::Kind::Tag => {}
        gix::objs::Kind::Tree | gix::objs::Kind::Blob => return Err(not_a_commit()),
    }
    object
        .peel_to_commit()
        .map_err(|e| failed(format!("{sha} could not be read as a commit ({e})")))?
        .tree()
        .map_err(|e| failed(format!("the tree of {sha} could not be read ({e})")))
}

fn compare(
    dir: &Path,
    from: &str,
    to: &str,
    limit: u64,
    stop: &AtomicBool,
) -> Result<DiffMap, DiffMapError> {
    let repo = git::open_trusted(dir).map_err(failed)?;
    let old = tree_of(&repo, from)?;
    let new = tree_of(&repo, to)?;
    let mut cache = repo.diff_resource_cache_for_tree_diff().map_err(|e| {
        failed(format!(
            "the repository's diff settings could not be read ({e})"
        ))
    })?;
    // As `--no-ext-diff`: a driver's `command` never takes the pair from the internal line diff.
    cache.options.skip_internal_diff_if_external_is_configured = false;
    let rewrites = gix::diff::Rewrites {
        copies: None,
        percentage: Some(0.5),
        // The setting is at most 32,767; a limit too large for this machine is no limit at all.
        limit: usize::try_from(limit).unwrap_or(0),
        track_empty: false,
    };
    let mut changes: Vec<Change> = Vec::new();
    let outcome = gix::diff::tree_with_rewrites(
        gix::objs::TreeRefIter::from_bytes(&old.data, old.id.kind()),
        gix::objs::TreeRefIter::from_bytes(&new.data, new.id.kind()),
        &mut cache,
        &mut gix::diff::tree::State::default(),
        &repo.objects,
        |change| {
            if stop.load(Ordering::Relaxed) {
                return Ok(ControlFlow::Break(()));
            }
            changes.push(change.into_owned());
            Ok(ControlFlow::Continue(()))
        },
        gix::diff::tree_with_rewrites::Options {
            location: Some(gix::diff::tree::recorder::Location::Path),
            rewrites: Some(rewrites),
        },
    )
    .map_err(|e| failed(format!("the commits could not be compared ({e})")))?;
    stopped(stop)?;
    if outcome.is_some_and(|o| o.num_similarity_checks_skipped_for_rename_tracking_due_to_limit > 0)
    {
        return Err(DiffMapError::RenamesSkipped { limit });
    }
    let textconv = TextconvDrivers::of(&cache);
    let mut builder = Builder::default();
    for change in &changes {
        stopped(stop)?;
        add_change(&repo, &mut cache, &textconv, &mut builder, change)?;
    }
    Ok(builder.finish())
}

/// The refusal for a submodule that changed: its files are not in the diff.
fn no_submodule(mode: EntryMode, location: &BStr) -> Result<(), DiffMapError> {
    if mode.is_commit() {
        return Err(DiffMapError::Unsupported {
            why: format!(
                "the submodule at {location} changed, and the lines of the files in it cannot be \
                 followed"
            ),
        });
    }
    Ok(())
}

/// One change of the tree diff, into the map.
fn add_change(
    repo: &gix::Repository,
    cache: &mut gix::diff::blob::Platform,
    textconv: &TextconvDrivers,
    builder: &mut Builder,
    change: &Change,
) -> Result<(), DiffMapError> {
    match change {
        Change::Addition {
            location,
            entry_mode,
            ..
        } => {
            // A folder is not a file: its files come as their own changes.
            if entry_mode.is_tree() {
                return Ok(());
            }
            no_submodule(*entry_mode, location.as_ref())?;
            builder.add(None, Some(location), Lines::Hunks(Vec::new()))
        }
        Change::Deletion {
            location,
            entry_mode,
            ..
        } => {
            if entry_mode.is_tree() {
                return Ok(());
            }
            no_submodule(*entry_mode, location.as_ref())?;
            builder.add(Some(location), None, Lines::Hunks(Vec::new()))
        }
        Change::Modification {
            location,
            previous_entry_mode,
            previous_id,
            entry_mode,
            id,
        } => {
            // A folder whose files changed; a folder that became a file (or the reverse) comes as
            // a removal and an addition instead.
            if previous_entry_mode.is_tree() || entry_mode.is_tree() {
                return Ok(());
            }
            no_submodule(*previous_entry_mode, location.as_ref())?;
            no_submodule(*entry_mode, location.as_ref())?;
            if previous_entry_mode.is_link() != entry_mode.is_link() {
                // A type change: git removes the old file and adds the new one.
                builder.add(Some(location), None, Lines::Hunks(Vec::new()))?;
                return builder.add(None, Some(location), Lines::Hunks(Vec::new()));
            }
            let lines = lines_between(
                repo,
                cache,
                textconv,
                (*previous_id, *previous_entry_mode, location.as_ref()),
                (*id, *entry_mode, location.as_ref()),
            )?;
            builder.add(Some(location), Some(location), lines)
        }
        Change::Rewrite {
            source_location,
            source_entry_mode,
            source_id,
            entry_mode,
            id,
            location,
            copy,
            ..
        } => {
            if *copy {
                return Err(DiffMapError::Unsupported {
                    why: "the comparison found a copy, and copies were not asked for".into(),
                });
            }
            // A folder rename is inferred from its files' renames, which come as their own.
            if source_entry_mode.is_tree() || entry_mode.is_tree() {
                return Ok(());
            }
            no_submodule(*source_entry_mode, source_location.as_ref())?;
            no_submodule(*entry_mode, location.as_ref())?;
            if source_entry_mode.is_link() != entry_mode.is_link() {
                builder.add(Some(source_location), None, Lines::Hunks(Vec::new()))?;
                return builder.add(None, Some(location), Lines::Hunks(Vec::new()));
            }
            let lines = lines_between(
                repo,
                cache,
                textconv,
                (*source_id, *source_entry_mode, source_location.as_ref()),
                (*id, *entry_mode, location.as_ref()),
            )?;
            builder.add(Some(source_location), Some(location), lines)
        }
    }
}

/// git's "binary" for a file whose diff driver has a text conversion (PR 952 round 1).
///
/// gitoxide expects such a file to be converted to text, so it skips the NUL check and turns the
/// driver's `binary = true` off. No conversion runs here (the blobs are read as stored), and the
/// removed shell-out ran `git diff --no-textconv`, where the file is binary when its driver says
/// so or, when the driver says nothing, when its first 8,000 bytes hold a NUL. This puts git's
/// rule back for those files; every other file keeps gitoxide's answer, which is git's.
struct TextconvDrivers {
    /// By driver index: `None` for a driver without a text conversion, else its `binary` setting.
    binary: Vec<Option<Option<bool>>>,
}

impl TextconvDrivers {
    /// git's own limit for the NUL check (`buffer_is_binary`).
    const FIRST_BYTES: usize = 8_000;

    fn of(cache: &gix::diff::blob::Platform) -> Self {
        Self {
            binary: cache
                .filter
                .drivers()
                .iter()
                .map(|d| d.binary_to_text_command.as_ref().map(|_| d.is_binary))
                .collect(),
        }
    }

    /// Whether git calls a side binary that gitoxide read as text. `driver` is the side's driver
    /// index, `content` its bytes as stored.
    fn is_binary(&self, driver: Option<usize>, content: &[u8]) -> bool {
        match driver.and_then(|i| self.binary.get(i).copied().flatten()) {
            // No text conversion: gitoxide's answer (text) is git's.
            None => false,
            Some(Some(binary)) => binary,
            Some(None) => content[..content.len().min(Self::FIRST_BYTES)].contains(&0),
        }
    }
}

/// What happened to the lines of one file kept (or renamed) between the commits: none changed
/// when its content is the same, `BinaryChanged` when either side is binary, else git's runs of
/// changed lines.
fn lines_between(
    repo: &gix::Repository,
    cache: &mut gix::diff::blob::Platform,
    textconv: &TextconvDrivers,
    old: (gix::ObjectId, EntryMode, &BStr),
    new: (gix::ObjectId, EntryMode, &BStr),
) -> Result<Lines, DiffMapError> {
    if old.0 == new.0 {
        return Ok(Lines::Hunks(Vec::new()));
    }
    let unreadable = |path: &BStr, e: &dyn std::fmt::Display| {
        failed(format!("the content of {path} could not be read ({e})"))
    };
    // Each file's content is read once: nothing else needs it afterwards.
    cache.clear_resource_cache_keep_allocation();
    cache
        .set_resource(
            Some(old.0),
            old.1.kind(),
            old.2,
            ResourceKind::OldOrSource,
            &repo.objects,
        )
        .map_err(|e| unreadable(old.2, &e))?;
    cache
        .set_resource(
            Some(new.0),
            new.1.kind(),
            new.2,
            ResourceKind::NewOrDestination,
            &repo.objects,
        )
        .map_err(|e| unreadable(new.2, &e))?;
    let prepared = cache.prepare_diff().map_err(|e| unreadable(new.2, &e))?;
    match prepared.operation {
        // Always the internal line diff (the cache is set above not to hand a pair to a driver's
        // `command`); its algorithm is not read, as `hunks` is git's default.
        Operation::InternalDiff {
            change: TextChange::Modification(pair),
            ..
        } => {
            let (before, after) = (pair.before().as_slice(), pair.after().as_slice());
            if textconv.is_binary(prepared.old.driver_index, before)
                || textconv.is_binary(prepared.new.driver_index, after)
            {
                return Ok(Lines::BinaryChanged);
            }
            Ok(Lines::Hunks(hunks(before, after)))
        }
        Operation::SourceOrDestinationIsBinary => Ok(Lines::BinaryChanged),
        other => Err(failed(format!(
            "the content of {} could not be compared ({other:?})",
            new.2
        ))),
    }
}

/// git's runs of changed lines between two texts, in the numbering of `--unified=0` hunk headers
/// (a side with no lines names the line before the change). Lines keep their line ends, so a
/// `\r` before one, or a last line without one, is a change as it is for git.
pub(super) fn hunks(old: &[u8], new: &[u8]) -> Vec<Hunk> {
    let input = InternedInput::new(
        gix::diff::blob::sources::byte_lines(old),
        gix::diff::blob::sources::byte_lines(new),
    );
    let mut diff = Diff::compute(Algorithm::Myers, &input);
    diff.postprocess_lines(&input);
    diff.hunks()
        .map(|h| {
            let side = |r: &std::ops::Range<u32>| -> (usize, usize) {
                let (start, len) = (r.start as usize, r.len());
                (if len == 0 { start } else { start + 1 }, len)
            };
            let (old_start, old_len) = side(&h.before);
            let (new_start, new_len) = side(&h.after);
            Hunk {
                old_start,
                old_len,
                new_start,
                new_len,
            }
        })
        .collect()
}
