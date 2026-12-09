//! The container check runner's settings: each one has a default and help text.
//!
//! Every setting the container runner reads lives here, in one place, with its default and the
//! sentence Settings shows under it ([`setting_help`]). The limits registry (#673,
//! `camerata_api_types::limits`) holds the limits a run reads at its start; no run selects this
//! runner yet, so these entries move into it, unchanged, with the run policy wiring (#659), and
//! [`ContainerRunnerSettings`] is then read from it.

use std::time::Duration;

/// The container command used when none is set: OrbStack, Colima (docker runtime) and Docker
/// Desktop all put a `docker` command on the path.
pub const DEFAULT_CONTAINER_COMMAND: &str = "docker";

/// How long the install phase (the only phase with network) may run.
pub const DEFAULT_INSTALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// How long each offline phase (build, then tests) may run.
pub const DEFAULT_TEST_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// How much output one phase keeps (the tail). The diagnostics a model sees are cut further, to
/// `camerata_core::DIAGNOSTICS_CAP_BYTES`.
pub const DEFAULT_OUTPUT_CAP_BYTES: usize = 1024 * 1024;

/// The memory one container may use, in MiB. Swap is held to the same figure.
pub const DEFAULT_MEMORY_CAP_MIB: u32 = 4096;

/// The CPUs one container may use.
pub const DEFAULT_CPU_CAP: u32 = 2;

/// The most processes one container may run at once (`--pids-limit`): a fork bomb in a client
/// test stops at this count instead of stalling the engine for every other container.
pub const DEFAULT_PROCESS_LIMIT: u32 = 512;

/// The most the copy of the worktree may hold while a phase runs, in MiB (10 GiB). The copy is a
/// folder on the host's disk mounted into the container, so a client step that writes without end
/// would otherwise fill the host's disk. Past it the phase is stopped as "could not run".
pub const DEFAULT_COPY_SIZE_CAP_MIB: u64 = 10 * 1024;

/// The smallest memory cap the runner accepts, in MiB: below this a package install cannot
/// start, and the failure would read as the client's code failing.
pub const MIN_MEMORY_CAP_MIB: u32 = 256;

/// The settings the container check runner reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerRunnerSettings {
    /// The Docker-compatible command line: `docker`, `podman`, `nerdctl` or a full path to one.
    pub container_command: String,
    /// How long the install phase may run before it is stopped.
    pub install_timeout: Duration,
    /// How long the build phase and the test phase may each run before they are stopped.
    pub test_timeout: Duration,
    /// How many bytes of output one phase keeps (the tail).
    pub output_cap_bytes: usize,
    /// The memory cap of one container, in MiB.
    pub memory_cap_mib: u32,
    /// The CPU cap of one container.
    pub cpu_cap: u32,
    /// The most processes one container may run at once.
    pub process_limit: u32,
    /// The most the copy of the worktree may hold while a phase runs, in MiB.
    pub copy_size_cap_mib: u64,
}

impl Default for ContainerRunnerSettings {
    fn default() -> Self {
        Self {
            container_command: DEFAULT_CONTAINER_COMMAND.to_string(),
            install_timeout: DEFAULT_INSTALL_TIMEOUT,
            test_timeout: DEFAULT_TEST_TIMEOUT,
            output_cap_bytes: DEFAULT_OUTPUT_CAP_BYTES,
            memory_cap_mib: DEFAULT_MEMORY_CAP_MIB,
            cpu_cap: DEFAULT_CPU_CAP,
            process_limit: DEFAULT_PROCESS_LIMIT,
            copy_size_cap_mib: DEFAULT_COPY_SIZE_CAP_MIB,
        }
    }
}

impl ContainerRunnerSettings {
    /// Why the container command cannot be used as set (empty, or holding arguments), or `None`.
    pub fn command_problem(&self) -> Option<String> {
        let command = self.container_command.trim();
        if command.is_empty() {
            Some("The container command in Settings is empty.".to_string())
        } else if command.chars().any(char::is_whitespace) {
            Some(format!(
                "The container command `{command}` holds a space: give one program name or \
                 path, with no arguments."
            ))
        } else {
            None
        }
    }

    /// Every setting the runner cannot work with, as one plain sentence each. Empty when the
    /// settings are usable. The runner refuses to start on any of them (fail closed).
    pub fn problems(&self) -> Vec<String> {
        let mut problems: Vec<String> = self.command_problem().into_iter().collect();
        if self.install_timeout.is_zero() {
            problems.push("The install timeout is zero.".to_string());
        }
        if self.test_timeout.is_zero() {
            problems.push("The test timeout is zero.".to_string());
        }
        if self.output_cap_bytes == 0 {
            problems.push("The output size cap is zero.".to_string());
        }
        if self.memory_cap_mib < MIN_MEMORY_CAP_MIB {
            problems.push(format!(
                "The memory cap is {} MiB; it must be at least {MIN_MEMORY_CAP_MIB} MiB.",
                self.memory_cap_mib
            ));
        }
        if self.cpu_cap == 0 {
            problems.push("The CPU cap is zero.".to_string());
        }
        if self.process_limit == 0 {
            problems.push("The container process limit is zero.".to_string());
        }
        if self.copy_size_cap_mib == 0 {
            problems.push("The copy size cap is zero.".to_string());
        }
        problems
    }

    /// The copy size cap in bytes.
    pub fn copy_size_cap_bytes(&self) -> u64 {
        self.copy_size_cap_mib.saturating_mul(1024 * 1024)
    }
}

/// One setting as Settings shows it: its key, label, default and help sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingHelp {
    /// The stable key the limits registry files it under.
    pub key: &'static str,
    /// The row label.
    pub label: &'static str,
    /// The default, as Settings shows it.
    pub default: String,
    /// The sentence under the row.
    pub help: &'static str,
}

/// Every container runner setting with its default and help text, in the order Settings shows
/// them.
pub fn setting_help() -> Vec<SettingHelp> {
    vec![
        SettingHelp {
            key: "container.command",
            label: "Container command",
            default: DEFAULT_CONTAINER_COMMAND.to_string(),
            help: "The Docker-compatible command line client tests run with: docker (OrbStack, \
                   Colima or Docker Desktop), podman or nerdctl.",
        },
        SettingHelp {
            key: "container.install_timeout",
            label: "Install timeout",
            default: format!("{} minutes", DEFAULT_INSTALL_TIMEOUT.as_secs() / 60),
            help: "How long installing the client's dependencies may take. Install is the only \
                   step with network.",
        },
        SettingHelp {
            key: "container.test_timeout",
            label: "Test timeout",
            default: format!("{} minutes", DEFAULT_TEST_TIMEOUT.as_secs() / 60),
            help: "How long the client's build, and then its tests, may each take. Both run \
                   with no network.",
        },
        SettingHelp {
            key: "container.output_cap",
            label: "Output size cap",
            default: format!("{} MiB", DEFAULT_OUTPUT_CAP_BYTES / (1024 * 1024)),
            help: "How much of each step's output is kept. The end of the output is kept, \
                   because that is where the failing test is.",
        },
        SettingHelp {
            key: "container.memory_cap",
            label: "Container memory cap",
            default: format!("{DEFAULT_MEMORY_CAP_MIB} MiB"),
            help: "The memory one container may use.",
        },
        SettingHelp {
            key: "container.cpu_cap",
            label: "Container CPU cap",
            default: DEFAULT_CPU_CAP.to_string(),
            help: "The CPUs one container may use.",
        },
        SettingHelp {
            key: "container.process_limit",
            label: "Container process limit",
            default: DEFAULT_PROCESS_LIMIT.to_string(),
            help: "The most processes one container may run at once, so a runaway test cannot \
                   stall the container engine.",
        },
        SettingHelp {
            key: "container.copy_size_cap",
            label: "Copy size cap",
            default: show_mib(DEFAULT_COPY_SIZE_CAP_MIB),
            help: "The most the copy of the client's code may hold while a step runs. A step \
                   that writes past it is stopped, and the check could not run.",
        },
    ]
}

/// A size in MiB as Settings and sentences show it: whole GiB when it is whole GiB.
pub fn show_mib(mib: u64) -> String {
    if mib >= 1024 && mib.is_multiple_of(1024) {
        format!("{} GiB", mib / 1024)
    } else {
        format!("{mib} MiB")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_usable() {
        assert!(ContainerRunnerSettings::default().problems().is_empty());
    }

    #[test]
    fn every_unusable_setting_is_named() {
        let s = ContainerRunnerSettings {
            container_command: "  ".to_string(),
            install_timeout: Duration::ZERO,
            test_timeout: Duration::ZERO,
            output_cap_bytes: 0,
            memory_cap_mib: 64,
            cpu_cap: 0,
            process_limit: 0,
            copy_size_cap_mib: 0,
        };
        let problems = s.problems();
        assert_eq!(problems.len(), 8, "{problems:?}");
        assert!(problems[0].contains("container command"));
        assert!(problems[4].contains("256 MiB"));
        assert!(problems[6].contains("process limit"), "{problems:?}");
        assert!(problems[7].contains("copy size cap"), "{problems:?}");
    }

    #[test]
    fn the_smallest_memory_cap_is_accepted() {
        let s = ContainerRunnerSettings {
            memory_cap_mib: MIN_MEMORY_CAP_MIB,
            ..ContainerRunnerSettings::default()
        };
        assert!(s.problems().is_empty(), "{:?}", s.problems());
    }

    #[test]
    fn a_command_with_arguments_is_refused() {
        let s = ContainerRunnerSettings {
            container_command: "docker --context other".to_string(),
            ..ContainerRunnerSettings::default()
        };
        assert!(s.problems()[0].contains("one program name"));
    }

    #[test]
    fn every_setting_has_a_default_and_help() {
        let help = setting_help();
        assert_eq!(help.len(), 8);
        for row in &help {
            assert!(!row.default.is_empty(), "{}", row.key);
            assert!(!row.help.is_empty(), "{}", row.key);
            assert!(!row.help.contains('\u{2014}'), "no em dash: {}", row.key);
        }
        assert_eq!(help[1].default, "10 minutes");
        assert_eq!(help[3].default, "1 MiB");
        assert_eq!(DEFAULT_OUTPUT_CAP_BYTES, 1_048_576);
        assert_eq!(help[2].default, "15 minutes");
        assert_eq!(help[6].key, "container.process_limit");
        assert_eq!(help[6].default, "512");
        assert_eq!(help[7].key, "container.copy_size_cap");
        assert_eq!(help[7].default, "10 GiB");
        assert_eq!(DEFAULT_COPY_SIZE_CAP_MIB, 10 * 1024);
    }
}
