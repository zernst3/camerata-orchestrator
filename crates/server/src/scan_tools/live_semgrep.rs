//! The real Semgrep for the tests that run it.

use std::path::{Path, PathBuf};

use crate::pinned_tools::{pins::SEMGREP_VERSION, semgrep_bin, semgrep_is_installed, ToolEnv};

/// The real Semgrep of the pinned version: the one on `PATH`, else the one Camerata installed on
/// this machine. Nothing is installed here. `None` where there is neither, which
/// [`camerata_test_env::semgrep_gate`] says aloud, and fails under CI.
pub(crate) fn program(test: &str) -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH")
        .iter()
        .flat_map(std::env::split_paths)
        .map(|folder| folder.join("semgrep"))
        .find(|p| p.is_file());
    let mut looked = match &on_path {
        None => "none on PATH".to_string(),
        Some(p) => format!("the one on PATH is {}", version(p)),
    };
    let installed = ToolEnv::product()
        .ok()
        .filter(semgrep_is_installed)
        .map(|env| semgrep_bin(&env.tooling));
    looked.push_str(match installed {
        None => ", none installed by Camerata",
        Some(_) => "",
    });
    let real = on_path
        .into_iter()
        .chain(installed)
        .find(|p| version(p) == SEMGREP_VERSION);
    let ci = std::env::var_os("CI").is_some();
    camerata_test_env::semgrep_gate(real.is_some(), ci, test, &looked);
    real
}

fn version(program: &Path) -> String {
    let mut command = std::process::Command::new(program);
    command.arg("--version");
    camerata_core::apply_semgrep_env(&mut command);
    match command.output() {
        Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        Err(e) => e.to_string(),
    }
}
