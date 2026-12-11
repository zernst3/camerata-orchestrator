//! The reviewed list: production functions that build a `tokio::process::Command` WITHOUT
//! starting it through the process tree themselves (`spawn_tree`, `output_tree`, `status_tree`
//! from `camerata-process-tree`, #867), each with the reason it is still started that way.
//! Functions that start what they build pass on their own and are not listed.
//!
//! Adding an entry is a review decision: name the helper that starts the command, or mark the
//! function a builder whose callers start it, and say why in `why`. The guard re-checks every
//! entry's evidence on each run (the helper still starts through the tree, every production
//! caller of the builder does, none of them uses a plain start) and fails on an entry whose site
//! is gone.

/// How a listed construction is started through the process tree.
#[derive(Debug, Clone, Copy)]
pub enum Verdict {
    /// The function hands the command to `func` in `file`, which starts it through the tree
    /// (directly, or through one function of its own file) and never with a plain start.
    Helper {
        file: &'static str,
        func: &'static str,
    },
    /// The function returns the command to its callers: every production function in the
    /// workspace that calls it starts through the tree and never with a plain start, and there
    /// is at least one.
    Builder,
}

/// One reviewed function.
#[derive(Debug, Clone, Copy)]
pub struct Reviewed {
    pub file: &'static str,
    pub func: &'static str,
    pub verdict: Verdict,
    pub why: &'static str,
}

const AGENT_HELPER: Verdict = Verdict::Helper {
    file: "crates/agent/src/lib.rs",
    func: "stream_subprocess_with_stdin",
};

/// The deadline-bounded `--version` probe (#801): `run_version_probe` starts it through the tree
/// and gives up at the deadline by dropping the wait.
const VERSION_PROBE: Verdict = Verdict::Helper {
    file: "crates/checks/src/version_probe.rs",
    func: "run_version_probe",
};

const INTAKE_HELPER: Verdict = Verdict::Helper {
    file: "crates/intake/src/engine.rs",
    func: "output_with_prompt",
};

const CHECKS_HELPER: Verdict = Verdict::Helper {
    file: "crates/checks/src/subprocess.rs",
    func: "run_with_heartbeat",
};

pub const REVIEWED: &[Reviewed] = &[
    // Agent starts: left as they are for #663 and #664, which change them.
    Reviewed {
        file: "crates/agent/src/lib.rs",
        func: "build_command",
        verdict: AGENT_HELPER,
        why: "the claude agent start; ClaudeCliDriver::run hands it to the streaming helper",
    },
    Reviewed {
        file: "crates/agent/src/generic.rs",
        func: "build_command",
        verdict: Verdict::Helper {
            file: "crates/agent/src/lib.rs",
            func: "stream_subprocess",
        },
        why: "the generic agent start; GenericCliDriver::run hands it to the streaming helper",
    },
    // The layer-2 checks: each builds its cargo command and hands it to the heartbeat runner.
    Reviewed {
        file: "crates/checks/src/subprocess.rs",
        func: "run_command",
        verdict: CHECKS_HELPER,
        why: "a manifest check command, run through run_with_heartbeat",
    },
    Reviewed {
        file: "crates/checks/src/subprocess.rs",
        func: "run_fmt_check",
        verdict: CHECKS_HELPER,
        why: "cargo fmt --check, run through run_with_heartbeat",
    },
    Reviewed {
        file: "crates/checks/src/subprocess.rs",
        func: "run_clippy",
        verdict: CHECKS_HELPER,
        why: "cargo clippy, run through run_with_heartbeat",
    },
    Reviewed {
        file: "crates/checks/src/subprocess.rs",
        func: "run_test",
        verdict: CHECKS_HELPER,
        why: "cargo test, run through run_with_heartbeat",
    },
    // Version probes, each run through the deadline-bounded probe.
    Reviewed {
        file: "crates/checks/src/manifest_runner.rs",
        func: "version_probe_command",
        verdict: VERSION_PROBE,
        why: "a manifest tool's --version probe",
    },
    Reviewed {
        file: "crates/server/src/pinned_tools.rs",
        func: "first_start_within",
        verdict: VERSION_PROBE,
        why: "a fresh install's first start",
    },
    Reviewed {
        file: "crates/server/src/tool_provisioning.rs",
        func: "eslint_probe",
        verdict: VERSION_PROBE,
        why: "the provisioned eslint's --version probe",
    },
    // The claude calls of the intake crate: each builder hands its command to the one runner
    // that feeds the prompt on stdin.
    Reviewed {
        file: "crates/intake/src/engine.rs",
        func: "build_command",
        verdict: INTAKE_HELPER,
        why: "the lead engineer's planning call, run through output_with_prompt",
    },
    Reviewed {
        file: "crates/intake/src/review.rs",
        func: "build_command",
        verdict: INTAKE_HELPER,
        why: "the refinement review call, run through output_with_prompt",
    },
    Reviewed {
        file: "crates/llm/src/llm/cli_run.rs",
        func: "build_cli_command",
        verdict: Verdict::Helper {
            file: "crates/llm/src/llm/cli_run.rs",
            func: "spawn_cli",
        },
        why: "one claude -p completion; spawn_cli starts it and feeds the prompt",
    },
    // Builders: the command is returned, and every production caller starts it through the
    // tree (or hands it to a function that does).
    Reviewed {
        file: "crates/checks/src/manifest_runner.rs",
        func: "manifest_check_command",
        verdict: Verdict::Builder,
        why: "a manifest check's sh -c; run_manifest_check starts it",
    },
    Reviewed {
        file: "crates/checks/src/container_runner/process.rs",
        func: "bare_command",
        verdict: Verdict::Builder,
        why: "the container command line with only its own environment; run and probe start it",
    },
    Reviewed {
        file: "crates/preview/src/verify.rs",
        func: "cargo_check_command",
        verdict: Verdict::Builder,
        why: "cargo check after an edit; run_check starts it",
    },
    Reviewed {
        file: "crates/server/src/pinned_tools/semgrep.rs",
        func: "python_child",
        verdict: Verdict::Builder,
        why: "venv, pip and the semgrep probe; run_step and the version probe start them",
    },
    Reviewed {
        file: "crates/server/src/scan_tools/invoke.rs",
        func: "tool_process_env",
        verdict: Verdict::Builder,
        why: "every scan tool; run_capture_status_env starts it",
    },
    Reviewed {
        file: "crates/server/src/tool_provisioning.rs",
        func: "npm_process",
        verdict: Verdict::Builder,
        why: "npm for the eslint install and its version probe",
    },
    Reviewed {
        file: "crates/server/src/workspace.rs",
        func: "git_command",
        verdict: Verdict::Builder,
        why: "the crate's one way to start git; every caller starts it with output_tree",
    },
];
