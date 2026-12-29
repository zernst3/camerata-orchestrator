//! Bring a command line inspection into the app for review (#562).
//!
//! `camerata inspect` saves its sealed report in the run's own folder (`report.json`, see
//! [`crate::run_store::REPORT_FILE`], #561). The app's review screens read only the app's own
//! inspection store ([`crate::inspections::InspectionStore`]), so a command line run has to be
//! imported before it can be triaged. This module is that import, in server code so the command
//! line and (later, #279) the app call the same function.
//!
//! # What the import does
//!
//! 1. Reads the run's record (`run.json`) and its saved report, and never writes into the run's
//!    folder: no lock is taken, no record is updated, nothing is created there.
//! 2. Refuses, naming the reason ([`ImportRefusal`]), when the run is neither complete nor held
//!    (every part done, only the client release gate refused the export; see
//!    [`crate::run_store::RunRecord::export_held`]), when a process is working on it, when its
//!    engine pin is missing or does not match the report it holds, when the rules it ran with
//!    cannot be read back from its folder, or when the report file is missing or cannot be read.
//! 3. Finds the app project whose repos are the run's repos (or the one named with `--project`).
//! 4. Hands the report to the app's own store path: [`AppState::prepare_full_inspection`] and
//!    [`AppState::try_record_inspection`], the same steps (restores, patterns, secret sweep,
//!    entry) an app scan goes through. Nothing here repeats them.
//! 5. Does nothing when the run is already in the store: importing twice never creates a second
//!    entry. A rechecked run replaces its entry, or, when that entry was already exported from the
//!    app, is added as a new entry beside it so the exported one stays as released (#646).
//!
//! # The pin check
//!
//! The run's engine pin ([`crate::run_store::engine_pin::EnginePin`]) must be present and name
//! its build, and the report must be the one that build made for this run: its run id and
//! Camerata version match the run's record, and so does its rule selection (below). The build
//! commit is NOT required to be the importing build's: the command line build that ran the
//! inspection may not have the import at all, and the app reads and exports a stored entry with
//! its own build anyway (as it does for its own scans after an update).
//!
//! # The rules the run ran with
//!
//! The import reads the rules from the run's own rule snapshot
//! ([`crate::run_store::rule_snapshot::read_run_dir`], verified against the run's pinned rule
//! digest), never from the library loaded now (#858). The app's review screens and every export
//! read the same snapshot ([`crate::export_rules`]), so a run made days ago imports after the
//! library has gained or changed rules. A run whose snapshot is missing or does not verify is
//! refused with the reason ([`ImportRefusal::RulesNotKept`]); a run saved before snapshots were
//! kept is saved one with `camerata run snapshot-rules` first.
//!
//! # The rule selection
//!
//! The run's record keeps one fingerprint of its rule selection: the ids and directives of the
//! whole selection the run STARTED with ([`crate::scan_cache::directives_fingerprint`], the
//! digest its scan key holds). The scan then drops every rule the rules mark as one a scan cannot
//! assess (`inspectable = false`), so the report's `provenance.audited_rule_ids` lists only the
//! SCANNED part, and its `provenance.rules_fingerprint` is of another kind (ids, repos and each
//! rule's content, for the scan cache; it is not read here, since it cannot be recomputed without
//! each rule's repos). The import rebuilds the started selection
//! ([`crate::onboard::selection::started_selection_matches`]): the scanned ids exactly, plus the
//! never-scanned rules the curated selection ([`crate::onboard::curated_rule_selection`]) held
//! for the report's stacks, all under their default directives in the run's snapshot, and
//! compares its fingerprint with the record's. A scanned rule more or less, a run started with a
//! directive that is not the default, a scanned id the snapshot does not hold or marks as never
//! scanned is refused. A record saved before this check is read the same way, so a run already
//! saved imports without a rerun.

use std::path::{Path, PathBuf};

use crate::onboard::ScanReport;
use crate::run_store::{RunRecord, RunStatus, REPORT_FILE, STORE_SCHEMA_VERSION};
use crate::AppState;

/// What one import asks for.
#[derive(Debug, Clone)]
pub struct ImportRequest<'a> {
    /// The run's folder (`<state dir>/runs/<run-id>`).
    pub run_dir: &'a Path,
    /// The app project to import into; `None` finds the one project whose repos are the run's.
    pub project_id: Option<&'a str>,
    /// The rule library loaded now; `None` when none loaded. Read only to say whether a recheck
    /// of an unfinished run could run on this build: the import itself reads the rules the run
    /// ran with from its own snapshot (see "The rules the run ran with").
    pub rules: Option<&'a camerata_rules::RuleSet>,
}

/// What an import did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    /// The app project the inspection belongs to.
    pub project_id: String,
    /// The project's name, for the message.
    pub project_name: String,
    /// The inspection entry's id in the app's store.
    pub entry_id: String,
    /// The run that was imported.
    pub run_id: String,
    /// True when the run was already in the store and nothing was written.
    pub already_imported: bool,
    /// How many findings the stored inspection holds.
    pub findings: usize,
    /// The reviewer's work the project already has on these findings.
    pub work: ReviewerWork,
}

/// How much of a reviewer's work stands on the rows of one inspection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReviewerWork {
    pub decisions: usize,
    pub edits: usize,
    pub checks: usize,
}

impl ReviewerWork {
    /// What `project_id` has on the rows of `report`. A group's own record is no row's.
    fn on(state: &AppState, project_id: &str, report: &ScanReport) -> Self {
        let rows: std::collections::HashSet<&str> = report
            .findings
            .iter()
            .map(|f| f.site_key.as_str())
            .collect();
        let on = |key: &str| rows.contains(key);
        let decisions = state.decisions.active(project_id);
        let edits = state.edits.active(project_id);
        let checks = state.checks.active(project_id);
        Self {
            decisions: decisions
                .iter()
                .filter(|d| !d.is_node_record() && on(&d.key))
                .count(),
            edits: edits.iter().filter(|e| on(&e.key)).count(),
            checks: checks.iter().filter(|c| on(&c.key)).count(),
        }
    }

    /// The sentence a message ends with, with a space before it; empty without any work.
    pub fn sentence(self) -> String {
        if self == Self::default() {
            return String::new();
        }
        let of = |n: usize, one: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {one}s"),
        };
        format!(
            " Your work on these findings is there: {}, {} and {}.",
            of(self.decisions, "decision"),
            of(self.edits, "edit"),
            of(self.checks, "check")
        )
    }
}

impl Imported {
    /// The plain message for the operator.
    pub fn message(&self) -> String {
        if self.already_imported {
            format!(
                "Run {} is already in the app as inspection {} of project {} ({}). Nothing was \
                 changed.",
                self.run_id, self.entry_id, self.project_name, self.project_id
            )
        } else {
            format!(
                "Imported run {} into project {} ({}) as inspection {} with {} findings. Open the \
                 app to review it; if the app is open, close it and open it again first.{}",
                self.run_id,
                self.project_name,
                self.project_id,
                self.entry_id,
                self.findings,
                self.work.sentence()
            )
        }
    }
}

/// Why an import was refused. Every refusal names its reason in plain words ([`Self::code`] is
/// the stable name a test or a caller can match on); nothing is written on any refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportRefusal {
    /// The run id is not a single folder name.
    InvalidRunId(String),
    /// There is no run folder, or it has no record.
    RunNotFound { run_id: String, dir: String },
    /// The run's record cannot be read or was written by another layout.
    RunUnreadable { run_id: String, why: String },
    /// The run is not complete.
    Incomplete {
        run_id: String,
        status: String,
        reasons: Vec<String>,
        /// Only the export part failed and the record does not say why (saved before the record
        /// carried it): the way on is a recheck, not a resume.
        export_only: bool,
        /// Why a recheck is refused on this build (its prompts or the rule library differ from
        /// the run's), when `export_only` and it is: then a recheck is a dead end and the way on
        /// is a build that matches the run, or a new inspection.
        recheck_blocked: Option<String>,
    },
    /// The run recorded no engine pin, or one that does not name its build.
    PinMissing { run_id: String, why: String },
    /// The saved report is not the one the run's pinned engine made for this run.
    EnginePinMismatch { run_id: String, why: String },
    /// The rules the run ran with cannot be read back from its snapshot (missing, unreadable or
    /// not the run's pinned digest).
    RulesNotKept { run_id: String, why: String },
    /// The run folder has no saved report.
    ReportMissing { run_id: String, path: String },
    /// The saved report cannot be read, or does not read back as a report.
    ReportUnreadable {
        run_id: String,
        path: String,
        why: String,
    },
    /// The report holds no audited repo (or is a gate or a block): there is nothing to review.
    NotAnInspection { run_id: String },
    /// No app project has the run's repos.
    NoProject { run_id: String, repos: Vec<String> },
    /// More than one app project has the run's repos.
    ProjectAmbiguous {
        run_id: String,
        repos: Vec<String>,
        projects: Vec<String>,
    },
    /// The project named does not exist in the app.
    ProjectUnknown { project_id: String },
    /// The project named does not hold every repo of the run.
    ProjectReposDiffer {
        run_id: String,
        project_id: String,
        missing: Vec<String>,
    },
    /// The project holds repos the run did not inspect, so the app would refuse the export.
    ProjectHasOtherRepos {
        run_id: String,
        project_id: String,
        extra: Vec<String>,
    },
    /// The run and the project disagree on whether this is a client engagement.
    ClientEngagementDiffers {
        run_id: String,
        project_id: String,
        run_is_client: bool,
    },
    /// The run's saved report is unfinished, though the run holds only its export.
    HeldReportUnfinished {
        run_id: String,
        reasons: Vec<String>,
    },
    /// A re-import would lose reviewer decisions: some decided site is gone or now ambiguous.
    DecisionsWouldBeLost {
        run_id: String,
        /// Reviewer work on sites that are gone from the rechecked report, counted per kind.
        missing: Vec<(String, usize)>,
        /// Reviewer work on sites whose group of identical rows changed (the key would land on
        /// another row) or whose destination is gone, counted per kind.
        changed: Vec<(String, usize)>,
    },
    /// An alternatives rescan was merged into the inspection in the app; a re-import would drop it.
    AmendedInApp { run_id: String, entry_id: String },
    /// A process is working on the run right now.
    RunBusy { run_id: String },
    /// The run was already imported into another project.
    ImportedElsewhere {
        run_id: String,
        project_id: String,
        entry_id: String,
    },
    /// The app's data folder cannot be found.
    NoDataDir,
    /// The app's store could not be written.
    StoreWriteFailed { run_id: String, why: String },
}

impl ImportRefusal {
    /// The stable name of the reason.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidRunId(_) => "invalid_run_id",
            Self::RunNotFound { .. } => "run_not_found",
            Self::RunUnreadable { .. } => "run_unreadable",
            Self::Incomplete { .. } => "incomplete",
            Self::PinMissing { .. } => "pin_missing",
            Self::EnginePinMismatch { .. } => "engine_pin_mismatch",
            Self::RulesNotKept { .. } => "rules_not_kept",
            Self::ReportMissing { .. } => "report_missing",
            Self::ReportUnreadable { .. } => "report_unreadable",
            Self::NotAnInspection { .. } => "not_an_inspection",
            Self::NoProject { .. } => "no_project",
            Self::ProjectAmbiguous { .. } => "project_ambiguous",
            Self::ProjectUnknown { .. } => "project_unknown",
            Self::ProjectReposDiffer { .. } => "project_repos_differ",
            Self::ProjectHasOtherRepos { .. } => "project_has_other_repos",
            Self::ClientEngagementDiffers { .. } => "client_engagement_differs",
            Self::HeldReportUnfinished { .. } => "held_report_unfinished",
            Self::DecisionsWouldBeLost { .. } => "decisions_would_be_lost",
            Self::AmendedInApp { .. } => "amended_in_app",
            Self::RunBusy { .. } => "run_busy",
            Self::ImportedElsewhere { .. } => "imported_elsewhere",
            Self::NoDataDir => "no_data_dir",
            Self::StoreWriteFailed { .. } => "store_write_failed",
        }
    }
}

/// `a and b`, `a, b and c`: a plain list with no serial comma.
pub(crate) fn plain_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

impl std::fmt::Display for ImportRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRunId(id) => write!(
                f,
                "\"{id}\" is not a run id. Give the id `camerata inspect` printed for the run."
            ),
            Self::RunNotFound { run_id, dir } => write!(
                f,
                "There is no saved run {run_id} (looked in {dir}). Give the id `camerata \
                 inspect` printed for the run."
            ),
            Self::RunUnreadable { run_id, why } => {
                write!(f, "The record of run {run_id} cannot be read: {why}.")
            }
            Self::Incomplete {
                run_id,
                status,
                reasons,
                export_only,
                recheck_blocked,
            } => {
                if let (true, Some(why)) = (*export_only, recheck_blocked) {
                    write!(
                        f,
                        "Run {run_id} is not complete: every part is done but the export was not \
                         written, and this run's record does not say why (it was saved before the \
                         record kept the reason). A recheck, which would record why, is refused \
                         on this build: {why} So the run cannot be offered for review from here. \
                         Either run `camerata inspect --recheck-saved {run_id}` on a build and \
                         rule library that match the run's, then import it again, or run a new \
                         inspection."
                    )?;
                } else if *export_only {
                    write!(
                        f,
                        "Run {run_id} is not complete: every part is done but the export was not \
                         written, and this run's record does not say why (it was saved before \
                         the record kept the reason), so it cannot be told from a secret in the \
                         package. Run `camerata inspect --recheck-saved {run_id}` on this build, \
                         which runs the release gate again and records the answer, and import it \
                         again."
                    )?;
                } else {
                    write!(
                        f,
                        "Run {run_id} is not complete ({status}), so it cannot be imported. \
                         Finish it with `camerata inspect --resume {run_id}` and import it again."
                    )?;
                }
                if !reasons.is_empty() {
                    write!(f, " Why it is not complete: {}.", reasons.join("; "))?;
                }
                Ok(())
            }
            Self::PinMissing { run_id, why } => write!(
                f,
                "Run {run_id} cannot be imported: {why}. The app cannot say which build and rule \
                 library made this inspection."
            ),
            Self::EnginePinMismatch { run_id, why } => write!(
                f,
                "Run {run_id} cannot be imported: its saved report does not match the build the \
                 run was pinned to ({why})."
            ),
            Self::RulesNotKept { run_id, why } => write!(
                f,
                "Run {run_id} cannot be imported: the rules it ran with cannot be read back from \
                 its folder, so the app could not review or export it with exactly those rules. \
                 {why}"
            ),
            Self::ReportMissing { run_id, path } => write!(
                f,
                "Run {run_id} has no saved report ({path} is missing), so there is nothing to \
                 import. A run saves its report when it finishes; finish it with `camerata \
                 inspect --resume {run_id}`."
            ),
            Self::ReportUnreadable { run_id, path, why } => write!(
                f,
                "The saved report of run {run_id} cannot be read ({path}: {why}), so it was not \
                 imported."
            ),
            Self::NotAnInspection { run_id } => write!(
                f,
                "The saved report of run {run_id} holds no inspected repository, so there is \
                 nothing to review."
            ),
            Self::NoProject { run_id, repos } => write!(
                f,
                "No project in the app holds the repositories of run {run_id} ({}). Create the \
                 project in the app with these repositories, or name one with --project.",
                plain_list(repos)
            ),
            Self::ProjectAmbiguous {
                run_id,
                repos,
                projects,
            } => write!(
                f,
                "More than one project in the app holds the repositories of run {run_id} ({}): \
                 {}. Name one with --project.",
                plain_list(repos),
                plain_list(projects)
            ),
            Self::ProjectUnknown { project_id } => {
                write!(f, "There is no project {project_id} in the app.")
            }
            Self::ProjectReposDiffer {
                run_id,
                project_id,
                missing,
            } => write!(
                f,
                "Project {project_id} does not hold every repository of run {run_id} (missing: \
                 {}), so the inspection would not open there.",
                plain_list(missing)
            ),
            Self::ProjectHasOtherRepos {
                run_id,
                project_id,
                extra,
            } => write!(
                f,
                "Project {project_id} also holds repositories that run {run_id} did not inspect \
                 ({}), so the app would refuse to export the inspection there. Name a project \
                 whose repositories are exactly the run's, or create one.",
                plain_list(extra)
            ),
            Self::ClientEngagementDiffers {
                run_id,
                project_id,
                run_is_client,
            } => {
                if *run_is_client {
                    write!(
                        f,
                        "Run {run_id} was a client inspection but project {project_id} is not set \
                         up as a client engagement, so the app would export it as an internal \
                         inspection. Turn on client engagement for the project, or name another \
                         project with --project."
                    )
                } else {
                    write!(
                        f,
                        "Run {run_id} was an internal inspection but project {project_id} is set \
                         up as a client engagement, so the app would export it as a client \
                         inspection. Turn off client engagement for the project, or name \
                         another project with --project."
                    )
                }
            }
            Self::HeldReportUnfinished { run_id, reasons } => write!(
                f,
                "Run {run_id} holds only its export, but its saved report is not finished: {}. \
                 Run `camerata inspect --recheck-saved {run_id}` and import it again.",
                reasons.join("; ")
            ),
            Self::DecisionsWouldBeLost {
                run_id,
                missing,
                changed,
            } => {
                let count = |list: &[(String, usize)]| {
                    plain_list(
                        &list
                            .iter()
                            .map(|(kind, n)| format!("{n} {kind}"))
                            .collect::<Vec<_>>(),
                    )
                };
                write!(
                    f,
                    "Run {run_id} was not imported again: reviewer work would be lost or moved."
                )?;
                if !missing.is_empty() {
                    write!(f, " Gone from the rechecked report: {}.", count(missing))?;
                }
                if !changed.is_empty() {
                    write!(
                        f,
                        " Would land on another row or have no destination: {}.",
                        count(changed)
                    )?;
                }
                write!(f, " Nothing in the app was changed.")
            }
            Self::AmendedInApp { run_id, entry_id } => write!(
                f,
                "Run {run_id} was rechecked, but inspection {entry_id} was changed in the app by \
                 an alternatives rescan that the run's report does not hold, so it is not \
                 replaced. Nothing was changed."
            ),
            Self::RunBusy { run_id } => write!(
                f,
                "Run {run_id} is being worked on right now. Wait for it to finish and import it \
                 again."
            ),
            Self::ImportedElsewhere {
                run_id,
                project_id,
                entry_id,
            } => write!(
                f,
                "Run {run_id} is already in the app as inspection {entry_id} of project \
                 {project_id}. A run is imported once."
            ),
            Self::NoDataDir => write!(
                f,
                "The app's data folder cannot be found, so there is no store to import into. Set \
                 CAMERATA_DATA_DIR to the app's data folder."
            ),
            Self::StoreWriteFailed { run_id, why } => write!(
                f,
                "Run {run_id} was not imported: the app's inspection store could not be written \
                 ({why})."
            ),
        }
    }
}

impl std::error::Error for ImportRefusal {}

/// Import the run in `request.run_dir` into the app's store in `state`. See the module docs.
pub fn import_cli_run(
    state: &AppState,
    request: &ImportRequest<'_>,
) -> Result<Imported, ImportRefusal> {
    // Is anything working on the run? Asked BEFORE the record is read and again after the report
    // is, so a recheck that finishes in between cannot pair an old record with a new report.
    let busy =
        || crate::run_store::liveness_of(request.run_dir) == crate::run_store::Liveness::Live;
    if busy() {
        let run_id = request
            .run_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Err(ImportRefusal::RunBusy { run_id });
    }
    let record = read_record_at(request.run_dir)?;
    // The run's model may have read raw code; the process masks model-written text from now on
    // when it did, or when the run does not say (#856 story 3).
    let _ = crate::onboard::redact::note_run_model_redaction(record.raw_model_input);
    let run_id = record.run_id.clone();
    let rule_digest = request
        .rules
        .map(camerata_rules::corpus_version)
        .unwrap_or_default();
    // A held run (every part done, only the client release gate refused) is the one incomplete
    // run the app takes: the owner decides the held rows here and exports from the app.
    // A complete run left running by a killed recheck of it is still complete (#646).
    let complete = record.settled_complete();
    if !complete && !record.export_held() {
        return Err(ImportRefusal::Incomplete {
            status: match record.status {
                RunStatus::Running => "it is marked running".to_string(),
                RunStatus::Incomplete => "a part failed or did not run".to_string(),
                RunStatus::Complete => unreachable!("checked above"),
            },
            reasons: record.incomplete_reasons.clone(),
            export_only: record.export_part_failed_alone(),
            recheck_blocked: record
                .export_part_failed_alone()
                .then(|| {
                    crate::run_store::engine_pin::check_pin_for_rerun(
                        record.pin.as_ref(),
                        &crate::run_store::engine_pin::BuildId::current(),
                        &rule_digest,
                    )
                    .err()
                })
                .flatten(),
            run_id,
        });
    }
    let pin = check_pin(&record)?;
    let snapshot = crate::run_store::rule_snapshot::read_run_dir(request.run_dir).map_err(|r| {
        ImportRefusal::RulesNotKept {
            run_id: run_id.clone(),
            why: kept_rules_refusal(&run_id, r),
        }
    })?;
    let mut report = read_report(&run_id, request.run_dir)?;
    if busy() {
        return Err(ImportRefusal::RunBusy { run_id });
    }
    check_report_is_the_runs(&record, pin, &snapshot.rules, &report)?;
    // The sessions the run listed on disk as it made its calls (#889) go onto the inspection, so
    // stage 2's, an earlier attempt's and those of a run that had no project are all deleted
    // with the project's source. An unreadable list refuses the import: ids are never dropped.
    crate::session_lists::merge_run_sessions(&mut report, request.run_dir).map_err(|why| {
        ImportRefusal::RunUnreadable {
            run_id: run_id.clone(),
            why,
        }
    })?;
    // #616: a run saved before rule fit existed has finder-named ids nobody judged. That is
    // recorded on the report as it comes in, so the run reads as unfinished (below, and at every
    // export from the app) until a recheck with `--judge-rule-fits` has had them judged.
    crate::rule_fit::mark_undecided(
        &mut report,
        "this run was saved before rule fit existed and has not been rechecked with \
         --judge-rule-fits",
    );
    if !complete && !report.incomplete_reasons().is_empty() {
        return Err(ImportRefusal::HeldReportUnfinished {
            run_id,
            reasons: report.incomplete_reasons(),
        });
    }
    if report.gated || report.blocked || report.provenance.audited_refs.is_empty() {
        return Err(ImportRefusal::NotAnInspection { run_id });
    }
    // Importing twice changes nothing, unless the run was rechecked since: a recheck of the same
    // run makes a newer report, which replaces the stored one (see [`reimport_rechecked`]).
    if let Some(found) = state.inspections.find_run(&run_id) {
        if request
            .project_id
            .is_some_and(|named| named != found.project_id)
        {
            return Err(ImportRefusal::ImportedElsewhere {
                run_id,
                project_id: found.project_id,
                entry_id: found.id,
            });
        }
        if rechecked_since(&found.report, &report) {
            // The same checks as a first import, against the project it went into.
            let project = resolve_project(state, &run_id, &report.repos, Some(&found.project_id))?;
            check_engagement(&record, &run_id, &project)?;
            return reimport_rechecked(state, run_id, found, report);
        }
        let project_name = state
            .projects
            .get(&found.project_id)
            .map(|p| p.name)
            .unwrap_or_default();
        return Ok(Imported {
            work: ReviewerWork::on(state, &found.project_id, &found.report),
            project_id: found.project_id,
            project_name,
            entry_id: found.id,
            run_id,
            already_imported: true,
            findings: found.report.findings.len(),
        });
    }
    let project = resolve_project(state, &run_id, &report.repos, request.project_id)?;
    check_engagement(&record, &run_id, &project)?;

    // The app's own store path, the steps an app scan goes through.
    let report = state.prepare_full_inspection(&project.id, report);
    let stored = state
        .try_record_inspection(
            &project.id,
            &report,
            crate::inspections::InspectionKind::Full,
        )
        .map_err(|e| ImportRefusal::StoreWriteFailed {
            run_id: run_id.clone(),
            why: e.to_string(),
        })?
        .ok_or_else(|| ImportRefusal::NotAnInspection {
            run_id: run_id.clone(),
        })?;
    state.set_last_scan_in_memory(project.id.clone(), report);
    Ok(Imported {
        work: ReviewerWork::on(state, &project.id, &stored.report),
        project_id: project.id,
        project_name: project.name,
        entry_id: stored.id,
        run_id,
        already_imported: false,
        findings: stored.report.findings.len(),
    })
}

/// Whether `new` (the run's saved report) is a later recheck than `stored` (the imported one):
/// its ledger names a rerun that started after the stored one's, or the stored one names none.
fn rechecked_since(stored: &ScanReport, new: &ScanReport) -> bool {
    match (stored.ledger.rerun(), new.ledger.rerun()) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(old), Some(newer)) => newer.at > old.at,
    }
}

/// The plain name of a decision's kind, for a refusal that carries counts only.
fn kind_label(state: &crate::decisions::DecisionState) -> &'static str {
    use crate::decisions::DecisionState as D;
    match state {
        D::Confirmed => "confirmed",
        D::Ignored => "ignored",
        D::FalsePositive => "false positive",
        D::TechDebtNow => "tech debt now",
        D::TechDebtLater => "tech debt later",
        D::MergedInto(_) => "merged",
        D::EngineRestored => "restored",
    }
}

/// Reviewer work counted per kind, for a refusal: the kind of work and how many.
type KindCounts = Vec<(String, usize)>;

/// One row of a report as the loss check sees it: its site key, its line and its advisory id (the
/// ordering the key's ordinal follows).
type KeyedRow = (String, usize, String);

/// The key without its ordinal: the (repo, path, fingerprint) group the ordinal numbers within.
fn group_of(key: &str) -> &str {
    key.rsplit_once('\u{0}').map_or(key, |(group, _)| group)
}

/// The rows of one (repo, path, fingerprint) group in the order the ordinal numbers them (line,
/// then advisory id), as (line, advisory).
fn group_lines(rows: &[KeyedRow], group: &str) -> Vec<(usize, String)> {
    let mut lines: Vec<(usize, String)> = rows
        .iter()
        .filter(|(k, _, _)| group_of(k) == group)
        .map(|(_, line, advisory)| (*line, advisory.clone()))
        .collect();
    lines.sort();
    lines
}

/// What became of a site the stored report had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// The key is in the new report and its group of identical rows is the same.
    Kept,
    /// The key is not in the new report.
    Gone,
    /// The key is there, but its group of identical rows (the rows that share its repo, path
    /// and fingerprint, whose ordinals number them) has another size or other lines, so the
    /// ordinal now names another row. A decision would land on the wrong line.
    Moved,
}

/// What became of the site `key` of the stored report `old` in the new report `new`.
fn fate(key: &str, old: &[KeyedRow], new: &[KeyedRow]) -> Fate {
    if !new.iter().any(|(k, _, _)| k == key) {
        return Fate::Gone;
    }
    let group = group_of(key);
    let (before, after) = (group_lines(old, group), group_lines(new, group));
    if before.len() != after.len() || (before.len() > 1 && before != after) {
        Fate::Moved
    } else {
        Fate::Kept
    }
}

/// What a re-import would lose or move: the reviewer's work that this inspection holds, counted
/// per kind, split into what is gone from the rechecked report and what is still there but
/// would land on another row.
#[derive(Debug, Default)]
struct Losses {
    gone: std::collections::BTreeMap<String, usize>,
    moved: std::collections::BTreeMap<String, usize>,
}

impl Losses {
    fn note(&mut self, label: &str, fate: Fate) {
        let map = match fate {
            Fate::Kept => return,
            Fate::Gone => &mut self.gone,
            Fate::Moved => &mut self.moved,
        };
        *map.entry(label.to_string()).or_default() += 1;
    }

    fn is_empty(&self) -> bool {
        self.gone.is_empty() && self.moved.is_empty()
    }

    fn counts(map: std::collections::BTreeMap<String, usize>) -> KindCounts {
        map.into_iter().collect()
    }
}

/// The reviewer work that would be lost or moved if `new` replaced `found`'s report. Only work
/// on a site the stored report HAS counts: a decision, edit or ruling about a site the stored
/// report never had is not touched by the replacement. Reviewer decisions are never dropped or
/// moved silently: they carry over exactly (same key, same group of identical rows) or the
/// import is refused.
///
/// Decisions, edits and checks are keyed by site key; a merge decision's target must carry over too; a
/// text edit of a tree node needs that node in the new tree; a ruling on a standard needs its
/// rule and its option in the new report.
fn reviewer_losses(
    state: &AppState,
    found: &crate::inspections::InspectionEntry,
    new: &ScanReport,
) -> Losses {
    let keyed = |report: &ScanReport| -> Vec<KeyedRow> {
        let mut rows = report.findings.clone();
        crate::inspections::backfill_site_keys(&mut rows);
        rows.into_iter()
            .map(|f| {
                let advisory = crate::inspections::advisory_of(&f).to_string();
                (f.site_key, f.line, advisory)
            })
            .collect()
    };
    let (old_rows, new_rows) = (keyed(&found.report), keyed(new));
    let in_old = |key: &str| old_rows.iter().any(|(k, _, _)| k == key);
    let mut losses = Losses::default();
    for d in state
        .decisions
        .active(&found.project_id)
        .iter()
        .filter(|d| !d.is_node_record())
    {
        if in_old(&d.key) {
            losses.note(kind_label(&d.state), fate(&d.key, &old_rows, &new_rows));
        }
        if let crate::decisions::DecisionState::MergedInto(target) = &d.state {
            if in_old(target) {
                losses.note("merge target", fate(target, &old_rows, &new_rows));
            }
        }
    }
    let node_in = |report: &ScanReport, id: &str| {
        report
            .tree
            .as_ref()
            .is_some_and(|t| t.nodes.iter().any(|n| n.id == id))
    };
    for e in state.edits.active(&found.project_id) {
        let label = serde_json::to_value(e.field)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "field".to_string())
            .replace('_', " ");
        if e.field.is_node_scope() {
            // A text edit of a tree node (a summary or a Fix's why text): keyed by the node id. It
            // is gone when the node was in the stored tree and the rechecked tree dropped it.
            if node_in(&found.report, &e.key) && !node_in(new, &e.key) {
                losses.note(&format!("edit of {label}"), Fate::Gone);
            }
            continue;
        }
        if !in_old(&e.key) {
            continue;
        }
        // A move to a sub-group is one edit per moved site, keyed by the site: the sub-group the
        // overlay builds from its label exists as long as those sites are still there, so the
        // site check is the destination check.
        let what = if e.field == crate::edits::EditField::Subgroup {
            "move to a rule group".to_string()
        } else {
            format!("edit of {label}")
        };
        losses.note(&what, fate(&e.key, &old_rows, &new_rows));
    }
    // A check is on one row as its decision is: it carries over with the row or it would be lost.
    for check in state.checks.active(&found.project_id) {
        if in_old(&check.key) {
            losses.note("check", fate(&check.key, &old_rows, &new_rows));
        }
    }
    let conventions = |report: &ScanReport| {
        let mut r = report.clone();
        crate::conventions::upgrade(&mut r);
        r.conventions
    };
    let (old_conv, new_conv) = (conventions(&found.report), conventions(new));
    for ruling in state
        .decisions
        .standards(&found.project_id)
        .iter()
        .filter(|r| r.is_active() && r.run_id == found.id)
    {
        let same_rule = |c: &camerata_api_types::audit::RuleConvention| {
            c.repo == ruling.repo && c.rule_id.eq_ignore_ascii_case(&ruling.rule_id)
        };
        if !old_conv.iter().any(same_rule) {
            continue;
        }
        let kept = new_conv
            .iter()
            .find(|c| same_rule(c))
            .is_some_and(|c| match &ruling.choice {
                camerata_api_types::decisions::StandardChoice::LeaveToClient => true,
                camerata_api_types::decisions::StandardChoice::Accept { option_id } => c
                    .options
                    .iter()
                    .any(|o| &o.option_id == option_id && !o.violates),
            });
        if !kept {
            losses.note("standard ruling", Fate::Gone);
        }
    }
    losses
}

/// Replace the imported inspection of a run with the run's rechecked report. The reviewer's
/// decisions, edits and rulings live in the app's stores keyed by site key, not inside the
/// report, so they carry over by key; the replacement is made only when every one of them still
/// lands on the same row ([`reviewer_losses`]). Otherwise nothing is changed and the refusal
/// names the counts by kind. An inspection amended in the app by an alternatives rescan is not
/// replaced: that work is not in the run's report and would be dropped. The app's recorded model
/// sessions are kept (the union with the report's).
///
/// An inspection already exported from the app (it has a package) stays frozen as it was
/// released (#417, #646): the rechecked report is added as a NEW inspection beside it, in the same
/// project, under the same checks. The decisions carry over to it by site key the same way, so
/// only its new rows need a decision, and its own export goes through the release gate.
fn reimport_rechecked(
    state: &AppState,
    run_id: String,
    found: crate::inspections::InspectionEntry,
    report: ScanReport,
) -> Result<Imported, ImportRefusal> {
    if found.amended {
        return Err(ImportRefusal::AmendedInApp {
            run_id,
            entry_id: found.id,
        });
    }
    if state.decisions.is_corrupt(&found.project_id)
        || state.edits.is_corrupt(&found.project_id)
        || state.checks.is_corrupt(&found.project_id)
    {
        return Err(ImportRefusal::StoreWriteFailed {
            run_id,
            why: "the project's decision, edit or check file is damaged, so its reviewer work cannot \
                  be checked"
                .to_string(),
        });
    }
    let report = state.prepare_full_inspection(&found.project_id, report);
    let losses = reviewer_losses(state, &found, &report);
    if !losses.is_empty() {
        return Err(ImportRefusal::DecisionsWouldBeLost {
            run_id,
            missing: Losses::counts(losses.gone),
            changed: Losses::counts(losses.moved),
        });
    }
    let (entry_id, findings) = if found.package.is_some() {
        // The packaged inspection is never touched: the new version goes beside it.
        let stored = state
            .try_record_inspection(
                &found.project_id,
                &report,
                crate::inspections::InspectionKind::Full,
            )
            .map_err(|e| ImportRefusal::StoreWriteFailed {
                run_id: run_id.clone(),
                why: e.to_string(),
            })?
            .ok_or_else(|| ImportRefusal::NotAnInspection {
                run_id: run_id.clone(),
            })?;
        (stored.id, stored.report.findings.len())
    } else {
        let mut sealed = report.clone();
        sealed.sweep_secrets_before_seal();
        let findings = sealed.findings.len();
        state
            .inspections
            .replace_report(&found.id, sealed)
            .map_err(|e| ImportRefusal::StoreWriteFailed {
                run_id: run_id.clone(),
                why: e.to_string(),
            })?;
        (found.id, findings)
    };
    let work = ReviewerWork::on(state, &found.project_id, &report);
    state.set_last_scan_in_memory(found.project_id.clone(), report);
    let project_name = state
        .projects
        .get(&found.project_id)
        .map(|p| p.name)
        .unwrap_or_default();
    Ok(Imported {
        work,
        project_id: found.project_id,
        project_name,
        entry_id,
        run_id,
        already_imported: false,
        findings,
    })
}

/// The app exports an imported inspection as a client or an internal one from the PROJECT's
/// setting, so a run and a project that disagree would export through the wrong path.
fn check_engagement(
    record: &RunRecord,
    run_id: &str,
    project: &crate::project::Project,
) -> Result<(), ImportRefusal> {
    let run_is_client = record
        .args
        .get("client_engagement")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    if run_is_client != project.client_engagement {
        return Err(ImportRefusal::ClientEngagementDiffers {
            run_id: run_id.to_string(),
            project_id: project.id.clone(),
            run_is_client,
        });
    }
    Ok(())
}

/// The run's record, read without taking its lock or writing anything.
fn read_record_at(run_dir: &Path) -> Result<RunRecord, ImportRefusal> {
    let run_id = run_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let path = run_dir.join("run.json");
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ImportRefusal::RunNotFound {
                run_id,
                dir: run_dir.display().to_string(),
            })
        }
        Err(e) => {
            return Err(ImportRefusal::RunUnreadable {
                run_id,
                why: format!("{} could not be read ({e})", path.display()),
            })
        }
    };
    let record: RunRecord =
        serde_json::from_slice(&bytes).map_err(|e| ImportRefusal::RunUnreadable {
            run_id: run_id.clone(),
            why: format!(
                "{} does not read back as a run record ({e})",
                path.display()
            ),
        })?;
    if record.schema != STORE_SCHEMA_VERSION {
        return Err(ImportRefusal::RunUnreadable {
            run_id,
            why: format!(
                "it was saved by another version of Camerata (layout {} instead of {})",
                record.schema, STORE_SCHEMA_VERSION
            ),
        });
    }
    Ok(record)
}

/// The run's pin, when it names its build.
/// Why the rules a run kept cannot be used, said for an import: the snapshot's own refusal text
/// is written for an export.
fn kept_rules_refusal(
    run_id: &str,
    refusal: crate::run_store::rule_snapshot::SnapshotRefusal,
) -> String {
    use crate::run_store::rule_snapshot::{backfill_command, RefusalKind};
    match refusal.kind {
        RefusalKind::NoRun => "The run has no record.".to_string(),
        RefusalKind::RunUnreadable(why) => format!("Its record could not be read ({why})."),
        RefusalKind::NoPin => "It was saved before Camerata recorded which rules a run ran with. \
                               Run the inspection again."
            .to_string(),
        RefusalKind::NoRules => {
            "It loaded no rule library. Run the inspection again with the rule \
                                 library in place."
                .to_string()
        }
        RefusalKind::Missing => format!(
            "They were not saved with it. Save them with `{}`, naming the rule library the \
             inspection ran with, then import again.",
            backfill_command(run_id)
        ),
        RefusalKind::Unreadable(why) => format!("The saved rules cannot be read ({why})."),
        RefusalKind::Dropped { rule, field } => format!(
            "The saved rules hold {field} on rule {rule}, which this build of Camerata cannot \
             read. Import it with a build that reads it."
        ),
        RefusalKind::DigestMismatch { pinned, found } => format!(
            "The saved rules are not the rules it ran with (they read as {found} and the run \
             recorded {pinned}). They may be damaged."
        ),
        RefusalKind::NotLoaded { .. } => refusal.to_string(),
    }
}

fn check_pin(
    record: &RunRecord,
) -> Result<&crate::run_store::engine_pin::EnginePin, ImportRefusal> {
    let run_id = || record.run_id.clone();
    let Some(pin) = record.pin.as_ref() else {
        return Err(ImportRefusal::PinMissing {
            run_id: run_id(),
            why: "it recorded no engine pin (it was started before Camerata recorded which build \
                  ran it)"
                .to_string(),
        });
    };
    if pin
        .build
        .commit
        .as_deref()
        .is_none_or(|c| c.trim().is_empty())
    {
        return Err(ImportRefusal::PinMissing {
            run_id: run_id(),
            why: "its engine pin did not record its commit".to_string(),
        });
    }
    Ok(pin)
}

/// The run's saved report, read whole.
fn read_report(run_id: &str, run_dir: &Path) -> Result<ScanReport, ImportRefusal> {
    let path = run_dir.join(REPORT_FILE);
    let shown = path.display().to_string();
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ImportRefusal::ReportMissing {
                run_id: run_id.to_string(),
                path: shown,
            })
        }
        Err(e) => {
            return Err(ImportRefusal::ReportUnreadable {
                run_id: run_id.to_string(),
                path: shown,
                why: e.to_string(),
            })
        }
    };
    serde_json::from_slice(&bytes).map_err(|e| ImportRefusal::ReportUnreadable {
        run_id: run_id.to_string(),
        path: shown,
        why: format!("it does not read back as a report ({e})"),
    })
}

/// The report must be the one the run's pinned engine made for this run: the same run, the same
/// Camerata version and the selection the run started with, rebuilt from the report's scanned
/// ids and stacks in `rules`, the rules the run ran with (see "The rule selection").
fn check_report_is_the_runs(
    record: &RunRecord,
    pin: &crate::run_store::engine_pin::EnginePin,
    rules: &camerata_rules::RuleSet,
    report: &ScanReport,
) -> Result<(), ImportRefusal> {
    let mismatch = |why: String| {
        Err(ImportRefusal::EnginePinMismatch {
            run_id: record.run_id.clone(),
            why,
        })
    };
    if report.run_id.as_deref() != Some(record.run_id.as_str()) {
        return mismatch(format!(
            "the report names run {}",
            report.run_id.as_deref().unwrap_or("(none)")
        ));
    }
    if report.provenance.camerata_version != pin.build.version {
        return mismatch(format!(
            "the report was made by Camerata {} and the run is pinned to {}",
            report.provenance.camerata_version, pin.build.version
        ));
    }
    match crate::onboard::selection::started_selection_matches(
        &report.provenance.audited_rule_ids,
        &report.stacks,
        &rules.clone().parked_by(pin.language_parking()),
        &record.rules_fingerprint,
    ) {
        Err(why) => mismatch(format!(
            "{why}, so its rule selection cannot be checked against the one the run was started \
             with"
        )),
        Ok(false) => mismatch(
            "the report's rule selection is not the one the run was started with".to_string(),
        ),
        Ok(true) => Ok(()),
    }
}

/// The app project the run goes into: the one named, which must hold exactly the repos of the run,
/// or else the one project that does.
fn resolve_project(
    state: &AppState,
    run_id: &str,
    repos: &[String],
    named: Option<&str>,
) -> Result<crate::project::Project, ImportRefusal> {
    let holds = |p: &crate::project::Project| -> Vec<String> {
        repos
            .iter()
            .filter(|r| {
                !p.repos
                    .iter()
                    .any(|have| have.trim().eq_ignore_ascii_case(r.trim()))
            })
            .cloned()
            .collect()
    };
    // The repos the project holds that the run did not inspect: the app refuses to export an
    // inspection to a project whose repos are not exactly the inspection's.
    let extra_repos = |p: &crate::project::Project| -> Vec<String> {
        p.repos
            .iter()
            .filter(|have| {
                !repos
                    .iter()
                    .any(|r| r.trim().eq_ignore_ascii_case(have.trim()))
            })
            .cloned()
            .collect()
    };
    if let Some(id) = named {
        let project = state
            .projects
            .get(id)
            .ok_or_else(|| ImportRefusal::ProjectUnknown {
                project_id: id.to_string(),
            })?;
        let missing = holds(&project);
        if !missing.is_empty() {
            return Err(ImportRefusal::ProjectReposDiffer {
                run_id: run_id.to_string(),
                project_id: project.id,
                missing,
            });
        }
        let extra = extra_repos(&project);
        if !extra.is_empty() {
            return Err(ImportRefusal::ProjectHasOtherRepos {
                run_id: run_id.to_string(),
                project_id: project.id,
                extra,
            });
        }
        return Ok(project);
    }
    let mut candidates: Vec<crate::project::Project> = state
        .projects
        .list()
        .into_iter()
        .filter(|p| holds(p).is_empty() && extra_repos(p).is_empty())
        .collect();
    match candidates.len() {
        0 => Err(ImportRefusal::NoProject {
            run_id: run_id.to_string(),
            repos: repos.to_vec(),
        }),
        1 => Ok(candidates.remove(0)),
        _ => Err(ImportRefusal::ProjectAmbiguous {
            run_id: run_id.to_string(),
            repos: repos.to_vec(),
            projects: candidates
                .iter()
                .map(|p| format!("{} ({})", p.name, p.id))
                .collect(),
        }),
    }
}

/// The folder of run `run_id` under `runs_root`, refusing an id that is not one folder name (so
/// an id can never reach outside the runs folder).
pub fn run_dir_in(runs_root: &Path, run_id: &str) -> Result<PathBuf, ImportRefusal> {
    let id = run_id.trim();
    if id.is_empty() || id != run_id || id == "." || id == ".." || id.contains(['/', '\\']) {
        return Err(ImportRefusal::InvalidRunId(run_id.to_string()));
    }
    Ok(runs_root.join(id))
}

/// The import as the command line runs it: the run `run_id` from this user's runs folder, into
/// the app's store in its data folder (`CAMERATA_DATA_DIR`), checked against the rule library
/// this build loads.
pub async fn import_cli_run_here(
    run_id: &str,
    project_id: Option<&str>,
) -> Result<Imported, ImportRefusal> {
    let run_dir = run_dir_in(&crate::run_store::runs_dir(), run_id)?;
    let data_dir = crate::app_dirs::camerata_dir().ok_or(ImportRefusal::NoDataDir)?;
    let corpus_path = camerata_rules::corpus_path();
    let rules = if corpus_path.exists() {
        Some(camerata_rules::load_corpus_lenient(&corpus_path).await.0)
    } else {
        None
    };
    let state = AppState::from_data_dir(&data_dir);
    import_cli_run(
        &state,
        &ImportRequest {
            run_dir: &run_dir,
            project_id,
            rules: rules.as_ref(),
        },
    )
}

#[cfg(test)]
mod tests;
