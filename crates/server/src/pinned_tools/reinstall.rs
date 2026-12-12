//! Reinstall one pinned tool (#1115): the one way out of a changed-install refusal (#709).
//!
//! A tool whose install folder changed after Camerata installed it is refused, never reinstalled
//! over. The operator clears the refusal with the app's "Reinstall <tool>" button or with
//! `camerata tools reinstall <tool>`, and nothing else reinstalls it. A reinstall:
//!
//! 1. refuses when Camerata is offline, with the offline install sentence, and touches nothing;
//! 2. moves the tool's install folder aside, never deleting it, to `changed/<tool>-<UTC time>`
//!    under the tooling folder, so whatever changed stays on disk for the operator to look at;
//! 3. installs the pinned version fresh, with the same checks as a first install, which writes a
//!    new whole-tree record.
//!
//! The result is one sentence: "<tool> was installed again. The changed copy is kept at <path
//! under the tooling folder>; you may delete it."

use std::path::{Path, PathBuf};

use super::pins::Artifact;
use super::tool_set::Component;
use super::ToolEnv;
use crate::tool_provisioning::{self, ProvisionError};

/// The folder under the tooling folder that changed installs are moved into.
pub const CHANGED_DIR: &str = "changed";

/// The tools a reinstall accepts, by the name the refusal sentence gives them, in the order a
/// list of them is shown.
pub const REINSTALLABLE_TOOLS: [&str; 7] = [
    "ruff",
    "node",
    "eslint",
    "python",
    "semgrep",
    "osv-scanner",
    "typst",
];

/// A finished reinstall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reinstalled {
    /// The tool, as the refusal sentence names it.
    pub tool: &'static str,
    /// Where the changed copy was moved, under the tooling folder (`changed/ruff-...`). `None`
    /// when there was no install to move (the tool was not installed).
    pub kept_at: Option<String>,
}

impl Reinstalled {
    /// The one sentence the app and the command line show.
    pub fn sentence(&self) -> String {
        match &self.kept_at {
            Some(kept) => format!(
                "{} was installed again. The changed copy is kept at {kept}; you may delete it.",
                self.tool
            ),
            None => format!("{} was installed again.", self.tool),
        }
    }
}

/// Why a reinstall did not finish.
#[derive(Debug, thiserror::Error)]
pub enum ReinstallError {
    /// No pinned tool has that name.
    #[error("there is no pinned tool named {name}; the tools are {}", REINSTALLABLE_TOOLS.join(", "))]
    UnknownTool { name: String },
    /// Nothing was moved: Camerata is offline, the machine is not supported, the lock could not
    /// be taken or the folder could not be moved.
    #[error("{0}")]
    NotStarted(ProvisionError),
    /// The changed copy was moved aside, then the fresh install failed. The copy stays where it
    /// was moved; the next inspection, or another reinstall, installs the tool.
    #[error(
        "{tool} could not be installed again: {source}. The changed copy is kept at {kept_at}."
    )]
    InstallFailed {
        tool: &'static str,
        kept_at: String,
        source: ProvisionError,
    },
}

impl ReinstallError {
    /// The refusal as one sentence, ending with a period, as the app and the command line show it.
    pub fn sentence(&self) -> String {
        let text = self.to_string();
        if text.ends_with('.') {
            text
        } else {
            format!("{text}.")
        }
    }
}

/// Reinstall `tool` (a name from [`REINSTALLABLE_TOOLS`]) in `env`'s tooling folder.
///
/// Refuses before touching anything when the name is not a pinned tool, when Camerata is offline
/// (a reinstall always downloads), when the machine has no build of the tool, or when a test
/// process points at the real tooling folder. Otherwise the install folder, if there is one, is
/// moved to `changed/<tool>-<UTC time>` under the tool's install lock, and the pinned version is
/// provisioned as on a first install.
pub async fn reinstall_tool(env: &ToolEnv, tool: &str) -> Result<Reinstalled, ReinstallError> {
    let component = component_named(tool).ok_or_else(|| ReinstallError::UnknownTool {
        name: tool.to_string(),
    })?;
    let name = component.name();
    preflight(env, component).map_err(ReinstallError::NotStarted)?;

    let kept_at = move_aside(env, component)
        .await
        .map_err(ReinstallError::NotStarted)?;
    if let Err(source) = super::tool_set::provision_component(env, component).await {
        return Err(match kept_at {
            Some(kept_at) => ReinstallError::InstallFailed {
                tool: name,
                kept_at,
                source,
            },
            None => ReinstallError::NotStarted(source),
        });
    }
    Ok(Reinstalled {
        tool: name,
        kept_at,
    })
}

/// The component a reinstall of `tool` provisions.
fn component_named(tool: &str) -> Option<Component> {
    [
        Component::Ruff,
        Component::Node,
        Component::EslintPackages,
        Component::Python,
        Component::SemgrepPackages,
        Component::OsvScanner,
        Component::Typst,
    ]
    .into_iter()
    .find(|c| c.name() == tool)
}

/// The pinned artifact behind a component installed from a release download, if it is one.
fn artifact_of(component: Component) -> Option<Artifact> {
    match component {
        Component::Ruff => Some(Artifact::Ruff),
        Component::Node => Some(Artifact::Node),
        Component::Python => Some(Artifact::Python),
        Component::OsvScanner => Some(Artifact::OsvScanner),
        Component::Typst => Some(Artifact::Typst),
        _ => None,
    }
}

/// Every refusal that leaves the tooling folder exactly as it is.
fn preflight(env: &ToolEnv, component: Component) -> Result<(), ProvisionError> {
    let name = component.name();
    if env.source.offline() {
        return Err(super::fetch::offline(name, &env.tooling));
    }
    let platform = env.require_platform(name)?;
    if let Some(artifact) = artifact_of(component) {
        env.pins(artifact)
            .for_platform(platform)
            .ok_or(ProvisionError::NoArtifactForPlatform {
                tool: name,
                platform: platform.label(),
            })?;
    }
    tool_provisioning::refuse_real_tooling_in_test_process(&env.tooling, name)
}

/// The folder a component's install lives in, when it is there. For eslint it is the generation
/// the workspace link points to, so the link itself is replaced by the fresh install.
async fn install_folder(env: &ToolEnv, component: Component) -> Option<PathBuf> {
    let folder = match component {
        Component::EslintPackages => {
            let link = tool_provisioning::eslint_workspace_dir(&env.tooling);
            tool_provisioning::resolve_eslint_workspace(&link)
                .await
                .ok()?
        }
        Component::SemgrepPackages => super::semgrep::semgrep_dir(&env.tooling),
        c => super::fetch::install_dir(&env.tooling, env.pins(artifact_of(c)?)),
    };
    tokio::fs::symlink_metadata(&folder).await.ok()?;
    Some(folder)
}

/// Move the component's install folder to `changed/<tool>-<UTC time>`, under its install lock,
/// and return that path relative to the tooling folder. `None` when there is no install folder.
async fn move_aside(env: &ToolEnv, component: Component) -> Result<Option<String>, ProvisionError> {
    let name = component.name();
    // Released before the fresh install, which takes the same lock.
    let _lock = tool_provisioning::acquire_provision_lock(
        &env.tooling,
        name,
        tool_provisioning::PROVISION_LOCK_TIMEOUT,
    )
    .await?;
    let Some(folder) = install_folder(env, component).await else {
        return Ok(None);
    };
    let changed = env.tooling.join(CHANGED_DIR);
    tokio::fs::create_dir_all(&changed).await?;
    let kept = free_name(&changed, name, &chrono::Utc::now()).await;
    tokio::fs::rename(&folder, changed.join(&kept)).await?;
    Ok(Some(format!("{CHANGED_DIR}/{kept}")))
}

/// `<tool>-<UTC time>`, with `-2`, `-3`, ... added when an earlier reinstall in the same second
/// already used the name, so a second reinstall keeps both changed copies.
async fn free_name(changed: &Path, tool: &str, now: &chrono::DateTime<chrono::Utc>) -> String {
    let base = format!("{tool}-{}", now.format("%Y%m%dT%H%M%SZ"));
    let mut candidate = base.clone();
    let mut n = 1;
    while tokio::fs::symlink_metadata(changed.join(&candidate))
        .await
        .is_ok()
    {
        n += 1;
        candidate = format!("{base}-{n}");
    }
    candidate
}
