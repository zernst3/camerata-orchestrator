//! The deterministic tools of an inspection, run before the AI review and joined after it.
//!
//! An inspection runs its external tools first ([`run_tools`]): the linters and semgrep over a
//! private copy of each repository, the end of life checks, the dependency audit, and the lookup of
//! known exploited vulnerabilities. A tool that cannot be provisioned then ends the run before any
//! model call is paid for.
//!
//! What they found is held ([`ToolResults`]) and joins the report only after the review
//! ([`ToolResults::join`]). So the review never sees a tool's row, no prompt depends on one, and who
//! takes in whom is decided on the reviewed report, in the order the ledger names its stages.
//! Nothing of it is saved with the run: "Run what remains" runs the tools again, as it always did,
//! so a run saved by an older build resumes the same way.
//!
//! The app's scan job and `camerata inspect` both run their tools here.
//! See `docs/design/tools-first.md`.

use std::path::PathBuf;
use std::time::Duration;

use crate::onboard::{CoverageNote, Finding, ScanReport, SelectedRule};
use crate::operator_stop::{RunControl, CANCEL_POLL};
use crate::runtime_audit::RuntimeAudit;
use crate::scan_tools::ToolProvisioningStop;
use crate::vuln_intel::{DependencyFeeds, OsvRun};
use crate::{collect_scan_preview, join_scan_preview, PreviewRun, PreviewStopped};

/// What the tools of one inspection are given.
#[derive(Clone, Copy)]
pub struct ToolInputs<'a> {
    pub sources: &'a [(String, PathBuf)],
    /// The mechanical rules a local tool can preview.
    pub preview_rules: &'a [SelectedRule],
    pub corpus: Option<&'a camerata_rules::RuleSet>,
    pub scope: &'a crate::onboard::scope::ScanScope,
    /// Whether a tool that runs the repository's own code may run.
    pub tooling: crate::client_lock::ClientTooling,
    pub tools: &'a crate::pinned_tools::ToolEnv,
    /// The job whose live view shows each tool and how much it found; `None` on the command line.
    pub job: Option<(&'a crate::jobs::JobStore, &'a str)>,
    /// How long one repository's dependency scan may take; `None` for no limit of its own.
    pub dep_audit_limit: Option<Duration>,
}

/// One repository's dependency audit.
struct DepAudit {
    findings: Vec<Finding>,
    note: Option<CoverageNote>,
    files: Vec<crate::scan_ledger::AuditedDependencyFile>,
    run: OsvRun,
}

/// What the tools found, held until the AI review is done.
pub struct ToolResults {
    preview: PreviewRun,
    runtime: RuntimeAudit,
    audits: Vec<DepAudit>,
    feeds: DependencyFeeds,
}

/// How the tools of an inspection ended.
pub enum ToolPhase {
    Done(Box<ToolResults>),
    /// The person stopped the inspection first. The tools and all they had started are gone, and
    /// nothing they found is kept: a resume runs them again.
    StoppedByPerson,
}

/// The name a stopped tool phase carries among the parts that did not run.
const PASS: &str = "Checks by tools";
/// Why, in the words of the report.
const STOPPED_FIRST: &str = "the inspection was stopped before its tools had finished";

/// TEST SUPPORT: with this set the app's job runs the tools after the review, as it once did, so a
/// test can compare the two orders. Production builds have no such switch.
#[cfg(test)]
pub(crate) const AFTER_THE_REVIEW: &str = "CAMERATA_TEST_TOOLS_AFTER_THE_REVIEW";

/// TEST SUPPORT: the time one repository's dependency scan may take, in milliseconds, so a test need
/// not wait for the real minute.
#[cfg(test)]
pub(crate) const DEP_AUDIT_LIMIT_MS: &str = "CAMERATA_TEST_DEP_AUDIT_LIMIT_MS";

#[cfg(test)]
pub(crate) fn short_dep_audit_limit() -> Option<Duration> {
    let ms = std::env::var(DEP_AUDIT_LIMIT_MS).ok()?;
    ms.parse().ok().map(Duration::from_millis)
}

/// Run every external tool of the inspection. `Err` is a tool that could not be provisioned: it
/// ends the run (#587, #582).
pub async fn run_tools(inputs: ToolInputs<'_>) -> Result<ToolResults, ToolProvisioningStop> {
    let ToolInputs {
        sources,
        preview_rules,
        corpus,
        scope,
        tooling,
        tools,
        job,
        dep_audit_limit,
    } = inputs;
    if let Some((jobs, id)) = job {
        // The live view bounds every row it is given by the corpus, so it has to know it before
        // the first tool ends (`audit_repos` registers the same one again).
        jobs.set_preview_corpus(id, corpus);
    }
    let preview = Box::pin(collect_scan_preview(
        sources,
        preview_rules,
        corpus,
        job,
        tooling,
        scope,
        tools,
    ))
    .await
    .map_err(|ended| ended.stop)?;
    if let Some((jobs, id)) = job {
        jobs.settle_unstarted_tools(id, crate::jobs::NEVER_STARTED, |tool| {
            !tool.ends_with("dep-audit") && !is_built_in(tool)
        });
    }

    // Runtime and framework end of life and known runtime vulnerabilities, then the dependency
    // audit: last, so a slow scan never holds the linters back.
    let runtime = Box::pin(crate::runtime_audit::collect_runtime_audit(sources, scope)).await;
    let mut audits: Vec<DepAudit> = Vec::new();
    for (spec, dir) in sources {
        let key = crate::jobs::progress_tool_key(spec, "dep-audit", sources.len() > 1);
        if let Some((jobs, id)) = job {
            // Running from the moment it starts, not queued until it has ended (#198).
            jobs.det_tool_running(id, &key);
        }
        let repo_scope = scope.for_repo(spec);
        // osv-scanner is provisioned outside the limit; a failure there stops the run (#587).
        let (findings, note, files) = match dep_audit_limit {
            Some(limit) => {
                Box::pin(crate::dep_audit::run_dep_audit_bounded(
                    spec,
                    dir,
                    &repo_scope,
                    tools,
                    limit,
                ))
                .await?
            }
            None => {
                Box::pin(crate::dep_audit::run_dep_audit_listed(
                    spec,
                    dir,
                    &repo_scope,
                    tools,
                ))
                .await?
            }
        };
        let mut note = note;
        if let Some((jobs, id)) = job {
            // The app names the repository on the note. The command line never has, and naming it
            // there would change its report.
            if let Some(note) = &mut note {
                note.repo.get_or_insert_with(|| spec.clone());
            }
            // An audit that checked nothing never reads as zero findings (#198).
            crate::dep_audit::show_dep_audit_progress(
                jobs,
                id,
                &key,
                &crate::dep_audit::dep_audit_progress(findings.len(), note.as_ref(), files.len()),
            );
        }
        audits.push(DepAudit {
            run: OsvRun::from_note(spec, note.as_ref()),
            findings,
            note,
            files,
        });
    }
    if let Some((jobs, id)) = job {
        jobs.settle_unstarted_tools(id, crate::jobs::NEVER_STARTED, |tool| !is_built_in(tool));
    }

    // KEV and EPSS, once per run. The live view gets the runtime and dependency rows only when they
    // are labelled, so it never shows one without. The wait is bounded: both feeds share
    // `vuln_intel::ENRICHMENT_BUDGET` (45 s), after which a feed counts as failed.
    let mut rows: Vec<Finding> = runtime.findings.clone();
    rows.extend(audits.iter().flat_map(|a| a.findings.iter().cloned()));
    let feeds = Box::pin(crate::vuln_intel::fetch_dependency_feeds(
        &rows,
        &audits.iter().map(|a| a.run.clone()).collect::<Vec<_>>(),
    ))
    .await;
    if let Some((jobs, id)) = job {
        if !rows.is_empty() {
            feeds.label(&mut rows);
            jobs.add_findings(id, rows);
        }
    }
    Ok(ToolResults {
        preview,
        runtime,
        audits,
        feeds,
    })
}

/// Whether the live view's tool `key` is one of Camerata's own checks, which run with the review of
/// their repository and not here.
fn is_built_in(key: &str) -> bool {
    key.ends_with("floor") || key.ends_with("architectural")
}

/// [`run_tools`], given up as soon as the person stops the inspection. Dropping the run ends the
/// tool that is running, with everything it started, and removes the private copy.
pub async fn run_tools_until_stopped(
    inputs: ToolInputs<'_>,
    control: &RunControl,
) -> Result<ToolPhase, ToolProvisioningStop> {
    let stopped = async {
        while !control.is_stopped() {
            tokio::time::sleep(CANCEL_POLL).await;
        }
    };
    tokio::select! {
        ended = Box::pin(run_tools(inputs)) => ended.map(|found| ToolPhase::Done(Box::new(found))),
        () = stopped => Ok(ToolPhase::StoppedByPerson),
    }
}

impl ToolPhase {
    /// [`ToolResults::join`], or, after a stop, what the report has to say about tools that never
    /// got to their end: their rules read "did not run", and each repository has a part that did
    /// not run, so the inspection is not a finished one and can be resumed.
    pub fn join(
        self,
        report: &mut ScanReport,
        sources: &[(String, PathBuf)],
        corpus: Option<&camerata_rules::RuleSet>,
    ) {
        match self {
            Self::Done(found) => found.join(report, sources, corpus),
            Self::StoppedByPerson => {
                let stopped = PreviewStopped {
                    why: STOPPED_FIRST.to_string(),
                    unfinished: sources.iter().map(|(spec, _)| spec.clone()).collect(),
                };
                join_scan_preview(report, PreviewRun::default(), corpus, Some(&stopped));
                report.failed_passes.extend(sources.iter().map(|(spec, _)| {
                    crate::ai_audit::FailedPass {
                        repo: spec.clone(),
                        pass: PASS.to_string(),
                        reason: format!("{STOPPED_FIRST}. A resume runs them."),
                        files_not_reviewed: 0,
                        class: crate::ai_audit::FailureClass::Content,
                        files: Vec::new(),
                        attempts: Vec::new(),
                        scope_note: false,
                    }
                }));
                let nothing = DependencyFeeds::nothing_scanned();
                let rows = report.findings.len();
                crate::vuln_intel::join_dependency_feeds(report, rows, &[], &nothing);
            }
        }
    }
}

impl ToolResults {
    /// Add what the tools found to the reviewed `report`: the preview rows, the runtime rows, the
    /// dependency rows and their labels, each with its notes and its ledger stage. After an outage
    /// stop none of them joins (#582), and a resume runs the tools again.
    ///
    /// The corpus severity bounds have the last word on every row, so the caller applies them after
    /// this (see `vuln_intel::apply`).
    pub fn join(
        self,
        report: &mut ScanReport,
        sources: &[(String, PathBuf)],
        corpus: Option<&camerata_rules::RuleSet>,
    ) {
        let Self {
            preview,
            runtime,
            mut audits,
            mut feeds,
        } = self;
        join_scan_preview(report, preview, corpus, None);
        // The runtime rows join the range the feeds label, like a dependency row.
        let runtime_rows_in = report.findings.len();
        crate::runtime_audit::join_runtime_audit(report, sources, runtime);
        let dep_audit_rows_in = report.findings.len();
        if let Some(note) = report.scan_merges_refusal("dependency audit") {
            report.note_once(note);
            audits.clear();
            feeds = feeds.with_nothing_joined();
        }
        let mut osv_runs: Vec<OsvRun> = Vec::new();
        for audit in audits {
            crate::dep_audit::record_audited_files(report, audit.files, Some(&audit.run));
            osv_runs.push(audit.run);
            report.findings.extend(audit.findings);
            report.coverage_notes.extend(audit.note);
        }
        crate::vuln_intel::join_dependency_feeds(report, runtime_rows_in, &osv_runs, &feeds);
        // One ledger stage for the whole loop's rows (see
        // `crate::scan_ledger::record_addition_stage`).
        crate::scan_ledger::record_addition_stage(
            &mut report.ledger,
            "dependency-audit-merge",
            dep_audit_rows_in,
            report.findings.len(),
            "dep_audit_findings",
        );
    }
}

#[cfg(test)]
#[path = "tool_phase/tests.rs"]
mod tests;
