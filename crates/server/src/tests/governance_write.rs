//! Where the governance files Camerata writes into a repository's folder land.

use std::path::Path;

async fn write_agents_file(repo: &Path) -> anyhow::Result<String> {
    emit(repo, false).await
}

async fn emit(repo: &Path, on_its_branch: bool) -> anyhow::Result<String> {
    crate::workspace::apply_local(
        &crate::project::ProjectStore::new(),
        &crate::key_values::FoundKeyValues::none(),
        repo,
        "acme/app",
        None,
        "camerata/onboard-governance",
        &[("docs/AGENTS.md".to_string(), "the rules\n".to_string())],
        "rules",
        "unused-token",
        on_its_branch,
        false,
    )
    .await
}

/// A repository whose `docs/AGENTS.md`, or `docs` itself, is a link out of it: nothing is
/// written, and the error names the file.
#[cfg(unix)]
#[tokio::test]
async fn a_governance_file_is_never_written_through_a_link() {
    use std::os::unix::fs::symlink;
    for linked_folder in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tmp.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("AGENTS.md"), "the operator's own file").unwrap();
        let repo = tmp.path().join("repo");
        crate::test_git::init_repo_with_origin(
            &repo,
            "https://github.com/acme/app.git",
            &[("a.txt", "one\n")],
        );
        if linked_folder {
            symlink(&outside, repo.join("docs")).unwrap();
        } else {
            std::fs::create_dir(repo.join("docs")).unwrap();
            symlink(outside.join("AGENTS.md"), repo.join("docs/AGENTS.md")).unwrap();
        }

        let result = write_agents_file(&repo).await;

        assert_eq!(
            std::fs::read_to_string(outside.join("AGENTS.md")).unwrap(),
            "the operator's own file"
        );
        let why = result.expect_err("refused").to_string();
        assert!(why.contains("docs/AGENTS.md"), "{why}");
    }
}

/// The plain case still writes, folders included.
#[tokio::test]
async fn a_governance_file_is_written_in_its_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    crate::test_git::init_repo_with_origin(
        &repo,
        "https://github.com/acme/app.git",
        &[("a.txt", "one\n")],
    );
    write_agents_file(&repo).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.join("docs/AGENTS.md")).unwrap(),
        "the rules\n"
    );
}

/// Committing in a linked folder starts no program the folder brings: none of its hooks, wherever
/// its configuration says they are, and not the signing program it names.
#[cfg(unix)]
#[tokio::test]
async fn the_governance_commit_starts_no_program_of_the_repository() {
    use std::os::unix::fs::PermissionsExt;
    for place in ["hooks", "hooksPath", "signing"] {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let ran = tmp.path().join("ran");
        crate::test_git::init_repo_with_origin(
            &repo,
            "https://github.com/acme/app.git",
            &[("a.txt", "one\n")],
        );
        let git = |args: &[&str]| crate::test_git::git(&repo, args);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
        ] {
            git(&["config", key, value]);
        }
        let folder = match place {
            "hooks" => repo.join(".git/hooks"),
            _ => repo.join("tools"),
        };
        std::fs::create_dir_all(&folder).unwrap();
        for name in [
            "pre-commit",
            "commit-msg",
            "post-commit",
            "post-checkout",
            "sign",
        ] {
            let file = folder.join(name);
            std::fs::write(
                &file,
                format!("#!/bin/sh\necho {name} >> '{}'\n", ran.display()),
            )
            .unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        match place {
            "hooksPath" => {
                git(&["config", "core.hooksPath", "tools"]);
            }
            "signing" => {
                git(&["config", "commit.gpgSign", "true"]);
                git(&[
                    "config",
                    "gpg.program",
                    &folder.join("sign").to_string_lossy(),
                ]);
            }
            _ => {}
        }

        emit(&repo, true).await.unwrap();

        assert!(
            !ran.exists(),
            "{place}: ran {}",
            std::fs::read_to_string(&ran).unwrap_or_default()
        );
        assert_eq!(
            git(&["log", "-1", "--format=%s"]).trim(),
            "rules",
            "{place}"
        );
    }
}
