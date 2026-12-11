//! The inventory of every limit-like constant in the console's run code (#673, round 2): each is
//! either registered as a setting or classified as not a console limit, with the reason. The
//! guard test (`guard_tests.rs`) scans the console crates and fails on a constant this list does
//! not name, so a new one is classified before it lands.

use super::LimitKey;

/// How one constant is classified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Class {
    /// It is the default of, or stands in for, this registered setting.
    Registered(LimitKey),
    /// A number the console uses as a limit that has no setting yet: the story that makes it
    /// one, and what it limits.
    KnownDebt {
        story: &'static str,
        what: &'static str,
    },
    /// Not a limit the owner sets: why.
    NotConsoleLimit(&'static str),
}

/// One classified constant (or, for a known debt that is not a constant, the text that holds
/// the number).
#[derive(Debug, Clone, Copy)]
pub(super) struct Entry {
    /// The file, from the workspace root.
    pub file: &'static str,
    /// The constant's name, or the text that holds the number.
    pub name: &'static str,
    pub class: Class,
}

/// Where the inventory looks: the console crates and the server's run paths.
pub(super) const SCOPE: &[&str] = &[
    "crates/agent/src",
    "crates/gateway/src",
    "crates/fleet/src",
    "crates/app-core/src",
    "crates/server/src/api_agent_driver.rs",
    "crates/server/src/api_agent_driver",
    "crates/server/src/dev_implement_run.rs",
    "crates/server/src/run_engine.rs",
    "crates/server/src/run_engine",
    "crates/server/src/live_fleet.rs",
    "crates/server/src/run.rs",
    "crates/server/src/run_target.rs",
    "crates/server/src/routes/runs.rs",
    "crates/server/src/routes/project_limits.rs",
    "crates/server/src/orchestrator_message.rs",
    "crates/server/src/investigation_run.rs",
    "crates/server/src/update_branch_run.rs",
    "crates/server/src/pr_resolve_run.rs",
    "crates/server/src/stall_sweep.rs",
    "crates/server/src/checkpoint.rs",
    "crates/server/src/escalation.rs",
    "crates/server/src/model_tier.rs",
    "crates/server/src/rate_limit.rs",
];

const SIZE_OF_ONE_FIELD: &str = "A size bound on one text field an agent files (a decision's \
     label, text or options), so one answer cannot flood the decisions store or the screen; not a \
     limit on work.";
const ENV_NAME: &str = "The name of an environment variable that carries the delegation depth \
     to a child gateway; it holds no number.";
const WAIT_BACKSTOP: &str = "A backstop on how long a caller waits for a run's end signal before \
     it stops waiting; the run itself is not stopped or limited by it.";
const FINDER_TRANSPORT: &str = "A network timeout on one HTTP call of the agent finder (a \
     transport bound for a reply that never comes); not a limit on the finder's work.";

/// Every limit-like constant in [`SCOPE`], classified, and the known debts that are not
/// constants (a literal or a project field).
pub(super) const INVENTORY: &[Entry] = &[
    // ── Registered ──
    Entry {
        file: "crates/agent/src/lib.rs",
        name: "DEFAULT_AGENT_TOTAL_TIMEOUT_SECS",
        // A governed run hands each CLI agent the project's CLI time; this is the ceiling of a
        // CLI agent started with no run (and the CLI time default, kept equal by a test).
        class: Class::Registered(LimitKey::CliTimeMinutes),
    },
    Entry {
        file: "crates/app-core/src/project.rs",
        name: "pub fn default_max_iterations",
        // The Loop guard's default (1), stored as the project's `max_iterations` and read through
        // the Loop guard row of Limits (PO ruling on #673).
        class: Class::Registered(LimitKey::LoopGuard),
    },
    // ── Known debt: numbers the console uses as limits, with no setting yet ──
    Entry {
        file: "crates/gateway/src/delegate.rs",
        name: "DEFAULT_MAX_DEPTH",
        class: Class::KnownDebt {
            story: "#664",
            what: "How deep agents may delegate: 1, a lead and its children.",
        },
    },
    Entry {
        file: "crates/server/src/api_agent_driver.rs",
        name: "max_depth: 1",
        class: Class::KnownDebt {
            story: "#664",
            what: "The delegation depth the API lead's orchestrator config is built with (the \
                   same 1 as the gateway's default).",
        },
    },
    // ── Not console limits ──
    Entry {
        file: "crates/gateway/src/delegate.rs",
        name: "DELEGATE_DEPTH_ENV",
        class: Class::NotConsoleLimit(ENV_NAME),
    },
    Entry {
        file: "crates/gateway/src/delegate.rs",
        name: "DELEGATE_MAX_DEPTH_ENV",
        class: Class::NotConsoleLimit(ENV_NAME),
    },
    Entry {
        file: "crates/fleet/src/orchestrator.rs",
        name: "DELEGATE_DEPTH_ENV",
        class: Class::NotConsoleLimit(ENV_NAME),
    },
    Entry {
        file: "crates/app-core/src/launchd_entry.rs",
        name: "MAX_CHECK_INTERVAL_MINUTES",
        class: Class::NotConsoleLimit(
            "The largest scheduled-check interval whose seconds still fit the number launchd \
             takes, so a longer one is refused instead of wrapping; a representable bound, not \
             a limit on work.",
        ),
    },
    Entry {
        file: "crates/app-core/src/launchd_drift.rs",
        name: "ESCAPES",
        class: Class::NotConsoleLimit(
            "The five XML entities the drift check unescapes when it reads the program path out \
             of the scheduler entry; a lookup table, not a limit (the name holds CAP).",
        ),
    },
    Entry {
        file: "crates/app-core/src/schedule_history.rs",
        name: "MAX_LEN",
        class: Class::NotConsoleLimit(
            "The longest release tag the schedule history accepts (255 bytes), a size bound on \
             one text field; not a limit on work.",
        ),
    },
    Entry {
        file: "crates/app-core/src/routine.rs",
        name: "ROUTINE_RUN_HISTORY_CAP",
        class: Class::NotConsoleLimit(
            "How many past runs a routine's history keeps for display; a storage size, not a \
             limit on work.",
        ),
    },
    Entry {
        file: "crates/server/src/api_agent_driver.rs",
        name: "MAX_WRITE_BYTES",
        class: Class::NotConsoleLimit(
            "A guard against one malformed write of more than 2 MiB in a single tool call (no \
             source file is that large); a safety bound on one call, not a limit on work.",
        ),
    },
    Entry {
        file: "crates/server/src/api_agent_driver.rs",
        name: "MAX_READ_OUTPUT_BYTES",
        class: Class::NotConsoleLimit(
            "How much of one read tool's output goes back to the model in one call, so a huge \
             file cannot fill the context window; the agent reads the rest in more calls.",
        ),
    },
    Entry {
        file: "crates/server/src/api_agent_driver/anthropic_wire.rs",
        name: "AGENT_MAX_OUTPUT_TOKENS",
        class: Class::NotConsoleLimit(
            "The runaway guard on one model reply of an agent turn; a reply that finishes \
             costs what it wrote, so it is not a budget.",
        ),
    },
    Entry {
        file: "crates/server/src/api_agent_driver/anthropic_wire.rs",
        name: "FINDER_TOTAL_TIMEOUT",
        class: Class::NotConsoleLimit(FINDER_TRANSPORT),
    },
    Entry {
        file: "crates/server/src/api_agent_driver/anthropic_wire.rs",
        name: "FINDER_CONNECT_TIMEOUT",
        class: Class::NotConsoleLimit(FINDER_TRANSPORT),
    },
    Entry {
        file: "crates/server/src/investigation_run.rs",
        name: "MAX_LABEL_CHARS",
        class: Class::NotConsoleLimit(SIZE_OF_ONE_FIELD),
    },
    Entry {
        file: "crates/server/src/investigation_run.rs",
        name: "MAX_TEXT_BYTES",
        class: Class::NotConsoleLimit(SIZE_OF_ONE_FIELD),
    },
    Entry {
        file: "crates/server/src/investigation_run.rs",
        name: "MAX_OPTIONS",
        class: Class::NotConsoleLimit(SIZE_OF_ONE_FIELD),
    },
    Entry {
        file: "crates/server/src/investigation_run.rs",
        name: "MAX_OPTION_CHARS",
        class: Class::NotConsoleLimit(SIZE_OF_ONE_FIELD),
    },
    Entry {
        file: "crates/server/src/investigation_run.rs",
        name: "MAX_OPTION_DESCRIPTION_CHARS",
        class: Class::NotConsoleLimit(SIZE_OF_ONE_FIELD),
    },
    Entry {
        file: "crates/server/src/orchestrator_message.rs",
        name: "EXECUTE_SAFETY_TIMEOUT",
        class: Class::NotConsoleLimit(WAIT_BACKSTOP),
    },
    Entry {
        file: "crates/server/src/routes/runs.rs",
        name: "SAFETY_TIMEOUT",
        class: Class::NotConsoleLimit(WAIT_BACKSTOP),
    },
    Entry {
        file: "crates/server/src/run_engine.rs",
        name: "pub(crate) fn single_pass",
        // `passes: 1` in `RunBudget::single_pass`. Read by no loop: it records the run kinds that
        // have none (the development run's passes come from the Loop guard).
        class: Class::NotConsoleLimit(
            "Records that the PR-resolve, update-branch and investigation runs run their agent \
             once: they have no bounce loop, so no pass is counted against it. The development \
             run's passes are the Loop guard.",
        ),
    },
];
