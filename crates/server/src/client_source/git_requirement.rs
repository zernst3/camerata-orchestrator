//! What Camerata still needs the system `git` for, and the pre-flight check that refuses
//! plainly when a run would need it and it is not installed (#587).
//!
//! The owner's ruling: Camerata neither downloads git nor requires it. The re-fetch
//! (`client_source::remote`, `refetch`, `git`), the build-artifact janitor's reads
//! (`camerata_checks::janitor`) and the inspection's own reads of a git checkout (`onboard`, the
//! PO's ruling of 2026-12-01) run in-process through gitoxide. What gitoxide does not cover
//! is listed in [`STILL_NEEDS_SYSTEM_GIT`], and for those the V1 answer is to require the system
//! git: the pre-flight checks for it before any model call and refuses in one plain line.
//!
//! Everything here is pure. [`git_on_path`] looks for the program on a PATH value it is given and
//! never starts it.

use std::ffi::OsStr;
use std::path::Path;

/// A git operation that still starts the system `git` program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemGitOperation {
    /// Copying a repository whose remote is a folder on this computer (a `file://` URL). gitoxide
    /// reads such a remote by starting `git-upload-pack`. Production remotes are GitHub over
    /// HTTPS, which needs no git; only tests and `GitRemotes` overrides use a folder.
    CopyFromLocalFolder,
}

impl SystemGitOperation {
    /// The operation in the words of the person running Camerata.
    pub fn in_words(self) -> &'static str {
        match self {
            Self::CopyFromLocalFolder => "copying a repository from a folder on this computer",
        }
    }

    /// Where the operation lives.
    pub fn source_file(self) -> &'static str {
        match self {
            Self::CopyFromLocalFolder => "crates/server/src/client_source/remote.rs",
        }
    }
}

/// Every operation in `client_source/remote.rs` and `checks/src/janitor.rs` that still needs the
/// system git. Every other git operation in those two files runs through gitoxide.
pub const STILL_NEEDS_SYSTEM_GIT: &[SystemGitOperation] =
    &[SystemGitOperation::CopyFromLocalFolder];

/// The operations a step against the remote `url` needs from the system git: a folder remote
/// needs one, a network remote (HTTPS, as GitHub is) none.
pub fn operations_for_remote(url: &str) -> Vec<SystemGitOperation> {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("file://") || Path::new(url.trim()).is_absolute() {
        vec![SystemGitOperation::CopyFromLocalFolder]
    } else {
        Vec::new()
    }
}

/// The operations an inspection of folders on this computer needs from the system git. An
/// inspection reads the folders it is given through gitoxide (the commit stamp, the tracked
/// files, the history counts) and never fetches through `client_source::remote`, so this is
/// empty. An operation the inspection comes to need that still shells out to git joins here,
/// and every run start then refuses without git ([`crate::pinned_tools::ToolEnv::git_refusal`]).
pub fn operations_for_inspection(
    _sources: &[(String, std::path::PathBuf)],
) -> Vec<SystemGitOperation> {
    Vec::new()
}

/// Whether a `git` program is on `path` (a PATH value), without starting it. On Windows the
/// program is `git.exe`.
pub fn git_on_path(path: Option<&OsStr>) -> bool {
    let Some(path) = path else {
        return false;
    };
    let names: &[&str] = if cfg!(windows) {
        &["git.exe", "git"]
    } else {
        &["git"]
    };
    std::env::split_paths(path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .any(|dir| names.iter().any(|name| is_program(&dir.join(name))))
}

#[cfg(unix)]
fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_program(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file())
}

/// `Ok` when the run can go on: it needs nothing from the system git, or git is installed.
/// Otherwise the one plain line the pre-flight refuses with, before any model call.
pub fn check(needed: &[SystemGitOperation], git_found: bool) -> Result<(), String> {
    if needed.is_empty() || git_found {
        return Ok(());
    }
    let mut words: Vec<&str> = Vec::new();
    for op in needed {
        if !words.contains(&op.in_words()) {
            words.push(op.in_words());
        }
    }
    let listed = match words.split_last() {
        Some((last, [])) => (*last).to_string(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    };
    Err(format!(
        "This needs git, which is not installed on this computer. Camerata uses git only for \
         {listed}. Install git and start it again. Nothing was sent to a model."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_source::remote::no_git_tests::{
        assert_no_git_on_path, delegated_to_empty_path_child, gix_remote, serve_smart_http,
    };

    #[test]
    fn nothing_needed_or_git_present_is_ok() {
        assert_eq!(check(&[], false), Ok(()));
        assert_eq!(check(&[], true), Ok(()));
        assert_eq!(check(STILL_NEEDS_SYSTEM_GIT, true), Ok(()));
    }

    #[test]
    fn a_needed_operation_without_git_is_refused_in_one_plain_line() {
        let why = check(STILL_NEEDS_SYSTEM_GIT, false).unwrap_err();
        assert_eq!(
            why,
            "This needs git, which is not installed on this computer. Camerata uses git only \
             for copying a repository from a folder on this computer. Install git and start it \
             again. Nothing was sent to a model."
        );
        // Client words: one line, no dashes of any kind.
        assert!(!why.contains('\n'));
        assert!(!why.contains('\u{2014}') && !why.contains('\u{2013}') && !why.contains(" - "));
        // The same operation twice is named once.
        let twice = [
            SystemGitOperation::CopyFromLocalFolder,
            SystemGitOperation::CopyFromLocalFolder,
        ];
        assert_eq!(check(&twice, false), Err(why));
    }

    #[test]
    fn the_still_needs_list_names_only_the_folder_remote_in_remote_rs() {
        assert_eq!(
            STILL_NEEDS_SYSTEM_GIT,
            &[SystemGitOperation::CopyFromLocalFolder]
        );
        for op in STILL_NEEDS_SYSTEM_GIT {
            assert_eq!(
                op.source_file(),
                "crates/server/src/client_source/remote.rs"
            );
        }
    }

    #[test]
    fn a_folder_remote_needs_git_and_an_https_remote_does_not() {
        assert_eq!(
            operations_for_remote("file:///Users/auditor/acme-app.git"),
            vec![SystemGitOperation::CopyFromLocalFolder]
        );
        assert_eq!(
            operations_for_remote("/Users/auditor/acme-app.git"),
            vec![SystemGitOperation::CopyFromLocalFolder]
        );
        assert!(operations_for_remote("https://github.com/acme/app.git").is_empty());
        assert!(
            operations_for_remote("https://x-access-token:t0k@github.com/acme/app.git").is_empty()
        );
    }

    #[test]
    fn an_inspection_of_local_folders_needs_nothing_from_git() {
        let sources = vec![(
            "acme/app".to_string(),
            std::path::PathBuf::from("/Users/auditor/acme-app"),
        )];
        assert!(operations_for_inspection(&sources).is_empty());
    }

    #[test]
    fn git_on_path_finds_the_program_and_never_an_empty_path() {
        let tmp = tempfile::TempDir::new().unwrap();
        assert!(!git_on_path(None));
        assert!(!git_on_path(Some(OsStr::new(""))));
        assert!(!git_on_path(Some(tmp.path().as_os_str())));
        let name = if cfg!(windows) { "git.exe" } else { "git" };
        let program = tmp.path().join(name);
        std::fs::write(&program, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // A file that cannot be run is not a program.
            assert!(!git_on_path(Some(tmp.path().as_os_str())));
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let joined = std::env::join_paths([Path::new("/no/such/dir"), tmp.path()]).unwrap();
        assert!(git_on_path(Some(&joined)));
    }

    /// Both halves in one child with an empty PATH: what gitoxide covers works, and what still
    /// needs the system git is refused by the pre-flight check.
    #[test]
    fn with_an_empty_path_gitoxide_works_and_the_rest_is_refused() {
        if delegated_to_empty_path_child(
            "client_source::git_requirement::tests::with_an_empty_path_gitoxide_works_and_the_rest_is_refused",
        ) {
            return;
        }
        assert_no_git_on_path();
        let path = std::env::var_os("PATH");
        assert!(!git_on_path(path.as_deref()));

        // Covered by gitoxide: an HTTPS-style remote needs nothing, and the probe and clone run.
        let tmp = tempfile::TempDir::new().unwrap();
        let ids = gix_remote(&tmp.path().join("remote.git"), 2);
        let url = serve_smart_http(tmp.path().join("remote.git"), 200);
        assert_eq!(check(&operations_for_remote(&url), false), Ok(()));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let head = rt
            .block_on(crate::client_source::remote::probe_remote_from(
                &url, "acme/app", "",
            ))
            .unwrap();
        assert_eq!(head.head_sha, ids[1].to_string());
        rt.block_on(crate::client_source::remote::clone_full_from(
            &url,
            "acme/app",
            &tmp.path().join("clone"),
            "",
        ))
        .unwrap();
        assert_eq!(
            check(
                &operations_for_inspection(&[("acme/app".to_string(), tmp.path().join("clone"))]),
                git_on_path(path.as_deref())
            ),
            Ok(())
        );

        // Still on the system git: a folder remote is refused before anything runs, by the
        // check and by the clone itself, in the same plain line.
        let folder = format!("file://{}", tmp.path().join("remote.git").display());
        let refused = check(
            &operations_for_remote(&folder),
            git_on_path(path.as_deref()),
        );
        let why = refused.unwrap_err();
        assert!(
            why.starts_with("This needs git, which is not installed"),
            "{why}"
        );
        let cloned = rt.block_on(crate::client_source::remote::clone_full_from(
            &folder,
            "acme/app",
            &tmp.path().join("from-folder"),
            "",
        ));
        assert_eq!(
            cloned,
            Err(crate::client_source::remote::RefetchError::Network(why))
        );
        assert!(!tmp.path().join("from-folder").exists());
    }
}
