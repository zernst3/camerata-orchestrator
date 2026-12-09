//! `camerata schedule set | show | pause | resume` (#491): the command line over one project's
//! inspection schedule.
//!
//! Every rule is the schedule record's own (`camerata_app_core::inspection_schedule`); this
//! module gathers the live facts, asks the store (`camerata_server::schedules`) and prints the
//! answer. A refusal is one plain sentence on stderr that names the problem and the fix, the
//! command exits 1 and nothing is written.
//!
//! - `set <project> --day D --time HH:MM [--run monthly]`: refused, in this order, for an unknown
//!   project, a time that is not `HH:MM`, a project with no released inspection, the release run
//!   kinds (until #498), a day outside 1 to 28, an unset "Scheduled inspection spend limit" (there
//!   is no limit flag: the limit lives in Settings, This project, Limits) and an API key that
//!   cannot be read without a prompt. The key check runs last and only when everything before it
//!   passed, because it runs the key reader.
//! - `show <project>`: the same summary line the Schedule panel (#500) shows, and the spend limit.
//!   A schedule file that cannot be read is reported and treated as no schedule.
//! - `pause <project>`: needs no check; it stops spend, it never starts it.
//! - `resume <project>`: the same key check as a save.
//!
//! Times are the machine's local time. The command makes no model call and needs no network; the
//! key check keeps only which outcome came back, never the key.

use std::future::Future;
use std::path::PathBuf;

use camerata_api_types::limits::SETTINGS_PLACE;
use camerata_app_core::inspection_schedule::{
    next_due, validate_save, KeyCheck, LocalTime, Refusal, RunKind, ScheduleInput, ScheduleRecord,
    UNREADABLE_SENTENCE,
};
use camerata_server::inspections::{InspectionEntry, InspectionStore};
use camerata_server::project::ProjectStore;
use camerata_server::schedule_facts::{self, SpendLimit};
use camerata_server::schedules::{ScheduleError, ScheduleStore, StoredSchedule};
use chrono::NaiveDateTime;

/// What `show` prints for a project with no schedule: the Schedule panel's own sentence.
pub const NO_SCHEDULE: &str =
    "No schedule. This project is re-inspected only when you click Re-inspect.";

/// The tail of a paused schedule's summary line.
pub const PAUSED: &str = "Paused. Nothing runs and nothing is recorded as missed.";

/// A `--time` that is not `HH:MM`. The form has a time field, so only the command line needs it.
pub const TIME_REFUSAL: &str = "Not saved: type the time as HH:MM, for example 09:00.";

/// `pause` of a project with no schedule.
pub const NOT_PAUSED_NO_SCHEDULE: &str =
    "Not paused: this project has no schedule. Set one with camerata schedule set.";

/// `resume` of a project with no schedule.
pub const NOT_RESUMED_NO_SCHEDULE: &str =
    "Not resumed: this project has no schedule. Set one with camerata schedule set.";

/// Where the command reads and writes: the Camerata data folder (`<data dir>/camerata`).
#[derive(Debug, Clone)]
pub struct ScheduleDirs {
    pub camerata: PathBuf,
}

impl ScheduleDirs {
    /// The real data folder (`CAMERATA_DATA_DIR` moves it).
    pub fn in_data_dir() -> anyhow::Result<Self> {
        camerata_server::app_dirs::camerata_dir()
            .map(|camerata| Self { camerata })
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "no data folder could be found; set CAMERATA_DATA_DIR to the folder that \
                     holds Camerata's data"
                )
            })
    }

    fn schedules(&self) -> ScheduleStore {
        ScheduleStore::at(self.camerata.join(camerata_server::schedules::DIR_NAME))
    }

    /// The project, read now. A project list that is not there is an empty one.
    fn projects(&self) -> ProjectStore {
        ProjectStore::load_or_new(self.camerata.join("projects.json"))
    }

    /// The project's inspections, read now, the way the app opens them.
    fn inspections(&self, project_id: &str) -> Vec<InspectionEntry> {
        InspectionStore::at(self.camerata.join("inspections")).list(project_id)
    }
}

/// What one command printed and whether it was refused (exit 1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    pub stdout: String,
    pub stderr: String,
    pub refused: bool,
}

impl Outcome {
    fn printed(line: impl Into<String>) -> Self {
        Self {
            stdout: format!("{}\n", line.into()),
            ..Self::default()
        }
    }

    fn refused(sentence: impl Into<String>) -> Self {
        Self {
            stderr: format!("{}\n", sentence.into()),
            refused: true,
            ..Self::default()
        }
    }

    fn with_note(mut self, note: &str) -> Self {
        self.stderr.push_str(&format!("Note: {note}\n"));
        self
    }
}

/// `set`'s arguments as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetArgs {
    pub project: String,
    pub run: RunKind,
    pub day: u32,
    pub time: String,
    pub release_tag_pattern: Option<String>,
}

/// The summary line of `record` at `now` (local time), as the Schedule panel shows it.
pub fn summary(record: &ScheduleRecord, now: NaiveDateTime) -> String {
    let monthly = format!("Monthly on day {} at {}", record.day, record.time);
    let release = || {
        format!(
            "after each release matching {}",
            record.release_tag_pattern.as_deref().unwrap_or("")
        )
    };
    let what = match record.kind {
        RunKind::Monthly => monthly,
        RunKind::Both => format!("{monthly} and {}", release()),
        RunKind::AfterEachRelease => {
            let mut text = release();
            text[..1].make_ascii_uppercase();
            text
        }
    };
    if record.paused {
        return format!("{what}. {PAUSED}");
    }
    match next_due(record, now) {
        Some(next) => format!("{what}. Next: {}.", next.format("%Y-%m-%d %H:%M")),
        None => format!("{what}."),
    }
}

/// The spend limit line `show` prints.
pub fn spend_line(limit: &SpendLimit) -> String {
    match limit {
        SpendLimit::Set(dollars) => format!("Spend limit per run: {dollars} US dollars."),
        SpendLimit::NotSet => format!(
            "Spend limit per run: not set. Scheduled inspections do not run until it is set in \
             {SETTINGS_PLACE}."
        ),
        SpendLimit::Unreadable(why) => {
            format!("Spend limit per run: cannot be read. {}", why.sentence)
        }
    }
}

/// The refusal for a project id nobody has, naming the ids there are.
fn unknown_project(id: &str, projects: &ProjectStore) -> String {
    let known: Vec<String> = projects
        .list()
        .iter()
        .map(|p| format!("{} ({})", p.id, p.name))
        .collect();
    if known.is_empty() {
        format!("Not saved: no project has the id {id}. Create the project in the app first.")
    } else {
        format!(
            "Not saved: no project has the id {id}. Use one of these project ids: {}.",
            known.join(", ")
        )
    }
}

/// The sentence for a store change that did not happen. A refusal is the record's own sentence.
fn store_refusal(error: &ScheduleError, no_schedule: &str) -> String {
    match error {
        ScheduleError::Refused(refusal) => refusal.sentence().to_string(),
        ScheduleError::NoSchedule => no_schedule.to_string(),
        ScheduleError::Unreadable => UNREADABLE_SENTENCE.to_string(),
        ScheduleError::Io(e) => format!(
            "Not saved: the schedule file could not be written ({e}). Check that the data folder \
             can be written to, then try again."
        ),
    }
}

/// `camerata schedule set`. `key_check` runs only when every other rule passed.
pub async fn set<F, Fut>(
    dirs: &ScheduleDirs,
    args: SetArgs,
    now: NaiveDateTime,
    key_check: F,
) -> Outcome
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = KeyCheck>,
{
    let projects = dirs.projects();
    let Some(project) = projects.get(&args.project) else {
        return Outcome::refused(unknown_project(&args.project, &projects));
    };
    let Some(time) = LocalTime::parse(&args.time) else {
        return Outcome::refused(TIME_REFUSAL);
    };
    let input = ScheduleInput {
        kind: args.run,
        day: args.day,
        time,
        release_tag_pattern: args.release_tag_pattern,
    };
    let inspections = dirs.inspections(&project.id);
    // Every rule but the key, judged first by the record's own validation, so the key reader
    // runs only for a save that would otherwise go through.
    let before_key = schedule_facts::save_facts(&project, &inspections, KeyCheck::Pass);
    if let Err(refusal) = validate_save(&input, &before_key) {
        let out = Outcome::refused(refusal.sentence());
        return match (refusal, schedule_facts::spend_limit(&project)) {
            (Refusal::SpendLimitNotSet, SpendLimit::Unreadable(why)) => {
                out.with_note(&why.sentence)
            }
            _ => out,
        };
    }
    let facts = schedule_facts::save_facts(&project, &inspections, key_check().await);
    match dirs.schedules().save(&project.id, input, facts).await {
        Ok(record) => Outcome::printed(format!("Saved. {}", summary(&record, now))),
        Err(e) => Outcome::refused(store_refusal(&e, NOT_RESUMED_NO_SCHEDULE)),
    }
}

/// `camerata schedule show`.
pub async fn show(dirs: &ScheduleDirs, project: &str, now: NaiveDateTime) -> Outcome {
    let stored = dirs.schedules().load(project).await;
    let first = match &stored {
        StoredSchedule::Set(record) => summary(record, now),
        StoredSchedule::None => NO_SCHEDULE.to_string(),
        StoredSchedule::Unreadable => UNREADABLE_SENTENCE.to_string(),
    };
    let mut out = Outcome::printed(first);
    if let Some(project) = dirs.projects().get(project) {
        out.stdout
            .push_str(&spend_line(&schedule_facts::spend_limit(&project)));
        out.stdout.push('\n');
    }
    out
}

/// `camerata schedule pause`.
pub async fn pause(dirs: &ScheduleDirs, project: &str, now: NaiveDateTime) -> Outcome {
    match dirs.schedules().pause(project).await {
        Ok(record) => Outcome::printed(summary(&record, now)),
        Err(e) => Outcome::refused(store_refusal(&e, NOT_PAUSED_NO_SCHEDULE)),
    }
}

/// `camerata schedule resume`. `key_check` runs only when there is a schedule to resume.
pub async fn resume<F, Fut>(
    dirs: &ScheduleDirs,
    project: &str,
    now: NaiveDateTime,
    key_check: F,
) -> Outcome
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = KeyCheck>,
{
    let store = dirs.schedules();
    match store.load(project).await {
        StoredSchedule::Set(_) => {}
        StoredSchedule::None => return Outcome::refused(NOT_RESUMED_NO_SCHEDULE),
        StoredSchedule::Unreadable => return Outcome::refused(UNREADABLE_SENTENCE),
    }
    match store.resume(project, key_check().await).await {
        Ok(record) => Outcome::printed(format!("Resumed. {}", summary(&record, now))),
        Err(e) => Outcome::refused(store_refusal(&e, NOT_RESUMED_NO_SCHEDULE)),
    }
}

#[cfg(test)]
#[path = "record_tests.rs"]
mod tests;
