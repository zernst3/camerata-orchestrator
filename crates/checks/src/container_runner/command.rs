//! The `run` arguments for one phase, built by a pure function.
//!
//! Three walls keep the host out of the container, each testable without a container:
//! 1. [`run_args`] never emits an environment flag: no `--env`, no `--env-file`, no host
//!    variable. The container sees only what its image sets.
//! 2. [`forbidden_arg`] reads the finished option list and refuses it if any option could carry
//!    host data in (an environment flag, `--privileged`, the host network, another container's
//!    volumes). The runner calls it before every spawn, so a later edit to [`run_args`] that adds
//!    one fails closed instead of leaking.
//! 3. [`cli_env`] gives the container command line itself only the variables it needs to reach
//!    its engine (its path, home folder and engine address), so even a `-e NAME` with no value
//!    (which copies the caller's value of `NAME`) would find nothing secret to copy.
//!
//! Network: the install phase runs on the engine's default bridge network and may pull its image;
//! the build and test phases run with `--network none` and `--pull never`.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use camerata_core::RuleId;

pub use super::copy::COPY_MARKER;
use super::settings::ContainerRunnerSettings;

/// Where the copy of the worktree is mounted inside the container.
pub const WORKDIR: &str = "/workspace";

/// The exit code the visibility guard uses when the copy is not in the container.
pub const COPY_NOT_VISIBLE_EXIT: i32 = 97;

/// The line the visibility guard prints. The runner reads it together with
/// [`COPY_NOT_VISIBLE_EXIT`], so a client test that happens to exit 97 is not mistaken for it.
pub const COPY_NOT_VISIBLE_LINE: &str =
    "camerata: the copy of the worktree is not visible inside the container";

/// The variables the container command line keeps from the host: what it needs to find its
/// engine (Docker, Podman and nerdctl all read these) and nothing else.
pub const CLI_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "TMPDIR",
    "XDG_RUNTIME_DIR",
    "DOCKER_HOST",
    "DOCKER_CONTEXT",
    "DOCKER_CONFIG",
    "DOCKER_CERT_PATH",
    "DOCKER_TLS_VERIFY",
    "CONTAINER_HOST",
    "CONTAINER_CONNECTION",
    "CONTAINERD_ADDRESS",
    "CONTAINERD_NAMESPACE",
];

/// One step of a container check, in the order they run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Install the client's dependencies. The only phase with network.
    Install,
    /// Build the client's code. No network.
    Build,
    /// Run the client's tests. No network.
    Test,
}

impl Phase {
    /// Every phase, in run order.
    pub const ALL: [Phase; 3] = [Phase::Install, Phase::Build, Phase::Test];

    /// The network the phase's container is given.
    pub fn network(self) -> Network {
        match self {
            Phase::Install => Network::Bridge,
            Phase::Build | Phase::Test => Network::None,
        }
    }

    /// How long the phase may run before it is stopped. Build and tests share the test timeout:
    /// both are offline steps over the client's own code.
    pub fn timeout(self, settings: &ContainerRunnerSettings) -> Duration {
        match self {
            Phase::Install => settings.install_timeout,
            Phase::Build | Phase::Test => settings.test_timeout,
        }
    }

    /// The rule a failing phase is reported under.
    pub fn rule(self) -> RuleId {
        RuleId(
            match self {
                Phase::Install => "LAYER2-CONTAINER-INSTALL-1",
                Phase::Build => "LAYER2-CONTAINER-BUILD-1",
                Phase::Test => "LAYER2-CONTAINER-TEST-1",
            }
            .to_string(),
        )
    }

    /// The phase as a sentence names it.
    pub fn label(self) -> &'static str {
        match self {
            Phase::Install => "install",
            Phase::Build => "build",
            Phase::Test => "tests",
        }
    }

    /// The `--pull` policy: only the networked phase may fetch an image.
    fn pull(self) -> &'static str {
        match self.network() {
            Network::Bridge => "missing",
            Network::None => "never",
        }
    }
}

/// The network a phase's container is attached to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// The engine's default bridge network (outbound access).
    Bridge,
    /// No network at all.
    None,
}

impl Network {
    fn as_arg(self) -> &'static str {
        match self {
            Network::Bridge => "bridge",
            Network::None => "none",
        }
    }
}

/// What one phase runs, and where.
#[derive(Debug, Clone)]
pub struct RunSpec<'a> {
    pub phase: Phase,
    /// The image the phase runs in.
    pub image: &'a str,
    /// The job's shell command for this phase.
    pub command: &'a str,
    /// The copy of the worktree (an absolute path), mounted at [`WORKDIR`].
    pub copy_dir: &'a Path,
    /// The container's name, so a timed-out container can be removed by name.
    pub container_name: &'a str,
}

/// The script the container's shell runs: first a check that the copy is visible (an engine that
/// does not share the temporary folder mounts an empty folder, and a test command run over an
/// empty folder may exit 0 having tested nothing), then the job's command on its own line.
pub fn shell_script(command: &str) -> String {
    format!(
        "if [ ! -f {WORKDIR}/{COPY_MARKER} ]; then echo '{COPY_NOT_VISIBLE_LINE}' >&2; \
         exit {COPY_NOT_VISIBLE_EXIT}; fi\n{command}"
    )
}

/// The `run` arguments for one phase (everything after the container command), or a sentence
/// saying why it cannot run. Pure: the same spec and settings always give the same list.
pub fn run_args(
    spec: &RunSpec<'_>,
    settings: &ContainerRunnerSettings,
) -> Result<Vec<String>, String> {
    let image = spec.image.trim();
    if image.is_empty() {
        return Err("Could not run: the container check has no image.".to_string());
    }
    if image.starts_with('-') || image.chars().any(char::is_whitespace) {
        return Err(format!("Could not run: `{image}` is not an image name."));
    }
    if spec.command.trim().is_empty() {
        return Err(format!(
            "Could not run: the container check has no {} command.",
            spec.phase.label()
        ));
    }
    let copy = spec.copy_dir.to_str().ok_or_else(|| {
        "Could not run: the copy of the worktree has a path that is not valid text.".to_string()
    })?;
    if !spec.copy_dir.is_absolute() || copy.contains(',') || copy.contains(':') {
        return Err(format!(
            "Could not run: the copy of the worktree at `{copy}` cannot be mounted (the path \
             must be absolute, with no comma or colon)."
        ));
    }
    let memory = format!("{}m", settings.memory_cap_mib);
    let args = [
        "run",
        "--rm",
        "--name",
        spec.container_name,
        "--network",
        spec.phase.network().as_arg(),
        "--pull",
        spec.phase.pull(),
        "--memory",
        &memory,
        "--memory-swap",
        &memory,
        "--cpus",
        &settings.cpu_cap.to_string(),
        "--security-opt",
        "no-new-privileges",
        "--mount",
        &format!("type=bind,source={copy},target={WORKDIR}"),
        "--workdir",
        WORKDIR,
        "--entrypoint",
        "sh",
        image,
        "-c",
        &shell_script(spec.command),
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    Ok(args)
}

/// The options (before the image) that take a value as the next argument. The image is the
/// first argument that is neither an option nor such a value.
const VALUE_OPTIONS: &[&str] = &[
    "--name",
    "--network",
    "--net",
    "--pull",
    "--memory",
    "--memory-swap",
    "--cpus",
    "--security-opt",
    "--mount",
    "--workdir",
    "--entrypoint",
];

/// The first option in `args` that could carry host data into the container, or `None`. Only the
/// options before the image are read: what follows the image is the container's own command.
pub fn forbidden_arg(args: &[String]) -> Option<&str> {
    let mut i = usize::from(args.first().is_some_and(|a| a == "run"));
    while i < args.len() {
        let arg = args[i].as_str();
        let is_env = arg == "-e"
            || (arg.starts_with("-e") && !arg.starts_with("--"))
            || arg.starts_with("--env");
        if is_env
            || arg == "--privileged"
            || arg.starts_with("--volumes-from")
            || arg == "--network=host"
            || arg == "--net=host"
        {
            return Some(arg);
        }
        if VALUE_OPTIONS.contains(&arg) {
            let value = args.get(i + 1).map(String::as_str);
            if matches!(arg, "--network" | "--net") && value == Some("host") {
                return value;
            }
            i += 2;
            continue;
        }
        if arg.starts_with('-') {
            i += 1;
            continue;
        }
        // The image: everything after it is the container's command.
        return None;
    }
    None
}

/// The environment the container command line runs with: only the [`CLI_ENV_ALLOWLIST`]
/// variables from `host`, in the order `host` gives them.
pub fn cli_env(host: impl IntoIterator<Item = (OsString, OsString)>) -> Vec<(OsString, OsString)> {
    host.into_iter()
        .filter(|(name, _)| {
            name.to_str()
                .is_some_and(|name| CLI_ENV_ALLOWLIST.contains(&name))
        })
        .collect()
}

#[cfg(test)]
#[path = "command_tests.rs"]
mod tests;
