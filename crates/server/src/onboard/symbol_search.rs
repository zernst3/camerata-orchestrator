//! The search behind the references to a symbol beside a finding (#734): what `git grep -z -n -w
//! -I -F --no-color --no-column --no-recurse-submodules -e <symbol> [<sha>] --` printed, made in
//! process through gitoxide, so no system git is needed.
//!
//! The output is git's own bytes (`[<sha>:]<path> NUL <line> NUL <text> LF` per matching line),
//! so everything after it (the parser, the output cap cut at a whole record, the noise filter,
//! the redaction, the hit limit) is unchanged from the command it replaces, and the agreement
//! test compares the two directly (`symbol_search_tests`).
//!
//! # git grep's rules, kept
//!
//! - **What is searched.** At a commit: every regular file (mode 100644 or 100755) of the
//!   commit's tree. In the working tree: every regular file of the index, read from the working
//!   tree (a file whose index entry is marked assume-unchanged is read from the index, and one
//!   marked skip-worktree is not searched; a working file that is gone, or is no longer a regular
//!   file, is skipped). A link, a submodule and anything outside the repository never count, and
//!   nothing falls back to a plain folder. Run from a folder inside the repository, only that
//!   folder is searched and paths are printed relative to it.
//! - **Order.** Path order, which is git's tree and index order.
//! - **Binary files (`-I`).** The repository's `diff` attribute decides first: set (`diff`)
//!   means text, unset (`-diff`, or the `binary` macro) means binary, a driver name means
//!   whatever `diff.<name>.binary` says, else the content decides. The content is binary when a
//!   NUL is among its first 8000 bytes. A file the attribute marks binary is never read, and a
//!   working file is probed (its first 8000 bytes) before it is read whole.
//! - **Whole words (`-w -F`).** Lines are split at LF. A fixed-string occurrence counts when the
//!   byte before it and the byte after it are not word bytes (ASCII letters, digits, `_`; a byte
//!   above ASCII is not one). When the first occurrence on a line fails, the search goes on from
//!   the first position after it that follows a non-word byte, as git's loop does.
//!
//! # Bounded
//!
//! The walk checks `stop` before each file and every few thousand lines of a file, so a search
//! stopped by its time limit ends promptly. It stops producing output once it passes
//! `max_output` bytes (returning whether it was cut).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use gix::bstr::{BStr, BString, ByteSlice};

use crate::client_source::git::{commit_of, is_full_sha, open_trusted};

/// git's `FIRST_FEW_BYTES`: a NUL among these many leading bytes makes a file binary.
const BINARY_PROBE_BYTES: usize = 8000;

/// How many lines of one file are matched between two checks of the stop flag.
const LINES_PER_STOP_CHECK: usize = 4096;

/// Where one search runs.
#[derive(Debug, Clone)]
pub(crate) enum Scope {
    /// The tracked files of the working tree.
    WorkingTree,
    /// The tree of this commit (40 hex characters), printed as git prints it, `<sha>:` first.
    Commit(String),
}

/// Why a search produced no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotSearched {
    /// The search could not run: not a repository, an unreadable index or object, a commit not
    /// in the clone. Nothing may be drawn from it.
    Failed(String),
    /// The search was stopped (its time limit passed).
    Stopped,
}

/// git grep's output for `symbol` at `scope` of the repository `dir` belongs to, up to
/// `max_output` bytes: `(bytes, cut)`, where `cut` is true when there was more. Blocking. A file
/// `admit` refuses is not read, so its lines cannot take the room of the others.
pub(crate) fn grep_output(
    dir: &Path,
    scope: &Scope,
    symbol: &str,
    max_output: usize,
    admit: &dyn Fn(&str) -> bool,
    stop: &AtomicBool,
) -> Result<(Vec<u8>, bool), NotSearched> {
    let failed = NotSearched::Failed;
    let repo = open_trusted(dir).map_err(failed)?;
    let prefix = folder_prefix(&repo, dir).map_err(failed)?;
    let index = repo
        .index_or_empty()
        .map_err(|e| failed(format!("the index could not be read: {e}")))?;
    let files = match scope {
        Scope::WorkingTree => index_files(&repo, &index, prefix.as_bstr()).map_err(failed)?,
        Scope::Commit(sha) => commit_files(&repo, sha, prefix.as_bstr()).map_err(failed)?,
    };
    // Listing a large tree takes time of its own.
    if stop.load(Ordering::Relaxed) {
        return Err(NotSearched::Stopped);
    }
    let source = if repo.workdir().is_some() {
        gix::worktree::stack::state::attributes::Source::WorktreeThenIdMapping
    } else {
        gix::worktree::stack::state::attributes::Source::IdMapping
    };
    let mut attributes = repo
        .attributes_only(&index, source)
        .map_err(|e| failed(format!("the attributes could not be read: {e}")))?;
    let mut diff_attribute = attributes.selected_attribute_matches(["diff"]);
    let config = repo.config_snapshot();
    let name_prefix = match scope {
        Scope::Commit(sha) => format!("{sha}:").into_bytes(),
        Scope::WorkingTree => Vec::new(),
    };

    let mut out = Vec::new();
    for file in &files {
        if stop.load(Ordering::Relaxed) {
            return Err(NotSearched::Stopped);
        }
        // A name that is not UTF-8 is in no answer either (`parse_hits`).
        if !std::str::from_utf8(&file.shown_path).is_ok_and(admit) {
            continue;
        }
        diff_attribute.reset();
        let platform = attributes
            .at_entry(
                file.repo_path.as_bstr(),
                Some(gix::index::entry::Mode::FILE),
            )
            .map_err(|e| failed(format!("the attributes could not be read: {e}")))?;
        platform.matching_attributes(&mut diff_attribute);
        let marked = diff_attribute
            .iter_selected()
            .next()
            .map(|m| m.assignment.state);
        // The attribute decides before anything is read; the content decides only when it
        // does not, and a working file is probed before it is read whole.
        let by_attribute = binary_by_attribute(marked, &config);
        if by_attribute == Some(true) {
            continue;
        }
        let Some(bytes) = file.read(&repo, by_attribute.is_none()).map_err(failed)? else {
            continue;
        };
        if by_attribute.is_none() && binary_by_content(&bytes) {
            continue;
        }
        for (number, line) in lines(&bytes).enumerate() {
            // A long file is checked as it is read too, so one file cannot outlast the limit.
            if number % LINES_PER_STOP_CHECK == LINES_PER_STOP_CHECK - 1
                && stop.load(Ordering::Relaxed)
            {
                return Err(NotSearched::Stopped);
            }
            if !has_whole_word(line, symbol.as_bytes()) {
                continue;
            }
            out.extend_from_slice(&name_prefix);
            out.extend_from_slice(&file.shown_path);
            out.push(0);
            out.extend_from_slice((number + 1).to_string().as_bytes());
            out.push(0);
            out.extend_from_slice(line);
            out.push(b'\n');
            if out.len() > max_output {
                out.truncate(max_output);
                return Ok((out, true));
            }
        }
    }
    Ok((out, false))
}

/// One file to search: its path from the repository's root (for attributes), the path git
/// prints (relative to the folder searched from) and where its bytes are.
struct File {
    repo_path: BString,
    shown_path: BString,
    from: Bytes,
}

enum Bytes {
    /// A blob of the object database.
    Object(gix::ObjectId),
    /// A file of the working tree.
    WorkingFile(std::path::PathBuf),
}

impl File {
    /// The file's bytes; `None` for a working file that is gone or no longer a regular file
    /// (git skips it), and, when `probe` is set, for a working file whose first
    /// [`BINARY_PROBE_BYTES`] say it is binary (it is never read whole). An object that cannot
    /// be read is an error, never an empty file.
    fn read(&self, repo: &gix::Repository, probe: bool) -> Result<Option<Vec<u8>>, String> {
        let failed = |e: std::io::Error| format!("{} could not be read: {e}", self.repo_path);
        match &self.from {
            Bytes::Object(id) => repo
                .find_blob(*id)
                .map(|blob| Some(blob.detach().data))
                .map_err(|e| format!("{} could not be read: {e}", self.repo_path)),
            Bytes::WorkingFile(path) => match std::fs::symlink_metadata(path) {
                Ok(meta) if meta.is_file() => {
                    use std::io::Read;
                    let mut opened = std::fs::File::open(path).map_err(failed)?;
                    let mut bytes = Vec::new();
                    if probe {
                        (&mut opened)
                            .take(BINARY_PROBE_BYTES as u64)
                            .read_to_end(&mut bytes)
                            .map_err(failed)?;
                        if binary_by_content(&bytes) {
                            return Ok(None);
                        }
                    }
                    opened.read_to_end(&mut bytes).map_err(failed)?;
                    Ok(Some(bytes))
                }
                _ => Ok(None),
            },
        }
    }
}

/// The folder `dir` within the repository's working tree, as a path prefix ending in `/`, or
/// empty at the root (and for a repository with no working tree).
fn folder_prefix(repo: &gix::Repository, dir: &Path) -> Result<BString, String> {
    let Some(workdir) = repo.workdir() else {
        return Ok(BString::default());
    };
    let canonical = |p: &Path| {
        std::fs::canonicalize(p).map_err(|e| format!("{} could not be read: {e}", p.display()))
    };
    let (root, here) = (canonical(workdir)?, canonical(dir)?);
    let inner = here
        .strip_prefix(&root)
        .map_err(|_| format!("{} is not in the working tree", dir.display()))?;
    let mut prefix = BString::default();
    for part in inner.components() {
        let std::path::Component::Normal(name) = part else {
            return Err(format!("{} is not in the working tree", dir.display()));
        };
        let name = gix::path::os_str_into_bstr(name)
            .map_err(|_| format!("{} is not a path git can name", dir.display()))?;
        prefix.extend_from_slice(name);
        prefix.push(b'/');
    }
    Ok(prefix)
}

/// `path` relative to the folder searched from, or `None` when it is outside it.
fn shown(path: &BStr, prefix: &BStr) -> Option<BString> {
    path.strip_prefix(prefix.as_bytes()).map(BString::from)
}

/// The regular files of the index, in index order (path order), read from the working tree.
fn index_files(
    repo: &gix::Repository,
    index: &gix::index::State,
    prefix: &BStr,
) -> Result<Vec<File>, String> {
    use gix::index::entry::{Flags, Mode};
    let workdir = repo
        .workdir()
        .ok_or_else(|| "the repository has no working tree to search".to_string())?;
    let mut files = Vec::new();
    let mut last: Option<&BStr> = None;
    for entry in index.entries() {
        let path = entry.path(index);
        // A path in conflict has one entry per stage: git searches it once.
        if last == Some(path) {
            continue;
        }
        last = Some(path);
        if entry.flags.contains(Flags::SKIP_WORKTREE) {
            continue;
        }
        if entry.mode == Mode::DIR {
            return Err(format!(
                "the index is sparse at {path}, and its files cannot be listed one by one"
            ));
        }
        if entry.mode != Mode::FILE && entry.mode != Mode::FILE_EXECUTABLE {
            continue;
        }
        let Some(shown_path) = shown(path, prefix) else {
            continue;
        };
        let from = if entry.flags.contains(Flags::ASSUME_VALID) {
            if entry.stage_raw() != 0 || entry.flags.contains(Flags::INTENT_TO_ADD) {
                continue;
            }
            Bytes::Object(entry.id)
        } else {
            let relative = gix::path::from_bstr(path)
                .map_err(|_| format!("{path} is not a path this system can open"))?;
            Bytes::WorkingFile(workdir.join(relative))
        };
        files.push(File {
            repo_path: path.to_owned(),
            shown_path,
            from,
        });
    }
    Ok(files)
}

/// The regular files of the commit `sha`'s tree, in path order (git's tree order).
fn commit_files(repo: &gix::Repository, sha: &str, prefix: &BStr) -> Result<Vec<File>, String> {
    if !is_full_sha(sha) {
        return Err(format!("{sha} is not a full commit name"));
    }
    let id = gix::ObjectId::from_hex(sha.as_bytes()).map_err(|e| e.to_string())?;
    let commit = commit_of(repo, id).ok_or_else(|| format!("{sha} is not a commit here"))?;
    let tree = repo
        .find_commit(commit)
        .and_then(|c| c.tree())
        .map_err(|e| format!("the tree of {sha} could not be read: {e}"))?;
    let mut recorder = gix::traverse::tree::Recorder::default();
    tree.traverse()
        .breadthfirst(&mut recorder)
        .map_err(|e| format!("the tree of {sha} could not be read: {e}"))?;
    let mut files: Vec<File> = recorder
        .records
        .into_iter()
        .filter(|entry| {
            matches!(
                entry.mode.kind(),
                gix::objs::tree::EntryKind::Blob | gix::objs::tree::EntryKind::BlobExecutable
            )
        })
        .filter_map(|entry| {
            let shown_path = shown(entry.filepath.as_bstr(), prefix)?;
            Some(File {
                repo_path: entry.filepath,
                shown_path,
                from: Bytes::Object(entry.oid),
            })
        })
        .collect();
    files.sort_by(|a, b| a.repo_path.cmp(&b.repo_path));
    Ok(files)
}

/// What the `diff` attribute says: set (`diff`) is text, unset (`-diff`, `binary`) is binary,
/// a driver name is whatever `diff.<name>.binary` says; `None` when the content decides.
fn binary_by_attribute(
    marked: Option<gix::attrs::StateRef<'_>>,
    config: &gix::config::Snapshot<'_>,
) -> Option<bool> {
    use gix::attrs::StateRef;
    match marked {
        Some(StateRef::Set) => Some(false),
        Some(StateRef::Unset) => Some(true),
        Some(StateRef::Value(name)) => {
            let key = format!("diff.{}.binary", name.as_bstr());
            config.boolean(key.as_str())
        }
        Some(StateRef::Unspecified) | None => None,
    }
}

/// git's content rule: a NUL among the first [`BINARY_PROBE_BYTES`] bytes.
fn binary_by_content(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_PROBE_BYTES)].contains(&0)
}

/// The lines of `bytes` as git grep splits them: at LF, the LF not part of the line, and a last
/// line with no LF still a line.
fn lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    let body = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let empty = bytes.is_empty();
    body.split(|b| *b == b'\n').filter(move |_| !empty)
}

/// git's `word_char`: an ASCII letter, digit or `_`.
fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Whether `line` holds `symbol` as a whole word, by git grep's own loop (see the module docs).
pub(crate) fn has_whole_word(line: &[u8], symbol: &[u8]) -> bool {
    if symbol.is_empty() {
        return false;
    }
    let mut from = 0;
    while from < line.len() {
        let Some(at) = line[from..]
            .windows(symbol.len())
            .position(|w| w == symbol)
            .map(|p| p + from)
        else {
            return false;
        };
        let end = at + symbol.len();
        let starts = at == 0 || !word_byte(line[at - 1]);
        let ends = end == line.len() || !word_byte(line[end]);
        if starts && ends {
            return true;
        }
        if at + 1 >= line.len() {
            return false;
        }
        // The next possible start: the first position after `at` that follows a non-word byte.
        from = at + 1;
        while from < line.len() && word_byte(line[from - 1]) {
            from += 1;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_word_rule_is_git_greps_loop() {
        for (line, symbol, hit) in [
            ("needle", "needle", true),
            ("xneedle needle", "needle", true),
            ("needlex", "needle", false),
            ("needle_x x_needle", "needle", false),
            ("(needle)", "needle", true),
            ("éneedle", "needle", true),
            ("a.b", "a.b", true),
            ("xa.b", "a.b", false),
            ("xa.b a.b", "a.b", true),
            ("a-x", "-x", false),
            ("a -x", "-x", true),
            ("-xx", "-x", false),
            ("needleneedle needle", "needle", true),
            ("needleneedle", "needle", false),
            ("", "needle", false),
        ] {
            assert_eq!(
                has_whole_word(line.as_bytes(), symbol.as_bytes()),
                hit,
                "{line:?}"
            );
        }
    }

    #[test]
    fn lines_are_split_as_git_splits_them() {
        let split = |b: &[u8]| lines(b).map(<[u8]>::to_vec).collect::<Vec<_>>();
        assert_eq!(split(b""), Vec::<Vec<u8>>::new());
        assert_eq!(split(b"\n"), vec![b"".to_vec()]);
        assert_eq!(split(b"a\nb"), vec![b"a".to_vec(), b"b".to_vec()]);
        assert_eq!(split(b"a\r\nb\n"), vec![b"a\r".to_vec(), b"b".to_vec()]);
        assert_eq!(split(b"a\n\n"), vec![b"a".to_vec(), b"".to_vec()]);
    }

    /// A stop asked for before the walk reaches a file ends the search as stopped, not as a list.
    #[test]
    fn a_stopped_search_is_stopped_never_an_empty_list() {
        let tmp = tempfile::TempDir::new().unwrap();
        let repo = gix::init(tmp.path()).unwrap();
        let blob = repo.write_blob(b"needle\n").unwrap().detach();
        let mut editor = repo.edit_tree(repo.empty_tree().id).unwrap();
        editor
            .upsert("a.rs", gix::objs::tree::EntryKind::Blob, blob)
            .unwrap();
        let tree = editor.write().unwrap().detach();
        let sig = gix::actor::Signature {
            name: "acme".into(),
            email: "acme@example.com".into(),
            time: gix::date::Time::new(1_700_000_000, 0),
        };
        let (mut t1, mut t2) = (
            gix::date::parse::TimeBuf::default(),
            gix::date::parse::TimeBuf::default(),
        );
        let commit = repo
            .commit_as(
                sig.to_ref(&mut t1),
                sig.to_ref(&mut t2),
                "HEAD",
                "acme",
                tree,
                None::<gix::ObjectId>,
            )
            .unwrap()
            .to_string();
        let scope = Scope::Commit(commit.clone());
        let running = AtomicBool::new(false);
        let expected = format!("{commit}:a.rs\x001\x00needle\n").into_bytes();
        assert_eq!(
            grep_output(tmp.path(), &scope, "needle", 1024, &|_| true, &running),
            Ok((expected, false))
        );
        let stopped = AtomicBool::new(true);
        assert_eq!(
            grep_output(tmp.path(), &scope, "needle", 1024, &|_| true, &stopped),
            Err(NotSearched::Stopped)
        );
        assert_eq!(
            grep_output(
                tmp.path(),
                &Scope::WorkingTree,
                "needle",
                1024,
                &|_| true,
                &stopped
            ),
            Err(NotSearched::Stopped)
        );
    }
}
