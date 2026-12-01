//! An install is used only while its files still hash to what was installed (#587, review round
//! 2): a corrupted install is reinstalled, never run. A truncated download or archive is refused
//! with a plain message and leaves nothing installed. A second run waiting on another's install
//! says so.

use std::sync::Arc;

use super::fetch;
use super::fixtures::{tar_gz, tar_xz, FakeTools};
use super::pins::{self, Artifact};
use super::*;
use crate::tool_provisioning::ProvisionError;

#[tokio::test]
async fn a_corrupted_install_is_reinstalled_never_run() {
    let tools = FakeTools::new();
    let ruff = tools.env.ensure_ruff().await.expect("provisions");
    let original = std::fs::read(&ruff).unwrap();
    // The same size, so only the content says it changed.
    let mut corrupted = original.clone();
    let last = corrupted.len() - 2;
    corrupted[last] = b'#';
    std::fs::write(&ruff, &corrupted).unwrap();

    assert!(
        !tools.env.is_installed(Artifact::Ruff),
        "a file that no longer hashes to what was installed is not an install"
    );
    let again = tools.env.ensure_ruff().await.expect("reinstalled");
    assert_eq!(again, ruff);
    assert_eq!(
        std::fs::read(&again).unwrap(),
        original,
        "the pinned file is back"
    );
    assert_eq!(
        tools.source.fetched().len(),
        2,
        "{:?}",
        tools.source.fetched()
    );
}

#[tokio::test]
async fn offline_a_corrupted_install_is_refused_never_run() {
    let tools = FakeTools::new();
    let ruff = tools.env.ensure_ruff().await.expect("provisions");
    std::fs::write(&ruff, "#!/bin/sh\necho corrupted\n").unwrap();
    let offline = ToolEnv::new(
        tools.tooling().to_path_buf(),
        Some(tools.platform),
        Arc::new(OfflineSource),
    )
    .with_pins({
        let env = tools.env.clone();
        move |a| env.pins(a)
    });
    let err = offline.ensure_ruff().await.expect_err("never handed out");
    assert!(
        matches!(err, ProvisionError::Offline { tool: "ruff", .. }),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_missing_hash_record_is_not_an_install() {
    let tools = FakeTools::new();
    tools.env.ensure_ruff().await.expect("provisions");
    let dir = fetch::install_dir(tools.tooling(), tools.env.pins(Artifact::Ruff));
    std::fs::remove_file(dir.join(fetch::INSTALLED_HASHES)).unwrap();
    assert!(!tools.env.is_installed(Artifact::Ruff));
}

#[tokio::test]
async fn a_truncated_download_is_refused_in_plain_words_and_nothing_is_installed() {
    let tools = FakeTools::new();
    tools.truncate(Artifact::Typst);
    let err = tools
        .env
        .ensure(Artifact::Typst)
        .await
        .expect_err("refused");
    let text = err.to_string();
    assert!(
        matches!(err, ProvisionError::ChecksumMismatch { tool: "typst", .. }),
        "{err:?}"
    );
    assert!(text.contains("typst"), "{text}");
    assert!(!tools.env.is_installed(Artifact::Typst));
    assert!(!fetch::install_dir(tools.tooling(), tools.env.pins(Artifact::Typst)).exists());
}

#[tokio::test]
async fn a_truncated_archive_that_matches_its_pin_is_refused_and_nothing_is_installed() {
    let platform = Platform::current().unwrap_or(Platform::LinuxX64);
    for (artifact, whole) in [
        (
            Artifact::Typst,
            tar_xz(&[(
                pins::pins(Artifact::Typst)
                    .for_platform(platform)
                    .unwrap()
                    .files[0],
                b"#!/bin/sh\necho typst\n",
            )]),
        ),
        (
            Artifact::Ruff,
            tar_gz(&[(
                pins::pins(Artifact::Ruff)
                    .for_platform(platform)
                    .unwrap()
                    .files[0],
                b"#!/bin/sh\necho ruff\n",
            )]),
        ),
    ] {
        let cut = whole[..whole.len() / 2].to_vec();
        let tools = FakeTools::with_archives(platform, &[(artifact, cut)]);
        let err = tools.env.ensure(artifact).await.expect_err("refused");
        let text = err.to_string();
        assert!(
            matches!(err, ProvisionError::InstallFailed { .. }),
            "{artifact:?}: {err:?}"
        );
        assert!(text.contains("could not unpack"), "{text}");
        assert!(!tools.env.is_installed(artifact));
        let root = fetch::pinned_root(tools.tooling());
        let left: Vec<_> = std::fs::read_dir(&root)
            .map(|d| d.filter_map(Result::ok).map(|e| e.file_name()).collect())
            .unwrap_or_default();
        assert!(
            left.iter().all(|n| n.to_string_lossy().starts_with(".")
                && !n.to_string_lossy().contains("staging")),
            "nothing installed and no staging folder left: {left:?}"
        );
    }
}

#[tokio::test]
async fn a_run_waiting_on_another_runs_install_says_so_once() {
    let dir = tempfile::tempdir().unwrap();
    let held = crate::tool_provisioning::acquire_provision_lock(
        dir.path(),
        "ruff",
        std::time::Duration::from_secs(1),
    )
    .await
    .unwrap();
    let said = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let sink = {
        let said = said.clone();
        move |line: &str| said.lock().unwrap().push(line.to_string())
    };
    let release = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        drop(held);
    });
    let _second = crate::tool_provisioning::acquire_provision_lock_with_notice(
        dir.path(),
        "ruff",
        std::time::Duration::from_secs(10),
        &sink,
    )
    .await
    .expect("gets the lock once the first run lets go");
    release.await.unwrap();
    let said = said.lock().unwrap().clone();
    assert_eq!(
        said,
        vec!["Waiting for another Camerata run to finish installing ruff.".to_string()]
    );
}

#[tokio::test]
async fn an_uncontended_lock_says_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let said = std::sync::Mutex::new(Vec::<String>::new());
    let sink = |line: &str| said.lock().unwrap().push(line.to_string());
    let _lock = crate::tool_provisioning::acquire_provision_lock_with_notice(
        dir.path(),
        "ruff",
        std::time::Duration::from_secs(1),
        &sink,
    )
    .await
    .unwrap();
    assert!(said.lock().unwrap().is_empty());
}

/// The one download source a test binary may use exists only in test builds (#587, review
/// round 2): a product build cannot construct it.
#[test]
fn the_first_run_harness_source_is_compiled_only_into_test_builds() {
    let src = include_str!("fetch.rs");
    let at = src
        .find("pub fn for_the_first_run_harness(")
        .expect("the harness constructor");
    let before: Vec<&str> = src[..at].trim_end().lines().rev().take(1).collect();
    assert_eq!(
        before,
        vec!["    #[cfg(any(test, feature = \"test-support\"))]"],
        "the line right above the constructor gates it to test builds"
    );
}
