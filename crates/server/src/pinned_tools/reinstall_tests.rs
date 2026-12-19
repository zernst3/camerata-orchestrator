//! #1115: the reinstall that clears a changed-install refusal (#709). The changed folder is moved
//! aside under `changed/`, never deleted, and the pinned version is installed fresh. Offline, it
//! refuses and touches nothing. Temporary folders only.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::fetch::{self, OfflineSource};
use super::fixtures::FakeTools;
use super::pins::Artifact;
use super::reinstall::{reinstall_tool, ReinstallError, CHANGED_DIR};
use super::ToolEnv;
use crate::tool_provisioning::ProvisionError;

/// Every entry under `root`: a file by its bytes, a link by its target, a folder by `dir`.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let rel = path.strip_prefix(root).unwrap().to_path_buf();
            let meta = std::fs::symlink_metadata(&path).unwrap();
            if meta.file_type().is_symlink() {
                let target = std::fs::read_link(&path).unwrap();
                out.insert(rel, target.to_string_lossy().as_bytes().to_vec());
            } else if meta.is_dir() {
                out.insert(rel, b"dir".to_vec());
                walk(root, &path, out);
            } else {
                out.insert(rel, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// The folders under `<tooling>/changed/`, by name.
fn kept_copies(tooling: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(tooling.join(CHANGED_DIR)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The ruff install, changed by a file added next to its binary.
async fn changed_ruff(tools: &FakeTools) -> PathBuf {
    let ruff = tools.env.ensure_ruff().await.expect("provisions");
    std::fs::write(ruff.with_file_name("ruff-plugin.so"), b"planted\n").unwrap();
    tools.env.ensure_ruff().await.expect_err("refused");
    fetch::install_dir(tools.tooling(), tools.env.pins(Artifact::Ruff))
}

#[tokio::test]
async fn a_reinstall_keeps_the_changed_folder_under_changed_and_installs_the_pin_fresh() {
    let tools = FakeTools::new();
    let dir = changed_ruff(&tools).await;
    let before = snapshot(&dir);

    let done = reinstall_tool(&tools.env, "ruff")
        .await
        .expect("reinstalled");
    let copies = kept_copies(tools.tooling());
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies[0].starts_with("ruff-"), "{copies:?}");
    let kept_at = format!("{CHANGED_DIR}/{}", copies[0]);
    assert_eq!(done.kept_at.as_deref(), Some(kept_at.as_str()));
    assert_eq!(
        done.sentence(),
        format!(
            "ruff was installed again. The changed copy is kept at {kept_at}; you may delete it."
        )
    );
    assert_eq!(
        snapshot(&tools.tooling().join(&kept_at)),
        before,
        "the changed copy is moved whole, its contents unchanged"
    );

    let ruff = tools
        .env
        .ensure_ruff()
        .await
        .expect("the fresh install is used");
    assert!(!ruff.with_file_name("ruff-plugin.so").exists());
    assert_eq!(
        tools.source.fetched().len(),
        2,
        "downloaded again from its pin: {:?}",
        tools.source.fetched()
    );
}

#[tokio::test]
async fn offline_a_reinstall_refuses_and_leaves_everything_in_place() {
    let tools = FakeTools::new();
    let dir = changed_ruff(&tools).await;
    let before = snapshot(tools.tooling());
    let offline = ToolEnv::new(
        tools.tooling().to_path_buf(),
        Some(tools.platform),
        Arc::new(OfflineSource),
    )
    .with_pins({
        let env = tools.env.clone();
        move |a| env.pins(a)
    });

    let err = reinstall_tool(&offline, "ruff").await.expect_err("offline");
    assert!(
        matches!(
            err,
            ReinstallError::NotStarted(ProvisionError::Offline { tool: "ruff", .. })
        ),
        "{err:?}"
    );
    assert_eq!(
        err.to_string(),
        fetch::offline("ruff", tools.tooling()).to_string(),
        "the offline install sentence"
    );
    assert_eq!(snapshot(tools.tooling()), before, "nothing was touched");
    assert!(dir.join("ruff-x86_64-unknown-linux-gnu").exists() || dir.exists());
    assert!(kept_copies(tools.tooling()).is_empty());
}

#[tokio::test]
async fn a_second_reinstall_of_the_same_tool_keeps_both_changed_copies() {
    let tools = FakeTools::new();
    changed_ruff(&tools).await;
    reinstall_tool(&tools.env, "ruff").await.expect("first");
    let ruff = tools.env.ensure_ruff().await.expect("fresh");
    std::fs::write(ruff.with_file_name("second.so"), b"again\n").unwrap();

    let second = reinstall_tool(&tools.env, "ruff").await.expect("second");
    let copies = kept_copies(tools.tooling());
    assert_eq!(copies.len(), 2, "both copies are kept: {copies:?}");
    assert_ne!(copies[0], copies[1]);
    let newest = tools.tooling().join(second.kept_at.as_deref().unwrap());
    assert!(snapshot(&newest).keys().any(|p| p.ends_with("second.so")));
    let first = copies
        .iter()
        .map(|c| tools.tooling().join(CHANGED_DIR).join(c))
        .find(|p| *p != newest)
        .unwrap();
    assert!(snapshot(&first)
        .keys()
        .any(|p| p.ends_with("ruff-plugin.so")));
}

#[tokio::test]
async fn a_changed_eslint_workspace_is_moved_aside_and_provisioned_again() {
    let tools = FakeTools::new();
    let node = tools.env.ensure_node().await.expect("node");
    let npm = tools.env.npm_command(&node);
    crate::tool_provisioning::ensure_eslint_with(tools.tooling(), &npm)
        .await
        .expect("eslint provisions");
    let workspace = crate::tool_provisioning::eslint_workspace_dir(tools.tooling())
        .canonicalize()
        .unwrap();
    std::fs::write(
        workspace.join("node_modules/eslint/bin/eslint.js"),
        "// changed\n",
    )
    .unwrap();
    let before = snapshot(&workspace);

    let done = reinstall_tool(&tools.env, "eslint")
        .await
        .expect("reinstalled");
    let kept = tools.tooling().join(done.kept_at.as_deref().unwrap());
    assert!(done
        .kept_at
        .as_deref()
        .unwrap()
        .starts_with("changed/eslint-"));
    assert_eq!(snapshot(&kept), before);
    crate::tool_provisioning::ensure_eslint_with(tools.tooling(), &npm)
        .await
        .expect("the fresh workspace is used");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_changed_semgrep_install_is_moved_aside_and_provisioned_again() {
    let _on = camerata_test_env::EnvGuard::remove(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR);
    let tools = FakeTools::new();
    super::ensure_semgrep(&tools.env).await.expect("provisions");
    let semgrep_dir = fetch::pinned_root(tools.tooling())
        .join(format!("semgrep-{}", super::pins::SEMGREP_VERSION));
    std::fs::write(semgrep_dir.join(".DS_Store"), b"finder\n").unwrap();
    super::ensure_semgrep(&tools.env)
        .await
        .expect_err("refused");

    let done = reinstall_tool(&tools.env, "semgrep")
        .await
        .expect("reinstalled");
    assert!(done
        .kept_at
        .as_deref()
        .unwrap()
        .starts_with("changed/semgrep-"));
    assert!(tools
        .tooling()
        .join(done.kept_at.as_deref().unwrap())
        .join(".DS_Store")
        .exists());
    super::ensure_semgrep(&tools.env)
        .await
        .expect("the fresh install is used");
}

#[tokio::test]
async fn a_tool_that_is_not_pinned_is_refused_by_name() {
    let tools = FakeTools::new();
    let err = reinstall_tool(&tools.env, "acme-lint")
        .await
        .expect_err("unknown");
    assert_eq!(
        err.to_string(),
        "there is no pinned tool named acme-lint; the tools are ruff, node, eslint, python, \
         semgrep, osv-scanner, typst"
    );
    assert!(kept_copies(tools.tooling()).is_empty());
}

#[test]
fn every_tool_a_refusal_can_name_is_one_a_reinstall_accepts() {
    for tool in super::reinstall::REINSTALLABLE_TOOLS {
        let component = super::reinstall::component_named(tool).expect(tool);
        assert_eq!(component.name(), tool);
    }
}

#[tokio::test]
async fn a_reinstall_of_a_tool_that_is_not_installed_installs_it_with_no_kept_copy() {
    let tools = FakeTools::new();
    let done = reinstall_tool(&tools.env, "ruff")
        .await
        .expect("reinstalled");
    assert_eq!(done.kept_at, None, "there was no install to move aside");
    assert_eq!(done.sentence(), "ruff was installed again.");
    assert!(kept_copies(tools.tooling()).is_empty());
    tools
        .env
        .ensure_ruff()
        .await
        .expect("the fresh install is used");
}

#[tokio::test]
async fn a_reinstall_whose_fresh_fetch_fails_after_the_move_names_the_kept_copy() {
    let tools = FakeTools::new();
    let dir = changed_ruff(&tools).await;
    let before = snapshot(&dir);
    tools.source.fail_everything("the network is down");

    let err = reinstall_tool(&tools.env, "ruff")
        .await
        .expect_err("the fresh fetch fails");
    let copies = kept_copies(tools.tooling());
    assert_eq!(copies.len(), 1, "{copies:?}");
    let kept_at = format!("{CHANGED_DIR}/{}", copies[0]);
    assert!(
        matches!(
            &err,
            ReinstallError::InstallFailed {
                tool: "ruff",
                kept_at: kept,
                source: ProvisionError::DownloadFailed { .. },
            } if kept == &kept_at
        ),
        "{err:?}"
    );
    assert_eq!(
        err.sentence(),
        format!(
            "ruff could not be installed again: downloading ruff failed: the network is down. \
             The changed copy is kept at {kept_at}."
        )
    );
    assert_eq!(
        snapshot(&tools.tooling().join(&kept_at)),
        before,
        "the changed copy stays whole where the sentence says"
    );
}
