//! The pinned Typst that renders the PDF report (#587).
//!
//! Every PDF Camerata writes (the CLI export, the app's PDF route and the package) is compiled by
//! the Typst pinned in [`super::pins`], installed into the tooling folder on first use and
//! started by its absolute path. A `typst` on the user's `PATH` is never run, and nothing is
//! installed onto it.

use std::ffi::OsString;
use std::path::PathBuf;

use super::pins::{Artifact, TYPST_VERSION};
use super::ToolEnv;
use crate::tool_provisioning::ProvisionError;

/// How the report export starts Typst.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypstCommand {
    /// The program: the provisioned binary's absolute path, except in the test-process case
    /// described on [`typst_for_report_in`].
    pub program: OsString,
    /// The `PATH` the program is started with ([`ToolEnv::child_path`]), never the user's.
    /// `None` only in the test-process case.
    pub path_env: Option<OsString>,
}

/// The pinned Typst in `env`, installed first when it is not there yet.
pub async fn ensure_typst(env: &ToolEnv) -> Result<PathBuf, ProvisionError> {
    env.ensure(Artifact::Typst).await
}

/// The Typst the product's report export runs: the pinned one in the product tooling folder,
/// provisioned on first use.
pub async fn typst_for_report() -> Result<TypstCommand, String> {
    let env = ToolEnv::product()?;
    typst_for_report_in(&env, super::fetch::in_a_test_process()).await
}

/// [`typst_for_report`] over `env`.
///
/// `test_process` is true only inside a cargo test binary. A test binary may not download
/// anything (`crates/cli/tests/no_test_downloads.rs`), and the template tests that compile PDFs in
/// process predate #587 and gate on the `typst` their own machine has, so a test process with no
/// pinned Typst installed runs that one. The product is never a test binary: the `camerata`
/// binary a test starts takes the other branch, and so does every user's machine.
pub async fn typst_for_report_in(
    env: &ToolEnv,
    test_process: bool,
) -> Result<TypstCommand, String> {
    if test_process && !env.is_installed(Artifact::Typst) {
        return Ok(TypstCommand {
            program: "typst".into(),
            path_env: None,
        });
    }
    let program = ensure_typst(env).await.map_err(|e| {
        format!("the PDF report needs Typst {TYPST_VERSION}, which could not be provisioned: {e}")
    })?;
    Ok(TypstCommand {
        program: program.into_os_string(),
        path_env: Some(env.child_path()),
    })
}
