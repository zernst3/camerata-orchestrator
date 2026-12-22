//! The Git submodules of a repository that were not fetched: the folder is there or not, and
//! nothing in it can be read. An inspection names each one under "not read", so code it never saw
//! is never silent.
//!
//! In a git checkout the index says which paths are submodules. A folder that is no checkout (an
//! unpacked download) and a fetched submodule's own submodules are read from `.gitmodules`: text,
//! never a repository a file of the client points at.

use std::collections::BTreeSet;
use std::path::{Component, Path};

/// The most of a `.gitmodules` file that is read.
const MAX_GITMODULES_BYTES: u64 = 1024 * 1024;

/// The paths (relative to `root`, forward-slashed, sorted) of every submodule that was not
/// fetched. `tracked` holds the submodule paths of the index, or is `None` when there is no index
/// to ask. A submodule that is a symbolic link on disk is left to the walk, which names links.
pub(super) fn not_fetched(root: &Path, tracked: Option<Vec<String>>) -> Vec<String> {
    let mut missing = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut open = tracked.unwrap_or_else(|| declared_in(root, ""));
    while let Some(rel) = open.pop() {
        if !seen.insert(rel.clone()) {
            continue;
        }
        let full = root.join(&rel);
        if std::fs::symlink_metadata(&full).is_ok_and(|m| m.file_type().is_symlink()) {
            continue;
        }
        if holds_files(root, &full) {
            open.extend(declared_in(root, &rel));
        } else {
            missing.insert(rel);
        }
    }
    missing.into_iter().collect()
}

/// Whether `full` is a real folder inside `root` with anything but git's own entry in it.
fn holds_files(root: &Path, full: &Path) -> bool {
    let (Ok(root), Ok(real)) = (root.canonicalize(), full.canonicalize()) else {
        return false;
    };
    real.starts_with(&root)
        && std::fs::read_dir(&real)
            .is_ok_and(|entries| entries.flatten().any(|e| e.file_name() != ".git"))
}

/// The submodule paths the `.gitmodules` file of the folder `rel` declares, relative to `root`.
fn declared_in(root: &Path, rel: &str) -> Vec<String> {
    use std::io::Read;
    let file = root.join(rel).join(".gitmodules");
    if !super::files::is_regular_file_inside(root, &file) {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    let read = std::fs::File::open(&file)
        .and_then(|f| f.take(MAX_GITMODULES_BYTES).read_to_end(&mut bytes));
    if read.is_err() {
        return Vec::new();
    }
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(declared_path)
        .map(|path| {
            if rel.is_empty() {
                path
            } else {
                format!("{rel}/{path}")
            }
        })
        .collect()
}

/// The path of a `path = libs/shared` line. A path that leaves the folder is no submodule git
/// would check out, so it is not one here.
fn declared_path(line: &str) -> Option<String> {
    let (key, value) = line.split_once('=')?;
    if !key.trim().eq_ignore_ascii_case("path") {
        return None;
    }
    let value = value.trim().trim_matches('"').trim_end_matches('/');
    let stays = Path::new(value)
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    (stays && !value.is_empty()).then(|| value.replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::super::files::{read_local_repo_files, ExtractedRepo};
    use super::super::scope::{RepoScope, ScanScope};
    use super::*;
    use crate::test_git::{git, write_file};

    /// A commit id no test repository holds.
    const PINNED: &str = "1111111111111111111111111111111111111111";

    fn declare(dir: &Path, paths: &[&str]) {
        let text: String = paths
            .iter()
            .map(|p| {
                format!("[submodule \"{p}\"]\n\tpath = {p}\n\turl = https://example.com/x.git\n")
            })
            .collect();
        write_file(dir, ".gitmodules", &text);
    }

    /// A repository with a source file and the submodules `paths`, none fetched: an empty folder
    /// for each, as a plain `git clone` leaves it.
    fn checkout(paths: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q", "-b", "main"]);
        write_file(root, "a.js", "let a = 1;\n");
        declare(root, paths);
        git(root, &["add", "."]);
        for p in paths {
            let link = format!("160000,{PINNED},{p}");
            git(root, &["update-index", "--add", "--cacheinfo", &link]);
            std::fs::create_dir_all(root.join(p)).unwrap();
        }
        git(root, &["commit", "-q", "-m", "one"]);
        dir
    }

    fn read(root: &Path) -> ExtractedRepo {
        read_local_repo_files(root, &RepoScope::none()).unwrap()
    }

    #[test]
    fn every_submodule_that_was_not_fetched_is_named() {
        let dir = checkout(&["libs/shared", "vendor/other", "gone"]);
        std::fs::remove_dir(dir.path().join("gone")).unwrap();
        assert_eq!(
            read(dir.path()).submodules,
            ["gone", "libs/shared", "vendor/other"]
        );
        // Without `.gitmodules` the index still says so.
        std::fs::remove_file(dir.path().join(".gitmodules")).unwrap();
        assert_eq!(read(dir.path()).submodules.len(), 3);
    }

    #[test]
    fn a_fetched_submodule_is_read_and_not_named_but_its_own_missing_one_is() {
        let dir = checkout(&["libs/shared"]);
        let shared = dir.path().join("libs/shared");
        write_file(&shared, ".git", "gitdir: ../../.git/modules/shared\n");
        write_file(&shared, "lib.js", "let b = 2;\n");
        let extracted = read(dir.path());
        assert!(extracted.submodules.is_empty());
        assert!(extracted
            .files
            .iter()
            .any(|(p, _)| p == "libs/shared/lib.js"));
        declare(&shared, &["deep/inner"]);
        assert_eq!(read(dir.path()).submodules, ["libs/shared/deep/inner"]);
    }

    /// An unpacked download has no index: `.gitmodules` names them.
    #[test]
    fn a_folder_that_is_no_checkout_names_them_too() {
        let dir = tempfile::tempdir().unwrap();
        write_file(dir.path(), "a.js", "let a = 1;\n");
        declare(
            dir.path(),
            &["libs/shared", "../outside", "/etc", "libs/shared"],
        );
        assert_eq!(read(dir.path()).submodules, ["libs/shared"]);
    }

    #[test]
    fn one_the_exclusion_list_names_is_excluded_by_agreement() {
        let dir = checkout(&["libs/shared", "libs/kept"]);
        let scope = ScanScope::from_patterns(&["app/libs/shared/**".to_string()]).unwrap();
        let extracted = read_local_repo_files(dir.path(), &scope.for_repo("acme/app")).unwrap();
        assert_eq!(extracted.submodules, ["libs/kept"]);
        assert_eq!(extracted.excluded_by_agreement, ["libs/shared"]);
        assert_eq!(extracted.excluded_submodules, ["libs/shared"]);
        assert_eq!(extracted.matched_patterns, [0]);
    }
}
