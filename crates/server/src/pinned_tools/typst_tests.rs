//! Typst, the PDF report's renderer, is provisioned like every other tool (#587): a pin with a
//! checksum per platform from its official release, an install in the tooling folder, a start by
//! absolute path with Camerata's child `PATH`, and a place in every inspection's tool set.

use std::sync::Arc;

use super::fixtures::FakeTools;
use super::pins::{self, Artifact};
use super::*;
use crate::tool_provisioning::ProvisionError;

/// The script CI installs its system Typst with, which pins the same Linux x86_64 file.
const CI_INSTALL_TYPST: &str = include_str!("../../../../scripts/ci-install-typst.sh");

#[test]
fn typst_is_pinned_from_its_official_release_for_every_platform() {
    let p = pins::pins(Artifact::Typst);
    assert_eq!(p.name, "typst");
    assert_eq!(p.version, pins::TYPST_VERSION);
    assert_eq!(
        p.official_source,
        "https://github.com/typst/typst/releases/download/"
    );
    assert_eq!(p.kind, pins::ArchiveKind::TarXz);
    for platform in Platform::ALL {
        let pin = p
            .for_platform(platform)
            .unwrap_or_else(|| panic!("typst has no pin for {}", platform.label()));
        assert!(
            pin.url
                .starts_with(&format!("{}v{}/", p.official_source, p.version)),
            "{}",
            pin.url
        );
        assert!(pin.url.ends_with(".tar.xz"), "{}", pin.url);
        assert_eq!(pin.files.len(), 1, "{}", pin.url);
        assert!(pin.files[0].ends_with("/typst"), "{:?}", pin.files);
    }
}

/// Two independent downloads of the Linux x86_64 file agree: the pin here and the one CI has
/// carried since it adopted this release.
#[test]
fn the_linux_x86_64_typst_checksum_is_the_one_ci_already_pins() {
    let pin = pins::pins(Artifact::Typst)
        .for_platform(Platform::LinuxX64)
        .unwrap();
    assert!(
        CI_INSTALL_TYPST.contains(&format!("TYPST_VERSION=\"{}\"", pins::TYPST_VERSION)),
        "CI installs the pinned version"
    );
    assert!(
        CI_INSTALL_TYPST.contains(&format!("TYPST_SHA256=\"{}\"", pin.sha256)),
        "CI pins the same checksum for {}",
        pin.url
    );
}

#[tokio::test]
async fn typst_is_downloaded_verified_unpacked_from_xz_and_runs_from_the_tooling_folder() {
    let tools = FakeTools::new();
    assert!(!tools.env.is_installed(Artifact::Typst));
    let typst = ensure_typst(&tools.env).await.expect("provisions");
    assert_eq!(typst, tools.entry(Artifact::Typst));
    assert!(typst.starts_with(tools.tooling()), "{}", typst.display());
    let out = std::process::Command::new(&typst)
        .arg("--version")
        .output()
        .expect("the installed typst starts");
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains(pins::TYPST_VERSION));
    ensure_typst(&tools.env).await.expect("still there");
    assert_eq!(
        tools.source.fetched().len(),
        1,
        "{:?}",
        tools.source.fetched()
    );
}

#[tokio::test]
async fn a_typst_download_that_does_not_match_its_checksum_is_refused() {
    let tools = FakeTools::new();
    tools.tamper(Artifact::Typst);
    let err = ensure_typst(&tools.env).await.expect_err("refused");
    assert!(
        matches!(err, ProvisionError::ChecksumMismatch { tool: "typst", .. }),
        "{err:?}"
    );
    assert!(!tools.env.is_installed(Artifact::Typst));
}

/// The export's Typst is the provisioned one, by absolute path, started with the child `PATH`:
/// never a `typst` from the user's `PATH`, even when one is there.
#[tokio::test]
async fn the_report_is_compiled_by_the_provisioned_typst_with_the_child_path() {
    let tools = FakeTools::new();
    let command = typst_for_report_in(&tools.env)
        .await
        .expect("the export's typst");
    assert_eq!(
        command.program,
        tools.entry(Artifact::Typst).into_os_string(),
        "the provisioned typst, by absolute path"
    );
    assert_eq!(command.path_env, Some(tools.env.child_path()));
    assert!(
        tools.env.is_installed(Artifact::Typst),
        "provisioned on first use"
    );
}

/// An in-process PDF test whose tooling folder has no Typst runs the one Camerata installed on this
/// machine, and looks for a `typst` on `PATH` only when there is none (#1068: the tooling folder
/// follows a test's own data folder, so the machine's is no longer the one it reads).
#[tokio::test]
async fn a_pdf_test_with_a_data_folder_of_its_own_runs_the_machines_installed_typst() {
    let own = tempfile::tempdir().unwrap();
    let env = ToolEnv::new(own.path(), Platform::current(), Arc::new(OfflineSource));
    let machine = tempfile::tempdir().unwrap();
    let machines = || typst::test_machine_typst(&env, Some(machine.path().into()));
    let on_path = machines().await.expect("a typst").expect("it is found");
    assert_eq!(on_path.program, "typst", "nothing is installed yet");
    super::fixtures::seed_fakes_under_the_real_pins(machine.path()).await;
    let installed = machines().await.expect("a typst").expect("it is found");
    assert!(
        std::path::Path::new(&installed.program).starts_with(machine.path()),
        "{installed:?}"
    );
    assert!(installed.path_env.is_some(), "started like the product's");
}

/// Offline with no Typst installed, the export is refused with the reason: it does not fall back
/// to a `typst` on `PATH`.
#[tokio::test]
async fn offline_with_no_typst_the_export_names_the_reason_and_never_falls_back_to_path() {
    let dir = tempfile::tempdir().unwrap();
    let env = ToolEnv::new(
        dir.path().join("tooling"),
        Some(Platform::current().unwrap_or(Platform::LinuxX64)),
        Arc::new(OfflineSource),
    );
    let err = typst_for_report_in(&env)
        .await
        .expect_err("refused offline");
    assert!(err.contains("Typst 0.15.0"), "{err}");
    assert!(err.contains(OFFLINE_ENV), "{err}");
}

#[test]
fn every_inspection_lists_typst_for_the_pdf_report_and_claude_as_the_machines_own() {
    let repo = tempfile::tempdir().unwrap();
    let sources = vec![("acme-app".to_string(), repo.path().to_path_buf())];
    let scope = crate::onboard::scope::ScanScope::none();
    let required = required_tool_set(&sources, &[], None, &scope, false);
    assert!(
        required.report_pdf,
        "every inspection writes the PDF report"
    );
    let tools = FakeTools::new();
    let report = tool_set_report(&tools.env, &required);
    let typst = report
        .entries
        .iter()
        .find(|e| e.component == Component::Typst)
        .unwrap_or_else(|| panic!("typst is in the list: {}", report.render()));
    assert_eq!(typst.state, ComponentState::WillInstall);
    assert_eq!(typst.needed_for, vec!["the PDF report"]);
    let claude = report
        .entries
        .iter()
        .find(|e| e.component == Component::ClaudeCli)
        .unwrap_or_else(|| panic!("claude is in the list: {}", report.render()));
    assert!(
        matches!(&claude.state, ComponentState::NotProvisioned(why) if why.contains("own claude")),
        "{:?}",
        claude.state
    );
    let text = report.render();
    assert!(
        text.contains("typst 0.15.0 (for the PDF report): will be installed"),
        "{text}"
    );
    assert!(text.contains("claude the machine's install"), "{text}");
}

#[tokio::test]
async fn provisioning_the_tool_set_installs_typst_before_the_run() {
    let tools = FakeTools::new();
    let required = RequiredTools {
        report_pdf: true,
        ..RequiredTools::default()
    };
    let report = provision_tool_set(&tools.env, &required, true)
        .await
        .expect("provisioned");
    assert!(
        tools.env.is_installed(Artifact::Typst),
        "{}",
        report.render()
    );
}

/// The product never falls back to a `typst` on `PATH` (#587, review round 2): the one fallback,
/// for in-process tests on a machine with no pinned Typst, is compiled only into test builds.
#[test]
fn the_test_machines_typst_is_compiled_only_into_test_builds() {
    let src = include_str!("typst.rs");
    let fallback = src
        .find("program: \"typst\".into()")
        .expect("the test fallback names the bare program once");
    assert_eq!(src.matches("\"typst\".into()").count(), 1, "one fallback");
    let gate = src[..fallback].rfind("#[cfg(any(test, feature = \"test-support\"))]");
    assert!(gate.is_some(), "the fallback is behind the test-build gate");
    let between = &src[gate.unwrap_or(0)..fallback];
    assert_eq!(
        between.matches("fn ").count(),
        1,
        "the gate covers the function that falls back, and only it: {between}"
    );
}
