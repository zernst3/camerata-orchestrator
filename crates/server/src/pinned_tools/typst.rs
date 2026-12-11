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
    /// The program: the provisioned binary's absolute path. Only a test build may hold the bare
    /// name (see [`test_machine_typst`]).
    pub program: OsString,
    /// The `PATH` the program is started with ([`ToolEnv::child_path`]), never the user's.
    /// `None` only in a test build's fallback.
    pub path_env: Option<OsString>,
}

/// The pinned Typst in `env`, installed first when it is not there yet.
pub async fn ensure_typst(env: &ToolEnv) -> Result<PathBuf, ProvisionError> {
    env.ensure(Artifact::Typst).await
}

/// The Typst the report export runs: the pinned one in the product tooling folder, provisioned
/// on first use. A product build has no other branch.
pub async fn typst_for_report() -> Result<TypstCommand, String> {
    let env = ToolEnv::product()?;
    #[cfg(any(test, feature = "test-support"))]
    if let Some(command) = test_machine_typst(&env) {
        return Ok(command);
    }
    typst_for_report_in(&env).await
}

/// The pinned Typst in `env`, by absolute path with the child `PATH`, provisioned on first use.
pub async fn typst_for_report_in(env: &ToolEnv) -> Result<TypstCommand, String> {
    let program = ensure_typst(env).await.map_err(|e| match e {
        // The sentence alone: it names typst and the file (#709).
        ProvisionError::InstallChanged { sentence, .. } => sentence,
        e => format!(
            "the PDF report needs Typst {TYPST_VERSION}, which could not be provisioned: {e}"
        ),
    })?;
    Ok(TypstCommand {
        program: program.into_os_string(),
        path_env: Some(env.child_path()),
    })
}

/// TEST BUILDS ONLY (`cfg(test)` or the `test-support` feature, which only dev-dependencies
/// enable): inside a cargo test binary with no pinned Typst installed, the in-process PDF tests
/// run the test machine's own `typst`. A test binary may not download
/// (`crates/cli/tests/no_test_downloads.rs`), and those tests gate on the machine's Typst as they
/// did before #587. A product build does not contain this function, and even a test build's
/// spawned `camerata` binary is not a test binary, so it provisions like the product.
#[cfg(any(test, feature = "test-support"))]
fn test_machine_typst(env: &ToolEnv) -> Option<TypstCommand> {
    (super::fetch::in_a_test_process() && !env.is_installed(Artifact::Typst)).then(|| {
        TypstCommand {
            program: "typst".into(),
            path_env: None,
        }
    })
}
