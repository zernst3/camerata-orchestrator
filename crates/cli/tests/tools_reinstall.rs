#![allow(clippy::unwrap_used)]
//! #1115: `camerata tools reinstall <tool>`, the command-line twin of the app's "Reinstall <tool>"
//! button. It moves a changed install aside under `changed/`, installs the pin fresh and prints
//! the same sentence the app shows. Offline it refuses and touches nothing. Fake tools served from
//! memory and temporary folders only: never the real tooling folder, never a download.

use std::path::Path;

use camerata_server::pinned_tools::fixtures::FakeTools;
use camerata_server::pinned_tools::{fetch, Artifact};

/// Every file under `root`, by path and bytes.
fn files(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                out.push((rel, std::fs::read(&path).unwrap()));
            }
        }
    }
    out.sort();
    out
}

#[tokio::test]
async fn the_reinstall_command_prints_the_sentence_and_keeps_the_changed_copy() {
    let tools = FakeTools::new();
    let ruff = tools.env.ensure_ruff().await.expect("provisions");
    std::fs::write(ruff.with_file_name("ruff-plugin.so"), b"planted\n").unwrap();
    let refused = tools.env.ensure_ruff().await.expect_err("refused");
    assert!(
        refused.to_string().starts_with("ruff was not run because"),
        "{refused}"
    );
    let changed = files(&fetch::install_dir(
        tools.tooling(),
        tools.env.pins(Artifact::Ruff),
    ));

    let sentence = camerata::tools_cmd::run_reinstall(&tools.env, "ruff")
        .await
        .expect("reinstalled");
    let kept = std::fs::read_dir(tools.tooling().join("changed"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(
        sentence,
        format!(
            "ruff was installed again. The changed copy is kept at changed/{}; you may delete it.",
            kept[0]
        )
    );
    assert_eq!(
        files(&tools.tooling().join("changed").join(&kept[0])),
        changed
    );
    tools
        .env
        .ensure_ruff()
        .await
        .expect("the fresh install runs");
}

/// `camerata tools reinstall <tool>` started as the binary, offline, with its own tooling and
/// state folders.
fn reinstall_offline(tooling: &Path, state: &Path, tool: &str) -> std::process::Output {
    camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .args(["tools", "reinstall", tool])
        .env("CAMERATA_TOOLING_DIR", tooling)
        .env("CAMERATA_STATE_DIR", state)
        .output()
        .unwrap()
}

#[test]
fn offline_the_command_refuses_with_the_offline_sentence_and_touches_nothing() {
    let tooling = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let ruff = tooling.path().join("pinned").join("ruff-acme");
    std::fs::create_dir_all(&ruff).unwrap();
    std::fs::write(ruff.join("ruff"), b"changed\n").unwrap();
    let before = files(tooling.path());

    let out = reinstall_offline(tooling.path(), state.path(), "ruff");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "camerata tools reinstall: {}.",
            fetch::offline("ruff", tooling.path())
        )),
        "{stderr}"
    );
    assert!(out.stdout.is_empty());
    assert_eq!(files(tooling.path()), before, "nothing was touched");
    assert!(!tooling.path().join("changed").exists());
}

#[test]
fn the_command_names_the_tools_when_the_name_is_not_one() {
    let tooling = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let out = reinstall_offline(tooling.path(), state.path(), "acme-lint");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(
            "camerata tools reinstall: there is no pinned tool named acme-lint; the tools are \
             ruff, node, eslint, python, semgrep, osv-scanner, typst."
        ),
        "{stderr}"
    );
}
