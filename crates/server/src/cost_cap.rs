//! The run-wide spend cap (`camerata inspect --max-cost-usd`) and the controls that travel with a
//! run.
//!
//! # What the cap is
//!
//! A guard against a runaway bill (a 200K-line repo with a mis-set rule set), not a saving.
//! It must therefore fail LOUDLY: a run that stops early is an incomplete run, and an
//! incomplete run says so everywhere it can (the failed-pass list, the operator ledger, the
//! export manifest, the exit code). It never drops or invents a finding.
//!
//! # How it stops
//!
//! * **Between passes, never mid-response.** Before a (chunk, rule-batch) pass starts, the run
//!   asks [`crate::ai_audit::UsageMeter::admit`]. A pass that was admitted always finishes, its
//!   truncation retry included. A pass that was refused is recorded as [`NotRunPass`] and
//!   reported as NOT RUN.
//! * **Later stages** (alternative recommendation, detail regeneration, calibration, the group
//!   reviewer, fix generation, the clone judge, the deep tier) check the cap before they start
//!   ([`crate::ai_audit::UsageMeter::stage_blocked`]) and are recorded as [`NotRunStage`]. A
//!   stage is blocked once spend reaches the cap AND once the cap has already stopped anything,
//!   so nothing starts after the cap has bitten. Inside calibration, fix generation and the
//!   deep tier each batch or call is admitted separately
//!   ([`crate::ai_audit::UsageMeter::admit_for_stage`]); the remainder of a stage that is
//!   stopped part way is recorded as `partial`, and its findings pass through unchanged. Every
//!   stage that sends a model call admits it that way (the group reviewer and the clone judge
//!   included); `ai_audit::spend_limit_stages_tests` runs all eight on a meter already past its
//!   limit and counts the calls.
//! * **A resume counts the whole run, and refuses only fresh sends.** The limit is checked
//!   against `fresh spend + stored spend - replayed` ([`RunControls::stored_spend_usd`], the
//!   meter's resumed counter), the same figure [`resume_limit_line`] prints. A reply the run
//!   already holds is never refused: the journal's replay ([`camerata_llm::LlmPort::replays`])
//!   is asked before admission, and a stage with stored work starts and replays it whatever the
//!   spend. A resume whose stored replies already pass the limit replays them all and sends
//!   nothing.
//! * **Message Batches** cannot be cancelled cheaply once submitted, so the cap is checked
//!   BEFORE a submission, against a projection (see
//!   [`crate::ai_audit::UsageMeter::refuse_batch_submission`]). A batch that was submitted runs
//!   to completion.
//!
//! # The overshoot bound
//!
//! Passes run concurrently, so the money a pass will cost is not known when the next one is
//! admitted. A pass (or a calibration or fix batch, or a deep-tier call) is admitted only while
//! `spent + in_flight * reserve < cap`, where `reserve` is the larger of the most any single CALL
//! has cost so far and the most any REQUEST built so far could cost: its whole prompt at the full
//! input rate plus its `max_tokens` (never above what the model can write) at the output rate
//! ([`crate::ai_audit::request_ceiling_usd`], noted for every request before it is sent). The
//! second half is what keeps the bound with generous output caps: a 128,000-token cap on Opus 5.5
//! is $2.56 of output alone, and a reserve that only remembered past (cheap) calls would admit a
//! dozen such passes at once. Until one call has reported a cost the run has not seen what a call
//! really costs, so exactly one pass is admitted and the others wait for it.
//!
//! The final total is at most **one request's ceiling over the cap**: the pass that crosses the
//! line, priced at what its request may cost and not at what an earlier call happened to cost.
//! Three things make it larger, and they are the real bound, not a footnote:
//!
//! * the reserve is per CALL and a pass can be two calls (a reply cut off at the output limit
//!   is retried once at a higher limit, inside the same admitted pass), so a retried pass can
//!   cost about twice the reserve;
//! * a call larger than every call before it adds the difference;
//! * a calibration site whose reply was cut off at the output limit is asked once more inside
//!   the same admission, like every other retried call.
//!
//! The first pass of a run is always admitted (nothing has been spent), so a cap smaller than
//! one pass still lets that one pass finish.
//!
//! An agent finder piece is admitted once for all its turns, so it checks the run's limit
//! ([`crate::ai_audit::UsageMeter::retry_blocked`]) before every turn after the first and stops
//! with a spend-limit stop, recorded as a failed part like any other stage the limit stopped.
//!
//! # What the cap needs from every call
//!
//! A cost. With a cap set, every model the run will call is checked for a list price before
//! anything runs ([`RunControls::refuse_if_cap_unenforceable`]), and every stage's request names
//! its model explicitly ([`crate::ai_audit::stage_model`]) so the model that was checked is the
//! model that is called. A request sent with no model is refused by the transport (it has no
//! default of its own), so a model no check saw can never run. Should a call's cost still be
//! unknowable, the cap is no longer enforceable and admits nothing more; the disclosures then
//! say the cap could not be enforced, not that it was reached
//! ([`CostCapRecord::cause`]).

use serde::{Deserialize, Serialize};

use crate::efficiency::EfficiencyConfig;
pub use camerata_llm::failure::FailureClass;

/// Everything about HOW a run executes that is not WHAT it scans: which efficiency measures are
/// on and how much it may spend. Built once per run, carried on the run's
/// [`crate::ai_audit::UsageMeter`] (which every model-calling stage already receives), so no
/// stage signature grows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunControls {
    pub efficiency: EfficiencyConfig,
    /// `--max-cost-usd`. `None` = no cap.
    pub max_cost_usd: Option<f64>,
    /// On a resumed run: everything the run's stored replies cost. The spend limit counts it
    /// from the first moment, so a resume is held to the whole run's spend at every stage, and
    /// the meter takes off the share a checkpoint replays onto it
    /// ([`crate::ai_audit::UsageMeter::record_resumed`]) so a stored dollar is counted once. It is
    /// the figure [`resume_limit_line`] prints. Zero for a run that is not resumed.
    pub stored_spend_usd: f64,
    /// The pre-flight estimate of the whole run, when the caller computed one. Used ONLY to
    /// decide whether a non-cancellable batch may be submitted (a real-time run is capped on
    /// actual spend alone).
    pub estimate_hint_usd: Option<f64>,
    /// The fix stage's explicit model (the project's fix step model, or
    /// `camerata inspect --fix-model`). `None` or blank = not set: the fix stage then follows the
    /// `fix_on_haiku` measure. See [`crate::ai_audit::resolve_fix_model`].
    pub fix_model: Option<String>,
    /// The clone judge's model: the open project's fast (Haiku) band in the cockpit, or
    /// `camerata inspect --clone-judge-model`. `None` or blank = the built-in default
    /// ([`crate::onboard::clone_advisory::resolve_clone_judge_model`]).
    pub clone_judge_model: Option<String>,
    /// H5: the three-pass consensus option (`crate::consensus`). Off by default: about three
    /// times the AI spend, and a finding only one pass in three reports is dropped.
    pub consensus: bool,
    /// The review tree's settings for this run: the group reviewer's model and the escalation
    /// rate, floor and over-budget reasons (the project's `review` settings, or
    /// `camerata inspect --group-review-model`, `--escalation-rate` and `--escalation-floor`).
    /// A blank `group_review_model` means the built-in default. Never the environment.
    pub review: camerata_api_types::project::ReviewSettings,
    /// `--finder agent|engine`: which finder the run uses. A new project and a bare `camerata inspect`
    /// run `Agent`; this struct's own default stays `Engine` (the existing scan passes), the value
    /// a saved run record without a finder resumes with.
    pub finder: crate::ai_audit::agent_finder::FinderChoice,
    /// `--finder-model`: the agent finder's model. `None` or blank = the built-in default
    /// ([`crate::ai_audit::agent_finder::DEFAULT_FINDER_MODEL`]). Never the environment.
    pub finder_model: Option<String>,
    /// `--finder-force-pieces K` (internal runs only): split every unit into at least K pieces.
    pub finder_force_pieces: Option<usize>,
    /// The cost checkpoint's settings: the pre-flight figures it projects from, the run folder
    /// it records into and the sink that prints it. The approved amount is `max_cost_usd`.
    pub checkpoint: crate::cost_checkpoint::CheckpointSettings,
    /// The project's exclusion list: files excluded by agreement are not read by this run, so
    /// they are not billed either ([`crate::onboard::scope`]). The caller builds it from the
    /// open project; the default excludes nothing.
    pub scope: crate::onboard::scope::ScanScope,
    /// The project's Batch highlight budget per file (#1023), read at the inspection start: how
    /// long the deterministic checkers may spend highlighting one file. The default is the
    /// registry's, what a run with no project reads within.
    pub batch_highlight_budget: camerata_api_types::limits::BatchHighlightBudget,
    /// Whether the agent finder lists the app's calls and the server's addresses and the two are
    /// compared (#1776, [`crate::app_server`]). On unless the operator's environment switches it
    /// off ([`Self::from_env`]); a resumed run keeps what it started with. The plain default of
    /// these controls reads no environment and leaves it off.
    pub compare_app_and_server: bool,
    /// Whether the queries of the app are compared with its database schema (#1776,
    /// [`crate::app_database`]). Code alone does it, so it doesn't depend on the finder. Off
    /// unless the operator's environment switches it on; a resumed run keeps what it started with.
    pub compare_app_and_database: bool,
    /// Whether the questions the finding agents left open are followed to the code that supplies
    /// the value ([`crate::trace_questions`]), and whether a part shows the files linked to it by
    /// a name. Off unless the operator's environment switches it on; a resumed run keeps what it
    /// started with.
    pub trace_open_questions: bool,
    /// Which of the other comparisons of two ends this run makes (#1808, [`crate::more_ends`]).
    /// Each is off unless the operator's environment switches it on; a resumed run keeps what it
    /// started with.
    pub more_ends: crate::more_ends::MoreEnds,
    /// Whether the finding agent writes a text for each place of a problem
    /// ([`crate::ai_audit::agent_finder::place_texts`]). Off unless the operator's environment
    /// switches it on; a resumed run keeps what it started with.
    pub text_per_place: bool,
    /// What those comparisons say. Whoever started the run takes the lines out at its end.
    pub operator_lines: crate::more_ends::OperatorLines,
}

impl RunControls {
    /// The highlight budget the deterministic checkers read each file within: this run's Batch
    /// highlight budget per file. A file past it is a Not assessed row naming it.
    pub fn highlight_budget(&self) -> camerata_checks::extract::highlight_budget::HighlightBudget {
        camerata_checks::extract::highlight_budget::HighlightBudget::batch(
            self.batch_highlight_budget.per_file(),
        )
    }

    /// Whether this run compares the app with its server (#1776): switched on, and on the agent
    /// finder, whose agents write the lists.
    pub fn compares_app_and_server(&self) -> bool {
        self.compare_app_and_server
            && self.finder == crate::ai_audit::agent_finder::FinderChoice::Agent
    }

    /// Whether each place of a problem gets a text of its own: switched on, and on the agent
    /// finder, the only one that lists places.
    pub fn writes_text_per_place(&self) -> bool {
        self.text_per_place && self.finder == crate::ai_audit::agent_finder::FinderChoice::Agent
    }

    /// What this run compares, for its estimate.
    pub fn compares(&self) -> crate::preflight::Compares {
        crate::preflight::Compares {
            app_and_server: self.compares_app_and_server(),
            app_and_database: self.compare_app_and_database
                && self.finder == crate::ai_audit::agent_finder::FinderChoice::Agent,
            open_questions: self.traces_open_questions(),
        }
    }

    /// Whether this run traces open questions: switched on, and on the agent finder, whose agents
    /// leave them.
    pub fn traces_open_questions(&self) -> bool {
        self.trace_open_questions
            && self.finder == crate::ai_audit::agent_finder::FinderChoice::Agent
    }

    /// Defaults plus the environment's switches; no cap.
    pub fn from_env() -> Self {
        Self {
            efficiency: EfficiencyConfig::from_env_or_default(),
            compare_app_and_server: camerata_api_types::features::Feature::CompareAppAndServer
                .on_in_environment(),
            compare_app_and_database: camerata_api_types::features::Feature::CompareAppAndDatabase
                .on_in_environment(),
            trace_open_questions: camerata_api_types::features::Feature::TraceOpenQuestions
                .on_in_environment(),
            more_ends: crate::more_ends::MoreEnds::from_env(),
            text_per_place: camerata_api_types::features::Feature::TextPerPlace.on_in_environment(),
            ..Self::default()
        }
    }

    /// A positive, finite cap, or `Err` with the reason. Zero and negative caps are refused:
    /// a cap of zero would still let the first pass run (see the module docs), which would
    /// read as "spend nothing" and do the opposite.
    pub fn validate_cap(cap: f64) -> Result<f64, String> {
        if cap.is_finite() && cap > 0.0 {
            Ok(cap)
        } else {
            Err(format!(
                "--max-cost-usd must be a positive dollar amount (got {cap})"
            ))
        }
    }

    /// Fill every model the project sets that this run was not already given: the group reviewer,
    /// the duplicate check, the agent finder and the clone judge. A model the run already carries
    /// (a command line flag) wins over the project's; a blank project field leaves the run on the
    /// built-in default. Never the environment.
    pub fn fill_models_from_project(
        &mut self,
        project: &camerata_api_types::project::ReviewSettings,
    ) {
        let blank = |m: &str| m.trim().is_empty();
        if blank(&self.review.group_review_model) {
            self.review
                .group_review_model
                .clone_from(&project.group_review_model);
        }
        if blank(&self.review.dup_check_model) {
            self.review
                .dup_check_model
                .clone_from(&project.dup_check_model);
        }
        if self.finder_model.as_deref().is_none_or(blank) && !blank(&project.finder_model) {
            self.finder_model = Some(project.finder_model.trim().to_string());
        }
        if self.clone_judge_model.as_deref().is_none_or(blank) && !blank(&project.clone_judge_model)
        {
            self.clone_judge_model = Some(project.clone_judge_model.trim().to_string());
        }
        if blank(&self.review.rule_fit_model) {
            self.review
                .rule_fit_model
                .clone_from(&project.rule_fit_model);
        }
    }

    /// The model this run's group reviewer (stage 2) calls: the explicit pick, else the built-in
    /// stage 2 default ([`crate::ai_audit::group_review::resolve_group_review_model`]).
    pub fn group_review_model_for(&self) -> String {
        crate::ai_audit::group_review::resolve_group_review_model(Some(
            self.review.group_review_model.as_str(),
        ))
    }

    /// The model this run's possible-duplicate check calls: the project setting or the
    /// `--dup-check-model` flag, else Sonnet 5.5. Never the environment.
    pub fn dup_check_model_for(&self) -> String {
        crate::possible_duplicate::check::resolve_dup_check_model(Some(
            self.review.dup_check_model.as_str(),
        ))
    }

    /// The model this run's rule fit judge calls (#616): the project setting or the
    /// `--rule-fit-model` flag, else Sonnet 5.5. Never the environment.
    pub fn rule_fit_model_for(&self) -> String {
        crate::rule_fit::judge::resolve_rule_fit_model(Some(self.review.rule_fit_model.as_str()))
    }

    /// The model this run's agent finder calls: the explicit pick, else the built-in default.
    pub fn finder_model_for(&self) -> String {
        self.finder_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || crate::ai_audit::agent_finder::DEFAULT_FINDER_MODEL.to_string(),
                str::to_string,
            )
    }

    /// The model this run's clone judge calls: the explicit pick, else the built-in fast default.
    pub fn clone_judge_model_for(&self) -> String {
        crate::onboard::clone_advisory::resolve_clone_judge_model(self.clone_judge_model.as_deref())
    }

    /// The model this run's fix stage calls, given the run's scan and calibration picks:
    /// [`crate::ai_audit::resolve_fix_model`] over this run's explicit fix model and its
    /// `fix_on_haiku` switch.
    pub fn fix_model_for<'a>(
        &'a self,
        model: Option<&'a str>,
        calibration_model: Option<&'a str>,
    ) -> Option<&'a str> {
        crate::ai_audit::resolve_fix_model(
            self.fix_model.as_deref(),
            self.efficiency.fix_on_haiku,
            model,
            calibration_model,
        )
    }
}

/// Every model a run will call, with the role it plays, resolved exactly as the stages resolve
/// them: the scan model, the calibration model (stage 1), the group review model (stage 2), the fix model, the deep tier's model (only when
/// the deep tier is on) and the clone judge (only when a clone rule is selected). Roles that
/// resolve to the same model appear once, with their roles joined.
pub fn models_the_run_will_use(
    model: Option<&str>,
    calibration_model: Option<&str>,
    deep: bool,
    selected_rule_ids: &[&str],
    controls: &RunControls,
) -> Vec<(String, String)> {
    // The SAME resolutions the stages apply to their requests (`crate::ai_audit::stage_model`,
    // `resolve_calibration_model`), so the models listed, priced and printed here are the models
    // the run calls. The alternatives recommendation, the detail step and the truncation retries
    // run on the scan model.
    let scan = crate::ai_audit::resolve_audit_model(model);
    let calibration = crate::ai_audit::resolve_calibration_model(calibration_model, &scan);
    let fix =
        crate::ai_audit::resolve_audit_model(controls.fix_model_for(model, calibration_model));
    let agent_finder = controls.finder == crate::ai_audit::agent_finder::FinderChoice::Agent;
    // The agent finder replaces the scan passes, the alternatives stage and calibration, so those
    // roles are not listed (and not price-checked) when it is on; the finder is.
    let mut roles: Vec<(&str, String)> = if agent_finder {
        vec![
            ("the finder", controls.finder_model_for()),
            ("group review", controls.group_review_model_for()),
            ("fix generation", fix),
        ]
    } else {
        vec![
            ("the scan", scan.clone()),
            ("calibration", calibration),
            ("group review", controls.group_review_model_for()),
            ("fix generation", fix),
        ]
    };
    roles.push(("the rule fit judge", controls.rule_fit_model_for()));
    roles.push(("the duplicate check", controls.dup_check_model_for()));
    if deep {
        roles.push(("the deep tier", scan));
    }
    if selected_rule_ids
        .iter()
        .any(|id| camerata_checks::clone_rules::RULE_IDS.contains(id))
    {
        roles.push(("the clone judge", controls.clone_judge_model_for()));
    }
    let mut out: Vec<(String, String)> = Vec::new();
    for (role, model) in roles {
        match out.iter_mut().find(|(_, m)| *m == model) {
            Some((roles, _)) => {
                roles.push_str(", ");
                roles.push_str(role);
            }
            None => out.push((role.to_string(), model)),
        }
    }
    out
}

impl RunControls {
    /// With a spend limit set, every model the run will use must have a list price, or its calls
    /// cannot be costed and the limit would silently count nothing for them. Returns the message
    /// that refuses the run (naming each unpriced model), or `None` when the run may start. With
    /// no limit set this is always `None`: nothing changes for an uncapped run.
    pub fn refuse_if_cap_unenforceable(&self, models: &[(String, String)]) -> Option<String> {
        self.max_cost_usd?;
        let unpriced: Vec<String> = models
            .iter()
            .filter(|(_, model)| !crate::llm::is_priced(model))
            .map(|(roles, model)| format!("`{model}` (used for {roles})"))
            .collect();
        if unpriced.is_empty() {
            return None;
        }
        Some(format!(
            "The spend limit cannot be enforced: {} {} no price in the model registry, so what \
             the calls cost cannot be counted against the limit. Nothing was run. Choose a priced \
             model, or remove the spend limit.",
            unpriced.join(" and "),
            if unpriced.len() == 1 { "has" } else { "have" }
        ))
    }
}

/// The line a resume prints beside the spend limit, before any call: the limit counts the whole
/// run, the stored replies included.
pub fn resume_limit_line(cap_usd: f64, stored_usd: f64) -> String {
    if stored_usd >= cap_usd {
        format!(
            "  spend limit: ${cap_usd:.2}. The limit counts the whole run, stored replies \
             and calls whose replies were not kept included, and ${stored_usd:.2} is already \
             spent: no further call will be sent. Raise the limit by what you are willing to spend on what remains."
        )
    } else {
        format!(
            "  spend limit: ${cap_usd:.2}. The limit counts the whole run, stored replies \
             and calls whose replies were not kept included: ${stored_usd:.2} is already spent, so ${:.2} remain for what is left to do.",
            cap_usd - stored_usd
        )
    }
}

/// One (chunk, rule-batch) scan pass that did not run because the cap was reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotRunPass {
    pub repo: String,
    /// The routing group label (`pass[all]`, `pass[rust]`, `resolution`).
    pub group: String,
    /// 1-based position.
    pub chunk: usize,
    pub n_chunks: usize,
    /// 1-based position.
    pub rule_batch: usize,
    pub n_rule_batches: usize,
    /// The rules that were in this rule-batch and so were not checked against this chunk.
    pub rule_ids: Vec<String>,
    /// The files of the chunk that was not checked (repo-relative paths). A file named here was
    /// not reviewed by this pass, so the incremental cache must not record it as audited.
    #[serde(default)]
    pub files: Vec<String>,
    /// Why this pass did not run: the spend limit, or an outage stop. A ledger written before
    /// the class existed holds only spend-limit refusals, so that is the default.
    #[serde(default = "FailureClass::spend_limit")]
    pub class: FailureClass,
}

/// A stage that did not run, or did not finish, because of the cap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotRunStage {
    pub repo: String,
    /// The name the failed-pass list shows (the same names the stages use when they fail).
    pub stage: String,
    /// True when the stage started and the cap stopped it part way (the remainder did not
    /// run); false when it never started.
    #[serde(default)]
    pub partial: bool,
    /// Why this stage did not run; see [`NotRunPass::class`].
    #[serde(default = "FailureClass::spend_limit")]
    pub class: FailureClass,
}

/// The failed-pass disclosures for passes and stages that did not run, grouped one entry per
/// (repo, group, chunk). `cause` completes "NOT RUN: <cause> before ..." and is the only thing
/// that differs between the spend limit and an outage stop.
pub(crate) fn not_run_failed_passes(
    passes_in: &[NotRunPass],
    stages_in: &[NotRunStage],
    cause: &str,
) -> Vec<crate::ai_audit::FailedPass> {
    let mut out: Vec<crate::ai_audit::FailedPass> = Vec::new();
    // One entry per (repo, group, chunk), listing its rule-batches, so a 200-chunk scan is
    // not 1,600 notes while every (chunk, rule-batch) pair is still named.
    // Passes are recorded in the order they were refused, which depends on scheduling;
    // the disclosure is in position order so it reads the same on every run.
    let mut passes = passes_in.to_vec();
    passes.sort_by(|a, b| {
        (&a.repo, &a.group, a.chunk, a.rule_batch).cmp(&(&b.repo, &b.group, b.chunk, b.rule_batch))
    });
    let mut i = 0;
    while i < passes.len() {
        let first = &passes[i];
        let mut batches = vec![first.rule_batch];
        let mut rules = first.rule_ids.len();
        let mut j = i + 1;
        while j < passes.len()
            && passes[j].repo == first.repo
            && passes[j].group == first.group
            && passes[j].chunk == first.chunk
        {
            batches.push(passes[j].rule_batch);
            rules += passes[j].rule_ids.len();
            j += 1;
        }
        let listed = batches
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        out.push(crate::ai_audit::FailedPass {
            repo: first.repo.clone(),
            pass: format!(
                "scan pass {} chunk {}/{}",
                first.group, first.chunk, first.n_chunks
            ),
            reason: format!(
                "NOT RUN: {cause} before rule-batch {listed} \
                 of {} ran, so {rules} rule check(s) were not made against this part of the \
                 code. This inspection is incomplete.",
                first.n_rule_batches
            ),
            // The files of this chunk were not checked by this pass. Counted so the
            // incremental cache and the completeness check treat the repo as unreviewed.
            files_not_reviewed: first.files.len(),
            class: first.class,
            files: first.files.clone(),
            attempts: Vec::new(),
            scope_note: false,
        });
        i = j;
    }
    for stage in stages_in {
        out.push(crate::ai_audit::FailedPass {
            repo: stage.repo.clone(),
            pass: stage.stage.clone(),
            reason: if stage.partial {
                format!(
                    "NOT RUN (in part): {cause} while this stage was running, so the rest of \
                     it did not run. This inspection is incomplete."
                )
            } else {
                format!(
                    "NOT RUN: {cause} before this stage started. This inspection is incomplete."
                )
            },
            files_not_reviewed: 0,
            class: stage.class,
            files: Vec::new(),
            attempts: Vec::new(),
            scope_note: false,
        });
    }
    out
}

/// How much of a rule's checking the cap left undone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleCoverage {
    /// Every pass that carries the rule ran.
    Complete,
    /// Some passes that carry the rule ran and some did not: it was checked on part of the
    /// code only. Never "clean".
    Partial,
    /// No pass that carries the rule ran.
    NotRun,
}

/// What the cap did, as the operator ledger records it. Dollar figures live HERE and in the CLI
/// output only, never in the client export.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CostCapRecord {
    pub cap_usd: f64,
    /// Actual spend when the report was built.
    pub spent_usd: f64,
    pub not_run_passes: Vec<NotRunPass>,
    pub not_run_stages: Vec<NotRunStage>,
    /// Plain-language operator notes (a refused batch submission and its projection).
    pub notes: Vec<String>,
    /// The repos the cap left unfinished: any repo with a pass or stage it refused, and any
    /// repo the run reached after the cap had already stopped it (such a repo is not read at
    /// all). In the order the run met them. A reader can tell which repos the inspection did
    /// not finish without reading the pass list.
    #[serde(default)]
    pub repos_not_finished: Vec<String>,
    /// True when a call's cost could not be determined (no reported figure, tokens that could
    /// not be priced) while the limit was set. The limit could then no longer be enforced, so
    /// everything after was refused; the limit was NOT reached. Every disclosure of what did not
    /// run says which of the two happened (see [`Self::cause`]).
    #[serde(default)]
    pub cost_unknown: bool,
    /// The latest cost checkpoint (see [`crate::cost_checkpoint`]); when it stopped the run, the
    /// cause is [`crate::cost_checkpoint::CAUSE_PROJECTED`].
    #[serde(default)]
    pub checkpoint: Option<crate::cost_checkpoint::CostCheckpoint>,
}

/// The cause the spend limit's disclosures name when a call's cost was unknown. No dollar
/// figure: the text reaches the client report.
pub const CAUSE_COST_UNKNOWN: &str = "the spend limit set for this run could not be enforced \
                                     (a call's cost could not be determined, so the run stopped \
                                     instead of running past the limit unseen)";

/// The cause the spend limit's disclosures name when actual spend reached the limit.
pub const CAUSE_LIMIT_REACHED: &str = "the spend limit set for this run was reached";

/// [`CostCapRecord::cause`] for a call site that has the meter's flag rather than the record.
pub fn cause_for(cost_unknown: bool) -> &'static str {
    if cost_unknown {
        CAUSE_COST_UNKNOWN
    } else {
        CAUSE_LIMIT_REACHED
    }
}

impl CostCapRecord {
    /// Why the limit stopped work, as every disclosure completes "NOT RUN: <cause> ...": the
    /// limit was reached, or it could no longer be enforced because a call's cost was unknown.
    /// Telling an operator the limit "was reached" when a few cents of a $10 limit were spent
    /// sends them looking for a spend that never happened.
    pub fn cause(&self) -> &'static str {
        if self.cost_unknown {
            CAUSE_COST_UNKNOWN
        } else if self.checkpoint.as_ref().is_some_and(|c| c.stopped) {
            crate::cost_checkpoint::CAUSE_PROJECTED
        } else {
            CAUSE_LIMIT_REACHED
        }
    }

    /// True when the cap actually stopped something. A cap that was set but never reached
    /// leaves the run complete.
    pub fn stopped_the_run(&self) -> bool {
        !self.not_run_passes.is_empty()
            || !self.not_run_stages.is_empty()
            || !self.repos_not_finished.is_empty()
    }

    /// The repos the cap left unfinished: those named in [`Self::repos_not_finished`] plus any
    /// repo with a pass or stage that did not run, sorted.
    pub fn unfinished_repos(&self) -> Vec<String> {
        let mut repos: std::collections::BTreeSet<String> =
            self.repos_not_finished.iter().cloned().collect();
        repos.extend(self.not_run_passes.iter().map(|p| p.repo.clone()));
        repos.extend(self.not_run_stages.iter().map(|s| s.repo.clone()));
        repos.into_iter().collect()
    }

    /// The files whose scan pass did not run, as `(repo, path)`. These were not reviewed.
    pub fn unreviewed_files(&self) -> std::collections::BTreeSet<(String, String)> {
        self.not_run_passes
            .iter()
            .flat_map(|p| p.files.iter().map(|f| (p.repo.clone(), f.clone())))
            .collect()
    }

    /// The failed-pass disclosures for everything the cap stopped. The text carries NO dollar
    /// figure (it reaches the client report); the amounts are in the ledger and the CLI output.
    /// Fold in what the cap stopped in a stage that ran after this record was made (the group
    /// reviewer reads the final report on a meter that continues the scan's). The spend and the
    /// causes are the later meter's, which counts the whole run.
    pub fn absorb(&mut self, later: CostCapRecord) {
        self.spent_usd = self.spent_usd.max(later.spent_usd);
        self.not_run_passes.extend(later.not_run_passes);
        self.not_run_stages.extend(later.not_run_stages);
        self.notes.extend(later.notes);
        for repo in later.repos_not_finished {
            if !self.repos_not_finished.contains(&repo) {
                self.repos_not_finished.push(repo);
            }
        }
        self.cost_unknown |= later.cost_unknown;
        if self.checkpoint.as_ref().is_none_or(|c| !c.stopped) && later.checkpoint.is_some() {
            self.checkpoint = later.checkpoint;
        }
    }

    pub fn failed_passes(&self) -> Vec<crate::ai_audit::FailedPass> {
        not_run_failed_passes(&self.not_run_passes, &self.not_run_stages, self.cause())
    }

    /// How much of `rule_id`'s checking on `repo` the cap left undone. A rule is `NotRun` only
    /// when every chunk of its routing group was refused; a rule refused on some chunks, or
    /// only in the resolution round, is `Partial`.
    pub fn rule_coverage(&self, repo: &str, rule_id: &str) -> RuleCoverage {
        let mine: Vec<&NotRunPass> = self
            .not_run_passes
            .iter()
            .filter(|p| p.repo == repo && p.rule_ids.iter().any(|r| r == rule_id))
            .collect();
        if mine.is_empty() {
            return RuleCoverage::Complete;
        }
        let main = mine.iter().filter(|p| p.group != "resolution");
        let refused_chunks: std::collections::BTreeSet<(&str, usize)> =
            main.clone().map(|p| (p.group.as_str(), p.chunk)).collect();
        let n_chunks = main.map(|p| p.n_chunks).max();
        match n_chunks {
            Some(n) if refused_chunks.len() >= n => RuleCoverage::NotRun,
            _ => RuleCoverage::Partial,
        }
    }
}

/// The mutable half of the cap, owned by the [`crate::ai_audit::UsageMeter`].
#[derive(Debug, Default)]
pub(crate) struct BudgetState {
    /// Every admitted pass in flight, request-scoped or not.
    pub in_flight: u64,
    /// The part of `in_flight` admitted for one request ([`crate::ai_audit::UsageMeter::admit_for_request`]).
    pub scoped_in_flight: u64,
    /// What those request-scoped passes reserve in total, in micro-dollars: each one its OWN
    /// request's ceiling, not the run's worst call.
    pub scoped_reserved_micro: u64,
    pub not_run_passes: Vec<NotRunPass>,
    pub not_run_stages: Vec<NotRunStage>,
    pub notes: Vec<String>,
    /// Repos the run reached after the cap had already stopped it (see
    /// [`CostCapRecord::repos_not_finished`]).
    pub repos_not_finished: Vec<String>,
    /// Repos the run reached after an outage stop (see [`crate::run_health::OutageRecord`]).
    pub outage_repos: Vec<String>,
    /// A call's cost could not be determined (no reported dollar figure and no way to price its
    /// tokens) while a cap was set. The cap can no longer be enforced, so nothing further is
    /// admitted: refusing a pass that might have fit beats running past the limit unseen.
    pub cost_unknown: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(chunk: usize, batch: usize, rules: &[&str]) -> NotRunPass {
        NotRunPass {
            files: Vec::new(),
            repo: "acme/api".into(),
            group: "pass[all]".into(),
            chunk,
            n_chunks: 3,
            rule_batch: batch,
            n_rule_batches: 4,
            rule_ids: rules.iter().map(|r| r.to_string()).collect(),
            class: camerata_llm::failure::FailureClass::SpendLimit,
        }
    }

    fn controls_with_cap(cap: Option<f64>) -> RunControls {
        RunControls {
            scope: Default::default(),
            max_cost_usd: cap,
            ..RunControls::default()
        }
    }

    /// #1776: on without its own variable, off with it, and never on the engine finder.
    #[test]
    #[serial_test::serial(process_env)]
    fn the_app_is_compared_with_its_server_unless_switched_off() {
        use crate::ai_audit::agent_finder::FinderChoice;
        let name = camerata_api_types::features::Feature::CompareAppAndServer.env_var();
        let _clear = camerata_test_env::EnvGuard::remove(&name);
        assert!(!RunControls::default().compare_app_and_server);
        for value in ["false", "0", "off", ""] {
            let _off = camerata_test_env::EnvGuard::set(&name, value);
            assert!(!RunControls::from_env().compare_app_and_server, "{value}");
        }
        let mut controls = RunControls::from_env();
        assert!(controls.compare_app_and_server);
        controls.finder = FinderChoice::Agent;
        assert!(controls.compares_app_and_server());
        controls.finder = FinderChoice::Engine;
        assert!(!controls.compares_app_and_server());
    }

    #[test]
    #[serial_test::serial(process_env)]
    fn a_text_for_each_place_is_written_only_when_switched_on() {
        use crate::ai_audit::agent_finder::FinderChoice;
        let name = camerata_api_types::features::Feature::TextPerPlace.env_var();
        assert_eq!(name, "CAMERATA_FEATURE_TEXT_PER_PLACE");
        let _clear = camerata_test_env::EnvGuard::remove(&name);
        assert!(!RunControls::default().text_per_place);
        assert!(!RunControls::from_env().text_per_place);
        let _on = camerata_test_env::EnvGuard::set(&name, "true");
        let mut controls = RunControls::from_env();
        controls.finder = FinderChoice::Agent;
        assert!(controls.writes_text_per_place());
        controls.finder = FinderChoice::Engine;
        assert!(!controls.writes_text_per_place());
    }

    /// #1776: each of the two comparisons has a variable of its own.
    #[test]
    #[serial_test::serial(process_env)]
    fn the_app_is_compared_with_its_database_only_when_switched_on() {
        use camerata_api_types::features::Feature;
        let server = Feature::CompareAppAndServer.env_var();
        let database = Feature::CompareAppAndDatabase.env_var();
        let _clear = camerata_test_env::EnvGuard::remove(&database);
        let _other = camerata_test_env::EnvGuard::set(&server, "true");
        assert!(!RunControls::from_env().compare_app_and_database);
        assert!(!RunControls::default().compare_app_and_database);
        let _on = camerata_test_env::EnvGuard::set(&database, "true");
        let _off = camerata_test_env::EnvGuard::set(&server, "false");
        let controls = RunControls::from_env();
        assert!(controls.compare_app_and_database && !controls.compare_app_and_server);
    }

    /// Tracing open questions needs its switch and the agent finder: the engine finder leaves none.
    #[test]
    #[serial_test::serial(process_env)]
    fn open_questions_are_traced_only_when_switched_on() {
        use crate::ai_audit::agent_finder::FinderChoice;
        let switch = camerata_api_types::features::Feature::TraceOpenQuestions.env_var();
        assert_eq!(switch, "CAMERATA_FEATURE_TRACE_OPEN_QUESTIONS");
        let _clear = camerata_test_env::EnvGuard::remove(&switch);
        assert!(!RunControls::from_env().trace_open_questions);
        assert!(!RunControls::default().trace_open_questions);
        let _on = camerata_test_env::EnvGuard::set(&switch, "true");
        let on = |finder| RunControls {
            finder,
            ..RunControls::from_env()
        };
        assert!(on(FinderChoice::Agent).traces_open_questions());
        assert!(on(FinderChoice::Agent).compares().open_questions);
        assert!(!on(FinderChoice::Engine).traces_open_questions());
    }

    #[test]
    fn a_cap_with_an_unpriced_model_refuses_to_start_and_names_the_model() {
        let models = vec![
            (
                "the scan, calibration".to_string(),
                "claude-sonnet-5".to_string(),
            ),
            (
                "fix generation".to_string(),
                "some-free-model:free".to_string(),
            ),
        ];
        let why = controls_with_cap(Some(5.0))
            .refuse_if_cap_unenforceable(&models)
            .expect("an unpriced model must stop a capped run");
        assert!(
            why.contains("`some-free-model:free`") && why.contains("fix generation"),
            "{why}"
        );
        assert!(
            why.contains("cannot be enforced") && why.contains("Nothing was run"),
            "{why}"
        );
        assert!(
            !why.contains("claude-sonnet-5"),
            "the priced model is not blamed: {why}"
        );
    }

    #[test]
    fn without_a_cap_an_unpriced_model_changes_nothing_and_priced_models_pass_with_one() {
        let unpriced = vec![("the scan".to_string(), "some-free-model:free".to_string())];
        assert!(controls_with_cap(None)
            .refuse_if_cap_unenforceable(&unpriced)
            .is_none());
        let priced = vec![("the scan".to_string(), "claude-sonnet-5".to_string())];
        assert!(controls_with_cap(Some(5.0))
            .refuse_if_cap_unenforceable(&priced)
            .is_none());
    }

    /// The pre-rank-10 controls: the fix stage follows the calibration model, else the scan model.
    fn fix_follows_calibration() -> RunControls {
        let mut controls = RunControls::default();
        controls.efficiency.fix_on_haiku = false;
        controls
    }

    #[test]
    fn the_models_a_run_uses_are_listed_by_role_and_deduplicated() {
        let off = fix_follows_calibration();
        let all = models_the_run_will_use(Some("claude-sonnet-5"), None, false, &["ARCH-1"], &off);
        // Stage 1 and stage 2 have defaults of their own (both Opus 5.5), so the scan and the
        // fix pass share a model and the two reviewers share Opus 5.5.
        let by_model: std::collections::BTreeMap<&str, &str> = all
            .iter()
            .map(|(roles, model)| (model.as_str(), roles.as_str()))
            .collect();
        // The default of the rule fit judge and of the duplicate check, Sonnet 5.5, is a third.
        assert_eq!(all.len(), 3, "three models fill the roles: {all:?}");
        assert_eq!(
            by_model["claude-sonnet-5-5"],
            "the rule fit judge, the duplicate check"
        );
        assert!(by_model["claude-sonnet-5"].contains("the scan"));
        assert!(by_model["claude-sonnet-5"].contains("fix generation"));
        assert!(by_model["claude-opus-5-5"].contains("calibration"));
        assert!(by_model["claude-opus-5-5"].contains("group review"));
        assert!(!all
            .iter()
            .any(|(roles, _)| roles.contains("clone judge") || roles.contains("deep")));

        let split = models_the_run_will_use(
            Some("claude-sonnet-5"),
            Some("claude-opus-5"),
            true,
            &[camerata_checks::clone_rules::RULE_SINGLE_SOURCE],
            &off,
        );
        let ids: Vec<&str> = split.iter().map(|(_, m)| m.as_str()).collect();
        assert!(
            ids.contains(&"claude-sonnet-5") && ids.contains(&"claude-opus-5"),
            "{ids:?}"
        );
        let text = format!("{split:?}");
        assert!(
            text.contains("the deep tier") && text.contains("the clone judge"),
            "{text}"
        );
    }

    /// The duplicate check's model: the project setting or `--dup-check-model`, else Sonnet 5.5,
    /// and never the environment (a variable of the likeliest names changes nothing).
    #[test]
    #[serial_test::serial(process_env)]
    fn the_duplicate_check_model_defaults_to_sonnet_5_5_and_is_never_read_from_the_environment() {
        let _a = camerata_test_env::EnvGuard::set("CAMERATA_DUP_CHECK_MODEL", "env-model");
        let _b = camerata_test_env::EnvGuard::set("CAMERATA_DUPLICATE_CHECK_MODEL", "env-model");
        let mut controls = RunControls::default();
        assert_eq!(controls.dup_check_model_for(), "claude-sonnet-5-5");
        controls.review.dup_check_model = "  ".to_string();
        assert_eq!(controls.dup_check_model_for(), "claude-sonnet-5-5");
        controls.review.dup_check_model = " claude-opus-5-5 ".to_string();
        assert_eq!(controls.dup_check_model_for(), "claude-opus-5-5");
    }

    /// A project's finder, duplicate check and clone judge models reach the run's controls; a
    /// blank project field leaves the built-in default; a model the run already carries (the
    /// command line flag) wins over the project's. The group reviewer follows the same rule.
    #[test]
    fn the_projects_models_fill_the_controls_and_a_flag_wins_over_them() {
        use camerata_api_types::project::ReviewSettings;
        let project = ReviewSettings {
            finder_model: "claude-opus-5-5".to_string(),
            dup_check_model: "claude-haiku-5-5".to_string(),
            clone_judge_model: "claude-haiku-4-5-20251001".to_string(),
            group_review_model: "claude-opus-5-5".to_string(),
            ..ReviewSettings::default()
        };
        // Nothing given on the command line: the project's models are the run's.
        let mut controls = RunControls::default();
        controls.fill_models_from_project(&project);
        assert_eq!(controls.finder_model_for(), "claude-opus-5-5");
        assert_eq!(controls.dup_check_model_for(), "claude-haiku-5-5");
        assert_eq!(
            controls.clone_judge_model_for(),
            "claude-haiku-4-5-20251001"
        );
        assert_eq!(controls.group_review_model_for(), "claude-opus-5-5");
        // A blank project: the built-in defaults.
        let mut blank = RunControls::default();
        blank.fill_models_from_project(&ReviewSettings::default());
        assert_eq!(blank.finder_model_for(), "claude-opus-5-5");
        assert_eq!(blank.dup_check_model_for(), "claude-sonnet-5-5");
        assert_eq!(blank.clone_judge_model_for(), "claude-haiku-5-5");
        // A flag wins over the project, for every role.
        let mut flagged = RunControls {
            scope: Default::default(),
            finder_model: Some("flag-finder".to_string()),
            clone_judge_model: Some("flag-judge".to_string()),
            review: ReviewSettings {
                dup_check_model: "flag-dup".to_string(),
                group_review_model: "flag-group".to_string(),
                ..ReviewSettings::default()
            },
            ..RunControls::default()
        };
        flagged.fill_models_from_project(&project);
        assert_eq!(flagged.finder_model_for(), "flag-finder");
        assert_eq!(flagged.dup_check_model_for(), "flag-dup");
        assert_eq!(flagged.clone_judge_model_for(), "flag-judge");
        assert_eq!(flagged.group_review_model_for(), "flag-group");
        // The pre-flight list names the chosen models.
        let listed = models_the_run_will_use(
            Some("claude-sonnet-5-5"),
            None,
            false,
            &[camerata_checks::clone_rules::RULE_SINGLE_SOURCE],
            &{
                let mut c = RunControls {
                    scope: Default::default(),
                    finder: crate::ai_audit::agent_finder::FinderChoice::Agent,
                    ..RunControls::default()
                };
                c.fill_models_from_project(&project);
                c
            },
        );
        let model_of = |role: &str| {
            listed
                .iter()
                .find(|(roles, _)| roles.contains(role))
                .map(|(_, m)| m.clone())
                .unwrap()
        };
        assert_eq!(model_of("the finder"), "claude-opus-5-5");
        assert_eq!(model_of("the clone judge"), "claude-haiku-4-5-20251001");
    }

    /// The clone judge is listed (and so priced and lock-checked) on the model the run will call:
    /// the project's fast band or `--clone-judge-model`, else the built-in Haiku 5.5. The older
    /// Haiku stays selectable and priced.
    #[test]
    fn the_clone_judge_role_is_listed_on_the_model_the_judge_will_call() {
        let judge_of = |controls: &RunControls| {
            models_the_run_will_use(
                Some("claude-sonnet-5-5"),
                None,
                false,
                &[camerata_checks::clone_rules::RULE_SINGLE_SOURCE],
                controls,
            )
            .into_iter()
            .find(|(roles, _)| roles.contains("the clone judge"))
            .map(|(_, model)| model)
            .unwrap()
        };
        assert_eq!(judge_of(&RunControls::default()), "claude-haiku-5-5");
        let picked = RunControls {
            scope: Default::default(),
            clone_judge_model: Some("claude-haiku-4-5-20251001".to_string()),
            ..RunControls::default()
        };
        assert_eq!(judge_of(&picked), "claude-haiku-4-5-20251001");
        assert!(crate::llm::is_priced("claude-haiku-4-5-20251001"));
        let blank = RunControls {
            scope: Default::default(),
            clone_judge_model: Some("  ".to_string()),
            ..RunControls::default()
        };
        assert_eq!(judge_of(&blank), "claude-haiku-5-5");
    }

    /// Rank 10: the spend-limit check lists the model the fix stage will actually call, in the
    /// same precedence as the call itself: an explicit fix model, else Haiku with the switch on.
    #[test]
    fn the_fix_role_is_listed_on_the_model_the_fix_stage_will_call() {
        let fix_model_of = |controls: &RunControls| {
            models_the_run_will_use(Some("claude-sonnet-5"), None, false, &[], controls)
                .into_iter()
                .find(|(roles, _)| roles.contains("fix generation"))
                .map(|(_, model)| model)
                .unwrap()
        };
        assert_eq!(
            fix_model_of(&RunControls::default()),
            crate::ai_audit::FIX_STAGE_HAIKU_MODEL
        );
        let explicit = RunControls {
            scope: Default::default(),
            fix_model: Some("claude-opus-5".to_string()),
            ..RunControls::default()
        };
        assert_eq!(fix_model_of(&explicit), "claude-opus-5");
        assert_eq!(fix_model_of(&fix_follows_calibration()), "claude-sonnet-5");

        // With a spend limit, the default run is refused exactly when Haiku has no list price
        // (until the model registry carries it), and the refusal names the fix role.
        let capped = controls_with_cap(Some(5.0));
        let models = models_the_run_will_use(Some("claude-sonnet-5"), None, false, &[], &capped);
        let haiku_priced = crate::llm::models()
            .iter()
            .any(|m| m.id == crate::ai_audit::FIX_STAGE_HAIKU_MODEL);
        match capped.refuse_if_cap_unenforceable(&models) {
            Some(why) => {
                assert!(!haiku_priced, "a priced model must not refuse: {why}");
                assert!(
                    why.contains(crate::ai_audit::FIX_STAGE_HAIKU_MODEL)
                        && why.contains("fix generation"),
                    "{why}"
                );
            }
            None => assert!(
                haiku_priced,
                "an unpriced fix model must refuse a capped run"
            ),
        }
    }

    #[test]
    fn a_non_positive_or_non_finite_cap_is_refused() {
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(RunControls::validate_cap(bad).is_err(), "{bad}");
        }
        assert_eq!(RunControls::validate_cap(2.5).unwrap(), 2.5);
    }

    #[test]
    fn failed_passes_name_every_pair_once_per_chunk_and_carry_no_dollars() {
        let record = CostCapRecord {
            repos_not_finished: Vec::new(),
            cost_unknown: false,
            cap_usd: 12.34,
            spent_usd: 13.57,
            not_run_passes: vec![
                pass(2, 3, &["A-1", "A-2"]),
                pass(2, 4, &["A-3"]),
                pass(3, 1, &["A-4"]),
            ],
            not_run_stages: vec![NotRunStage {
                repo: "acme/api".into(),
                stage: "calibration".into(),
                partial: false,
                class: camerata_llm::failure::FailureClass::SpendLimit,
            }],
            notes: vec![],
            checkpoint: None,
        };
        let failed = record.failed_passes();
        assert_eq!(failed.len(), 3, "2 chunks + 1 stage: {failed:?}");
        assert!(failed[0].pass.contains("chunk 2/3"));
        assert!(
            failed[0].reason.contains("rule-batch 3, 4 of 4"),
            "{}",
            failed[0].reason
        );
        assert!(
            failed[0].reason.contains("3 rule check"),
            "{}",
            failed[0].reason
        );
        assert!(failed[1].reason.contains("rule-batch 1 of 4"));
        assert_eq!(failed[2].pass, "calibration");
        for fp in &failed {
            assert!(fp.reason.starts_with("NOT RUN"), "{}", fp.reason);
            assert!(fp.reason.contains("incomplete"), "{}", fp.reason);
            assert!(!fp.reason.contains('$') && !fp.reason.contains("12.34"));
        }
    }

    #[test]
    fn a_stage_stopped_part_way_says_so() {
        let record = CostCapRecord {
            cap_usd: 1.0,
            spent_usd: 2.0,
            not_run_stages: vec![NotRunStage {
                repo: "r".into(),
                stage: "calibration".into(),
                partial: true,
                class: camerata_llm::failure::FailureClass::SpendLimit,
            }],
            ..CostCapRecord::default()
        };
        let failed = record.failed_passes();
        assert!(
            failed[0].reason.contains("NOT RUN (in part)"),
            "{}",
            failed[0].reason
        );
        assert!(record.stopped_the_run());
    }

    #[test]
    fn rule_coverage_separates_not_run_from_partly_run() {
        // 3 chunks in the group; the rule's batch was refused on chunks 2 and 3 only.
        let mut record = CostCapRecord {
            cap_usd: 1.0,
            spent_usd: 2.0,
            not_run_passes: vec![pass(2, 1, &["A-1"]), pass(3, 1, &["A-1", "B-1"])],
            ..CostCapRecord::default()
        };
        assert_eq!(
            record.rule_coverage("acme/api", "A-1"),
            RuleCoverage::Partial
        );
        assert_eq!(
            record.rule_coverage("acme/api", "Z-9"),
            RuleCoverage::Complete
        );
        assert_eq!(
            record.rule_coverage("other/repo", "A-1"),
            RuleCoverage::Complete
        );
        // Refused on all three chunks: not run at all.
        record.not_run_passes.push(pass(1, 1, &["A-1"]));
        assert_eq!(
            record.rule_coverage("acme/api", "A-1"),
            RuleCoverage::NotRun
        );
        assert_eq!(
            record.rule_coverage("acme/api", "B-1"),
            RuleCoverage::Partial
        );
        // Refused only in the resolution round: partial.
        let mut resolution = pass(1, 1, &["C-1"]);
        resolution.group = "resolution".into();
        record.not_run_passes.push(resolution);
        assert_eq!(
            record.rule_coverage("acme/api", "C-1"),
            RuleCoverage::Partial
        );
    }

    /// A pass refused because a call's cost could not be priced was not refused because the
    /// limit was REACHED (the run may have spent cents against a $10 limit). The disclosure
    /// says what actually happened, so an operator reading the failed-pass list does not go
    /// looking for a spend that never occurred; it still names no dollar figure.
    #[test]
    fn a_pass_refused_because_a_cost_was_unknown_does_not_say_the_limit_was_reached() {
        let record = CostCapRecord {
            cap_usd: 10.0,
            spent_usd: 0.0095,
            not_run_passes: vec![pass(1, 1, &["A-1"])],
            not_run_stages: vec![NotRunStage {
                repo: "acme/shop".into(),
                stage: "fix-specific generation".into(),
                partial: false,
                class: FailureClass::SpendLimit,
            }],
            notes: Vec::new(),
            repos_not_finished: Vec::new(),
            cost_unknown: true,
            checkpoint: None,
        };
        assert!(record.stopped_the_run());
        let failed = record.failed_passes();
        assert_eq!(failed.len(), 2);
        for f in &failed {
            assert!(
                !f.reason.contains("was reached"),
                "the limit was not reached: {}",
                f.reason
            );
            assert!(
                f.reason.contains("could not be enforced") && f.reason.contains("cost"),
                "{}",
                f.reason
            );
            assert!(!f.reason.contains('$'), "{}", f.reason);
        }
        // The plain reached case is unchanged.
        let reached = CostCapRecord {
            cost_unknown: false,
            ..record
        };
        assert!(reached.failed_passes()[0].reason.contains("was reached"));
    }

    #[test]
    fn a_cap_that_stopped_nothing_leaves_the_run_complete() {
        let record = CostCapRecord {
            cap_usd: 5.0,
            spent_usd: 1.0,
            ..CostCapRecord::default()
        };
        assert!(!record.stopped_the_run());
        assert!(record.failed_passes().is_empty());
    }

    #[test]
    fn a_resume_prints_the_stored_spend_beside_the_limit_before_any_call() {
        let over = resume_limit_line(25.0, 43.51);
        assert!(
            over.contains("$25.00") && over.contains("$43.51"),
            "both figures: {over}"
        );
        assert!(
            over.contains("counts") && over.contains("stored"),
            "it says the limit counts the stored spend: {over}"
        );
        assert!(
            over.contains("no further call will be sent"),
            "past the limit nothing more is sent: {over}"
        );
        let under = resume_limit_line(25.0, 10.0);
        assert!(
            under.contains("$15.00 remain"),
            "what is left under the limit: {under}"
        );
        assert!(!under.contains("no further call"), "{under}");
    }
}
