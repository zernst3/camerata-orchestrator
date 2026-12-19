#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #995 (owner ruling: "nothing lets a subfolder through"): `camerata repeatability --repo` and
//! `camerata count` refuse a folder inside a repository the way `camerata inspect --repo` does,
//! through the same root check (`repo_path_rule::enclosing_root_blocking`), naming the root.
//! `repeatability` runs model inspections, so it refuses before the key lookup and any model call;
//! `count` calls no model, but it follows the same ruling. Synthetic data only.

use std::path::{Path, PathBuf};

/// A one-commit git repository with a `src/api` subfolder.
fn acme_widgets() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "t@example.com"]);
    g(&["config", "user.name", "T"]);
    std::fs::create_dir_all(dir.path().join("src/api")).unwrap();
    std::fs::write(
        dir.path().join("src/api/index.ts"),
        "export const run = () => 1;\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src/index.ts"),
        "export const top = () => 2;\n",
    )
    .unwrap();
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "one"]);
    dir
}

fn root_of(repo: &tempfile::TempDir) -> PathBuf {
    repo.path().canonicalize().unwrap()
}

fn camerata(state: &Path) -> std::process::Command {
    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    cmd.env("CAMERATA_STATE_DIR", state)
        .env("CAMERATA_DATA_DIR", state.join("data"))
        .env("CAMERATA_DISABLE_DEP_AUDIT", "1")
        .env_remove("ANTHROPIC_API_KEY");
    cmd
}

/// `camerata repeatability --repo <subfolder>` with no key: refused naming the root, before the
/// key lookup (so not about the missing key) and before any model call.
#[test]
fn repeatability_on_a_subfolder_refuses_naming_the_root() {
    let repo = acme_widgets();
    let root = root_of(&repo);
    let state = tempfile::tempdir().unwrap();
    let output = camerata(state.path())
        .args(["repeatability", "--max-cost-usd", "1", "--repo"])
        .arg(repo.path().join("src/api"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "refused: {stderr}");
    assert!(
        stderr.contains(&format!(
            "is inside the repository at {}, not its root. Run again with --repo {}",
            root.display(),
            root.display()
        )),
        "the refusal names the root: {stderr}"
    );
    assert!(
        !stderr.contains("no API key is configured"),
        "the key was not looked up first: {stderr}"
    );
}

/// `camerata count <subfolder>`: refused naming the root, and nothing is counted. The root itself
/// counts as before.
#[test]
fn count_on_a_subfolder_refuses_naming_the_root_and_the_root_counts() {
    let repo = acme_widgets();
    let root = root_of(&repo);
    let state = tempfile::tempdir().unwrap();
    let output = camerata(state.path())
        .arg("count")
        .arg(repo.path().join("src/api"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "refused: {stderr}");
    assert!(
        stderr.contains(&format!(
            "is inside the repository at {}, not its root. Run again with camerata count {}",
            root.display(),
            root.display()
        )),
        "the refusal names the root: {stderr}"
    );
    assert!(output.stdout.is_empty(), "nothing was counted");

    let counted = camerata(state.path())
        .args(["count", "--json"])
        .arg(repo.path())
        .output()
        .unwrap();
    assert!(
        counted.status.success(),
        "{}",
        String::from_utf8_lossy(&counted.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&counted.stdout).unwrap();
    assert!(json["total_lines"].as_u64().unwrap() >= 2, "{json}");
}
