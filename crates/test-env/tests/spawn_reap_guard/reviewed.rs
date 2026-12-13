//! The reviewed list: production functions that build a `tokio::process::Command` WITHOUT
//! setting `kill_on_drop(true)` themselves, each with the reason it is still reaped. Functions
//! that set the flag pass on their own and are not listed.
//!
//! Adding an entry is a review decision: name the helper or owner that reaps the child, and say
//! why in `why`. The guard re-checks every entry's evidence on each run (the helper still sets
//! the flag, the owner still has its `Drop`) and fails on an entry whose site is gone.

/// How a listed construction is reaped.
#[derive(Debug, Clone, Copy)]
pub enum Verdict {
    /// The function hands the command to `func` in `file`, which sets `kill_on_drop(true)`
    /// before it spawns (directly, or through one function of its own file).
    Helper {
        file: &'static str,
        func: &'static str,
    },
    /// The function sets `kill_on_drop(false)` on purpose: `owner`'s `Drop` (in the same file)
    /// terminates the child itself.
    OwnerDrop { owner: &'static str },
    /// The function builds ONE command whose program is picked in a `match`, so the
    /// constructions outnumber the single `kill_on_drop(true)` that covers them all.
    OneFlagForArms,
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

/// The deadline-bounded `--version` probe (#801): `run_version_probe` sets the flag and gives up
/// at the deadline by dropping the wait.
const VERSION_PROBE: Verdict = Verdict::Helper {
    file: "crates/checks/src/version_probe.rs",
    func: "run_version_probe",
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
    Reviewed {
        file: "crates/llm/src/llm/cli_run.rs",
        func: "build_cli_command",
        verdict: Verdict::OneFlagForArms,
        why: "one claude command whose program is the clean room's own or the shared lookup",
    },
    Reviewed {
        file: "crates/preview/src/process.rs",
        func: "spawn",
        verdict: Verdict::OwnerDrop {
            owner: "PreviewServer",
        },
        why: "dx serve must get SIGTERM first so it stops its own cargo and rustc children; \
              PreviewServer's Drop sends it, then SIGKILL",
    },
];
