//! The tool set an inspection needs, its state on this machine, and provisioning it.
//!
//! One computation serves every caller: `camerata inspect` (the real run and `--plan-only`) calls
//! [`required_tool_set`] and the app's scan paths call [`required_tool_set_for_run`] (the same set
//! with the deterministic pass on; Typst alone with only the AI review on), then
//! [`tool_set_report`] or [`provision_tool_set`], so what the operator is shown before the start
//! is what the run provisions and then runs.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::path::PathBuf;

use super::pins::{self, Artifact, SEMGREP_VERSION};
use super::{semgrep, ToolEnv};
use crate::scan_tools::ScanTool;
use crate::tool_provisioning::{self, ProvisionError};

/// What an inspection runs: the preview scan tools its selected rules route to on the stacks it
/// detected, whether the dependency audit runs, and whether it writes the PDF report (every
/// inspection of at least one repository does).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequiredTools {
    pub scan_tools: BTreeSet<ScanTool>,
    pub dep_audit: bool,
    /// The PDF report: Typst renders it.
    pub report_pdf: bool,
}

impl RequiredTools {
    /// This tool set without what the test-isolation variables switch off.
    ///
    /// `CAMERATA_DISABLE_DEP_AUDIT` and `CAMERATA_DISABLE_SEMGREP` already stop their passes at
    /// scan time; the tool set honours them too, so a run that will not use osv-scanner or semgrep
    /// never provisions them (and a test that sets them never reaches a download for them).
    pub fn without_disabled(mut self) -> Self {
        let set = |var: &str| std::env::var(var).is_ok_and(|v| !v.is_empty());
        if set(crate::dep_audit::DISABLE_ENV_VAR) {
            self.dep_audit = false;
        }
        if set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR) {
            self.scan_tools.remove(&ScanTool::Semgrep);
        }
        self
    }
}

/// One thing Camerata installs (or, for clippy, one thing it does not).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Component {
    Ruff,
    Node,
    EslintPackages,
    Python,
    SemgrepPackages,
    OsvScanner,
    /// Typst, which renders the PDF report.
    Typst,
    /// `cargo clippy`: built with the repository's own Rust toolchain from this machine.
    /// Camerata does not provision a Rust toolchain (an open question on #587).
    RustToolchain,
    /// The `claude` command an AI review through Claude Code starts: the machine's own install
    /// and sign-in. Camerata does not provision it; a run with an API key does not start it.
    ClaudeCli,
}

impl Component {
    pub fn name(self) -> &'static str {
        match self {
            Component::Ruff => "ruff",
            Component::Node => "node",
            Component::EslintPackages => "eslint",
            Component::Python => "python",
            Component::SemgrepPackages => "semgrep",
            Component::OsvScanner => "osv-scanner",
            Component::Typst => "typst",
            Component::RustToolchain => "cargo clippy",
            Component::ClaudeCli => "claude",
        }
    }

    pub fn version(self) -> &'static str {
        match self {
            Component::Ruff => pins::RUFF_VERSION,
            Component::Node => pins::NODE_VERSION,
            Component::EslintPackages => tool_provisioning::ESLINT_VERSION,
            Component::Python => pins::PYTHON_VERSION,
            Component::SemgrepPackages => SEMGREP_VERSION,
            Component::OsvScanner => pins::OSV_SCANNER_VERSION,
            Component::Typst => pins::TYPST_VERSION,
            Component::RustToolchain => "the machine's toolchain",
            Component::ClaudeCli => "the machine's install",
        }
    }
}

/// The components a tool needs, runtime first.
fn components_for(tool: ScanTool) -> &'static [Component] {
    match tool {
        ScanTool::Ruff => &[Component::Ruff],
        ScanTool::Eslint => &[Component::Node, Component::EslintPackages],
        ScanTool::Semgrep => &[Component::Python, Component::SemgrepPackages],
        ScanTool::Clippy => &[Component::RustToolchain],
    }
}

/// A component's state on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComponentState {
    /// Installed from its pin.
    Ready,
    /// Not installed yet; provisioning will download it.
    WillInstall,
    /// Camerata has no build of it for this machine. A client inspection that needs it is
    /// refused before it starts.
    CannotProvision(String),
    /// Not provisioned by Camerata at all (clippy). Shown so the list is complete; never a
    /// refusal, because it is the one spawn #587 left on the machine's own toolchain.
    NotProvisioned(String),
}

/// One line of the tool list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSetEntry {
    pub component: Component,
    /// The scan tools it is needed for ("eslint", "osv-scanner", ...).
    pub needed_for: Vec<&'static str>,
    pub state: ComponentState,
}

/// The tool list: every component the inspection needs and its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSetReport {
    pub tooling: PathBuf,
    pub entries: Vec<ToolSetEntry>,
}

impl ToolSetReport {
    /// The entries that cannot be provisioned on this machine.
    pub fn cannot_provision(&self) -> Vec<&ToolSetEntry> {
        self.entries
            .iter()
            .filter(|e| matches!(e.state, ComponentState::CannotProvision(_)))
            .collect()
    }

    /// The entries provisioning will download.
    pub fn will_install(&self) -> Vec<&ToolSetEntry> {
        self.entries
            .iter()
            .filter(|e| e.state == ComponentState::WillInstall)
            .collect()
    }

    /// The operator's text: one line per component, then the folder.
    pub fn render(&self) -> String {
        let mut out = String::new();
        if self.entries.is_empty() {
            out.push_str("tools: none (no scan tool runs in this inspection)\n");
            return out;
        }
        for e in &self.entries {
            let state = match &e.state {
                ComponentState::Ready => "ready".to_string(),
                ComponentState::WillInstall => "will be installed".to_string(),
                ComponentState::CannotProvision(why) => format!("cannot be provisioned: {why}"),
                ComponentState::NotProvisioned(why) => format!("not provisioned: {why}"),
            };
            let _ = writeln!(
                out,
                "  {} {} (for {}): {state}",
                e.component.name(),
                e.component.version(),
                e.needed_for.join(" and "),
            );
        }
        let _ = writeln!(out, "  tooling folder: {}", self.tooling.display());
        out
    }
}

/// Why an inspection's tool set could not be provisioned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSetRefusal {
    pub component: Component,
    pub reason: String,
    pub report: ToolSetReport,
}

impl std::fmt::Display for ToolSetRefusal {
    /// One clause with no closing period, because the app and `camerata inspect` add their own
    /// sentence after it. A reason that is a whole sentence (a changed install, #709) gives up its
    /// period here, so the line never reads "installed it.. Nothing was sent".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {} could not be provisioned: {}",
            self.component.name(),
            self.component.version(),
            self.reason.trim_end().trim_end_matches('.')
        )
    }
}

/// The tool set an inspection needs, from the rules it previews and the stacks of its
/// repositories. Mirrors `crate::collect_scan_preview` exactly: per repository, the preview rules that
/// apply to it, gated by the languages its admitted files are in
/// ([`crate::scan_tools::group_by_tool`]). Reads the repositories' file lists (no tool runs, no
/// network).
pub fn required_tool_set(
    sources: &[(String, PathBuf)],
    preview_rules: &[crate::onboard::SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
    scope: &crate::onboard::scope::ScanScope,
    dep_audit: bool,
) -> RequiredTools {
    let mut required = RequiredTools {
        scan_tools: BTreeSet::new(),
        dep_audit: dep_audit && !sources.is_empty(),
        report_pdf: !sources.is_empty(),
    };
    let Some(set) = corpus else {
        return required.without_disabled();
    };
    if preview_rules.is_empty() {
        return required.without_disabled();
    }
    let lookup = |id: &str| set.get_by_id(id);
    for (spec, dir) in sources {
        let for_repo: Vec<crate::onboard::SelectedRule> = preview_rules
            .iter()
            .filter(|r| r.applies_to(spec))
            .cloned()
            .collect();
        if for_repo.is_empty() {
            continue;
        }
        let languages: HashSet<String> =
            match crate::onboard::files::read_local_repo_files(dir, &scope.for_repo(spec)) {
                Ok(ex) => crate::scan_tools::languages_from_files(&ex.files),
                Err(_) => HashSet::new(),
            };
        let (by_tool, _) = crate::scan_tools::group_by_tool(&for_repo, &lookup, Some(&languages));
        required.scan_tools.extend(by_tool.keys().copied());
    }
    required.without_disabled()
}

/// The tool set of one app run, from whether its deterministic pass runs.
///
/// With the deterministic pass on, it is [`required_tool_set`] (the scan tools and the
/// dependency audit). With only the AI review on, no scan tool runs, but the run still writes its
/// PDF report, so Typst is still required: provisioned before the first model call, as the
/// command line does, so a paid run never finishes and then fails its PDF (offline, or after a
/// failed download).
pub fn required_tool_set_for_run(
    sources: &[(String, PathBuf)],
    preview_rules: &[crate::onboard::SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
    scope: &crate::onboard::scope::ScanScope,
    run_deterministic: bool,
) -> RequiredTools {
    if run_deterministic {
        return required_tool_set(sources, preview_rules, corpus, scope, true);
    }
    RequiredTools {
        scan_tools: BTreeSet::new(),
        dep_audit: false,
        report_pdf: !sources.is_empty(),
    }
}

/// Every component `required` needs, each with the tools it is for, in a stable order.
fn components(required: &RequiredTools) -> BTreeMap<Component, Vec<&'static str>> {
    let mut out: BTreeMap<Component, Vec<&'static str>> = BTreeMap::new();
    for tool in &required.scan_tools {
        for c in components_for(*tool) {
            out.entry(*c).or_default().push(tool.name());
        }
    }
    if required.dep_audit {
        out.entry(Component::OsvScanner)
            .or_default()
            .push("osv-scanner");
    }
    if required.report_pdf {
        out.entry(Component::Typst)
            .or_default()
            .push("the PDF report");
        // Listed with every inspection so the list names every program a run may start; whether
        // this run starts it depends on the model backend, decided after the list.
        out.entry(Component::ClaudeCli)
            .or_default()
            .push("an AI review through Claude Code");
    }
    out
}

fn artifact_state(env: &ToolEnv, artifact: Artifact) -> ComponentState {
    let pins = env.pins(artifact);
    let Some(platform) = env.platform else {
        return ComponentState::CannotProvision(super::platform::unsupported_platform_reason());
    };
    if pins.for_platform(platform).is_none() {
        return ComponentState::CannotProvision(format!(
            "{} {} publishes no build for {}",
            pins.name,
            pins.version,
            platform.label()
        ));
    }
    if env.is_installed(artifact) {
        ComponentState::Ready
    } else {
        ComponentState::WillInstall
    }
}

fn component_state(env: &ToolEnv, c: Component) -> ComponentState {
    match c {
        Component::Ruff => artifact_state(env, Artifact::Ruff),
        Component::Node => artifact_state(env, Artifact::Node),
        Component::Python => artifact_state(env, Artifact::Python),
        Component::OsvScanner => artifact_state(env, Artifact::OsvScanner),
        Component::Typst => artifact_state(env, Artifact::Typst),
        Component::EslintPackages => match artifact_state(env, Artifact::Node) {
            ComponentState::CannotProvision(why) => {
                ComponentState::CannotProvision(format!("it runs on Node.js, and {why}"))
            }
            _ if env.is_installed(Artifact::Node)
                && tool_provisioning::eslint_workspace_is_current(
                    &tool_provisioning::eslint_workspace_dir(&env.tooling),
                ) =>
            {
                ComponentState::Ready
            }
            _ => ComponentState::WillInstall,
        },
        Component::SemgrepPackages => match semgrep::semgrep_unavailable_reason(env) {
            Some(why) => ComponentState::CannotProvision(why),
            None if semgrep::semgrep_is_installed(env) => ComponentState::Ready,
            None => ComponentState::WillInstall,
        },
        Component::RustToolchain => ComponentState::NotProvisioned(
            "cargo clippy builds the repository with this machine's own Rust toolchain".to_string(),
        ),
        Component::ClaudeCli => ComponentState::NotProvisioned(
            "an AI review through Claude Code runs this machine's own claude command and sign-in; \
             a run with an API key does not start it"
                .to_string(),
        ),
    }
}

/// The state of every component `required` needs. Reads the disk only: no download, no install,
/// no process. This is what `--plan-only` and the pre-flight show.
pub fn tool_set_report(env: &ToolEnv, required: &RequiredTools) -> ToolSetReport {
    ToolSetReport {
        tooling: env.tooling.clone(),
        entries: components(required)
            .into_iter()
            .map(|(component, needed_for)| ToolSetEntry {
                component,
                needed_for,
                state: component_state(env, component),
            })
            .collect(),
    }
}

pub(super) async fn provision_component(env: &ToolEnv, c: Component) -> Result<(), ProvisionError> {
    match c {
        Component::Ruff => env.ensure(Artifact::Ruff).await.map(drop),
        Component::Node => env.ensure(Artifact::Node).await.map(drop),
        Component::Python => env.ensure(Artifact::Python).await.map(drop),
        Component::OsvScanner => env.ensure_osv_scanner().await.map(drop),
        Component::Typst => env.ensure(Artifact::Typst).await.map(drop),
        Component::EslintPackages => {
            let node = env.ensure_node().await?;
            tool_provisioning::ensure_eslint_with(&env.tooling, &env.npm_command(&node))
                .await
                .map(drop)
        }
        Component::SemgrepPackages => semgrep::ensure_semgrep(env).await.map(drop),
        Component::RustToolchain | Component::ClaudeCli => Ok(()),
    }
}

/// The whole-tree check (#709) of a component that reads Ready, before anything is started.
/// `Ok(true)` when it matches its record; `Ok(false)` when it turns out not to be current (the
/// eslint link cannot be resolved right now) and is provisioned like a missing one; and
/// [`ProvisionError::InstallChanged`] when its tree differs from its record.
async fn ready_component_unchanged(env: &ToolEnv, c: Component) -> Result<bool, ProvisionError> {
    match c {
        Component::Ruff => env.verify_tree(Artifact::Ruff).await.map(|()| true),
        Component::Node => env.verify_tree(Artifact::Node).await.map(|()| true),
        Component::Python => env.verify_tree(Artifact::Python).await.map(|()| true),
        Component::OsvScanner => env.verify_tree(Artifact::OsvScanner).await.map(|()| true),
        Component::Typst => env.verify_tree(Artifact::Typst).await.map(|()| true),
        Component::EslintPackages => {
            tool_provisioning::eslint_tree_unchanged(&tool_provisioning::eslint_workspace_dir(
                &env.tooling,
            ))
            .await
        }
        Component::SemgrepPackages => semgrep::semgrep_trees_unchanged(env).await.map(|()| true),
        Component::RustToolchain | Component::ClaudeCli => Ok(true),
    }
}

/// Provision every component `required` needs, or refuse.
///
/// Called when an inspection is triggered, before its first model call.
///
/// - A component Camerata has no build of for this machine refuses a CLIENT inspection before
///   anything is installed. An internal inspection goes ahead without it: the list already said
///   it cannot be provisioned, and the tool's pass is disclosed as not run.
/// - Every other missing component is installed in order (a runtime before the tool that runs on
///   it). The first one that fails (a download error, a checksum that does not match, an install
///   step that fails) refuses the inspection, client or internal: the owner's rule is that every
///   tool a scan needs is there when the scan starts.
/// - Every component already installed is checked against its whole-tree record (#709). One
///   that changed since its install refuses the inspection, client or internal, with the one
///   sentence that names the tool and the first file that differs (PR 1094 round 1). Nothing is
///   started and nothing is reinstalled over it: the operator deletes the tool's folder.
/// - The one exception is the test-process guard ([`ProvisionError::RealToolingProtected`]): a
///   cargo test binary may not install into the real per-user tooling folder, so the component
///   is left as it is and the scan step discloses it, as it did before #587. It cannot occur in
///   the product.
///
/// On success every installable component is ready and the returned report says so.
pub async fn provision_tool_set(
    env: &ToolEnv,
    required: &RequiredTools,
    client_engagement: bool,
) -> Result<ToolSetReport, ToolSetRefusal> {
    let before = tool_set_report(env, required);
    if client_engagement {
        if let Some(entry) = before.cannot_provision().first() {
            let ComponentState::CannotProvision(why) = &entry.state else {
                unreachable!("cannot_provision returns only CannotProvision entries");
            };
            return Err(ToolSetRefusal {
                component: entry.component,
                reason: why.clone(),
                report: before.clone(),
            });
        }
    }
    for entry in &before.entries {
        let install = match entry.state {
            ComponentState::WillInstall => true,
            ComponentState::Ready => match ready_component_unchanged(env, entry.component).await {
                Ok(unchanged) => !unchanged,
                Err(e) => {
                    return Err(ToolSetRefusal {
                        component: entry.component,
                        reason: e.to_string(),
                        report: before.clone(),
                    });
                }
            },
            ComponentState::CannotProvision(_) | ComponentState::NotProvisioned(_) => false,
        };
        if !install {
            continue;
        }
        match provision_component(env, entry.component).await {
            Ok(()) | Err(ProvisionError::RealToolingProtected { .. }) => {}
            Err(e) => {
                return Err(ToolSetRefusal {
                    component: entry.component,
                    reason: e.to_string(),
                    report: tool_set_report(env, required),
                });
            }
        }
    }
    Ok(tool_set_report(env, required))
}
