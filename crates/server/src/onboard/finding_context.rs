//! On-demand enclosing-code-block lookup for ONE finding — backs
//! `GET /api/onboard/finding-context` (`docs/design/2026-07-27_finding-code-context.md`).
//!
//! Deliberately NOT scan-time cached: a finding modal opens rarely relative to scan volume
//! (a handful of reads per triage session vs. thousands of findings per scan), a per-finding
//! parse of one file is milliseconds, and computing on demand means the context always
//! reflects the file as it exists NOW rather than a stale scan-time snapshot that would need
//! its own invalidation story. See the design doc §3 for the full tradeoff.
//!
//! This module owns the pure/async lookup (path containment, the SINGLE-file read, response
//! assembly) so it is unit-testable without spinning up the axum router; `crate::lib`'s
//! handler is a thin adapter that resolves the repo dir from `AppState` and calls in here.
//!
//! # The floor: every failure degrades, nothing panics, nothing regresses
//!
//! The stored `FindingView::snippet` is the universal floor the UI already renders today.
//! Every failure mode this module can report — file missing, non-UTF8, oversized, the
//! violation line no longer existing, or a path-traversal refusal — maps to a `status` other
//! than `"ok"` plus a one-line human `reason`; the UI's job is to fall back to the stored
//! snippet plus that reason. This module can only ADD context on top of what the modal shows
//! today, never take away from it.

use std::path::{Path, PathBuf};

use camerata_checks::extract::enclosing::{enclosing_block, slice_lines};

use super::files::MAX_FILE_BYTES;
use super::source_file::{decode, read_bytes, Origin, Refused};
use crate::workspace::GIT_READS;

/// The result of one finding-context lookup. Serializes straight to the endpoint's JSON body
/// via [`to_json`](FindingContextOutcome::to_json) — see the design doc §3 for the wire shape.
#[derive(Debug, Clone, PartialEq)]
pub enum FindingContextOutcome {
    /// The enclosing block was resolved and read successfully.
    Ok {
        lines: Vec<String>,
        start_line: usize,
        end_line: usize,
        violation_line: usize,
        kind: &'static str,
        language: String,
        /// Whether the violation line's CURRENT content still contains (or is contained by)
        /// the caller-supplied `expect` snippet text — `true` when no `expect` was supplied
        /// (nothing to compare, so nothing is flagged stale).
        matches_snippet: bool,
    },
    /// The file doesn't exist at the resolved path (moved/deleted since the scan, or the repo
    /// itself isn't resolved locally — see `resolve_repo_dir`).
    FileMissing,
    /// The file exists but isn't valid UTF-8 (a binary file, or genuinely corrupt encoding).
    NotUtf8,
    /// The file exceeds [`MAX_FILE_BYTES`] — the same cap the onboarding scan itself enforces.
    TooLarge,
    /// The code viewer refuses the file: over its cap, or too slow to prepare. Same `too_large`
    /// status as [`TooLarge`](FindingContextOutcome::TooLarge), with a reason that does not name
    /// the read limit.
    TooLargeToView,
    /// The file is named by the project's exclusion list (`onboard::scope`): the inspection did
    /// not read it, so nothing of it is shown.
    ExcludedByAgreement,
    /// The file is readable, but `line` is past its current end (the file shrank).
    LineGone,
    /// The requested `path` resolves outside the repo directory — refused before any read.
    PathTraversal,
    /// The inspected commit is not in this clone (history was rewritten, or the clone is
    /// shallow). The working tree is read instead and the response says so.
    CommitUnavailable,
    /// The repo's source was deleted on purpose and not fetched back. Nothing on disk is read.
    SourceDeleted {
        deleted_at: String,
        record_id: String,
    },
    /// The repo is not linked to the project, or has no local folder: nothing was looked for in
    /// any file. Distinct from [`FileMissing`](FindingContextOutcome::FileMissing), which is a
    /// file really absent at a resolved folder. `reason` is in plain words (it names the folder
    /// that was looked for when there is one).
    RepoUnlinked { reason: String },
    /// A search could not run at all (git missing, not a repository, an error exit). Nothing was
    /// searched, so no answer, empty or otherwise, may be drawn from it.
    SearchFailed,
    /// A search ran past its time limit and was stopped.
    SearchTooSlow,
    /// Too many reads of client code were already running; try again in a moment.
    Busy,
}

impl FindingContextOutcome {
    /// The JSON body the endpoint returns. `"ok"` carries the full block; every other status
    /// carries a one-line human `reason` the UI shows alongside the stored snippet fallback.
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            FindingContextOutcome::Ok {
                lines,
                start_line,
                end_line,
                violation_line,
                kind,
                language,
                matches_snippet,
            } => serde_json::json!({
                "status": "ok",
                "lines": lines,
                "start_line": start_line,
                "end_line": end_line,
                "violation_line": violation_line,
                "kind": kind,
                "language": language,
                "matches_snippet": matches_snippet,
            }),
            FindingContextOutcome::FileMissing => serde_json::json!({
                "status": "file_missing",
                "reason": "file not found — changed since scan?",
            }),
            FindingContextOutcome::RepoUnlinked { reason } => serde_json::json!({
                "status": "repo_unlinked",
                "reason": reason,
            }),
            FindingContextOutcome::NotUtf8 => serde_json::json!({
                "status": "not_utf8",
                "reason": "file is not valid UTF-8 (binary?)",
            }),
            FindingContextOutcome::TooLarge => serde_json::json!({
                "status": "too_large",
                "reason": format!("file exceeds the {} cap", super::files::max_file_label()),
            }),
            FindingContextOutcome::TooLargeToView => serde_json::json!({
                "status": "too_large",
                "reason": format!(
                    "file is too large to view here (over {} MB, or too slow to prepare)",
                    super::source_file::MAX_VIEWER_BYTES / (1024 * 1024)
                ),
            }),
            FindingContextOutcome::ExcludedByAgreement => serde_json::json!({
                "status": "excluded_by_agreement",
                "reason": "this file is excluded from the inspection by agreement, so it is not shown",
            }),
            FindingContextOutcome::LineGone => serde_json::json!({
                "status": "line_gone",
                "reason": "file changed since scan",
            }),
            FindingContextOutcome::PathTraversal => serde_json::json!({
                "status": "path_traversal",
                "reason": "requested path escapes the repo directory",
            }),
            FindingContextOutcome::CommitUnavailable => serde_json::json!({
                "status": "commit_unavailable",
                "reason": "Inspected commit not available in this clone; showing the working tree",
            }),
            FindingContextOutcome::SearchFailed => serde_json::json!({
                "status": "unavailable",
                "reason": "the search could not run",
            }),
            FindingContextOutcome::SearchTooSlow => serde_json::json!({
                "status": "too_large",
                "reason": "the search took too long; try a more specific symbol",
            }),
            FindingContextOutcome::Busy => serde_json::json!({
                "status": "unavailable",
                "reason": "too many code reads are running; try again in a moment",
            }),
            FindingContextOutcome::SourceDeleted {
                deleted_at,
                record_id,
            } => serde_json::json!({
                "status": "source_deleted",
                "reason": format!(
                    "Source deleted on {}, re-fetch to view",
                    crate::client_source::records::long_date(deleted_at)
                ),
                "deleted_at": deleted_at,
                "record_id": record_id,
            }),
        }
    }
}

/// Resolve + read the SINGLE file at `repo_dir` joined with `rel_path`, compute its enclosing
/// block around `line` (1-based), and compare the violation line's current content against
/// `expect` (trimmed containment either direction) for a staleness signal. Never panics; every
/// failure mode maps to a non-`Ok` [`FindingContextOutcome`] variant (see module docs).
///
/// This is the ONLY side-effecting piece here (reads exactly one file, never the whole-tree
/// `read_local_repo_files` walker). Path containment runs BEFORE any filesystem read.
pub async fn lookup(
    repo_dir: &Path,
    rel_path: &str,
    line: usize,
    expect: Option<&str>,
) -> FindingContextOutcome {
    lookup_at(Origin::WorkingTree(repo_dir), rel_path, line, expect).await
}

/// [`lookup`] over an explicit [`Origin`]: the working tree, or a commit read through git
/// objects. The read is `source_file::read_bytes`, the one place a `(origin, path)` becomes bytes
/// (path jail first, a git path additionally refused when absolute, with a `..` segment or a
/// NUL), at this endpoint's own cap ([`MAX_FILE_BYTES`]).
pub async fn lookup_at(
    origin: Origin<'_>,
    rel_path: &str,
    line: usize,
    expect: Option<&str>,
) -> FindingContextOutcome {
    match read_bytes(origin, rel_path, MAX_FILE_BYTES).await {
        Ok(bytes) => describe(bytes, rel_path, line, expect),
        Err(refused) => outcome_of(refused),
    }
}

/// A refusal in the shared vocabulary at THIS endpoint's cap: `finding-context` and the batch
/// answer an oversized file with the read-limit `too_large` reason, not the viewer's.
pub(crate) fn outcome_of(refused: Refused) -> FindingContextOutcome {
    match refused {
        Refused::TooLarge => FindingContextOutcome::TooLarge,
        other => other.into(),
    }
}

thread_local! {
    /// Test seam: how many working-tree files this thread's lookups have read. Lets a test prove
    /// that a deleted or unresolved repo never reaches the filesystem.
    #[cfg(test)]
    pub(crate) static WORKING_TREE_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Read one file from the working tree. The single place the working tree is read.
pub(crate) async fn read_working_tree_file(abs_path: &Path) -> std::io::Result<Vec<u8>> {
    #[cfg(test)]
    WORKING_TREE_READS.with(|c| c.set(c.get() + 1));
    tokio::fs::read(abs_path).await
}

/// A repo-relative path that is safe to put after `<sha>:` — no leading `/`, no `..` segment, no
/// NUL.
pub(crate) fn is_plain_relative_path(rel_path: &str) -> bool {
    !rel_path.starts_with('/')
        && !rel_path.contains('\0')
        && !rel_path.split(['/', '\\']).any(|seg| seg == "..")
}

/// Why a git object read did not return a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GitReadError {
    /// The commit is not in this clone.
    CommitUnavailable,
    /// The commit exists but has no such file (or the path is a directory).
    NotFound,
    /// The blob is larger than the caller's cap.
    TooLarge,
    /// Every slot for reading client code was busy for too long ([`crate::workspace::GIT_READS`]).
    Busy,
}

/// A commit that has been checked to exist in a clone. Checking opens the repository, and a batch asks
/// for many files of one commit, so the check is its own step: [`VerifiedCommit::verify`] once,
/// then [`read_git_blob_at`] per file. A single-file read is that same pair
/// (`source_file::read_bytes`, `Origin::Git`); the batch holds the commit and uses
/// `Origin::Verified`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedCommit {
    pub(crate) dir: PathBuf,
    pub(crate) sha: String,
}

impl VerifiedCommit {
    /// `Ok` when `sha` names a commit in the clone at `dir`.
    pub(crate) async fn verify(dir: &Path, sha: &str) -> Result<Self, GitReadError> {
        #[cfg(test)]
        trace::VERIFIES.with(|c| c.set(c.get() + 1));
        if !crate::client_source::git::commit_exists(dir, sha).await {
            return Err(GitReadError::CommitUnavailable);
        }
        Ok(Self {
            dir: dir.to_path_buf(),
            sha: sha.to_string(),
        })
    }
}

/// The file `rel_path` as it was at a verified commit, never the working tree, read in process
/// through gitoxide (#733: no system git is needed). Only a regular file is shown (tree entry mode
/// 100644 or 100755): a link's blob is its target path and a submodule is a commit, neither of
/// which is the code a reader expects, and a folder is not a file either. The size comes from the
/// object's header first, so a blob over `cap_bytes` is refused without being read into memory.
///
/// The path is looked up as the name git stores, one `/`-separated component at a time: a name
/// git's command line would read as a pathspec (`:colon.rs`) is that file, and an empty
/// component (`a//b`, a trailing `/`) or a `.` names nothing. An object the clone cannot read is
/// refused as not found, never shown as an empty file.
///
/// The gate slot ([`GIT_READS`]) is taken here, per file, and released when the blob is read.
pub(crate) async fn read_git_blob_at(
    commit: &VerifiedCommit,
    rel_path: &str,
    cap_bytes: usize,
) -> Result<Vec<u8>, GitReadError> {
    // From here a read of client code runs: one of a bounded number at once.
    let Some(_slot) = GIT_READS.enter().await else {
        return Err(GitReadError::Busy);
    };
    #[cfg(test)]
    let _trace = trace::SlotTrace::enter();
    let (dir, sha, rel_path) = (commit.dir.clone(), commit.sha.clone(), rel_path.to_string());
    crate::client_source::git::blocking_until_dropped(move |_stop| {
        blob_at_commit(&dir, &sha, &rel_path, cap_bytes)
    })
    .await
    .unwrap_or(Err(GitReadError::NotFound))
}

/// [`read_git_blob_at`]'s blocking read.
fn blob_at_commit(
    dir: &Path,
    sha: &str,
    rel_path: &str,
    cap_bytes: usize,
) -> Result<Vec<u8>, GitReadError> {
    use crate::client_source::git::{commit_of, is_full_sha, open_trusted};
    let repo = open_trusted(dir).map_err(|_| GitReadError::NotFound)?;
    if !is_full_sha(sha) {
        return Err(GitReadError::CommitUnavailable);
    }
    let id =
        gix::ObjectId::from_hex(sha.as_bytes()).map_err(|_| GitReadError::CommitUnavailable)?;
    let commit = commit_of(&repo, id).ok_or(GitReadError::CommitUnavailable)?;
    let mut tree = repo
        .find_commit(commit)
        .and_then(|c| c.tree())
        .map_err(|_| GitReadError::NotFound)?;
    let components: Vec<&str> = rel_path.split('/').collect();
    let Some((last, folders)) = components.split_last() else {
        return Err(GitReadError::NotFound);
    };
    for folder in folders {
        let entry = entry_named(&tree, folder)?;
        if !entry.mode.is_tree() {
            return Err(GitReadError::NotFound);
        }
        tree = repo
            .find_tree(entry.oid)
            .map_err(|_| GitReadError::NotFound)?;
    }
    let entry = entry_named(&tree, last)?;
    if !matches!(
        entry.mode.kind(),
        gix::objs::tree::EntryKind::Blob | gix::objs::tree::EntryKind::BlobExecutable
    ) {
        return Err(GitReadError::NotFound);
    }
    let header = repo
        .find_header(entry.oid)
        .map_err(|_| GitReadError::NotFound)?;
    if header.size() > cap_bytes as u64 {
        return Err(GitReadError::TooLarge);
    }
    let blob = repo
        .find_blob(entry.oid)
        .map_err(|_| GitReadError::NotFound)?;
    Ok(blob.detach().data)
}

/// The entry of `tree` whose stored name is exactly `name`. An empty name (from `a//b` or a
/// trailing `/`) and `.` match nothing, as no tree holds them.
fn entry_named(tree: &gix::Tree<'_>, name: &str) -> Result<gix::objs::tree::Entry, GitReadError> {
    if name.is_empty() || name == "." {
        return Err(GitReadError::NotFound);
    }
    for entry in tree.iter() {
        let entry = entry.map_err(|_| GitReadError::NotFound)?;
        if entry.filename() == name.as_bytes() {
            return Ok(gix::objs::tree::Entry {
                mode: entry.mode(),
                filename: entry.filename().to_owned(),
                oid: entry.oid().to_owned(),
            });
        }
    }
    Err(GitReadError::NotFound)
}

/// Test seams of the git object read, thread-local so parallel tests cannot see each other.
#[cfg(test)]
pub(crate) mod trace {
    use std::cell::Cell;

    thread_local! {
        /// Commit checks started on this thread.
        pub(crate) static VERIFIES: Cell<usize> = const { Cell::new(0) };
        /// `(held now, most held at once, taken in all)` read-gate slots on this thread.
        static SLOTS: Cell<(usize, usize, usize)> = const { Cell::new((0, 0, 0)) };
    }

    /// Held for as long as a read holds a gate slot.
    pub(crate) struct SlotTrace;

    impl SlotTrace {
        pub(crate) fn enter() -> Self {
            SLOTS.with(|c| {
                let (now, max, all) = c.get();
                c.set((now + 1, max.max(now + 1), all + 1));
            });
            SlotTrace
        }
    }

    impl Drop for SlotTrace {
        fn drop(&mut self) {
            SLOTS.with(|c| {
                let (now, max, all) = c.get();
                c.set((now - 1, max, all));
            });
        }
    }

    /// Zero this thread's counters before a measurement.
    pub(crate) fn reset() {
        VERIFIES.with(|c| c.set(0));
        SLOTS.with(|c| c.set((0, 0, 0)));
    }

    /// The most gate slots one read pass held at once, and how many were taken in all.
    pub(crate) fn slots() -> (usize, usize) {
        SLOTS.with(|c| {
            let (_, max, all) = c.get();
            (max, all)
        })
    }
}

/// The shared tail of a lookup: size cap and UTF-8 (`source_file::decode`), enclosing block,
/// redaction.
fn describe(
    bytes: Vec<u8>,
    rel_path: &str,
    line: usize,
    expect: Option<&str>,
) -> FindingContextOutcome {
    let source = match decode(bytes, MAX_FILE_BYTES) {
        Ok(source) => source,
        Err(refused) => return outcome_of(refused),
    };

    let Some(block) = enclosing_block(rel_path, &source, line) else {
        return FindingContextOutcome::LineGone;
    };

    // The block goes to the operator's screen (and screen shares), so it is redacted like every
    // other surface that shows client code: the WHOLE FILE at once, then the block is cut from
    // it. A multi-line key body is only recognisable as a block, and a wallet key whose wallet
    // word sits above the block only with the file (#856 story 3). The `\n` count is preserved,
    // so line numbers hold.
    let all: Vec<String> = source.lines().map(str::to_string).collect();
    let redacted = redact_block(&all).join("\n");
    let lines = slice_lines(&redacted, block.start_line, block.end_line);
    // The staleness check compares the line AS DISPLAYED (redacted with its block): a caller's
    // `expect` must not be able to probe text the display hides.
    let displayed = line
        .checked_sub(block.start_line)
        .and_then(|i| lines.get(i))
        .map(String::as_str);
    let matches_snippet = snippet_matches(displayed, expect);

    FindingContextOutcome::Ok {
        lines,
        start_line: block.start_line,
        end_line: block.end_line,
        violation_line: line,
        kind: block.kind.label(),
        language: language_label(rel_path),
        matches_snippet,
    }
}

/// Whether the violation line, as DISPLAYED (already redacted in the context of its file), still
/// matches the caller-supplied `expect` snippet text. `true` when there is nothing to compare
/// (no `expect`), so nothing is flagged stale; `false` when the line is gone. The predicate is
/// `camerata_api_types::snippet::line_matches_snippet`, the one the detail pane applies too;
/// finding-context and the batch endpoint both call this.
pub(crate) fn snippet_matches(displayed_line: Option<&str>, expect: Option<&str>) -> bool {
    match expect.map(str::trim).filter(|e| !e.is_empty()) {
        None => true, // nothing to compare against: don't flag stale
        Some(exp) => displayed_line
            .is_some_and(|line| camerata_api_types::snippet::line_matches_snippet(line, exp)),
    }
}

/// Redact a block of lines as one text, returning the same number of lines.
pub(crate) fn redact_block(lines: &[String]) -> Vec<String> {
    let joined = lines.join("\n");
    match camerata_secrets::redact_str(&joined) {
        std::borrow::Cow::Borrowed(_) => lines.to_vec(),
        std::borrow::Cow::Owned(redacted) => redacted.split('\n').map(str::to_string).collect(),
    }
}

/// `"sql"` for a `.sql` path, else the [`camerata_checks::extract::SourceLang`] label, else
/// `"text"` for anything the extractor layer doesn't cover — purely cosmetic (the UI's
/// "language" tag), never affects which block is resolved.
pub(crate) fn language_label(rel_path: &str) -> String {
    if rel_path
        .rsplit('.')
        .next()
        .map(|e| e.eq_ignore_ascii_case("sql"))
        .unwrap_or(false)
    {
        return "sql".to_string();
    }
    camerata_checks::extract::lang_for_path(rel_path)
        .map(|l| l.label().to_string())
        .unwrap_or_else(|| "text".to_string())
}

/// Resolve `rel_path` against `repo_dir` and verify the result is still CONTAINED within it —
/// refuses a `../../etc/passwd`-style traversal, an absolute path pointing elsewhere, or any
/// symlink that would smuggle the read outside the repo. Mirrors the containment jail
/// `api_agent_driver::assert_in_worktree` uses for writes: canonicalize the deepest EXISTING
/// ancestor of both the target and the root (resolving any symlinks in it), then compare with
/// `starts_with`. Using the existing-ancestor form (rather than requiring the exact target to
/// exist) means containment can still be checked for a file that's already been deleted.
pub(crate) fn resolve_contained_path(repo_dir: &Path, rel_path: &str) -> Option<PathBuf> {
    if rel_path.trim().is_empty() {
        return None;
    }
    let candidate = repo_dir.join(rel_path);
    let root = canonicalize_existing_prefix(&normalize_lexical(repo_dir));
    let target = canonicalize_existing_prefix(&normalize_lexical(&candidate));
    if target.starts_with(&root) {
        Some(target)
    } else {
        None
    }
}

/// Lexically collapse `.`/`..` components WITHOUT touching the filesystem (no symlink
/// resolution) — the first pass before [`canonicalize_existing_prefix`] resolves symlinks in
/// whatever prefix actually exists on disk.
pub(crate) fn normalize_lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in p.components() {
        match comp {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Canonicalize the deepest EXISTING ancestor of `p` (resolving any symlinks in it), then
/// rejoin the remaining not-yet-existing tail components as-is. Lets containment be verified
/// even for a path that doesn't exist (a deleted file, or a traversal attempt into a path that
/// was never real) — [`std::fs::canonicalize`] alone would just error in that case.
pub(crate) fn canonicalize_existing_prefix(p: &Path) -> PathBuf {
    let mut ancestor = p.to_path_buf();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(canon) = std::fs::canonicalize(&ancestor) {
            let mut resolved = canon;
            for seg in tail.iter().rev() {
                resolved.push(seg);
            }
            return resolved;
        }
        match ancestor.file_name() {
            Some(name) => {
                tail.push(name.to_os_string());
                if !ancestor.pop() {
                    return normalize_lexical(p);
                }
            }
            None => return normalize_lexical(p),
        }
    }
}

#[cfg(test)]
#[path = "commit_blob_tests.rs"]
mod commit_blob_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, rel: &str, content: &str) -> PathBuf {
        let full = dir.join(rel);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&full, content).unwrap();
        full
    }

    #[tokio::test]
    async fn ok_for_a_real_fixture_finding() {
        let tmp = tempfile::tempdir().unwrap();
        write(
            tmp.path(),
            "src/lib.rs",
            "fn f() -> i32 {\n    let bad = 1;\n    bad\n}\n",
        );
        let outcome = lookup(tmp.path(), "src/lib.rs", 2, None).await;
        match outcome {
            FindingContextOutcome::Ok {
                start_line,
                end_line,
                kind,
                language,
                matches_snippet,
                ..
            } => {
                assert_eq!((start_line, end_line), (1, 4));
                assert_eq!(kind, "function");
                assert_eq!(language, "rust");
                assert!(
                    matches_snippet,
                    "no `expect` supplied — must not flag stale"
                );
            }
            other => panic!("expected Ok, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn matches_snippet_false_when_expect_diverges() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "src/lib.rs", "fn f() {\n    let x = 1;\n}\n");
        let outcome = lookup(tmp.path(), "src/lib.rs", 2, Some("let x = 999;")).await;
        match outcome {
            FindingContextOutcome::Ok {
                matches_snippet, ..
            } => {
                assert!(
                    !matches_snippet,
                    "expect text doesn't match — must flag stale"
                )
            }
            other => panic!("expected Ok, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn matches_snippet_true_when_expect_matches() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "src/lib.rs", "fn f() {\n    let x = 1;\n}\n");
        let outcome = lookup(tmp.path(), "src/lib.rs", 2, Some("let x = 1;")).await;
        match outcome {
            FindingContextOutcome::Ok {
                matches_snippet, ..
            } => assert!(matches_snippet),
            other => panic!("expected Ok, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn path_traversal_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "src/lib.rs", "fn f() {}\n");
        for traversal in ["../../../../etc/passwd", "../outside.txt", "/etc/passwd"] {
            let outcome = lookup(tmp.path(), traversal, 1, None).await;
            assert_eq!(
                outcome,
                FindingContextOutcome::PathTraversal,
                "must refuse `{traversal}`"
            );
        }
    }

    #[tokio::test]
    async fn path_traversal_is_refused_even_when_the_target_does_not_exist() {
        let tmp = tempfile::tempdir().unwrap();
        let outcome = lookup(tmp.path(), "../../nowhere/does/not/exist.rs", 1, None).await;
        assert_eq!(outcome, FindingContextOutcome::PathTraversal);
    }

    #[tokio::test]
    async fn missing_file_reports_file_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let outcome = lookup(tmp.path(), "src/does_not_exist.rs", 1, None).await;
        assert_eq!(outcome, FindingContextOutcome::FileMissing);
    }

    #[tokio::test]
    async fn oversized_file_reports_too_large() {
        let tmp = tempfile::tempdir().unwrap();
        let big = "x".repeat(MAX_FILE_BYTES + 1);
        write(tmp.path(), "src/huge.rs", &big);
        let outcome = lookup(tmp.path(), "src/huge.rs", 1, None).await;
        assert_eq!(outcome, FindingContextOutcome::TooLarge);
    }

    #[tokio::test]
    async fn non_utf8_file_reports_not_utf8() {
        let tmp = tempfile::tempdir().unwrap();
        let full = tmp.path().join("src/binary.rs");
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, [0xFFu8, 0xFE, 0x00, 0x01, 0xC0, 0xC1]).unwrap();
        let outcome = lookup(tmp.path(), "src/binary.rs", 1, None).await;
        assert_eq!(outcome, FindingContextOutcome::NotUtf8);
    }

    #[tokio::test]
    async fn line_past_eof_reports_line_gone() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "src/lib.rs", "fn f() {}\n");
        let outcome = lookup(tmp.path(), "src/lib.rs", 500, None).await;
        assert_eq!(outcome, FindingContextOutcome::LineGone);
    }

    #[tokio::test]
    async fn sql_language_label_and_raw_lines() {
        let tmp = tempfile::tempdir().unwrap();
        write(
            tmp.path(),
            "supabase/policy.sql",
            "create table a (id int);\ncreate policy p on a\n  using (true);\n",
        );
        let outcome = lookup(tmp.path(), "supabase/policy.sql", 2, None).await;
        match outcome {
            FindingContextOutcome::Ok { language, kind, .. } => {
                assert_eq!(language, "sql");
                assert_eq!(kind, "sql_statement");
            }
            other => panic!("expected Ok, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn unresolvable_repo_dir_is_the_callers_responsibility_not_this_fns() {
        // `lookup` always receives an already-resolved repo_dir; a repo that isn't linked
        // locally at all is handled one layer up (the endpoint maps `resolve_repo_dir() ==
        // None` straight to `FileMissing` without calling `lookup`). Documented here so the
        // division of responsibility is explicit and doesn't silently drift.
        let tmp = tempfile::tempdir().unwrap();
        let never_created = tmp.path().join("not-a-real-checkout");
        let outcome = lookup(&never_created, "src/lib.rs", 1, None).await;
        assert_eq!(outcome, FindingContextOutcome::FileMissing);
    }

    /// A wallet key whose wallet word sits above its enclosing block (#856 story 3, review round
    /// 2): the block is cut from the file redacted as a whole, so the key never shows.
    #[tokio::test]
    async fn a_key_named_only_above_its_block_is_masked_in_the_block() {
        let tmp = tempfile::tempdir().unwrap();
        let key = camerata_secrets::fixtures::wallet_hex_key(420);
        write(
            tmp.path(),
            "src/payout.ts",
            &format!("// payout wallet\nfunction k() {{\n  return \"{key}\";\n}}\n"),
        );
        match lookup(tmp.path(), "src/payout.ts", 3, None).await {
            FindingContextOutcome::Ok {
                lines, start_line, ..
            } => {
                assert_eq!(start_line, 2, "the block starts below the wallet word");
                let shown = lines.join("\n");
                assert!(!shown.contains(&key[2..]), "the key showed");
                assert!(shown.contains("(64 hex chars, private signing material)"));
            }
            other => panic!("expected Ok, got {other:?}"),
        }
    }
}
