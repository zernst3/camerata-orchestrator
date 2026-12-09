//! Which check runner a run gets, and whether the container tool is ready: both pure.
//!
//! [`select_check_runner`] is the rule "client tests run only in a container": a client run never
//! gets the host runner, whatever it asks for and whatever the machine has. When the container
//! tool is not ready, a client run is refused with the reason; it is never moved to the host.
//!
//! [`container_tool_ready`] turns the answers of `<command> --version` and of the engine probe
//! (the server version, [`super::process::ENGINE_PROBES`]) into the Readiness row: found (with
//! the tool's name, its version and the engine's version) or blocked (with the sentence that says
//! what to install or start). Only an answer that holds an engine's version counts: a command
//! that merely exits 0 (`true`, `echo`) is not an engine, and nothing it "runs" is a check. It is decided before any model call. The probing itself
//! (the I/O) is [`super::process::probe_container_tool`].

use std::time::Duration;

use crate::version_probe::show_deadline;

/// The sentence a client run that asks for the host runner is refused with.
pub const HOST_REFUSED: &str = "Client tests run only in a container.";

/// The Readiness row's sentence when no container tool is found.
pub const INSTALL_SENTENCE: &str = "No container tool found: install OrbStack, Colima or Docker \
                                    Desktop, or set the container command in Settings.";

/// Whose code the run checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engagement {
    /// The operator's own code.
    Internal,
    /// A client's code.
    Client,
    /// The project could not be read. Treated as a client (fail closed).
    Unknown,
}

/// Where a run's checks execute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckRunnerKind {
    /// On the host, in the worktree, with the host environment.
    Host,
    /// In a container, on a copy of the worktree, with no host environment.
    Container,
}

/// How one probe of the container command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeAnswer {
    /// The command ran and exited.
    Exited {
        success: bool,
        /// What it printed (stdout, then stderr).
        output: String,
    },
    /// The command could not be started (not installed, not executable).
    CouldNotStart,
    /// The command did not exit within the deadline and was stopped.
    NoAnswer { after: Duration },
}

/// The two probes of the container command: `--version` (is it installed) and the engine probe
/// (does an engine answer with its version). `engine` is `None` when it was not asked, which is
/// never ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerToolProbe {
    pub version: ProbeAnswer,
    pub engine: Option<ProbeAnswer>,
}

/// The Readiness row for the container tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContainerToolReadiness {
    /// Installed and its engine answers.
    Found {
        /// The container command, as set.
        command: String,
        /// The first line of its `--version` output.
        version: String,
        /// The version the engine reported (its server version): what actually runs the checks.
        engine_version: String,
    },
    /// Not usable, with the sentence the row shows.
    Blocked { reason: String },
}

impl ContainerToolReadiness {
    /// Whether container checks can run.
    pub fn is_ready(&self) -> bool {
        matches!(self, ContainerToolReadiness::Found { .. })
    }

    /// The sentence the row shows when blocked.
    pub fn blocked_reason(&self) -> Option<&str> {
        match self {
            ContainerToolReadiness::Found { .. } => None,
            ContainerToolReadiness::Blocked { reason } => Some(reason),
        }
    }
}

/// The first non-empty line of `text`, trimmed.
fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
}

fn blocked(reason: String) -> ContainerToolReadiness {
    ContainerToolReadiness::Blocked { reason }
}

/// The engine version an answer holds: its first line, when that line is a version (digits and
/// dots, with an optional leading `v` and a suffix such as `-ce` or `+rc1`). `None` for anything
/// else, an empty answer included.
pub fn engine_version_of(output: &str) -> Option<String> {
    let first = first_line(output);
    let digits = first.strip_prefix('v').unwrap_or(first);
    let looks_like_version = digits.starts_with(|c: char| c.is_ascii_digit())
        && digits.contains('.')
        && digits
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'));
    looks_like_version.then(|| first.to_string())
}

/// What an engine probe's answer says: the engine's version, or the sentence for why `command`
/// is not an engine that can run checks. Only a command that answered with a version passes; a
/// command that exited 0 and said something else (or nothing) is not an engine. Pure.
pub fn engine_answer(command: &str, answer: &ProbeAnswer) -> Result<String, String> {
    match answer {
        ProbeAnswer::Exited {
            success: true,
            output,
        } => engine_version_of(output).ok_or_else(|| {
            format!(
                "`{command}` ran, but it did not answer with a container engine's version, so it \
                 is not a container engine and no check was run. Set the container command in \
                 Settings to docker, podman, nerdctl or a wrapper that runs one."
            )
        }),
        ProbeAnswer::Exited { success: false, .. } | ProbeAnswer::CouldNotStart => Err(format!(
            "`{command}` is installed but its engine is not running: start OrbStack, Colima or \
             Docker Desktop."
        )),
        ProbeAnswer::NoAnswer { after } => Err(format!(
            "`{command}` is installed but its engine did not answer within {}: start OrbStack, \
             Colima or Docker Desktop.",
            show_deadline(*after)
        )),
    }
}

/// The Readiness row for `command` given its probe answers. Pure.
pub fn container_tool_ready(command: &str, probe: &ContainerToolProbe) -> ContainerToolReadiness {
    let command = command.trim();
    if command.is_empty() {
        return blocked("The container command in Settings is empty.".to_string());
    }
    let version = match &probe.version {
        ProbeAnswer::CouldNotStart => return blocked(INSTALL_SENTENCE.to_string()),
        ProbeAnswer::NoAnswer { after } => {
            return blocked(format!(
                "`{command}` did not answer within {}, so it was stopped.",
                show_deadline(*after)
            ))
        }
        ProbeAnswer::Exited {
            success: false,
            output,
        } => {
            return blocked(format!(
                "`{command} --version` failed: {}",
                first_line(output)
            ))
        }
        ProbeAnswer::Exited {
            success: true,
            output,
        } => first_line(output).to_string(),
    };
    match &probe.engine {
        Some(answer @ ProbeAnswer::Exited { success: true, .. }) => {
            match engine_answer(command, answer) {
                Ok(engine_version) => ContainerToolReadiness::Found {
                    command: command.to_string(),
                    version,
                    engine_version,
                },
                Err(reason) => blocked(reason),
            }
        }
        Some(ProbeAnswer::NoAnswer { after }) => blocked(format!(
            "`{command}` is installed but its engine did not answer within {}: start OrbStack, \
             Colima or Docker Desktop.",
            show_deadline(*after)
        )),
        Some(ProbeAnswer::Exited { success: false, .. }) | Some(ProbeAnswer::CouldNotStart) => {
            blocked(format!(
                "`{command}` is installed but its engine is not running: start OrbStack, Colima \
                 or Docker Desktop."
            ))
        }
        None => blocked(format!(
            "`{command}` is installed but its engine was not checked."
        )),
    }
}

/// Why a run cannot have the check runner it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunnerRefusal {
    /// A client run asked for the host runner.
    HostOnClient,
    /// The container runner is needed and the container tool is not ready (the row's reason).
    ContainerNotReady(String),
}

impl RunnerRefusal {
    /// The plain sentence the run shows.
    pub fn sentence(&self) -> String {
        match self {
            RunnerRefusal::HostOnClient => HOST_REFUSED.to_string(),
            RunnerRefusal::ContainerNotReady(reason) => {
                format!("{HOST_REFUSED} {reason}")
            }
        }
    }
}

/// The check runner a run gets. A client (or unknown) run gets the container runner or a
/// refusal, never the host runner. An internal run gets the host runner unless it asks for the
/// container. Pure.
pub fn select_check_runner(
    engagement: Engagement,
    requested: Option<CheckRunnerKind>,
    tool: &ContainerToolReadiness,
) -> Result<CheckRunnerKind, RunnerRefusal> {
    let wanted = match engagement {
        Engagement::Client | Engagement::Unknown => {
            if requested == Some(CheckRunnerKind::Host) {
                return Err(RunnerRefusal::HostOnClient);
            }
            CheckRunnerKind::Container
        }
        Engagement::Internal => requested.unwrap_or(CheckRunnerKind::Host),
    };
    match (wanted, tool.blocked_reason()) {
        (CheckRunnerKind::Container, Some(reason)) => {
            Err(RunnerRefusal::ContainerNotReady(reason.to_string()))
        }
        _ => Ok(wanted),
    }
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
