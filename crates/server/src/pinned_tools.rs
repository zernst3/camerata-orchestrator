//! Camerata provisions every scan tool and every runtime a tool needs itself, at pinned
//! versions, into its own tooling folder. Nothing is taken from the user's `PATH` or global
//! installs, and nothing is installed onto them (#587).
//!
//! # What is provisioned
//!
//! | Tool        | Runs on                         | Downloaded from                                 |
//! |-------------|---------------------------------|-------------------------------------------------|
//! | ruff        | itself (static binary)          | github.com/astral-sh/ruff releases              |
//! | eslint      | the pinned Node.js              | nodejs.org/dist, then registry.npmjs.org (lock) |
//! | semgrep     | the pinned CPython (a venv)     | python-build-standalone releases, then PyPI     |
//! | osv-scanner | itself (static binary)          | github.com/google/osv-scanner releases          |
//! | typst       | itself (static binary)          | github.com/typst/typst releases                 |
//!
//! Each downloaded file is checked against a SHA-256 pinned in [`pins`] before it is unpacked.
//! The eslint packages are pinned by the committed `package-lock.json` (npm checks every
//! package's integrity hash), and semgrep with every dependency by the committed hash-locked
//! `assets/semgrep/requirements.txt` (pip `--require-hashes`).
//!
//! Typst renders the PDF report ([`typst`]): every inspection needs it, so it is in every tool
//! set, and the export provisions it on first use as well.
//!
//! Two programs a run may start are NOT provisioned, and the tool list says so: `cargo clippy`
//! builds the repository with the machine's own Rust toolchain, and an AI review through the
//! `claude` command uses the machine's own Claude Code install and sign-in.
//!
//! # When
//!
//! The tool set an inspection needs is decided from the stacks it detects and the rules it
//! selected ([`tool_set`]), reported by `camerata inspect --plan-only` and the pre-flight, and
//! provisioned when the inspection is triggered, before the first model call
//! ([`provision_tool_set`]). A client inspection whose tool set cannot be provisioned is refused
//! before anything is spent. A tool that cannot be provisioned later, mid-run, stops the run
//! ([`crate::scan_tools::ToolProvisioningStop`]); it is never a coverage note.
//!
//! # The child environment
//!
//! Every provisioned tool is started by its absolute path, with `PATH` set to
//! [`ToolEnv::child_path`]: Camerata's own runtime folders first, then the operating system's
//! base folders (`/usr/bin:/bin:/usr/sbin:/sbin`, which hold OS utilities such as `uname` that
//! semgrep's engine calls). The user's `PATH` is never passed on.

pub mod fetch;
pub mod pins;
pub mod platform;
pub mod reinstall;
mod semgrep;
mod tool_set;
pub mod tree;
pub mod typst;

#[cfg(any(test, feature = "test-support"))]
pub mod fixtures;
#[cfg(test)]
mod integrity_tests;
#[cfg(test)]
mod layer2_ruff_tests;
#[cfg(test)]
mod notices_tests;
#[cfg(test)]
#[cfg(unix)]
mod probe_deadline_tests;
#[cfg(test)]
mod reinstall_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tree_tests;
#[cfg(test)]
mod typst_tests;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use fetch::{ArtifactSource, OfficialReleaseSource, OfflineSource};
pub use pins::Artifact;
pub use platform::Platform;
pub use semgrep::{ensure_semgrep, semgrep_bin, semgrep_is_installed, SEMGREP_REQUIREMENTS};
pub use tool_set::{
    provision_tool_set, required_tool_set, required_tool_set_for_run, tool_set_report, Component,
    ComponentState, RequiredTools, ToolSetEntry, ToolSetRefusal, ToolSetReport,
};
pub use typst::{ensure_typst, typst_for_report, typst_for_report_in, TypstCommand};

use crate::tool_provisioning::ProvisionError;

/// The environment variable that makes Camerata offline: a tool that is not installed is a
/// refusal, never a download. Every test that starts the `camerata` binary sets it.
pub const OFFLINE_ENV: &str = "CAMERATA_OFFLINE";

/// True when [`OFFLINE_ENV`] is set to anything but empty or `0`.
pub fn offline_requested() -> bool {
    std::env::var_os(OFFLINE_ENV).is_some_and(|v| !v.is_empty() && v != "0")
}

/// The operating system's base folders a tool may find OS utilities in. Never a folder a
/// package manager installs tools into (no `/usr/local/bin`, no `/opt/homebrew/bin`).
pub const SYSTEM_PATH_DIRS: [&str; 4] = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"];

/// Where tools are provisioned, for which platform, and where their files come from.
///
/// The product uses [`ToolEnv::product`]. Tests build one over a temporary folder with a
/// source that serves fake archives, so no test downloads anything.
#[derive(Clone)]
pub struct ToolEnv {
    pub tooling: PathBuf,
    pub platform: Option<Platform>,
    pub source: Arc<dyn ArtifactSource>,
    /// The pins this environment installs from: [`pins::pins`] in the product. A test replaces
    /// them with pins over fake archives ([`ToolEnv::with_pins`]), so the checksum check runs on
    /// every test install exactly as it does in the product.
    pins: Arc<dyn Fn(Artifact) -> &'static pins::ArtifactPins + Send + Sync>,
    /// Set by [`ToolEnv::for_machine`] for a machine Camerata does not run on.
    machine_refusal: Option<&'static str>,
    /// Where this environment looks for the system git, as a PATH value: `None` is this
    /// process's `PATH` (the product). A test passes an empty one.
    git_path: Option<std::ffi::OsString>,
    /// What a test says a run needs from the system git, on top of what the inspection itself
    /// needs ([`crate::client_source::git_requirement::operations_for_inspection`]). Always empty
    /// in the product.
    extra_git_needs: Vec<crate::client_source::git_requirement::SystemGitOperation>,
    /// How long a test lets one run of semgrep take. Always `None` in the product, where the code
    /// it reads decides (`scan_tools::semgrep_run`).
    pub(crate) semgrep_time: Option<std::time::Duration>,
}

impl std::fmt::Debug for ToolEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolEnv")
            .field("tooling", &self.tooling)
            .field("platform", &self.platform)
            .finish_non_exhaustive()
    }
}

impl ToolEnv {
    pub fn new(
        tooling: impl Into<PathBuf>,
        platform: Option<Platform>,
        source: Arc<dyn ArtifactSource>,
    ) -> Self {
        Self {
            tooling: tooling.into(),
            platform,
            source,
            pins: Arc::new(pins::pins),
            machine_refusal: None,
            git_path: None,
            extra_git_needs: Vec::new(),
            semgrep_time: None,
        }
    }

    /// The environment for a machine named by its OS and architecture (as Rust names them):
    /// the product passes this machine's; a test passes another machine's.
    pub fn for_machine(
        os: &str,
        arch: &str,
        tooling: impl Into<PathBuf>,
        source: Arc<dyn ArtifactSource>,
    ) -> Self {
        let mut env = Self::new(tooling, Platform::from_os_arch(os, arch), source);
        env.machine_refusal = platform::machine_refusal(os, arch);
        env
    }

    /// Why Camerata does not run on this machine at all ([`platform::INTEL_MAC_REFUSAL`]), when it
    /// does not. Checked before any model call.
    pub fn machine_refusal(&self) -> Option<&'static str> {
        self.machine_refusal
    }

    /// The one plain line a run over `sources` refuses with when it needs the system git and git
    /// is not installed (#587). Checked beside [`Self::machine_refusal`], before any model call.
    /// Camerata reads, clones and fetches through gitoxide, so an inspection needs nothing from
    /// the system git today and this is `None`; an operation that comes to need it joins
    /// [`crate::client_source::git_requirement::operations_for_inspection`] and is refused here.
    pub fn git_refusal(&self, sources: &[(String, PathBuf)]) -> Option<String> {
        use crate::client_source::git_requirement::{
            check, git_on_path, operations_for_inspection,
        };
        let mut needed = operations_for_inspection(sources);
        needed.extend(self.extra_git_needs.iter().copied());
        let path = self.git_path.clone().or_else(|| std::env::var_os("PATH"));
        check(&needed, git_on_path(path.as_deref())).err()
    }

    /// This environment on a machine whose PATH is `path`, for a run that needs `needs` from the
    /// system git: how a test shows the git check refusing at a run's start (tests only).
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_system_git_for_test(
        mut self,
        path: &str,
        needs: &[crate::client_source::git_requirement::SystemGitOperation],
    ) -> Self {
        self.git_path = Some(path.into());
        self.extra_git_needs = needs.to_vec();
        self
    }

    /// This environment over other pins (tests: pins over fake archives).
    pub fn with_pins(
        mut self,
        pins: impl Fn(Artifact) -> &'static pins::ArtifactPins + Send + Sync + 'static,
    ) -> Self {
        self.pins = Arc::new(pins);
        self
    }

    /// The pins of `artifact` in this environment.
    pub fn pins(&self, artifact: Artifact) -> &'static pins::ArtifactPins {
        (self.pins)(artifact)
    }

    /// The product's environment: the per-user tooling folder, this machine's platform and the
    /// official release locations. `Err` when the data folder cannot be resolved.
    pub fn product() -> Result<Self, String> {
        let tooling = crate::tool_provisioning::tooling_dir().ok_or_else(|| {
            "could not resolve Camerata's data folder for the tooling folder".to_string()
        })?;
        let source: Arc<dyn ArtifactSource> = if offline_requested() {
            Arc::new(fetch::OfflineSource)
        } else {
            Arc::new(OfficialReleaseSource::default())
        };
        Ok(Self::for_machine(
            std::env::consts::OS,
            std::env::consts::ARCH,
            tooling,
            source,
        ))
    }

    /// The platform, or the refusal for a machine Camerata does not provision for.
    pub fn require_platform(&self, tool: &'static str) -> Result<Platform, ProvisionError> {
        self.platform
            .ok_or_else(|| ProvisionError::UnsupportedPlatform {
                tool,
                detail: platform::unsupported_platform_reason(),
            })
    }

    /// The bin folder of an installed runtime, when it is installed.
    fn runtime_bin_dir(&self, artifact: Artifact) -> Option<PathBuf> {
        let platform = self.platform?;
        let pins = self.pins(artifact);
        if !fetch::is_installed(&self.tooling, pins, platform) {
            return None;
        }
        fetch::entry_point(&self.tooling, pins, platform)?
            .parent()
            .map(Path::to_path_buf)
    }

    /// The `PATH` every provisioned tool is started with: the installed pinned runtimes' bin
    /// folders, then [`SYSTEM_PATH_DIRS`]. Never the user's `PATH`.
    pub fn child_path(&self) -> OsString {
        let mut dirs: Vec<PathBuf> = [Artifact::Node, Artifact::Python]
            .into_iter()
            .filter_map(|a| self.runtime_bin_dir(a))
            .collect();
        dirs.extend(SYSTEM_PATH_DIRS.iter().map(PathBuf::from));
        std::env::join_paths(dirs).unwrap_or_else(|_| SYSTEM_PATH_DIRS.join(":").into())
    }

    /// Install (or verify) one downloaded artifact and return its entry point.
    pub async fn ensure(&self, artifact: Artifact) -> Result<PathBuf, ProvisionError> {
        self.ensure_started(artifact, None).await
    }

    /// [`Self::ensure`], with a first start of a fresh install before its marker is written when
    /// `first_start` (the child `PATH`) is given ([`fetch::ensure_artifact_started`]).
    async fn ensure_started(
        &self,
        artifact: Artifact,
        first_start: Option<&std::ffi::OsStr>,
    ) -> Result<PathBuf, ProvisionError> {
        let pins = self.pins(artifact);
        let platform = self.require_platform(pins.name)?;
        fetch::ensure_artifact_started(
            &self.tooling,
            pins,
            platform,
            self.source.as_ref(),
            first_start,
        )
        .await?;
        let entry = fetch::entry_point(&self.tooling, pins, platform).ok_or(
            ProvisionError::NoArtifactForPlatform {
                tool: pins.name,
                platform: platform.label(),
            },
        )?;
        self.verify_tree(artifact).await?;
        Ok(entry)
    }

    /// The whole-tree check of `artifact`'s install before it is used (#709): a file missing,
    /// added or changed since the install refuses it with one sentence
    /// ([`ProvisionError::InstallChanged`]). It is never reinstalled over: a changed tree is a
    /// finding about the machine, and the operator decides.
    pub(crate) async fn verify_tree(&self, artifact: Artifact) -> Result<(), ProvisionError> {
        let tooling = self.tooling.clone();
        let pins = self.pins(artifact);
        tokio::task::spawn_blocking(move || fetch::verify_install_tree(&tooling, pins))
            .await
            .map_err(|e| ProvisionError::InstallFailed {
                tool: pins.name,
                detail: format!("the install check task failed: {e}"),
            })?
    }

    /// True when `artifact` is installed from its pin. Reads the disk only.
    pub fn is_installed(&self, artifact: Artifact) -> bool {
        self.platform
            .is_some_and(|p| fetch::is_installed(&self.tooling, self.pins(artifact), p))
    }

    /// The pinned ruff binary, provisioned if it is not there yet.
    pub async fn ensure_ruff(&self) -> Result<PathBuf, ProvisionError> {
        self.ensure(Artifact::Ruff).await
    }

    /// The pinned osv-scanner binary, provisioned if it is not there yet.
    ///
    /// A fresh install starts the new binary once (`--version`) before its install marker is
    /// written, as semgrep's install does. On macOS the first start of a program just written to
    /// disk waits for the system's one-time check of it (about 0.2 s for a small script, longer
    /// for a large binary); that wait belongs to provisioning, never to the dependency scan's time
    /// limit. It runs once per install, not once per scan. A binary that does not answer is a
    /// provisioning failure and leaves no marker, so every later run installs and checks it
    /// again (and stops again) instead of running it.
    pub async fn ensure_osv_scanner(&self) -> Result<PathBuf, ProvisionError> {
        if self.is_installed(Artifact::OsvScanner) {
            return self.ensure(Artifact::OsvScanner).await;
        }
        let path_env = self.child_path();
        self.ensure_started(Artifact::OsvScanner, Some(&path_env))
            .await
    }

    /// The pinned Node.js runtime, provisioned if it is not there yet.
    pub async fn ensure_node(&self) -> Result<NodeRuntime, ProvisionError> {
        let node = self.ensure(Artifact::Node).await?;
        Ok(NodeRuntime::from_node(node))
    }

    /// The installed Node.js runtime, without provisioning.
    pub fn installed_node(&self) -> Option<NodeRuntime> {
        let platform = self.platform?;
        let pins = self.pins(Artifact::Node);
        if !fetch::is_installed(&self.tooling, pins, platform) {
            return None;
        }
        fetch::entry_point(&self.tooling, pins, platform).map(NodeRuntime::from_node)
    }

    /// The `npm` command of the pinned Node.js: `node npm-cli.js`, with the child `PATH`, so
    /// neither npm nor anything it starts finds a `node` on the user's `PATH`.
    pub fn npm_command(&self, node: &NodeRuntime) -> crate::tool_provisioning::NpmCommand {
        crate::tool_provisioning::NpmCommand {
            launcher: node.node.clone().into_os_string(),
            prefix: vec![node.npm_cli.clone().into_os_string()],
            path_env: Some(self.child_path()),
            offline: self.source.offline(),
            home: Some(self.tooling.join("npm")),
        }
    }
}

/// The most the first start of a freshly installed program may take: the same cap the
/// dependency scan's own osv-scanner process has. Longer than the steady-state
/// [`camerata_checks::version_probe::VERSION_PROBE_DEADLINE`] because a first start may be slow
/// for reasons a later one is not (a first-run security scan of the new binary, a cold cache).
pub(crate) const FIRST_START_LIMIT: std::time::Duration = std::time::Duration::from_secs(120);

/// Start a freshly installed program once with `--version` and the child `PATH`
/// ([`ToolEnv::ensure_osv_scanner`]). `Err` when it does not start, exits non-zero or runs past
/// [`FIRST_START_LIMIT`].
async fn first_start(
    bin: &Path,
    path_env: &std::ffi::OsStr,
    tool: &'static str,
) -> Result<(), ProvisionError> {
    first_start_within(bin, path_env, tool, FIRST_START_LIMIT).await
}

/// [`first_start`] with its deadline given, so a test need not wait the full one.
async fn first_start_within(
    bin: &Path,
    path_env: &std::ffi::OsStr,
    tool: &'static str,
    deadline: std::time::Duration,
) -> Result<(), ProvisionError> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.env("PATH", path_env);
    let out = camerata_checks::version_probe::run_version_probe(cmd, tool, deadline)
        .await
        .map_err(|e| crate::tool_provisioning::probe_stop(tool, e))?;
    if out.status.success() {
        return Ok(());
    }
    Err(ProvisionError::InstallFailed {
        tool,
        detail: format!(
            "the installed {tool} answering --version exited with {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
                .trim()
                .chars()
                .take(600)
                .collect::<String>()
        ),
    })
}

/// Register the product's pinned ruff as the one the layer-2 Python check runs
/// ([`camerata_checks::multilang::set_ruff_provider`]): provisioned on first use into the
/// product tooling folder, started by its absolute path. Called once by the server's router;
/// later calls change nothing.
pub fn register_ruff_for_layer2_checks() {
    camerata_checks::multilang::set_ruff_provider(Arc::new(
        || -> camerata_checks::multilang::RuffFuture {
            Box::pin(async {
                let env = ToolEnv::product()?;
                env.ensure_ruff().await.map_err(|e| e.to_string())
            })
        },
    ));
}

/// The paths of a pinned Node.js install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeRuntime {
    /// `<install>/node-<version>-<platform>/bin/node`.
    pub node: PathBuf,
    /// `<install>/node-<version>-<platform>/lib/node_modules/npm/bin/npm-cli.js`.
    pub npm_cli: PathBuf,
}

impl NodeRuntime {
    fn from_node(node: PathBuf) -> Self {
        let root = node
            .parent()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let npm_cli = root
            .join("lib")
            .join("node_modules")
            .join("npm")
            .join("bin")
            .join("npm-cli.js");
        Self { node, npm_cli }
    }
}
