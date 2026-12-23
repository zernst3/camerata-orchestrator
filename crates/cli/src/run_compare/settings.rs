//! The settings a run was made with, as far as it records them. Two runs are a baseline only when
//! these are equal: what they differ in then comes from the answers and from nothing else.

use camerata_server::run_store::RunOrigin;
use serde_json::Value;

use super::load::LoadedRun;

/// What a run says about one setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    Is(String),
    /// Nothing, or not enough to compare it, with the reason.
    Unknown(&'static str),
}

const NOT_RECORDED: &str = "not recorded by";
const UNCOMMITTED: &str = "not known for";

fn word(value: &str) -> Recorded {
    if value.trim().is_empty() {
        Recorded::Unknown(NOT_RECORDED)
    } else {
        Recorded::Is(value.to_string())
    }
}

fn on(value: bool) -> Recorded {
    Recorded::Is(if value { "on" } else { "off" }.to_string())
}

/// The build that made the run: its version and commit. A build with uncommitted changes is
/// unknown, because two of them at one commit need not be the same.
pub fn build(run: &LoadedRun) -> Recorded {
    match &run.report.provenance.scanned_with {
        Some(b) if b.dirty => Recorded::Unknown(UNCOMMITTED),
        Some(b) if b.commit.is_some() => Recorded::Is(b.readme_label()),
        _ => Recorded::Unknown(NOT_RECORDED),
    }
}

/// The builds that ran the automatic checks again after the run, or `none`.
pub fn later_builds(run: &LoadedRun) -> Recorded {
    let builds: Vec<String> = run
        .record
        .reruns
        .iter()
        .map(|r| r.deterministic_build.short_commit().unwrap_or_default())
        .collect();
    if builds.iter().any(String::is_empty) {
        Recorded::Unknown(NOT_RECORDED)
    } else if run
        .record
        .reruns
        .iter()
        .any(|r| r.deterministic_build.dirty)
    {
        Recorded::Unknown(UNCOMMITTED)
    } else if builds.is_empty() {
        Recorded::Is("none".to_string())
    } else {
        Recorded::Is(builds.join(", "))
    }
}

/// Every setting, always in the same order. The rule library, the selected rules, their texts and
/// the inspected code are not here: [`super::check`] refuses runs that differ in them.
pub fn settings(run: &LoadedRun) -> Vec<(&'static str, Recorded)> {
    let (record, provenance) = (&run.record, &run.report.provenance);
    let (m, pin) = (&record.models, record.pin.as_ref());
    let pinned = |model: Option<&String>| model.map_or(word(""), |m| word(m));
    // An option of the command line. One that was not given is not in the record's arguments, or
    // empty there: the run used the default. A run started in the app keeps other arguments, which
    // do not say these.
    let given = |path: &str| {
        if record.origin != RunOrigin::Cli {
            return Recorded::Unknown(NOT_RECORDED);
        }
        let value = record.args.pointer(path).unwrap_or(&Value::Null);
        Recorded::Is(match value {
            Value::Null | Value::Bool(false) => "the default".to_string(),
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
    };
    vec![
        ("backend", word(&m.backend)),
        ("mode", word(&m.mode)),
        ("finder", word(&m.finder)),
        (
            "finder model",
            if m.finder == "engine" {
                Recorded::Is("none".to_string())
            } else {
                word(&m.finder_model)
            },
        ),
        ("rule index", on(m.finder_rule_index)),
        ("audit model", word(&m.audit)),
        ("calibration model", word(&m.calibration)),
        ("fix model", word(&m.fix)),
        ("group review model", word(&m.group_review)),
        (
            "clone judge model",
            pinned(pin.map(|p| &p.clone_judge_model)),
        ),
        ("rule fit model", pinned(pin.map(|p| &p.rule_fit_model))),
        ("duplicate check model", given("/dup_check_model")),
        (
            "efficiency measures",
            run.report
                .ledger
                .efficiency()
                .map_or(Recorded::Unknown(NOT_RECORDED), |e| {
                    let off = e.disabled();
                    Recorded::Is(if off.is_empty() {
                        "all on".to_string()
                    } else {
                        format!("off: {}", off.join(", "))
                    })
                }),
        ),
        ("thorough", on(provenance.thorough)),
        ("deep", on(provenance.deep)),
        ("consensus", given("/consensus")),
        ("forced pieces", given("/finder/force_pieces")),
        ("escalation rate", given("/escalation_rate")),
        ("escalation floor", given("/escalation_floor")),
        ("client tools", given("/run_client_tooling")),
        ("build", build(run)),
        ("build that ran the checks again", later_builds(run)),
    ]
}

/// Whether both runs were made by one build, checks run again included. `false` when either does
/// not say.
pub fn one_build(a: &LoadedRun, b: &LoadedRun) -> bool {
    let same =
        |x: Recorded, y: Recorded| matches!((x, y), (Recorded::Is(x), Recorded::Is(y)) if x == y);
    same(build(a), build(b)) && same(later_builds(a), later_builds(b))
}

/// The settings in which two runs differ, or that one of them does not record, one phrase each:
/// `backend (cli and api)`, `rule fit model (not recorded by run 2)`.
pub fn differences(a: &LoadedRun, b: &LoadedRun) -> Vec<String> {
    settings(a)
        .into_iter()
        .zip(settings(b))
        .filter_map(|((name, x), (_, y))| match (x, y) {
            (Recorded::Is(x), Recorded::Is(y)) if x == y => None,
            (Recorded::Is(x), Recorded::Is(y)) => Some(format!("{name} ({x} and {y})")),
            (x, y) => {
                let unknown: Vec<(&str, usize)> = [(x, a.number), (y, b.number)]
                    .into_iter()
                    .filter_map(|(value, run)| match value {
                        Recorded::Unknown(why) => Some((why, run)),
                        Recorded::Is(_) => None,
                    })
                    .collect();
                let runs: Vec<String> = unknown.iter().map(|(_, n)| format!("run {n}")).collect();
                let changed = unknown.iter().any(|(why, _)| *why == UNCOMMITTED);
                Some(format!(
                    "{name} ({} {}{})",
                    if changed { UNCOMMITTED } else { NOT_RECORDED },
                    runs.join(" and "),
                    if changed {
                        ": it had uncommitted changes"
                    } else {
                        ""
                    }
                ))
            }
        })
        .collect()
}
