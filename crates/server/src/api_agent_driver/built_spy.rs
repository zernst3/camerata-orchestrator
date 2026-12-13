//! A test-only record of every driver that was built with a run's controls: who it is (its
//! read-log label), which read log and spend meter it holds and its Agent turns limit. A test builds a lead and a
//! child through the real factories and asks whether they hold the run's handles.

use std::sync::Mutex;

use super::{ApiAgentDriver, ReadLog, SpendMeter};

pub(crate) struct Built {
    pub label: String,
    pub read_log: ReadLog,
    pub spend: SpendMeter,
    pub max_turns: usize,
}

static BUILT: Mutex<Vec<Built>> = Mutex::new(Vec::new());

pub(super) fn record(driver: &ApiAgentDriver) {
    BUILT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(Built {
            label: driver.agent_label.clone(),
            read_log: driver.read_log(),
            spend: driver.spend_meter(),
            max_turns: driver.max_turns(),
        });
}

/// The labels of the built drivers holding `log`, each paired with whether it also holds `meter`.
pub(crate) fn holding(log: &ReadLog, meter: &SpendMeter) -> Vec<(String, bool)> {
    BUILT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .filter(|b| b.read_log.same_log(log))
        .map(|b| (b.label.clone(), b.spend.same_meter(meter)))
        .collect()
}

/// The labels of the built drivers holding `log`, each with the Agent turns limit it was built
/// with.
pub(crate) fn turns_holding(log: &ReadLog) -> Vec<(String, usize)> {
    BUILT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .filter(|b| b.read_log.same_log(log))
        .map(|b| (b.label.clone(), b.max_turns))
        .collect()
}

/// A Claude CLI driver built with a run's controls: who it is, the read log of its run and the
/// CLI turns and CLI time it was built with.
pub(crate) struct BuiltCli {
    pub label: String,
    pub read_log: Option<ReadLog>,
    pub args: Vec<String>,
    pub total_timeout: std::time::Duration,
}

static BUILT_CLI: Mutex<Vec<BuiltCli>> = Mutex::new(Vec::new());

pub(super) fn record_cli(
    driver: &camerata_agent::ClaudeCliDriver,
    controls: &super::DriverControls,
) {
    let role = camerata_core::Role {
        name: "spy".to_string(),
        rule_subset: vec![],
        allowed_paths: vec![],
    };
    BUILT_CLI
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(BuiltCli {
            label: controls
                .agent_label
                .clone()
                .unwrap_or_else(|| "agent".to_string()),
            read_log: controls.read_log.clone(),
            args: driver.build_args(&role),
            total_timeout: driver.total_timeout(),
        });
}

/// The CLI drivers built holding `log`: label, the `--max-turns` value and the CLI time.
pub(crate) fn cli_holding(log: &ReadLog) -> Vec<(String, Option<String>, std::time::Duration)> {
    BUILT_CLI
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .filter(|b| b.read_log.as_ref().is_some_and(|l| l.same_log(log)))
        .map(|b| {
            let turns = b
                .args
                .iter()
                .position(|a| a == "--max-turns")
                .and_then(|i| b.args.get(i + 1).cloned());
            (b.label.clone(), turns, b.total_timeout)
        })
        .collect()
}
