//! `camerata tools`: the pinned scan tools Camerata installs in its tooling folder.
//!
//! `camerata tools reinstall <tool>` (#1115) is the command-line twin of the app's "Reinstall
//! <tool>" button: the way out of a changed-install refusal (#709). It moves the tool's install
//! folder aside to `changed/<tool>-<UTC time>` under the tooling folder, never deleting it, and
//! installs the pinned version fresh. Offline it refuses and touches nothing. It prints the same
//! sentence the app shows.

use camerata_server::pinned_tools::reinstall::reinstall_tool;
use camerata_server::pinned_tools::ToolEnv;

/// Reinstall `tool` in `env`'s tooling folder. `Ok` is the sentence to print; `Err` is the
/// refusal sentence (exit 1).
pub async fn run_reinstall(env: &ToolEnv, tool: &str) -> Result<String, String> {
    match reinstall_tool(env, tool).await {
        Ok(done) => Ok(done.sentence()),
        Err(e) => Err(e.sentence()),
    }
}
