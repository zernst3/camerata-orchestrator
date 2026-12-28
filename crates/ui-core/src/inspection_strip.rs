//! What the strip of the Inspection screen, the run chip and the notice line say (#1597, #1514,
//! navigation plan A4).
//!
//! The strip has four slots, always in this order: Status, Cost, Start and Export. Everything here
//! is worked out from plain facts the screen hands in. What there is to say about the run itself
//! comes from the one [`Run`] in all of them, so the slots, the chip and the notice line cannot
//! disagree about it. What a slot or a button opens is for the screen that draws it.

use crate::readiness::ProjectReadiness;
use crate::run_figures::NOT_RECORDED;
use crate::scan::inspection_run::{ChecksToRun, RunFigure, DETERMINISTIC_ONLY_ESTIMATE};
use crate::source::format_date;
use crate::tree::thousands;

mod from_server;
mod from_session;
mod notices;

pub use from_server::ServerRun;
pub use from_session::{session_chip, Session};
pub use notices::{in_order, notice_line, Notice, NoticeLine, RunNotice};

/// How far a run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    pub done: usize,
    /// 0 while the run has not said how many parts it has.
    pub total: usize,
}

impl Parts {
    /// "14 of 40 parts", or `None` while the total is not known.
    fn text(self) -> Option<String> {
        (self.total > 0).then(|| {
            format!(
                "{} of {}",
                thousands(self.done.min(self.total)),
                count(self.total, "part", "parts")
            )
        })
    }

    /// The width of the bar, or `None` while the total is not known. Only a run with every part
    /// done fills it.
    fn percent(self) -> Option<u8> {
        let share = (self.done.min(self.total) * 100).checked_div(self.total)?;
        u8::try_from(share).ok()
    }
}

/// The inspection on screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    /// The project has no inspection yet.
    NotRun,
    Running {
        parts: Parts,
        spent_usd: f64,
        /// The limit this run was started with. `None` is no limit.
        limit_usd: Option<f64>,
    },
    /// Stopped at its spend limit, waiting for a person.
    Paused {
        parts: Parts,
        spent_usd: f64,
        limit_usd: Option<f64>,
    },
    /// Ended before every part ran: the person stopped it, its limit or an outage ended it or the
    /// app went away in the middle. The server cannot always tell these apart, so they are one
    /// state. What was finished is kept.
    Stopped {
        parts: Parts,
        /// `None` when the run recorded no cost.
        cost_usd: Option<f64>,
        /// Whether this app can go on with it
        /// ([`resumable_here`](crate::saved_inspections::SavedInspection::resumable_here)).
        can_resume: bool,
    },
    /// Ended without a result because something in it failed.
    Failed {
        /// The text the server gave.
        reason: String,
        /// `None` when the run recorded no cost.
        cost_usd: Option<f64>,
    },
    /// Ended with a result.
    Finished {
        /// When it ended (RFC 3339).
        at: String,
        cost_usd: Option<f64>,
        completeness: Completeness,
        /// The files the inspection did not read: too large, generated, excluded and the like.
        /// They are left out on purpose, so the run still counts as finished. `None` when the run
        /// did not record it.
        files_not_read: Option<u64>,
    },
}

/// The results the Export slot speaks of: the latest inspection of the project that saved a report.
/// That need not be the run on screen. After a second run that was stopped, failed or crashed
/// before it saved one, the first is still the latest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Results {
    /// When that inspection ended (RFC 3339).
    pub at: String,
    /// Whether it did everything it was started for. No client package can be built from one that
    /// did not.
    pub complete: bool,
    /// How many decisions the client package still waits for. `None` when that could not be read.
    pub held: Option<usize>,
}

/// Whether an inspection did everything it was started for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completeness {
    Complete,
    /// Something did not run. No client package can be built from it.
    Incomplete {
        /// The parts that did not finish. 0 when what is missing is not counted in parts.
        missing_parts: usize,
        total_parts: usize,
    },
}

/// Something that has to be done before an inspection can start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    NoRepository,
    NotLinked,
    SourceDeleted,
    /// A line in Excluded by agreement matches no file or cannot be checked.
    Exclusions,
    NoRules,
}

impl Hold {
    /// What is missing, for the slot.
    fn missing(self) -> &'static str {
        match self {
            Self::NoRepository => "a repository",
            Self::NotLinked => "every repository linked",
            Self::SourceDeleted => "source code",
            Self::Exclusions => "a look at the excluded files",
            Self::NoRules => "rules",
        }
    }

    /// What to do about it, for the list of holds.
    pub fn text(self) -> &'static str {
        match self {
            Self::NoRepository => "Add a repository.",
            Self::NotLinked => "Link every repository to its folder on this machine.",
            Self::SourceDeleted => "The source of a repository was deleted. Fetch it again.",
            Self::Exclusions => {
                "A line in Excluded by agreement matches no file or cannot be checked. Correct it."
            }
            Self::NoRules => "Choose at least one rule.",
        }
    }
}

/// What decides whether an inspection can start.
#[derive(Clone, Copy, Debug)]
pub struct StartFacts {
    pub repos: usize,
    /// Whether the repositories are on this machine. `None` while that is still being checked: it
    /// holds nothing on a guess.
    pub readiness: Option<ProjectReadiness>,
    /// A repository to inspect has no source on this machine any more
    /// ([`scan_block_for`](crate::readiness::scan_block_for)).
    pub source_deleted: bool,
    /// The check of the excluded files holds the start
    /// ([`OverLimitBlock::blocks`](crate::readiness::OverLimitBlock::blocks)).
    pub exclusions_hold: bool,
    /// How many rules are chosen.
    pub rules: usize,
}

/// Everything that holds the start, in the order a person would put it right.
pub fn holds(facts: &StartFacts) -> Vec<Hold> {
    let has_repos = facts.repos > 0;
    let not_linked = facts.readiness.is_some_and(ProjectReadiness::is_paused);
    [
        (!has_repos, Hold::NoRepository),
        (has_repos && not_linked, Hold::NotLinked),
        (has_repos && facts.source_deleted, Hold::SourceDeleted),
        (has_repos && facts.exclusions_hold, Hold::Exclusions),
        (facts.rules == 0, Hold::NoRules),
    ]
    .into_iter()
    .filter_map(|(holds, hold)| holds.then_some(hold))
    .collect()
}

/// What holds "Run what remains": the source has to be on this machine. The rules and the excluded
/// files are the ones the saved run started with, so they hold nothing.
pub fn resume_holds(facts: &StartFacts) -> Vec<Hold> {
    holds(facts)
        .into_iter()
        .filter(|hold| match hold {
            Hold::NoRepository | Hold::NotLinked | Hold::SourceDeleted => true,
            Hold::Exclusions | Hold::NoRules => false,
        })
        .collect()
}

/// What the four slots are worked out from.
#[derive(Clone, Debug)]
pub struct StripFacts<'a> {
    pub run: &'a Run,
    /// The results there are, or `None` when no inspection of the project has saved a report. With
    /// `read_only` they are the ones of the inspection on screen.
    pub results: Option<Results>,
    /// The inspection on screen is an earlier one, opened read only. Never the latest with results:
    /// that one can be decided.
    pub read_only: bool,
    /// What the next run is expected to cost. `None` until it is worked out.
    pub estimate: Option<RunFigure>,
    /// The checks the next run makes.
    pub checks: ChecksToRun,
    /// The spend limit of the next run. `None` is no limit.
    pub limit_usd: Option<f64>,
    /// What holds the next run ([`holds`]).
    pub holds: &'a [Hold],
}

/// One slot: what it says and the smaller line under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub value: String,
    pub detail: Option<String>,
}

impl Slot {
    fn new(value: impl Into<String>, detail: Option<String>) -> Self {
        Self {
            value: value.into(),
            detail,
        }
    }
}

/// The strip, left to right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strip {
    pub status: Slot,
    /// The bar in the Status slot, in percent, while a run is going or paused.
    pub progress: Option<u8>,
    pub cost: Slot,
    pub start: Slot,
    pub export: Slot,
}

/// The four slots.
pub fn strip(facts: &StripFacts) -> Strip {
    Strip {
        status: status(facts.run),
        progress: match facts.run {
            Run::Running { parts, .. } | Run::Paused { parts, .. } => parts.percent(),
            Run::NotRun | Run::Stopped { .. } | Run::Failed { .. } | Run::Finished { .. } => None,
        },
        cost: cost(facts),
        start: start(facts),
        export: export(facts),
    }
}

/// The chip on every screen while an inspection runs, waits at its spend limit or failed (#1514).
pub fn run_chip(run: &Run) -> Option<String> {
    match run {
        Run::Running { parts, .. } => Some(match parts.text() {
            Some(parts) => format!("Inspection running: {parts}"),
            None => "Inspection starting".to_string(),
        }),
        Run::Paused { .. } => Some(PAUSED.to_string()),
        Run::Failed { .. } => Some("Inspection failed".to_string()),
        Run::NotRun | Run::Stopped { .. } | Run::Finished { .. } => None,
    }
}

/// The Status slot and the chip say this in the same words.
const PAUSED: &str = "Paused at the spend limit";

fn status(run: &Run) -> Slot {
    let with = |parts: &Parts| {
        let word = run.word();
        let value = parts.text().map(|parts| format!("{word}, {parts}"));
        value.unwrap_or_else(|| word.to_string())
    };
    match run {
        Run::Running { parts, .. } if parts.total == 0 => Slot::new("Starting", None),
        Run::Running { parts, .. } | Run::Stopped { parts, .. } => Slot::new(with(parts), None),
        Run::Paused { parts, .. } => Slot::new(run.word(), parts.text()),
        Run::NotRun | Run::Failed { .. } => Slot::new(run.word(), None),
        Run::Finished {
            at,
            completeness,
            files_not_read,
            ..
        } => {
            let detail = match *completeness {
                Completeness::Complete => finished(at, *files_not_read),
                Completeness::Incomplete {
                    missing_parts,
                    total_parts,
                } => (missing_parts > 0).then(|| {
                    format!(
                        "{} of {} missing",
                        thousands(missing_parts),
                        count(total_parts.max(missing_parts), "part", "parts")
                    )
                }),
            };
            Slot::new(run.word(), detail)
        }
    }
}

/// "24 Dec 2026, 12 files not read": the date, and the files that were left out if there are any.
fn finished(at: &str, files_not_read: Option<u64>) -> Option<String> {
    let files = match files_not_read {
        Some(0) => None,
        Some(n) => Some(format!(
            "{} not read",
            count(usize::try_from(n).unwrap_or(usize::MAX), "file", "files")
        )),
        None => Some(format!("files not read: {NOT_RECORDED}")),
    };
    let date = Some(format_date(at)).filter(|date| !date.is_empty());
    let parts: Vec<String> = date.into_iter().chain(files).collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn cost(facts: &StripFacts) -> Slot {
    match facts.run {
        Run::NotRun if !facts.checks.uses_a_model() => Slot::new(DETERMINISTIC_ONLY_ESTIMATE, None),
        Run::NotRun => Slot::new(
            facts.estimate.map_or_else(
                || "No estimate yet".to_string(),
                |figure| capitalized(&figure.words()),
            ),
            Some(capitalized(&limit(facts.limit_usd))),
        ),
        Run::Running {
            spent_usd,
            limit_usd,
            ..
        }
        | Run::Paused {
            spent_usd,
            limit_usd,
            ..
        } => Slot::new(
            format!("{} spent", money(*spent_usd)),
            Some(capitalized(&limit(*limit_usd))),
        ),
        Run::Stopped { cost_usd, .. }
        | Run::Failed { cost_usd, .. }
        | Run::Finished { cost_usd, .. } => {
            Slot::new(cost_usd.map_or("Not recorded".to_string(), money), None)
        }
    }
}

fn start(facts: &StripFacts) -> Slot {
    if facts.read_only {
        return Slot::new("Read only", Some("An earlier inspection".to_string()));
    }
    let button = match facts.run {
        Run::Running { .. } => return Slot::new("Running", None),
        Run::Paused { .. } => return Slot::new("Paused", None),
        Run::NotRun => "Inspect",
        Run::Stopped { .. } | Run::Failed { .. } | Run::Finished { .. } => "Inspect again",
    };
    if !facts.holds.is_empty() {
        let missing: Vec<&str> = facts.holds.iter().map(|h| h.missing()).collect();
        return Slot::new(
            count(missing.len(), "hold", "holds"),
            Some(capitalized(&missing.join(", "))),
        );
    }
    let checks = facts.checks.label();
    let this_run = if facts.checks.uses_a_model() {
        format!("{checks}, {}", limit(facts.limit_usd))
    } else {
        checks.to_string()
    };
    Slot::new(button, Some(this_run))
}

/// Status, Cost and Start speak of the run, this one of the results there are. While they may be of
/// another inspection, it says of which.
fn export(facts: &StripFacts) -> Slot {
    match (&facts.results, facts.run) {
        (Some(results), Run::Finished { .. }) => export_of(results, None),
        (Some(results), _) => {
            let date = format_date(&results.at);
            let whose = if date.is_empty() {
                "an earlier inspection".to_string()
            } else {
                format!("the inspection of {date}")
            };
            export_of(results, Some(&whose))
        }
        (None, Run::Finished { .. }) => not_known(),
        (None, Run::Running { .. } | Run::Paused { .. }) => Slot::new("After the run", None),
        (None, Run::NotRun | Run::Stopped { .. } | Run::Failed { .. }) => {
            Slot::new("Nothing to export yet", None)
        }
    }
}

/// Clear only when it is certain: complete, read and nothing waiting. `whose` names the inspection
/// when it may not be the run on screen.
fn export_of(results: &Results, whose: Option<&str>) -> Slot {
    let detail = if results.complete {
        whose.map(|whose| format!("From {whose}"))
    } else {
        let whose = whose.unwrap_or("the inspection");
        Some(capitalized(&format!("{whose} is incomplete")))
    };
    match results.held {
        Some(0) if results.complete => Slot::new("Clear", detail),
        Some(0) => Slot::new("Held", detail),
        Some(n) => Slot::new(format!("{} held", thousands(n)), detail),
        None => not_known(),
    }
}

fn not_known() -> Slot {
    Slot::new(
        "Not known",
        Some("The held work could not be read".to_string()),
    )
}

/// "limit $50.00" or "no limit".
fn limit(usd: Option<f64>) -> String {
    usd.map_or("no limit".to_string(), |usd| {
        format!("limit {}", money(usd))
    })
}

fn money(usd: f64) -> String {
    if usd > 0.0 && usd < 0.01 {
        "<$0.01".to_string()
    } else {
        format!("${usd:.2}")
    }
}

/// "1 part", "1,204 parts".
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", thousands(n), if n == 1 { one } else { many })
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + chars.as_str()
    })
}

#[cfg(test)]
mod tests;
