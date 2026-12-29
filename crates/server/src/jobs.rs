//! Async audit JOBS — the delivery layer for scan Mode 3.
//!
//! A scan can take many minutes on a big multi-repo run; holding one HTTP request open that
//! long is fragile (proxy timeouts, a frozen-looking app, all-or-nothing loss). Instead the
//! audit runs in a background `tokio::spawn`, writing PROGRESS + incremental FINDINGS into
//! this store as it goes, and the UI polls the job by id. So the user can submit, walk away,
//! and watch findings stream in — and the run survives a dropped poll because the work is
//! decoupled from the request.
//!
//! In-memory and ephemeral (like the transcript store): a job lives for the app session. The
//! findings accumulated while running are a RAW preview (pre-final-dedup/calibration, but already
//! severity-bounded: see `JobStore::add_findings`); the
//! `report` set on completion is the authoritative result the UI switches to.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use camerata_liveness::LivenessTracker;

use camerata_rules::RuleSet;

use crate::onboard::{Finding, ScanReport};

/// Per-job activity metadata for stall detection and cancel signalling.
#[derive(Debug, Clone)]
pub struct JobMeta {
    /// Liveness tracker: wraps the epoch-ms timestamp + optional progress label.
    /// Replaces the previous bare `last_activity_ms: u128` field.
    pub tracker: LivenessTracker,
    /// Set to `true` when a cancel has been requested; checked by the job worker.
    pub cancel_requested: Arc<std::sync::atomic::AtomicBool>,
    /// The job's work is done and its result is being saved: too late to stop it
    /// ([`JobStore::close_to_stops`]).
    saving: bool,
    /// The rule corpus the job's scan runs against, registered by the scan (see
    /// [`JobStore::set_preview_corpus`]) so the live preview can apply the same severity
    /// bounds the final report will. Released when the job ends.
    pub preview_corpus: Option<Arc<RuleSet>>,
    /// While set, the job's body is still running: [`JobStore::finish`] and [`JobStore::fail`]
    /// keep the end in `held_end` instead of applying it (#942, see [`JobStore::hold_end`]).
    end_held: bool,
    /// The end the body asked for while `end_held` was set, applied by
    /// [`JobStore::release_end`].
    held_end: Option<end_hold::HeldEnd>,
    /// The waits the provider asked for that are running now (#948), served by the job poll
    /// ([`JobStore::provider_wait`]).
    provider_waits: provider_wait::Marks,
}

mod end_hold;
mod provider_wait;
mod start_claim;
mod stop;

pub use provider_wait::{ProviderWait, ProviderWaitGuard, ProviderWaitReason};
pub(crate) use start_claim::{AlreadyRunning, StartClaim};
#[cfg(test)]
pub(crate) use stop::late_press::LatePress;
pub(crate) use stop::Stopped;

/// The lifecycle status of one deterministic scan tool, mirroring how the AI passes stream
/// `running` → `done` into the transcript. Stable wire strings so the UI can style each state.
pub mod det_status {
    /// Queued but not started.
    pub const STARTING: &str = "starting";
    /// The tool is executing.
    pub const RUNNING: &str = "running";
    /// The tool finished (findings counted).
    pub const DONE: &str = "done";
    /// The tool ended without checking anything (#198): it did not run, failed or found nothing
    /// it could check. Its findings count is not a result, so the panel never reads it as zero
    /// findings; [`super::DetToolProgress::reason`] says why, in the run record's own words.
    pub const NOT_CHECKED: &str = "not_checked";
}

/// Why a declared tool that never started checked nothing, when nothing says more.
pub const NEVER_STARTED: &str = "it did not start in this run";

/// One deterministic-scan tool's live progress: which tool, its lifecycle status, and how
/// many findings it has produced so far. The "floor" (the always-on security scanner) is one
/// such entry; each scan-preview tool (clippy/ruff/eslint/semgrep) is another. Keyed by
/// `tool` so a status/findings update locates the right row.
#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct DetToolProgress {
    /// The tool name (`floor`, `clippy`, `ruff`, `eslint`, `semgrep`, …).
    pub tool: String,
    /// `starting` | `running` | `done` | `not_checked` (see [`det_status`]).
    pub status: String,
    /// Findings this tool has produced so far.
    pub findings: usize,
    /// Why a `not_checked` tool checked nothing: the coverage note the run records for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The deterministic pass's overall progress: every tool's per-row state plus an aggregate
/// done/total so the UI can render a single bar AND the per-tool breakdown. Mirrors the AI
/// passes' `done`/`total` shape so the cockpit renders both consistently.
#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct DetProgress {
    /// Per-tool rows in registration order (floor first, then each preview tool).
    pub tools: Vec<DetToolProgress>,
    /// Tools finished (`status == done`).
    pub done: usize,
    /// Tools known so far (grows as the floor + each preview tool registers).
    pub total: usize,
}

/// Where one post-scan stage stands inside a batch, for the cockpit's status line ("Calibration:
/// batch msgbatch_x, 12,400 of 30,000 ended, 41 min"). Set by the shared batch runner on every
/// poll tick from the provider's own counts.
#[derive(Clone, Debug, Serialize, Default, PartialEq, Eq)]
pub struct StageProgress {
    /// The stage's short name (`calibration`, `fix`, ...).
    pub stage: String,
    /// Items that have ended (succeeded, errored, cancelled or expired) so far.
    pub done: usize,
    /// Items the stage submitted in all.
    pub total: usize,
    /// Epoch-ms at which this stage first reported progress, so the cockpit can show how long it
    /// has been running.
    pub since_ms: u128,
}

/// A live audit job's state, as the UI polls it.
#[derive(Clone, Debug, Serialize, Default)]
pub struct JobState {
    /// `running` | `done` | `failed`.
    pub status: String,
    /// Passes completed so far.
    pub done: usize,
    /// Total passes known so far (grows as repos are fetched + chunked).
    pub total: usize,
    /// Passes that were refused and did NOT run (the spend limit). Counted separately from
    /// `done` so a stopped scan never reads as 100% complete.
    #[serde(default)]
    pub not_run: usize,
    /// Findings discovered so far — a live preview (pre-final calibration).
    pub findings: Vec<Finding>,
    /// Live progress of the DETERMINISTIC pass (the always-on floor + the scan-preview
    /// tools) — per-tool status + findings + an overall done/total. Separate from the AI
    /// `done`/`total` above so the UI can show a "Deterministic scan" progress view even in
    /// deterministic-only mode (where the AI agent drawer is empty).
    #[serde(default)]
    pub deterministic: DetProgress,
    /// The final, authoritative report once `status == "done"`.
    pub report: Option<ScanReport>,
    /// A human note (e.g. the failure reason).
    pub message: Option<String>,
    /// Batch mode (#61): the Anthropic Message Batch id currently being processed
    /// (`msgbatch_01...`). Set when the batch scan mode submits a batch; cleared on
    /// completion. The UI can surface this for status/debugging ("batch in flight:
    /// msgbatch_01AbCd"). `None` for parallel/sequential mode jobs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_id: Option<String>,
    /// Where the stage currently waiting on a batch stands (see [`StageProgress`]). `None` before
    /// any stage reports and after the job ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_progress: Option<StageProgress>,
    /// ROUTES-5: the project this job scanned, captured at creation from the active
    /// project. `latest_deep_report(project_id)` filters on this so a project's
    /// deep-report export returns ITS OWN latest deep report, not an arbitrary one.
    /// `None` for jobs created with no active project (e.g. an ad-hoc repo scan).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// ROUTES-5: epoch-ms at which the job completed (`finish`). Used to pick the LATEST
    /// deep report within a project deterministically instead of relying on HashMap
    /// iteration order. `None` while the job is still running / failed / cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at_ms: Option<u128>,
    /// The run's cost against the amount approved (its spend limit): approved, spent, projected,
    /// pieces done and left, and on a stop the new estimate and the difference (see
    /// [`crate::cost_checkpoint`]). `None` for a job with no spend limit or before the first
    /// piece finishes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_checkpoint: Option<crate::cost_checkpoint::CostCheckpoint>,
    /// The rule file a start refused on (#816): the job failed before it began because the rule
    /// library did not load in full, and this is the first rule file the refusal names, for the
    /// app's Show button. `None` for every other failure, and when the refusal names only the
    /// library folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_file: Option<crate::RuleFileProblem>,
}

impl JobState {
    fn running(project_id: Option<String>) -> Self {
        Self {
            status: "running".to_string(),
            project_id,
            ..Self::default()
        }
    }
}

/// In-memory job store, shared into handlers + the background worker.
#[derive(Clone)]
pub struct JobStore {
    inner: Arc<Mutex<HashMap<String, JobState>>>,
    counter: Arc<AtomicU64>,
    /// What tells this store's ids from those of every other start of the server
    /// ([`stop::store_mark`]).
    mark: Arc<str>,
    job_meta: Arc<Mutex<HashMap<String, JobMeta>>>,
    /// The app's usage ledger (the usage meter in the nav), when these are the app's jobs: a
    /// job's meter passes it the paid calls that skip the shared model client (#197).
    usage_ledger: Option<Arc<crate::usage_ledger::UsageLedger>>,
}

/// The key a deterministic tool is tracked under in a job's progress. A one-repo scan keeps the
/// tool's own name. A scan over several repos keys it by repo and tool (`owner/repo:eslint`), so
/// the second repo's run of a tool starts its own row instead of overwriting the first's count.
#[must_use]
pub fn progress_tool_key(repo: &str, tool: &str, multi_repo: bool) -> String {
    if multi_repo && !repo.is_empty() {
        format!("{repo}:{tool}")
    } else {
        tool.to_string()
    }
}

impl Default for JobStore {
    fn default() -> Self {
        Self::new()
    }
}

impl JobStore {
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
            counter: Arc::new(AtomicU64::new(0)),
            mark: stop::store_mark(),
            job_meta: Arc::new(Mutex::new(HashMap::new())),
            usage_ledger: None,
        }
    }

    /// These jobs are the app's: each job's meter reports to `ledger` too (#197).
    #[must_use]
    pub fn with_usage_ledger(mut self, ledger: Arc<crate::usage_ledger::UsageLedger>) -> Self {
        self.usage_ledger = Some(ledger);
        self
    }

    /// The app's usage ledger, when these are the app's jobs.
    pub(crate) fn usage_ledger(&self) -> Option<Arc<crate::usage_ledger::UsageLedger>> {
        self.usage_ledger.clone()
    }

    /// Create a fresh `running` job and return its id.
    ///
    /// `project_id` is the active project this scan belongs to (or `None` for an ad-hoc
    /// scan with no active project). It is recorded on the job so `latest_deep_report`
    /// can return a project's OWN latest deep report (ROUTES-5).
    pub fn create(&self, _label: &str, project_id: Option<String>) -> String {
        let job = |_: &HashMap<String, JobState>| {
            Ok::<_, std::convert::Infallible>(JobState::running(project_id))
        };
        match self.insert_job(job) {
            Ok(id) => id,
            Err(never) => match never {},
        }
    }

    fn lock_jobs(&self) -> std::sync::MutexGuard<'_, HashMap<String, JobState>> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Add the job `make` gives for the jobs there are, looked at and added under one lock.
    fn insert_job<E>(
        &self,
        make: impl FnOnce(&HashMap<String, JobState>) -> Result<JobState, E>,
    ) -> Result<String, E> {
        let mut jobs = self.lock_jobs();
        let job = make(&jobs)?;
        let number = self.counter.fetch_add(1, Ordering::Relaxed) + 1;
        let id = format!("job-{}-{number}", self.mark);
        let meta = JobMeta {
            // LivenessTracker::new() initialises to current wall clock (not stalled).
            tracker: LivenessTracker::new(),
            cancel_requested: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            saving: false,
            preview_corpus: None,
            end_held: false,
            held_end: None,
            provider_waits: provider_wait::Marks::new(),
        };
        // Before the job can be found: a stop looks for this right after it found the job.
        self.job_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id.clone(), meta);
        jobs.insert(id.clone(), job);
        Ok(id)
    }

    /// Run `f` on the job's metadata, if the job is known.
    fn with_meta<F: FnOnce(&mut JobMeta)>(&self, id: &str, f: F) {
        if let Some(meta) = self
            .job_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_mut(id)
        {
            f(meta);
        }
    }

    fn with<F: FnOnce(&mut JobState)>(&self, id: &str, f: F) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(j) = g.get_mut(id) {
                f(j);
            }
        }
    }

    /// Update the job's last-activity timestamp to now. Called by `det_tool_running`,
    /// `det_tool_done`, and the streaming scan-tool path (per stdout line and per mtime
    /// advance) so idle time stays low while a tool is actively running.
    pub(crate) fn touch_activity(&self, id: &str) {
        if let Some(meta) = self
            .job_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
        {
            meta.tracker.tick();
        }
    }

    /// Grow the known total pass count (repos are discovered + chunked incrementally, so the
    /// denominator climbs as the job learns how much work there is).
    pub fn add_total(&self, id: &str, n: usize) {
        self.with(id, |j| j.total += n);
    }

    /// Mark `n` passes complete.
    pub fn inc_done(&self, id: &str, n: usize) {
        self.with(id, |j| j.done += n);
    }

    /// Keep the run's latest cost checkpoint on the job, for the UI that polls it. Its spent
    /// figure never goes below what the job already heard ([`Self::note_spent`]): a checkpoint
    /// built before another piece's call and published after it would otherwise take the panel
    /// back (#197).
    pub fn set_cost_checkpoint(&self, id: &str, mut cp: crate::cost_checkpoint::CostCheckpoint) {
        self.with(id, |j| {
            if let Some(heard) = j.cost_checkpoint.as_ref().map(|c| c.spent_usd) {
                if heard > cp.spent_usd {
                    cp.spent_usd = heard;
                    cp.projected_usd = cp.projected_usd.max(heard);
                }
            }
            j.cost_checkpoint = Some(cp);
        });
    }

    /// Record `n` passes that were refused and did not run. NOT counted in `done`.
    pub fn inc_not_run(&self, id: &str, n: usize) {
        self.with(id, |j| j.not_run += n);
    }

    /// Register (or, with `None`, clear) the rule corpus the job's scan runs against. From then
    /// on [`Self::add_findings`] bounds every streamed finding by the corpus's authored severity
    /// bounds. The scan calls this once, at the top of `audit_repos`, where its corpus is in
    /// scope; no streaming call site has to carry the corpus itself. Released when the job
    /// finishes, fails or is cancelled.
    pub fn set_preview_corpus(&self, id: &str, corpus: Option<&RuleSet>) {
        if let Ok(mut m) = self.job_meta.lock() {
            if let Some(meta) = m.get_mut(id) {
                meta.preview_corpus = corpus.map(|c| Arc::new(c.clone()));
            }
        }
    }

    /// The corpus registered for `id`, if any (see [`Self::set_preview_corpus`]).
    pub(crate) fn preview_corpus_for(&self, id: &str) -> Option<Arc<RuleSet>> {
        self.job_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .and_then(|m| m.preview_corpus.clone())
    }

    /// Append findings discovered by a pass (live preview).
    ///
    /// The preview is RAW in that it precedes the final dedup and calibration, but it is never
    /// UNBOUNDED: every finding is run through the same severity chain as the final report
    /// ([`crate::severity_bounds::apply_scan_severity_bounds`]: floor, C4-R1, ceilings) before it
    /// is stored, so a finding cannot flash a severity above its rule's `max_severity` and then
    /// drop when the report lands. With no corpus registered for the job, the bounds that need
    /// none (the deviation ceiling's default, C4-R1) still apply, as in a scan that ran without
    /// one. The streamed `kind` is whatever the producer had assigned by now, so a bound that
    /// needs a kind (the floor, the deviation ceiling) applies only once the producer set it.
    pub fn add_findings(&self, id: &str, mut findings: Vec<Finding>) {
        let corpus = self.preview_corpus_for(id);
        crate::severity_bounds::apply_scan_severity_bounds(&mut findings, corpus.as_deref());
        self.with(id, |j| j.findings.extend(findings));
    }

    /// Release the job's registered corpus: it is only needed while findings are streaming.
    fn release_preview_corpus(&self, id: &str) {
        self.set_preview_corpus(id, None);
    }

    /// Register a deterministic tool that is about to run (status `starting`), growing the
    /// deterministic `total`. Idempotent on `tool`: registering an ALREADY-KNOWN tool is a
    /// no-op (it neither double-counts the total NOR resets an in-flight/done status — so a
    /// later `det_tool_done` still sees its true prior state). Called as the floor and each
    /// preview tool come into scope, so the per-tool list + denominator build up live.
    pub fn det_register_tool(&self, id: &str, tool: &str) {
        self.with(id, |j| {
            if j.deterministic.tools.iter().any(|t| t.tool == tool) {
                return;
            }
            j.deterministic.tools.push(DetToolProgress {
                tool: tool.to_string(),
                status: det_status::STARTING.to_string(),
                findings: 0,
                reason: None,
            });
            j.deterministic.total += 1;
        });
    }

    /// Mark a deterministic tool as `running`. Registers it first if unseen (so a caller can
    /// skip the explicit register step). Does not change the done count.
    pub fn det_tool_running(&self, id: &str, tool: &str) {
        self.det_register_tool(id, tool);
        self.with(id, |j| {
            if let Some(t) = j.deterministic.tools.iter_mut().find(|t| t.tool == tool) {
                t.status = det_status::RUNNING.to_string();
            }
        });
        self.touch_activity(id);
    }

    /// Mark a deterministic tool `done` with its final findings count, incrementing the
    /// deterministic `done` aggregate once (a re-finish of an already-done tool is a no-op on
    /// the aggregate). Registers the tool first if unseen.
    pub fn det_tool_done(&self, id: &str, tool: &str, findings: usize) {
        self.det_register_tool(id, tool);
        self.with(id, |j| {
            if let Some(t) = j.deterministic.tools.iter_mut().find(|t| t.tool == tool) {
                let was_done = t.status == det_status::DONE || t.status == det_status::NOT_CHECKED;
                t.status = det_status::DONE.to_string();
                t.findings = findings;
                t.reason = None;
                if !was_done {
                    j.deterministic.done += 1;
                }
            }
        });
        self.touch_activity(id);
    }

    /// Mark a deterministic tool as ended without checking anything (#198), with `reason` in the
    /// run record's own words. It counts toward the deterministic `done` aggregate once, like a
    /// finished tool (it will not run again in this job), but it never reads as zero findings.
    /// Registers the tool first if unseen.
    pub fn det_tool_not_checked(&self, id: &str, tool: &str, reason: impl Into<String>) {
        self.det_register_tool(id, tool);
        let reason = reason.into();
        self.with(id, |j| {
            if let Some(t) = j.deterministic.tools.iter_mut().find(|t| t.tool == tool) {
                let was_ended = t.status == det_status::DONE || t.status == det_status::NOT_CHECKED;
                t.status = det_status::NOT_CHECKED.to_string();
                t.findings = 0;
                t.reason = Some(reason);
                if !was_ended {
                    j.deterministic.done += 1;
                }
            }
        });
        self.touch_activity(id);
    }

    /// Pre-declare the COMPLETE set of deterministic tools the scan will run, all at once,
    /// before any of them starts executing.  This is the "N" in the "1/N tools" progress
    /// display: by registering every tool upfront the UI shows the true pipeline size from
    /// the very first poll rather than growing the denominator one tool at a time.
    ///
    /// Each tool is registered with status `starting`; subsequent `det_tool_running` /
    /// `det_tool_done` calls update them in place.  Idempotent: already-known tools are
    /// skipped (their existing status/findings are not reset).
    pub fn declare_tools(&self, id: &str, tools: &[&str]) {
        for tool in tools {
            self.det_register_tool(id, tool);
        }
    }

    /// [`Self::declare_tools`] for one repo of a multi-repo scan: each tool is declared under the
    /// key [`progress_tool_key`] gives it for that repo, so the denominator counts a tool once
    /// per repo it will run on.
    pub fn declare_repo_tools(&self, id: &str, repo: &str, tools: &[&str]) {
        for tool in tools {
            self.det_register_tool(id, &progress_tool_key(repo, tool, true));
        }
    }

    /// End every declared tool that never started, with `reason`: the step it belongs to is over,
    /// so it will not run in this job and must not read as one that still waits. A tool that ended
    /// or runs keeps its state.
    pub fn settle_unstarted_tools(&self, id: &str, reason: &str, belongs: impl Fn(&str) -> bool) {
        let waiting: Vec<String> = self
            .det_progress(id)
            .map(|p| p.tools)
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.status == det_status::STARTING && belongs(&t.tool))
            .map(|t| t.tool)
            .collect();
        for tool in waiting {
            self.det_tool_not_checked(id, &tool, reason);
        }
    }

    /// Snapshot the deterministic progress (test/poll helper).
    #[must_use]
    pub fn det_progress(&self, id: &str) -> Option<DetProgress> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.get(id).map(|j| j.deterministic.clone()))
    }

    /// Record the Anthropic Message Batch id on the job. Called by the batch scan mode
    /// immediately after `Llm::submit_batch` succeeds so the UI can display the batch id
    /// in the status line. Cleared by `finish` (the batch completed and the id is no
    /// longer informative).
    pub fn set_batch_id(&self, id: &str, batch_id: impl Into<String>) {
        self.with(id, |j| j.batch_id = Some(batch_id.into()));
    }

    /// Report how far `stage` has got inside its batch: `done` of `total` items ended. Called on
    /// every poll tick by the shared batch runner. It also counts as activity on the job, so a
    /// batch that runs for hours never reads as stalled while its polls succeed, and it labels the
    /// liveness tracker so the stall warning can say what the job is waiting for.
    pub fn set_stage_progress(
        &self,
        id: &str,
        stage: crate::stage_telemetry::Stage,
        done: usize,
        total: usize,
    ) {
        let label = stage.label();
        let now = now_epoch_ms();
        self.with(id, |j| {
            let since_ms = match &j.stage_progress {
                Some(p) if p.stage == label => p.since_ms,
                _ => now,
            };
            j.stage_progress = Some(StageProgress {
                stage: label.to_string(),
                done,
                total,
                since_ms,
            });
        });
        if let Some(meta) = self
            .job_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
        {
            meta.tracker
                .record_progress(format!("{label}: {done} of {total} ended"));
        }
    }

    /// Make the job look as if nothing had happened on it for a long time, so a test can see
    /// that a later call touched it.
    #[cfg(test)]
    pub(crate) fn age_activity_for_test(&self, id: &str) {
        if let Some(meta) = self
            .job_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_mut(id)
        {
            meta.tracker = LivenessTracker::with_initial_ms(1);
        }
    }

    /// The stage is paused waiting out a rate limit or an overload: count it as activity and say
    /// so on the liveness label, so a long `retry-after` never reads as a stalled job.
    pub fn note_paused(&self, id: &str) {
        if let Some(meta) = self
            .job_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
        {
            meta.tracker.record_progress("paused: rate limited");
        }
    }

    /// `llm`, telling this job while each of its turns streams (#984): every content event moves
    /// the job's activity clock, so a single long turn never reads as a stall. Keepalives do not
    /// ([`camerata_llm::turn_progress`]).
    pub(crate) fn watch_turns(&self, id: &str, llm: crate::llm::Llm) -> crate::llm::Llm {
        let (jobs, id) = (self.clone(), id.to_string());
        llm.with_turn_progress(camerata_llm::TurnProgress::new(move || {
            jobs.touch_activity(&id);
        }))
    }

    /// The label the job's liveness tracker last recorded (`calibration: 6 of 6 ended`), which
    /// outlives the stage's progress line.
    #[cfg(test)]
    pub(crate) fn last_progress_label(&self, id: &str) -> Option<String> {
        self.job_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .and_then(|m| m.tracker.last_label())
    }

    /// The stage is no longer waiting on a batch: drop its progress line.
    pub fn clear_stage_progress(&self, id: &str) {
        self.with(id, |j| j.stage_progress = None);
    }

    /// The run behind the job has spent `spent_usd` in all (the figure its spend limit is checked
    /// against): the cost panel's "Spent" is brought up to it (#197). The panel otherwise hears
    /// the spend only when a piece ends or a pause is recorded, so it fell behind every call made
    /// after that. Only ever raised: a later stage's meter starts from the run's figure, and a
    /// reading never goes back. Nothing without a cost checkpoint (a run with no spend limit).
    pub fn note_spent(&self, id: &str, spent_usd: f64) {
        self.with(id, |j| {
            if let Some(cp) = j.cost_checkpoint.as_mut() {
                if spent_usd > cp.spent_usd {
                    cp.spent_usd = spent_usd;
                    cp.projected_usd = cp.projected_usd.max(spent_usd);
                }
            }
        });
    }

    /// Request cancellation of a job by setting its cancel flag. The background worker is
    /// expected to check `is_cancel_requested` periodically and stop early.
    pub fn request_cancel(&self, id: &str) {
        if let Some(meta) = self
            .job_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
        {
            meta.cancel_requested
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Return `true` when a cancel has been requested for this job, or when the job is gone. Only a
    /// job that is over is ever removed ([`Self::remove_finished_for_project`]), so what still
    /// works for a removed one was stopped and must not go on.
    pub fn is_cancel_requested(&self, id: &str) -> bool {
        self.job_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .is_none_or(|m| m.cancel_requested.load(std::sync::atomic::Ordering::SeqCst))
    }

    /// How many milliseconds has this job been idle (no tool activity) relative to `now_ms`?
    /// Returns `None` for an unknown job id.
    ///
    /// The signature accepts and returns `u128` for backwards-compatibility with the HTTP
    /// polling endpoint. Internally delegates to `LivenessTracker::idle_ms` (which uses `u64`
    /// — safe for all practical wall-clock values, saturating past year 584 million).
    pub fn idle_ms(&self, id: &str, now_ms: u128) -> Option<u128> {
        self.job_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .map(|m| u128::from(m.tracker.idle_ms(now_ms.try_into().unwrap_or(u64::MAX))))
    }

    /// Finish the job with the authoritative report.
    ///
    /// No-op if the job was already `cancelled`: cancellation is terminal, so a late completion
    /// from a worker that hadn't yet observed the cancel flag must not resurrect it to `done`.
    /// The one exception is a report that misses nothing ([`Self::finishes_all_the_same`]).
    pub fn finish(&self, id: &str, report: ScanReport) {
        let Some(end_hold::HeldEnd::Finish(report)) =
            self.keep_if_held(id, end_hold::HeldEnd::Finish(Box::new(report)))
        else {
            return;
        };
        let report = *report;
        let now_ms = now_epoch_ms();
        self.with(id, |j| {
            if !self.stays_stopped(id, j) {
                j.status = "done".to_string();
                j.report = Some(report);
                j.batch_id = None; // batch completed — id no longer informative
                j.stage_progress = None;
                // ROUTES-5: stamp completion time so latest_deep_report can pick the newest
                // deep report within a project deterministically (not by HashMap order).
                j.completed_at_ms = Some(now_ms);
            }
            // Under the same lock as the change, so no reader sees the end before the hooks did.
            self.ended(id, j);
        });
        self.release_preview_corpus(id);
    }

    /// Fail the job with a reason.
    ///
    /// No-op if the job was already `cancelled` (see [`Self::finish`]): a cancelled job stays
    /// cancelled even if the worker later reports an error on its way out.
    pub fn fail(&self, id: &str, message: impl Into<String>) {
        let Some(end_hold::HeldEnd::Fail(message)) =
            self.keep_if_held(id, end_hold::HeldEnd::Fail(message.into()))
        else {
            return;
        };
        self.with(id, |j| {
            if !self.stays_stopped(id, j) {
                j.status = "failed".to_string();
                j.message = Some(message);
            }
            // Under the same lock as the change, so no reader sees the end before the hooks did.
            self.ended(id, j);
        });
        self.release_preview_corpus(id);
    }

    /// Fail the job because its start was refused on a rule library that did not load in full
    /// (#816): the refusal's sentence is the job's message, and the rule file it names (if any) is
    /// kept for the app's Show button.
    pub fn fail_on_rule_library(&self, id: &str, refusal: crate::RuleLibraryRefusal) {
        self.fail(id, refusal.message);
        self.with(id, |j| {
            if j.status == "failed" {
                j.rule_file = refusal.rule_file;
            }
        });
    }

    /// Snapshot a job's state (None for an unknown id).
    #[must_use]
    pub fn get(&self, id: &str) -> Option<JobState> {
        self.inner.lock().ok().and_then(|g| g.get(id).cloned())
    }

    /// ROUTES-5: return the deep-tier report from `project_id`'s most recently COMPLETED
    /// deep-audit job.
    ///
    /// Filters to jobs whose `project_id` matches AND that carry a non-None `report.deep`,
    /// then picks the one with the greatest `completed_at_ms` (newest wins WITHIN the
    /// project). Previously this iterated all jobs in HashMap order and returned the FIRST
    /// deep report found — an arbitrary job that could belong to a DIFFERENT project. Used by
    /// the `GET /api/projects/:id/deep-report` export to find that project's last successful
    /// deep audit without needing the job id. Returns `None` when the project has no completed
    /// deep report yet.
    #[must_use]
    pub fn latest_deep_report(&self, project_id: &str) -> Option<crate::ai_audit::DeepReport> {
        self.latest_deep_report_with_key_values(project_id)
            .map(|(deep, _)| deep)
    }

    /// [`Self::latest_deep_report`] with the key values its run's secret search found (#924), so
    /// the export can refuse a deep report that holds one.
    pub fn latest_deep_report_with_key_values(
        &self,
        project_id: &str,
    ) -> Option<(
        crate::ai_audit::DeepReport,
        crate::key_values::KeyValueRecord,
    )> {
        let guard = self.inner.lock().ok()?;
        guard
            .values()
            .filter(|j| j.project_id.as_deref() == Some(project_id))
            .filter_map(|j| {
                let report = j.report.as_ref()?;
                let deep = report.deep.clone()?;
                // Order by completion time; a completed deep job always has completed_at_ms,
                // but default to 0 defensively so a stamped job never loses to an unstamped one.
                Some((
                    j.completed_at_ms.unwrap_or(0),
                    (deep, report.ledger.key_values().clone()),
                ))
            })
            .max_by_key(|(ts, _)| *ts)
            .map(|(_, found)| found)
    }

    /// Put the key-value record of a saved inspection (#1005) on every finished job of
    /// `project_id` whose report is that inspection (the run that started at `started_at`), so
    /// the deep report export reads the same record as the other exports. Returns how many jobs
    /// took it.
    pub fn record_key_values(
        &self,
        project_id: &str,
        started_at: &str,
        record: &crate::key_values::KeyValueRecord,
    ) -> usize {
        let Ok(mut guard) = self.inner.lock() else {
            return 0;
        };
        let mut n = 0;
        for job in guard.values_mut() {
            if job.project_id.as_deref() != Some(project_id) {
                continue;
            }
            if let Some(report) = job.report.as_mut() {
                if report.provenance.started_at == started_at {
                    report.ledger.record_key_values(record.clone());
                    n += 1;
                }
            }
        }
        n
    }

    /// Whether a scan job that could be touching `project_id`'s repos is still `running`. A job
    /// created with no active project (`project_id == None`) might be scanning ANY repo, so it
    /// counts for every project: source deletion errs toward refusing, never toward removing a
    /// checkout out from under a live scan.
    #[must_use]
    pub fn has_running_for_project(&self, project_id: &str) -> bool {
        self.inner.lock().is_ok_and(|g| {
            g.values().any(|j| {
                j.status == "running"
                    && j.project_id
                        .as_deref()
                        .is_none_or(|owner| owner == project_id)
            })
        })
    }

    /// Drop every FINISHED (`done`, `failed` or `cancelled`) job of `project_id`, with its
    /// bookkeeping; returns how many were dropped. A finished job holds its report and streamed
    /// findings in memory, i.e. client code excerpts; running jobs are left alone.
    pub fn remove_finished_for_project(&self, project_id: &str) -> usize {
        let Ok(mut jobs) = self.inner.lock() else {
            return 0;
        };
        let doomed: Vec<String> = jobs
            .iter()
            .filter(|(_, j)| j.status != "running" && j.project_id.as_deref() == Some(project_id))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &doomed {
            jobs.remove(id);
        }
        drop(jobs);
        if let Ok(mut meta) = self.job_meta.lock() {
            for id in &doomed {
                meta.remove(id);
            }
        }
        doomed.len()
    }

    /// Test-only: force a job's completion timestamp so `latest_deep_report`'s "newest
    /// wins within a project" ordering can be exercised deterministically (two jobs finished
    /// in the same wall-clock millisecond would otherwise tie).
    #[cfg(test)]
    fn set_completed_at_ms(&self, id: &str, ms: u128) {
        self.with(id, |j| j.completed_at_ms = Some(ms));
    }
}

/// Current wall-clock epoch time in milliseconds. Saturates to 0 if the clock is before the
/// epoch (never in practice). Kept module-local so `finish` can stamp completion time.
fn now_epoch_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(rule: &str) -> Finding {
        Finding {
            could_be_intentional: false,
            site_key: String::new(),
            group_path: Vec::new(),
            group_role: crate::review_tree::GroupRole::Primary,
            review: Default::default(),
            flagged_by: Vec::new(),
            possible_duplicate_of: None,
            repo: "me/api".into(),
            kind: None,
            path: "src/x.rs".into(),
            line: 1,
            rule_id: rule.into(),
            severity: "high".into(),
            snippet: "x".into(),
            detail: "d".into(),
            status: "active".into(),
            also_matches: Vec::new(),
            preview: false,
            preview_tool: None,
            tool_fixable: None,
            in_test: false,
            needs_review: false,
            confidence: None,
            effort: None,
            category: None,
            located: true,
            captures: Default::default(),
            evaluated_option_id: None,
            also_locations: Vec::new(),
            compared_with: None,
            all_calls: None,
            fix_specific: None,
            calibration_rationale: None,
        }
    }

    #[test]
    fn lifecycle_create_progress_findings_finish() {
        let store = JobStore::new();
        let id = store.create("audit", None);
        assert_eq!(store.get(&id).unwrap().status, "running");

        store.add_total(&id, 4);
        store.inc_done(&id, 1);
        store.add_findings(&id, vec![finding("R1")]);
        store.inc_done(&id, 1);
        store.add_findings(&id, vec![finding("R2"), finding("R3")]);

        let j = store.get(&id).unwrap();
        assert_eq!((j.done, j.total), (2, 4));
        assert_eq!(j.findings.len(), 3);
        assert!(j.report.is_none());

        let report = ScanReport::gated(&["me/api".to_string()]);
        store.finish(&id, report);
        let j = store.get(&id).unwrap();
        assert_eq!(j.status, "done");
        assert!(j.report.is_some());
    }

    /// A corpus with one rule that declares `max_severity = "low"`.
    fn ceiling_corpus() -> RuleSet {
        let mut rule = camerata_rules::bare_rule("CEIL-1", "test-fixture");
        rule.max_severity = Some("low".to_string());
        let mut set = RuleSet::default();
        set.push(rule);
        set
    }

    fn streamed_severities(store: &JobStore, id: &str) -> Vec<String> {
        store
            .get(id)
            .unwrap()
            .findings
            .iter()
            .map(|f| f.severity.clone())
            .collect()
    }

    /// The live preview must never show a severity the finished scan cannot end with: a finding
    /// whose rule declares a ceiling is clamped the moment it is streamed, not at the final
    /// report. FAILS BEFORE THE FIX: `add_findings` stored the producer's severity verbatim, so
    /// a `critical` flashed in the cockpit and then dropped to `low`.
    #[test]
    fn streamed_findings_never_exceed_a_declared_ceiling() {
        let store = JobStore::new();
        let id = store.create("audit", None);
        store.set_preview_corpus(&id, Some(&ceiling_corpus()));

        let mut critical = finding("CEIL-1");
        critical.severity = "critical".into();
        let unbounded = finding("OTHER-1"); // no rule, no bound: keeps its own severity
        store.add_findings(&id, vec![critical, unbounded]);

        assert_eq!(streamed_severities(&store, &id), vec!["low", "high"]);
    }

    /// Every path that streams a finding goes through `add_findings`, so the bound applies to
    /// each of them without the call sites having to remember it.
    #[test]
    fn every_streamed_batch_is_bounded_not_just_the_first() {
        let store = JobStore::new();
        let id = store.create("audit", None);
        store.set_preview_corpus(&id, Some(&ceiling_corpus()));
        for _ in 0..3 {
            let mut f = finding("CEIL-1");
            f.severity = "critical".into();
            store.add_findings(&id, vec![f]);
        }
        assert_eq!(streamed_severities(&store, &id), vec!["low", "low", "low"]);
    }

    /// The preview shows the same C4-R1 `info` for an unlocated finding as the final report.
    #[test]
    fn a_streamed_unlocated_finding_is_already_info() {
        let store = JobStore::new();
        let id = store.create("audit", None);
        store.set_preview_corpus(&id, Some(&ceiling_corpus()));
        let mut f = finding("OTHER-1");
        f.path = String::new();
        f.line = 0;
        store.add_findings(&id, vec![f]);
        assert_eq!(streamed_severities(&store, &id), vec!["info"]);
    }

    /// With no corpus registered the bounds that need no corpus (the deviation ceiling's
    /// `medium` default, C4-R1) still apply, exactly as for a scan that ran without a corpus;
    /// the per-rule ceiling, which needs the corpus, does not.
    #[test]
    fn with_no_corpus_registered_only_the_corpus_free_bounds_apply() {
        let store = JobStore::new();
        let id = store.create("audit", None);
        let mut ceiling_rule = finding("CEIL-1");
        ceiling_rule.severity = "critical".into();
        let mut unlocated = finding("OTHER-1");
        unlocated.path = String::new();
        unlocated.line = 0;
        store.add_findings(&id, vec![ceiling_rule, unlocated]);
        assert_eq!(streamed_severities(&store, &id), vec!["critical", "info"]);
    }

    /// The corpus is per job and is released when the job ends, however it ends.
    #[test]
    fn the_preview_corpus_is_per_job_and_released_when_the_job_ends() {
        let store = JobStore::new();
        let a = store.create("audit", None);
        let b = store.create("audit", None);
        store.set_preview_corpus(&a, Some(&ceiling_corpus()));
        assert!(store.preview_corpus_for(&a).is_some());
        assert!(
            store.preview_corpus_for(&b).is_none(),
            "a corpus registered for one job must not bound another job's preview"
        );

        store.finish(&a, ScanReport::gated(&["me/api".to_string()]));
        assert!(store.preview_corpus_for(&a).is_none(), "released on finish");

        let failed = store.create("audit", None);
        store.set_preview_corpus(&failed, Some(&ceiling_corpus()));
        store.fail(&failed, "boom");
        assert!(
            store.preview_corpus_for(&failed).is_none(),
            "released on fail"
        );

        let cancelled = store.create("audit", None);
        store.set_preview_corpus(&cancelled, Some(&ceiling_corpus()));
        store.cancel(&cancelled);
        assert!(
            store.preview_corpus_for(&cancelled).is_none(),
            "released on cancel"
        );

        // Registering `None` clears an earlier registration.
        let c = store.create("audit", None);
        store.set_preview_corpus(&c, Some(&ceiling_corpus()));
        store.set_preview_corpus(&c, None);
        assert!(store.preview_corpus_for(&c).is_none());
    }

    #[test]
    fn unique_ids_and_fail_path() {
        let store = JobStore::new();
        let a = store.create("audit", None);
        let b = store.create("audit", None);
        assert_ne!(a, b);
        store.fail(&a, "no token");
        assert_eq!(store.get(&a).unwrap().status, "failed");
        assert_eq!(store.get(&a).unwrap().message.as_deref(), Some("no token"));
        assert!(store.get("job-nope").is_none());
    }

    /// The deterministic-progress model: registering tools grows `total`, a start→done
    /// transition increments `done` exactly once, and findings counts are recorded per tool.
    #[test]
    fn deterministic_progress_lifecycle() {
        let store = JobStore::new();
        let id = store.create("audit", None);

        // Nothing yet.
        let p = store.det_progress(&id).unwrap();
        assert_eq!((p.done, p.total), (0, 0));
        assert!(p.tools.is_empty());

        // The floor registers + runs + finishes.
        store.det_tool_running(&id, "floor");
        let p = store.det_progress(&id).unwrap();
        assert_eq!((p.done, p.total), (0, 1), "running grows total, not done");
        assert_eq!(p.tools[0].tool, "floor");
        assert_eq!(p.tools[0].status, det_status::RUNNING);

        store.det_tool_done(&id, "floor", 3);
        let p = store.det_progress(&id).unwrap();
        assert_eq!((p.done, p.total), (1, 1), "done increments once");
        assert_eq!(p.tools[0].status, det_status::DONE);
        assert_eq!(p.tools[0].findings, 3);

        // A second tool: register (starting) then done.
        store.det_register_tool(&id, "clippy");
        let p = store.det_progress(&id).unwrap();
        assert_eq!((p.done, p.total), (1, 2));
        assert_eq!(p.tools[1].status, det_status::STARTING);

        store.det_tool_done(&id, "clippy", 0);
        let p = store.det_progress(&id).unwrap();
        assert_eq!((p.done, p.total), (2, 2));

        // Re-finishing an already-done tool must not double-count.
        store.det_tool_done(&id, "clippy", 5);
        let p = store.det_progress(&id).unwrap();
        assert_eq!((p.done, p.total), (2, 2), "re-finish is idempotent on done");
        assert_eq!(p.tools[1].findings, 5);
    }

    /// The deterministic progress serializes onto the job state with its `tools`/`done`/
    /// `total` shape (the wire contract the UI's poll deserializes).
    #[test]
    fn deterministic_progress_serializes() {
        let store = JobStore::new();
        let id = store.create("audit", None);
        store.det_tool_done(&id, "floor", 2);
        let js = store.get(&id).unwrap();
        let json = serde_json::to_string(&js).unwrap();
        assert!(json.contains("\"deterministic\""));
        assert!(json.contains("\"floor\""));
        assert!(json.contains("\"tools\""));
        // A round-trip back into a Value confirms the nested shape.
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["deterministic"]["done"].as_u64(), Some(1));
        assert_eq!(v["deterministic"]["total"].as_u64(), Some(1));
        assert_eq!(
            v["deterministic"]["tools"][0]["tool"].as_str(),
            Some("floor")
        );
        assert_eq!(v["deterministic"]["tools"][0]["findings"].as_u64(), Some(2));
    }

    /// `set_batch_id` persists the batch id on the job, and `finish` clears it.
    #[test]
    fn batch_id_lifecycle() {
        let store = JobStore::new();
        let id = store.create("audit", None);

        // Initially absent.
        assert!(store.get(&id).unwrap().batch_id.is_none());

        // Set when a batch is submitted.
        store.set_batch_id(&id, "msgbatch_01AbCd");
        assert_eq!(
            store.get(&id).unwrap().batch_id.as_deref(),
            Some("msgbatch_01AbCd")
        );

        // Cleared on completion (batch id no longer informative once done).
        let report = ScanReport::gated(&["me/api".to_string()]);
        store.finish(&id, report);
        assert!(
            store.get(&id).unwrap().batch_id.is_none(),
            "batch_id cleared on finish"
        );
    }

    #[test]
    fn job_cancel_marks_done_and_sets_flag() {
        let store = JobStore::new();
        let id = store.create("audit", None);
        assert!(!store.is_cancel_requested(&id));
        assert_eq!(store.cancel(&id), Stopped::Yes);
        assert!(store.is_cancel_requested(&id));
        let job = store.get(&id).unwrap();
        assert_eq!(job.status, "cancelled");
    }

    #[test]
    fn cancel_is_terminal_and_not_clobbered_by_finish_or_fail() {
        // A worker that hadn't yet observed the cancel flag may call finish/fail after a
        // cancel; the cancelled status must survive (it's terminal).
        let store = JobStore::new();
        let a = store.create("audit", None);
        store.cancel(&a);
        store.finish(&a, ScanReport::gated(&["me/api".to_string()]));
        assert_eq!(
            store.get(&a).unwrap().status,
            "cancelled",
            "finish must not clobber cancel"
        );
        assert!(
            store.get(&a).unwrap().report.is_none(),
            "no report written onto a cancelled job"
        );

        let b = store.create("audit", None);
        store.cancel(&b);
        store.fail(&b, "late error");
        assert_eq!(
            store.get(&b).unwrap().status,
            "cancelled",
            "fail must not clobber cancel"
        );
        assert!(
            store.get(&b).unwrap().message.is_none(),
            "no failure message onto a cancelled job"
        );
    }

    #[test]
    fn idle_ms_returns_none_for_unknown_job() {
        let store = JobStore::new();
        assert!(store.idle_ms("nonexistent", 99999).is_none());
    }

    #[test]
    fn det_tool_running_touches_activity() {
        let store = JobStore::new();
        let id = store.create("audit", None);
        // Record activity time just before
        let before_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        // Small sleep to ensure time advances
        std::thread::sleep(std::time::Duration::from_millis(5));
        store.det_tool_running(&id, "bash");
        let after_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let idle = store.idle_ms(&id, after_ms).unwrap();
        // idle should be very small (just updated)
        assert!(
            idle < after_ms - before_ms + 10,
            "idle should be near 0 after touch"
        );
    }

    /// `declare_tools` pre-registers the full pipeline upfront so `total` reflects the true
    /// count BEFORE any tool starts executing.  Subsequent `det_tool_running` / `det_tool_done`
    /// calls must update in place without double-counting (idempotent re-registration).
    #[test]
    fn declare_tools_predeclares_full_pipeline() {
        let store = JobStore::new();
        let id = store.create("audit", None);

        // Declare the full pipeline: floor + two preview linters + dep-audit (4 tools).
        store.declare_tools(&id, &["floor", "clippy", "semgrep", "dep-audit"]);

        let p = store.det_progress(&id).unwrap();
        assert_eq!(p.total, 4, "total must equal the declared pipeline size");
        assert_eq!(p.done, 0, "no tool has run yet");
        assert_eq!(p.tools.len(), 4, "four tool rows");
        assert!(
            p.tools.iter().all(|t| t.status == det_status::STARTING),
            "all declared tools start in `starting` status"
        );

        // Now run the floor — it transitions starting → running → done.
        // The total must NOT grow (floor was already declared).
        store.det_tool_running(&id, "floor");
        let p = store.det_progress(&id).unwrap();
        assert_eq!(p.total, 4, "total unchanged after running a declared tool");

        store.det_tool_done(&id, "floor", 2);
        let p = store.det_progress(&id).unwrap();
        assert_eq!((p.done, p.total), (1, 4), "one done, total still 4");

        // Run the rest.
        store.det_tool_done(&id, "clippy", 0);
        store.det_tool_done(&id, "semgrep", 1);
        store.det_tool_done(&id, "dep-audit", 3);
        let p = store.det_progress(&id).unwrap();
        assert_eq!((p.done, p.total), (4, 4), "all four done");
    }

    /// `declare_tools` is idempotent: re-declaring already-known tools (e.g. calling it
    /// twice) must not grow the total or reset their status.
    #[test]
    fn declare_tools_idempotent_on_known_tools() {
        let store = JobStore::new();
        let id = store.create("audit", None);

        store.declare_tools(&id, &["floor", "dep-audit"]);
        store.det_tool_done(&id, "floor", 1);

        // Re-declare the same set — total stays 2, floor stays done.
        store.declare_tools(&id, &["floor", "dep-audit"]);
        let p = store.det_progress(&id).unwrap();
        assert_eq!(p.total, 2, "re-declare must not grow total");
        assert_eq!(p.done, 1, "floor remains done after re-declare");
        assert_eq!(
            p.tools.iter().find(|t| t.tool == "floor").unwrap().status,
            det_status::DONE,
            "floor status must not be reset by re-declare"
        );
    }

    // ── ROUTES-5: latest_deep_report is project-scoped + newest-wins ──────────

    /// Build a `ScanReport` carrying a deep report tagged with `marker` in its disclaimer,
    /// so a test can identify WHICH deep report came back.
    fn report_with_deep(marker: &str) -> ScanReport {
        let mut r = ScanReport::gated(&["me/api".to_string()]);
        r.deep = Some(crate::ai_audit::DeepReport {
            lenses: Vec::new(),
            advisory: true,
            disclaimer: marker.to_string(),
        });
        r
    }

    /// Two projects each with their own completed deep job: each project's export must get
    /// ITS OWN deep report, never the other project's (the old code returned an arbitrary
    /// job's deep report by HashMap order).
    #[test]
    fn latest_deep_report_is_scoped_to_the_requested_project() {
        let store = JobStore::new();

        let a = store.create("audit", Some("proj-a".to_string()));
        store.finish(&a, report_with_deep("deep-A"));

        let b = store.create("audit", Some("proj-b".to_string()));
        store.finish(&b, report_with_deep("deep-B"));

        assert_eq!(
            store.latest_deep_report("proj-a").unwrap().disclaimer,
            "deep-A",
            "proj-a must get proj-a's deep report"
        );
        assert_eq!(
            store.latest_deep_report("proj-b").unwrap().disclaimer,
            "deep-B",
            "proj-b must get proj-b's deep report"
        );
        // A project with no deep job gets nothing.
        assert!(store.latest_deep_report("proj-c").is_none());
    }

    /// Within a single project, the NEWEST completed deep report wins (by completion
    /// timestamp), regardless of insertion / HashMap iteration order.
    #[test]
    fn latest_deep_report_newest_wins_within_a_project() {
        let store = JobStore::new();

        // Older job finishes first (lower timestamp)...
        let older = store.create("audit", Some("proj-a".to_string()));
        store.finish(&older, report_with_deep("deep-old"));
        store.set_completed_at_ms(&older, 1_000);

        // ...newer job finishes later (higher timestamp).
        let newer = store.create("audit", Some("proj-a".to_string()));
        store.finish(&newer, report_with_deep("deep-new"));
        store.set_completed_at_ms(&newer, 2_000);

        assert_eq!(
            store.latest_deep_report("proj-a").unwrap().disclaimer,
            "deep-new",
            "the newest deep report within the project must win"
        );
    }

    /// A running (not-yet-finished) deep job for a project is NOT returned — only completed
    /// jobs carry a materialised deep report.
    #[test]
    fn latest_deep_report_ignores_jobs_without_a_deep_report() {
        let store = JobStore::new();

        // A finished job WITHOUT a deep field (standard scan) contributes nothing.
        let plain = store.create("audit", Some("proj-a".to_string()));
        store.finish(&plain, ScanReport::gated(&["me/api".to_string()]));

        assert!(
            store.latest_deep_report("proj-a").is_none(),
            "a completed job with no deep field yields no deep report"
        );

        // Add a real deep job → now it's found.
        let deep = store.create("audit", Some("proj-a".to_string()));
        store.finish(&deep, report_with_deep("deep-A"));
        assert_eq!(
            store.latest_deep_report("proj-a").unwrap().disclaimer,
            "deep-A"
        );
    }

    /// Source deletion must never pull a checkout out from under a live scan: a running job of
    /// the project blocks it, and so does a running job of NO project (it might be scanning
    /// anything). A finished job, or another project's job, does not.
    #[test]
    fn running_scan_blocks_only_its_own_project_or_an_unowned_job() {
        let store = JobStore::new();
        assert!(!store.has_running_for_project("proj-a"));

        let mine = store.create("audit", Some("proj-a".to_string()));
        assert!(store.has_running_for_project("proj-a"));
        assert!(!store.has_running_for_project("proj-b"));

        store.finish(&mine, ScanReport::gated(&["me/api".to_string()]));
        assert!(!store.has_running_for_project("proj-a"), "finished");

        let failed = store.create("audit", Some("proj-a".to_string()));
        store.fail(&failed, "boom");
        assert!(!store.has_running_for_project("proj-a"), "failed");

        let unowned = store.create("audit", None);
        assert!(store.has_running_for_project("proj-a"));
        assert!(store.has_running_for_project("proj-b"));
        store.cancel(&unowned);
        assert!(!store.has_running_for_project("proj-a"), "cancelled");
    }

    #[test]
    fn remove_finished_for_project_drops_finished_jobs_and_keeps_running_ones() {
        let store = JobStore::new();
        let done = store.create("audit", Some("proj-a".to_string()));
        store.finish(&done, ScanReport::gated(&["me/api".to_string()]));
        let failed = store.create("audit", Some("proj-a".to_string()));
        store.fail(&failed, "boom");
        let running = store.create("audit", Some("proj-a".to_string()));
        let other = store.create("audit", Some("proj-b".to_string()));
        store.finish(&other, ScanReport::gated(&["me/web".to_string()]));

        assert_eq!(store.remove_finished_for_project("proj-a"), 2);

        assert!(store.get(&done).is_none());
        assert!(store.get(&failed).is_none());
        assert!(
            store.get(&running).is_some(),
            "a running job is not dropped"
        );
        assert!(
            store.get(&other).is_some(),
            "another project's job survives"
        );
        assert_eq!(store.remove_finished_for_project("proj-a"), 0);
    }
}
