//! The facts a pre-flight cost estimate is built from, gathered with the SAME functions the scan
//! uses, so the estimate prices what the scan will actually be fed.
//!
//! The arithmetic itself is `camerata_ui_core::scan::estimate_run_cost_by_repo` (the estimator the
//! cockpit shows); there is deliberately no second estimator here. This module only answers the
//! questions that estimator asks: how much code, how many rules, how many with alternatives.
//! The caller (`camerata inspect`) formats the result.
//!
//! Nothing here makes a model call. The exact token count of one pass
//! ([`exact_sample_tokens`]) goes through the `count_tokens` endpoint, which Anthropic does not
//! bill.

pub mod full_scan;
pub mod wording;

use crate::ai_audit::{representative_scan_sample, ScanMode};
use crate::onboard::SelectedRule;

/// What one repo will be fed.
pub struct RepoScanFacts {
    pub repo: String,
    /// The audited files (the same collection the scan reads).
    pub files: Vec<(String, String)>,
    /// Characters of code across `files`.
    pub code_chars: usize,
    /// The rules the AI tier checks for this repo (every inspectable selected rule that applies).
    pub semantic: Vec<(String, String)>,
    /// How many of those offer 2+ alternatives (the one-off recommendation pass).
    pub multi_option_rules: usize,
    /// Why this repo could not be read, when it could not. Such a repo has no files and no
    /// characters, so its estimate is zero; the caller must say so rather than let a missing
    /// repo read as a cheap one.
    pub read_error: Option<String>,
    /// Files the run could not read because they are over [`crate::onboard::files::MAX_FILE_BYTES`]
    /// and not excluded by agreement. A warning before the start, never a refusal.
    pub over_limit: Vec<crate::onboard::files::OverLimitFile>,
    /// The patterns of the project's Excluded by agreement list this repo's files matched.
    pub matched_patterns: Vec<usize>,
    /// Files that declare themselves generated: not read, not billed, searched for secrets only.
    /// The count and the non-blank lines in them, so the pre-start check shows what was left out.
    pub generated_files: usize,
    pub generated_lines: usize,
    /// The generated files' paths, in path order, so the pre-start check names them.
    pub generated_paths: Vec<String>,
    /// Hand-written files of a type the inspection does not read yet, in path order: not read,
    /// billed or searched for secrets, and named by the pre-start check.
    pub not_inspected_paths: Vec<String>,
    /// Files of a type nothing reads or lists, in path order (#855): not read, billed or searched
    /// for secrets, and named by the pre-start check by type.
    pub unrecognized_paths: Vec<String>,
    /// One line per detected language or framework with no rule group of its own (#855).
    pub general_rules_only: Vec<String>,
    /// The files the finder's rooms name and do not show.
    pub left_out: crate::onboard::left_out_names::LeftOutNames,
    /// Whether a server may stand in a file the run leaves out (#1776), so the run compares.
    pub left_out_may_answer: bool,
}

/// Read each source the way the scan does and count what the AI tier will be given. A source
/// that cannot be read is NOT skipped: it comes back with `read_error` set and nothing counted,
/// so the caller can refuse or say that repo is missing from the estimate.
pub async fn gather_scan_facts(
    sources: &[(String, std::path::PathBuf)],
    selected: &[SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
    scope: &crate::onboard::scope::ScanScope,
) -> Vec<RepoScanFacts> {
    let scan_rules = crate::onboard::inspectable_rules_for_scan(selected, corpus);
    let mut out = Vec::new();
    for (spec, dir) in sources {
        let spec = spec.trim();
        if spec.is_empty() {
            continue;
        }
        // The walk of a missing folder is an empty walk, not an error; without this check a repo
        // that is not there would read as an empty (free) one.
        if !dir.is_dir() {
            out.push(unreadable(
                spec,
                &format!("{} does not exist or is not a folder", dir.display()),
            ));
            continue;
        }
        let dir = dir.clone();
        let repo_scope = scope.for_repo(spec);
        let read = tokio::task::spawn_blocking(move || {
            crate::onboard::files::read_local_repo_files(&dir, &repo_scope).map(|extracted| {
                let generated_lines =
                    crate::onboard::count::non_blank_lines_in_files(&dir, &extracted.generated);
                // Opened for stack detection only, as a run opens them (#370, #856).
                let ai_manifests = crate::onboard::files::read_for_ai_detection(
                    &dir,
                    &extracted.ai_detection_only,
                );
                let may_answer = crate::app_server::may_hold_a_server(&dir, &extracted);
                (extracted, generated_lines, ai_manifests, may_answer)
            })
        })
        .await;
        let (extracted, generated_lines, ai_manifests, left_out_may_answer) = match read {
            Ok(Ok(read)) => read,
            Ok(Err(e)) => {
                out.push(unreadable(spec, &e.to_string()));
                continue;
            }
            Err(e) => {
                out.push(unreadable(spec, &e.to_string()));
                continue;
            }
        };
        let semantic = crate::onboard::semantic_rule_ids_for_repo_public(&scan_rules, spec);
        let multi_option_rules = corpus
            .map(|c| {
                crate::onboard::audit::build_rule_alternatives(
                    c,
                    semantic.iter().map(|(id, _)| id.as_str()),
                    &std::collections::HashMap::new(),
                )
                .len()
            })
            .unwrap_or(0);
        let code_chars = extracted.files.iter().map(|(_, c)| c.len()).sum();
        let over_limit = extracted.over_limit_files();
        let left_out = crate::onboard::left_out_names::LeftOutNames::of(&extracted);
        let matched_patterns = extracted.matched_patterns.clone();
        let generated_files = extracted.generated.len();
        let generated_paths = extracted.generated.clone();
        let not_inspected_paths = extracted.not_inspected.clone();
        let unrecognized_paths = extracted.unrecognized.clone();
        let general_rules_only = crate::onboard::propose::general_rules_only_lines(
            &crate::onboard::propose::detect_stack_with_ai_manifests(
                spec,
                &extracted.files,
                &ai_manifests,
            ),
            &corpus.map(|c| c.parking().clone()).unwrap_or_default(),
        );
        out.push(RepoScanFacts {
            repo: spec.to_string(),
            files: extracted.files,
            code_chars,
            semantic,
            multi_option_rules,
            read_error: None,
            over_limit,
            matched_patterns,
            generated_files,
            generated_lines,
            generated_paths,
            not_inspected_paths,
            unrecognized_paths,
            general_rules_only,
            left_out,
            left_out_may_answer,
        });
    }
    out
}

/// The cost checkpoint's pre-flight plan for a new run: THE one producer (#635). `camerata
/// inspect`, `--plan-only` and the app's scan job all build the plan a new run projects from here,
/// from the run's own controls and the facts its pre-flight priced, so a run started from the app
/// pauses where the same run started from the command line would.
///
/// `inputs` are the run's pre-flight inputs (the facts in `inputs.repos`, the models, the backend
/// and the stage efforts): the stages after the finder are priced from them (#891), as the
/// pre-flight text prices them.
///
/// `Ok(None)` when the run has no plan to project from: its finder is the engine's (only the agent
/// finder's pieces are priced) or no piece is planned. `Err` names a repository that could not be
/// read: its pieces would be missing from the projection, so the run must not start.
pub fn checkpoint_plan_for_run(
    controls: &crate::cost_cap::RunControls,
    inputs: &wording::PreflightInputs<'_>,
) -> Result<Option<crate::cost_checkpoint::CheckpointPlan>, String> {
    if controls.finder != crate::ai_audit::agent_finder::FinderChoice::Agent {
        return Ok(None);
    }
    if let Some(bad) = inputs.repos.iter().find(|f| f.read_error.is_some()) {
        return Err(format!(
            "{} could not be read ({})",
            bad.repo,
            bad.read_error.as_deref().unwrap_or("unknown error")
        ));
    }
    Ok(wording::agent_finder_checkpoint_plan(
        inputs,
        controls.finder_force_pieces,
        &crate::ai_audit::agent_finder::finder_model_for(controls),
    ))
}

/// [`checkpoint_plan_for_run`] for a new run started from the app, which has not gathered its
/// pre-flight facts: they are gathered here the way the command line gathers them
/// ([`gather_scan_facts`] over the run's sources, rules and exclusion list), and only for the agent
/// finder, the one finder with a plan. `Err` is the sentence the job fails with: the run does not
/// start, so it never runs without the plan the command line's run would have.
pub async fn new_run_checkpoint_plan(
    controls: &crate::cost_cap::RunControls,
    sources: &[(String, std::path::PathBuf)],
    selected: &[SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
    calls: &NewRunCalls<'_>,
) -> Result<Option<crate::cost_checkpoint::CheckpointPlan>, String> {
    if controls.finder != crate::ai_audit::agent_finder::FinderChoice::Agent {
        return Ok(None);
    }
    let facts = gather_scan_facts(sources, selected, corpus, &controls.scope).await;
    checkpoint_plan_for_run(controls, &new_run_inputs(controls, &facts, selected, calls))
        .map_err(plan_refusal)
}

/// The sentence a new app run fails with when its checkpoint plan cannot be built.
fn plan_refusal(why: String) -> String {
    format!(
        "This inspection did not start: the plan its cost checkpoint projects from could not be \
         built, because {why}. Nothing was saved and no model was called. Check that the \
         repository's local folder is there and can be read, then start again."
    )
}

/// What a new run started from the app takes from its pre-flight: the cost checkpoint's plan
/// (#635) and the estimate of the whole run it saves with its record (#852), the estimate a
/// resume of it prices its unfinished stages from.
#[derive(Debug, Clone, PartialEq)]
pub struct NewRunPreflight {
    pub plan: Option<crate::cost_checkpoint::CheckpointPlan>,
    /// `None` when a model is unpriced or a repository could not be read (a repository counted
    /// as empty would make the figure too low, so none is saved).
    pub estimate_usd: Option<f64>,
}

/// How a new app run calls its models, as the job resolved it: what the estimate prices.
pub struct NewRunCalls<'a> {
    pub backend: crate::llm::ProjectBackend,
    /// The scan runs as a Message Batch.
    pub batch: bool,
    /// The audit and calibration models picked (`None` or blank for the default).
    pub model: Option<&'a str>,
    pub calibration_model: Option<&'a str>,
    /// The run builds on an earlier inspection's baseline.
    pub incremental: bool,
    /// The stage efforts the run asks for (#866): the project's saved ones, read at the start.
    pub stage_efforts: camerata_api_types::limits::StageEfforts,
}

/// [`new_run_checkpoint_plan`] and the run's pre-flight estimate (#852), from one gathering of
/// the facts. The estimate is built by the functions `camerata inspect` and `--plan-only` build
/// theirs with ([`wording::build`], [`wording::build_agent_finder`]) from the same inputs, with
/// no exact token count (that is a network call), so the app saves the figure its own pre-flight
/// showed. `Err` is [`new_run_checkpoint_plan`]'s refusal: the run does not start.
pub async fn new_run_preflight(
    controls: &crate::cost_cap::RunControls,
    sources: &[(String, std::path::PathBuf)],
    selected: &[SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
    calls: &NewRunCalls<'_>,
) -> Result<NewRunPreflight, String> {
    let facts = gather_scan_facts(sources, selected, corpus, &controls.scope).await;
    let inputs = new_run_inputs(controls, &facts, selected, calls);
    let plan = checkpoint_plan_for_run(controls, &inputs).map_err(plan_refusal)?;
    Ok(NewRunPreflight {
        plan,
        estimate_usd: new_run_estimate(controls, &inputs),
    })
}

/// The pre-flight estimate of a new run over `inputs`, as `--plan-only` builds it.
fn new_run_estimate(
    controls: &crate::cost_cap::RunControls,
    inputs: &wording::PreflightInputs<'_>,
) -> Option<f64> {
    if inputs.repos.iter().any(|f| f.read_error.is_some()) {
        return None;
    }
    let pf = if controls.finder == crate::ai_audit::agent_finder::FinderChoice::Agent {
        wording::build_agent_finder(
            inputs,
            controls.finder_force_pieces,
            &crate::ai_audit::agent_finder::finder_model_for(controls),
        )
    } else {
        wording::build(inputs)
    };
    pf.estimate_usd
}

/// The pre-flight inputs of a new app run over `facts`, from the run's controls and how it calls
/// its models: the inputs `--plan-only` builds from its flags.
pub(crate) fn new_run_inputs<'a>(
    controls: &crate::cost_cap::RunControls,
    facts: &'a [RepoScanFacts],
    selected: &[SelectedRule],
    calls: &NewRunCalls<'_>,
) -> wording::PreflightInputs<'a> {
    let model = calls.model.filter(|m| !m.trim().is_empty());
    let calibration_model = calls.calibration_model.filter(|m| !m.trim().is_empty());
    let ids: Vec<&str> = selected.iter().map(|r| r.id.as_str()).collect();
    let judge_selected =
        crate::cost_cap::models_the_run_will_use(model, calibration_model, false, &ids, controls)
            .iter()
            .any(|(roles, _)| roles.contains("the clone judge"));
    let audit_model = crate::ai_audit::resolve_audit_model(model);
    wording::PreflightInputs {
        backend: calls.backend,
        batch: calls.batch,
        fix_model: Some(crate::ai_audit::resolve_audit_model(
            controls.fix_model_for(model, calibration_model),
        )),
        clone_judge_model: judge_selected.then(|| controls.clone_judge_model_for()),
        calibration_model: crate::ai_audit::resolve_calibration_model(
            calibration_model,
            &audit_model,
        ),
        group_review_model: controls.group_review_model_for(),
        rule_fit_model: controls.rule_fit_model_for(),
        duplicate_check_model: controls.dup_check_model_for(),
        model: audit_model,
        repos: facts,
        incremental: calls.incremental,
        cap_usd: controls.max_cost_usd,
        exact: None,
        terse_output: controls.efficiency.terse_output,
        consensus: controls.consensus,
        efforts: calls.stage_efforts.clone(),
        compares: controls.compares(),
    }
}

/// The facts of a repo that could not be read: nothing counted, the reason kept.
fn unreadable(spec: &str, why: &str) -> RepoScanFacts {
    RepoScanFacts {
        repo: spec.to_string(),
        files: Vec::new(),
        code_chars: 0,
        semantic: Vec::new(),
        multi_option_rules: 0,
        read_error: Some(why.to_string()),
        over_limit: Vec::new(),
        matched_patterns: Vec::new(),
        generated_files: 0,
        generated_lines: 0,
        generated_paths: Vec::new(),
        not_inspected_paths: Vec::new(),
        unrecognized_paths: Vec::new(),
        general_rules_only: Vec::new(),
        left_out: Default::default(),
        left_out_may_answer: false,
    }
}

/// One repo's size as the cockpit's estimate needs it: what the scan will read from it, or why
/// it cannot be read. The wire form of [`RepoScanFacts`] without the file bodies.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RepoSizeWire {
    pub repo: String,
    pub files: usize,
    pub code_chars: usize,
    /// Set when the repo could not be read (no folder, not a git clone, read failure).
    #[serde(default)]
    pub error: Option<String>,
    /// The agent finder's figures for this repo, so the cockpit shows the same numbers as the
    /// command line. `None` for a repo that could not be read.
    #[serde(default)]
    pub agent_finder: Option<AgentFinderWire>,
    /// Files over the read limit that are not excluded by agreement: the desktop lists them
    /// before an inspection starts and holds Start until each is excluded.
    #[serde(default)]
    pub over_limit: Vec<crate::onboard::files::OverLimitFile>,
    /// Files that declare themselves generated and the non-blank lines in them: not read, not
    /// billed, searched for secrets only. The desktop states both before an inspection starts.
    #[serde(default)]
    pub generated_files: usize,
    #[serde(default)]
    pub generated_lines: usize,
    /// The generated files' paths, in the form the exclusion list uses, so the desktop names
    /// them (capped there) as the command line does.
    #[serde(default)]
    pub generated_paths: Vec<String>,
    /// Hand-written files of a type the inspection does not read yet, in the form the exclusion
    /// list uses: not read, billed or searched for secrets. The desktop names them (capped there)
    /// as the command line does.
    #[serde(default)]
    pub not_inspected_paths: Vec<String>,
    /// The part of the list above that the engine still opens for declared runtime and package
    /// versions (a project file, a `Gemfile`): not billed or searched for secrets, and never
    /// called plainly not read. Named separately so the desktop words them as the command line
    /// does.
    #[serde(default)]
    pub not_inspected_versions_only_paths: Vec<String>,
    /// Smart contract files (#855), in the form the exclusion list uses: not read, billed or
    /// searched for secrets, because smart contract auditing is outside this inspection. Named
    /// apart from `not_inspected_paths`, with their own reason.
    #[serde(default)]
    pub smart_contract_paths: Vec<String>,
    /// The files of a type nothing reads or lists (#855), one entry per type: the line the
    /// pre-start check shows ("File type not recognized (.zzz, 2 files)") and the files, in the
    /// form the exclusion list uses. Information only, never a hold.
    #[serde(default)]
    pub unrecognized_types: Vec<NotReadTypeWire>,
    /// One line per detected language or framework with no rule group of its own (#855):
    /// "Kotlin: read under the general rules only; no rules written for Kotlin yet."
    /// Information only, never a hold.
    #[serde(default)]
    pub general_rules_only: Vec<String>,
    /// The read limit as a person reads it ("1 MB"), from the engine's own constant, so the
    /// desktop never states a number the engine does not apply.
    #[serde(default)]
    pub read_limit: String,
    /// The largest over-limit file the secret checks still search ("20 MB"), from the engine's own
    /// constant, so the desktop prints the same ceiling as the command line and Coverage.
    #[serde(default)]
    pub secret_search_limit: String,
    /// Patterns of the project's Excluded by agreement list that match no file in any repo. The
    /// desktop lists each with "Remove pattern" and holds Start until none is left.
    #[serde(default)]
    pub unmatched_patterns: Vec<String>,
    /// One entry per unmatched pattern: why it can never match ("node_modules is never read, so
    /// this pattern is not needed"), or empty.
    #[serde(default)]
    pub unmatched_reasons: Vec<String>,
    /// Patterns naming a project repo that was not read: they cannot be checked, they block a
    /// start, and they are never offered for removal. Reasons in `unchecked_reasons`.
    #[serde(default)]
    pub unchecked_patterns: Vec<String>,
    #[serde(default)]
    pub unchecked_reasons: Vec<String>,
    /// Patterns that match only files never read anyway, with the reason in `warned_reasons`: a
    /// warning, never a block; the desktop offers Remove pattern (removing changes nothing).
    #[serde(default)]
    pub warned_patterns: Vec<String>,
    #[serde(default)]
    pub warned_reasons: Vec<String>,
}

/// One type of file nothing reads or lists, as the pre-start check lists it (#855).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NotReadTypeWire {
    /// "File type not recognized (.zzz, 2 files)".
    pub line: String,
    /// The files of the type, in path order.
    pub paths: Vec<String>,
}

/// The files of a type nothing reads or lists, by type (most files first, then by name), each
/// with its line and paths in pattern form.
fn unrecognized_types_wire(
    requested: &[String],
    spec: &str,
    paths: &[String],
) -> Vec<NotReadTypeWire> {
    let shown: Vec<String> = paths
        .iter()
        .map(|p| crate::onboard::scope::pattern_form(requested, spec, p))
        .collect();
    crate::onboard::scope::not_read_rows(&[], &shown)
        .into_iter()
        .map(|row| NotReadTypeWire {
            line: row.line,
            paths: row.paths,
        })
        .collect()
}

/// The agent finder's pre-flight figures for one repo (the same function the command line
/// prints from: `camerata_ui_core::scan::estimate_agent_finder`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AgentFinderWire {
    pub pieces: usize,
    pub lines: usize,
    pub joints_calls: usize,
    pub expected_usd: f64,
    pub low_usd: f64,
    pub high_usd: f64,
    /// The Finder model has too few recorded runs for a token fit of its own, so the figure is
    /// the pooled fit at its prices and is less certain (GitHub #715).
    #[serde(default)]
    pub less_certain: bool,
    /// The registry has no prices for the Finder model, so the default model's prices were used.
    #[serde(default)]
    pub default_prices: bool,
}

/// The request body of `POST /api/onboard/preflight`.
#[derive(serde::Deserialize)]
pub(crate) struct PreflightReq {
    #[serde(default)]
    pub repos: Vec<String>,
}

/// One [`RepoSizeWire`] per requested repo, in request order. A requested repo that did not
/// resolve to a local clone (`unresolved`, `LocalSources::unresolved` from `resolve_local_sources`,
/// the one place that decides a repo has no usable folder) or could not
/// be read is a row with an `error`, never absent: an estimate that silently drops a repo prices
/// a smaller job than the scan will run.
///
/// `finder_model` is the model the agent finder's figure is priced for
/// ([`agent_finder_pricing`]; `None` when the caller does not know it).
pub fn repo_sizes(
    requested: &[String],
    facts: &[RepoScanFacts],
    unresolved: &[(String, String)],
    finder_model: Option<&str>,
) -> Vec<RepoSizeWire> {
    repo_sizes_of(
        requested,
        facts,
        unresolved,
        finder_model,
        Compares::default(),
    )
}

/// [`repo_sizes`] for a run that `compares` the app with its server or its database.
fn repo_sizes_of(
    requested: &[String],
    facts: &[RepoScanFacts],
    unresolved: &[(String, String)],
    finder_model: Option<&str>,
    compares: Compares,
) -> Vec<RepoSizeWire> {
    let compares = compares.for_code(facts);
    requested
        .iter()
        .map(|spec| spec.trim())
        .filter(|spec| !spec.is_empty())
        .map(|spec| match facts.iter().find(|f| f.repo == spec) {
            Some(f) => RepoSizeWire {
                repo: spec.to_string(),
                files: f.files.len(),
                code_chars: f.code_chars,
                error: f.read_error.clone(),
                agent_finder: f
                    .read_error
                    .is_none()
                    .then(|| agent_finder_wire(f, finder_model, compares)),
                over_limit: f
                    .over_limit
                    .iter()
                    .map(|o| crate::onboard::files::OverLimitFile {
                        display: crate::onboard::scope::pattern_form(requested, spec, &o.path),
                        ..o.clone()
                    })
                    .collect(),
                generated_files: f.generated_files,
                generated_lines: f.generated_lines,
                generated_paths: f
                    .generated_paths
                    .iter()
                    .map(|p| crate::onboard::scope::pattern_form(requested, spec, p))
                    .collect(),
                not_inspected_paths: crate::onboard::files::split_not_inspected(
                    &f.not_inspected_paths,
                )
                .0
                .iter()
                .map(|p| crate::onboard::scope::pattern_form(requested, spec, p))
                .collect(),
                not_inspected_versions_only_paths: crate::onboard::files::split_not_inspected(
                    &f.not_inspected_paths,
                )
                .1
                .iter()
                .map(|p| crate::onboard::scope::pattern_form(requested, spec, p))
                .collect(),
                smart_contract_paths: crate::onboard::files::split_not_inspected(
                    &f.not_inspected_paths,
                )
                .2
                .iter()
                .map(|p| crate::onboard::scope::pattern_form(requested, spec, p))
                .collect(),
                unrecognized_types: unrecognized_types_wire(requested, spec, &f.unrecognized_paths),
                general_rules_only: f.general_rules_only.clone(),
                read_limit: crate::onboard::files::max_file_label(),
                secret_search_limit: crate::onboard::files::secret_scan_label(),
                unmatched_patterns: Vec::new(),
                unmatched_reasons: Vec::new(),
                unchecked_patterns: Vec::new(),
                unchecked_reasons: Vec::new(),
                warned_patterns: Vec::new(),
                warned_reasons: Vec::new(),
            },
            None => RepoSizeWire {
                repo: spec.to_string(),
                files: 0,
                code_chars: 0,
                error: Some(
                    unresolved
                        .iter()
                        .find(|(name, _)| name == spec)
                        .map(|(_, why)| why.as_str())
                        .unwrap_or("no local folder is set for this repo")
                        .to_string(),
                ),
                agent_finder: None,
                over_limit: Vec::new(),
                generated_files: 0,
                generated_lines: 0,
                generated_paths: Vec::new(),
                not_inspected_paths: Vec::new(),
                not_inspected_versions_only_paths: Vec::new(),
                smart_contract_paths: Vec::new(),
                unrecognized_types: Vec::new(),
                general_rules_only: Vec::new(),
                read_limit: crate::onboard::files::max_file_label(),
                secret_search_limit: crate::onboard::files::secret_scan_label(),
                unmatched_patterns: Vec::new(),
                unmatched_reasons: Vec::new(),
                unchecked_patterns: Vec::new(),
                unchecked_reasons: Vec::new(),
                warned_patterns: Vec::new(),
                warned_reasons: Vec::new(),
            },
        })
        .collect()
}

/// The pieces the agent finder would cut a repo into, with each piece's lines: build 1's planner
/// over the same model-facing (redacted) text the room is built from. Lines are counted lines
/// (`onboard::count::counted_lines`), the same basis as the per-piece spend ceiling
/// (`run/piece.rs` `lines_of`) and as the rest of the product.
pub fn agent_finder_pieces(
    facts: &RepoScanFacts,
    force_pieces: Option<usize>,
) -> Vec<(crate::ai_audit::agent_finder::Piece, usize)> {
    agent_finder_pieces_of(&facts.repo, &facts.files, force_pieces)
}

/// [`agent_finder_pieces`] over the given files of `repo`.
pub(crate) fn agent_finder_pieces_of(
    repo: &str,
    files: &[(String, String)],
    force_pieces: Option<usize>,
) -> Vec<(crate::ai_audit::agent_finder::Piece, usize)> {
    let files = crate::onboard::redact::files_for_model(files);
    let units = crate::ai_audit::agent_finder::pieces::units_for(repo, &files);
    let lines: std::collections::HashMap<&str, usize> = files
        .iter()
        // Counted lines, as the per-piece spend ceiling counts them (`run/piece.rs` `lines_of`).
        .map(|(p, text)| (p.as_str(), crate::onboard::count::counted_lines(text)))
        .collect();
    crate::ai_audit::agent_finder::pieces::plan_pieces(
        &units,
        &files,
        crate::ai_audit::agent_finder::pieces::TARGET_BYTES,
        force_pieces,
    )
    .into_iter()
    .map(|piece| {
        let n = piece
            .files
            .iter()
            .map(|p| lines.get(p.as_str()).copied().unwrap_or(0))
            .sum();
        (piece, n)
    })
    .collect()
}

/// What the agent finder's estimate is priced for (GitHub #693, #715): `model`'s own token fit when
/// it has one, else the pooled fit, priced at `model`'s API prices from the model registry
/// (`camerata_llm::model_registry::rates_for`; cache writes at the five minute price). `None`, a
/// caller that does not know the model, and a model the registry cannot price get the pooled fit
/// at the default finder model's prices ([`crate::ai_audit::agent_finder::DEFAULT_FINDER_MODEL`]).
pub fn agent_finder_pricing(model: Option<&str>) -> camerata_ui_core::scan::AgentFinderPricing<'_> {
    use camerata_ui_core::scan::{AgentFinderPricing, FinderTokenPrices};
    // A finder turn on a piece carries a prompt above any long-prompt tier threshold, so a model
    // with such a tier is priced at it (the fit stays tokens; only the prices are applied). This
    // errs high for a piece too small to reach the tier, the safe side for the estimate and the
    // ceiling.
    let prices_of = |id: &str| {
        camerata_llm::model_registry::rates_for(id, u64::MAX).map(|r| FinderTokenPrices {
            input: r.input,
            cache_read: r.cache_read,
            cache_write: r.cache_write_5m,
            output: r.output,
        })
    };
    let named = model
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .and_then(|m| prices_of(m).map(|prices| (m, prices)));
    match named {
        Some((m, prices)) => AgentFinderPricing {
            model: Some(m),
            prices,
        },
        None => AgentFinderPricing {
            model: None,
            // The default finder model is in the registry (a test holds it to that).
            prices: prices_of(crate::ai_audit::agent_finder::DEFAULT_FINDER_MODEL).unwrap_or(
                FinderTokenPrices {
                    input: 0.0,
                    cache_read: 0.0,
                    cache_write: 0.0,
                    output: 0.0,
                },
            ),
        },
    }
}

/// The agent finder's estimate for one repo (the finder stage only), priced for `finder_model`
/// ([`agent_finder_pricing`]; `None` when the caller does not know it).
pub fn agent_finder_estimate(
    facts: &RepoScanFacts,
    force_pieces: Option<usize>,
    finder_model: Option<&str>,
) -> camerata_ui_core::scan::AgentFinderEstimate {
    agent_finder_estimate_of(facts, force_pieces, finder_model, Compares::default())
}

/// What a run compares (#1776, `RunControls::compares`). Each comes with calls of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Compares {
    pub app_and_server: bool,
    pub app_and_database: bool,
    /// Tracing the open questions, which is no comparison but is paid beside them.
    pub open_questions: bool,
}

impl Compares {
    /// What a run over exactly this code compares: an app without a server, or without any call, is
    /// asked for no list, so it is not priced for one either.
    pub fn for_code(self, facts: &[RepoScanFacts]) -> Self {
        let shows_both = || {
            let mut signs = crate::app_server::Signs::default();
            for repo in facts {
                signs.add(&repo.files, repo.left_out_may_answer);
            }
            signs.both()
        };
        Self {
            app_and_server: self.app_and_server && shows_both(),
            ..self
        }
    }
}

/// [`agent_finder_estimate`] for a run that `compares` the app with its server or its database.
pub fn agent_finder_estimate_of(
    facts: &RepoScanFacts,
    force_pieces: Option<usize>,
    finder_model: Option<&str>,
    compares: Compares,
) -> camerata_ui_core::scan::AgentFinderEstimate {
    let sizes: Vec<camerata_ui_core::scan::AgentFinderPieceSize> =
        agent_finder_pieces(facts, force_pieces)
            .into_iter()
            .map(
                |(piece, lines)| camerata_ui_core::scan::AgentFinderPieceSize {
                    unit: piece.unit,
                    files: piece.files.len(),
                    lines,
                },
            )
            .collect();
    let pricing = agent_finder_pricing(finder_model);
    let mut estimate = camerata_ui_core::scan::estimate_agent_finder(&sizes, &pricing);
    if compares.app_and_server {
        estimate = estimate.with_comparison(&pricing);
    }
    if compares.app_and_database {
        let differences = crate::app_database::differences_of(facts);
        let calls = differences.div_ceil(crate::two_ends::PER_SHEET);
        estimate = estimate.with_database_calls(calls, &pricing);
    }
    if compares.open_questions {
        estimate = estimate.with_open_questions(&pricing);
    }
    estimate
}

fn agent_finder_wire(
    facts: &RepoScanFacts,
    finder_model: Option<&str>,
    compares: Compares,
) -> AgentFinderWire {
    let e = agent_finder_estimate_of(facts, None, finder_model, compares);
    AgentFinderWire {
        pieces: e.pieces,
        lines: e.rows.iter().map(|r| r.lines).sum(),
        joints_calls: e.joints_calls,
        expected_usd: e.expected_usd,
        low_usd: e.low_usd,
        high_usd: e.high_usd,
        less_certain: e.less_certain,
        default_prices: e.default_prices,
    }
}

/// The patterns of `scope` that no walked file matched, judged only against repos that were READ
/// (a pattern naming a repo that was not read cannot be checked), in list order.
pub fn unmatched_of(
    scope: &crate::onboard::scope::ScanScope,
    facts: &[RepoScanFacts],
) -> crate::onboard::scope::PatternChecks {
    let matched: Vec<bool> = (0..scope.patterns().len())
        .map(|i| facts.iter().any(|f| f.matched_patterns.contains(&i)))
        .collect();
    let read_ok: Vec<String> = facts
        .iter()
        .filter(|f| f.read_error.is_none())
        .map(|f| f.repo.clone())
        .collect();
    let all: Vec<String> = facts.iter().map(|f| f.repo.clone()).collect();
    crate::onboard::scope::classify_patterns(scope, &all, &read_ok, &matched)
}

/// `POST /api/onboard/preflight`: what each repo would be fed to the scan, for the pre-audit cost
/// estimate. Reads the same files the scan reads (the scan chunks and calibrates PER REPO, so the
/// estimate has to be built per repo too). Makes no model call and reads no rule.
pub(crate) async fn onboard_preflight(
    axum::extract::State(state): axum::extract::State<crate::AppState>,
    axum::Json(req): axum::Json<PreflightReq>,
) -> axum::Json<Vec<RepoSizeWire>> {
    let local = crate::resolve_local_sources(&state, &req.repos);
    // The Finder model the active project runs, which the agent finder's figure is priced for
    // (GitHub #693): the project's setting, else the default finder model, as a run resolves it.
    let finder_model = state
        .projects
        .active()
        .map(|p| p.review.finder_model.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| crate::ai_audit::agent_finder::DEFAULT_FINDER_MODEL.to_string());
    // As the run reads its switch (`RunControls::from_env`).
    use camerata_api_types::features::Feature;
    let compares = Compares {
        app_and_server: Feature::CompareAppAndServer.on_in_environment(),
        app_and_database: Feature::CompareAppAndDatabase.on_in_environment(),
        open_questions: Feature::TraceOpenQuestions.on_in_environment(),
    };
    // An exclusion list that cannot be used reads as an error on every repo: never as "nothing
    // is excluded", which would size and bill files the agreement leaves out.
    let scope = match crate::onboard::scope::ScanScope::of_project(state.projects.active().as_ref())
    {
        Ok(scope) => scope,
        Err(why) => {
            let facts: Vec<RepoScanFacts> = local
                .sources
                .iter()
                .map(|(spec, _)| unreadable(spec, &why))
                .collect();
            return axum::Json(repo_sizes_of(
                &req.repos,
                &facts,
                &local.unresolved,
                Some(&finder_model),
                compares,
            ));
        }
    };
    // No rule is picked yet, so the library is an empty one: it says only which languages' rules an
    // inspection would leave out (#1787).
    let languages = camerata_rules::RuleSet::default();
    let languages = languages.parked_by(state.feature_flags.language_parking());
    let facts = gather_scan_facts(&local.sources, &[], Some(&languages), &scope).await;
    let mut sizes = repo_sizes_of(
        &req.repos,
        &facts,
        &local.unresolved,
        Some(&finder_model),
        compares,
    );
    let checks = unmatched_of(&scope, &facts);
    let notes = crate::onboard::scope::unmatched_notes(&checks.unmatched, scope.repos());
    for row in &mut sizes {
        row.unmatched_reasons = notes.clone();
        row.unmatched_patterns = checks.unmatched.clone();
        row.unchecked_patterns = checks.unchecked.iter().map(|(p, _)| p.clone()).collect();
        row.unchecked_reasons = checks.unchecked.iter().map(|(_, r)| r.clone()).collect();
        row.warned_patterns = checks.warned.iter().map(|(p, _)| p.clone()).collect();
        row.warned_reasons = checks.warned.iter().map(|(_, r)| r.clone()).collect();
    }
    axum::Json(sizes)
}

/// The exact input size of one representative scan pass, from `count_tokens` (free, API backend
/// only), and the number of passes the main scan will make. `None` when there is nothing to
/// sample or the count was unavailable (no key, network error): the estimate then stands on its
/// heuristic alone and says so.
pub struct ExactSample {
    pub input_tokens: u64,
    pub passes: usize,
}

/// [`ExactSample`] for the first repo that has files, through the batch path's own sample
/// builder ([`representative_scan_sample`] and `exact_input_token_count`).
pub async fn exact_sample_tokens(
    llm: &crate::llm::Llm,
    facts: &[RepoScanFacts],
    mode: ScanMode,
    model: Option<&str>,
    efficiency: crate::efficiency::EfficiencyConfig,
) -> Option<ExactSample> {
    let repo = facts.iter().find(|f| !f.files.is_empty())?;
    let sample =
        representative_scan_sample(&repo.repo, &repo.files, &repo.semantic, mode, efficiency)?;
    let model = crate::ai_audit::resolve_audit_model(model);
    let input_tokens = crate::llm::exact_input_token_count(llm, &sample.request, &model).await?;
    Some(ExactSample {
        input_tokens,
        passes: sample.passes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &std::path::Path, rel: &str, body: &str) {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    /// M1: two repos each with `src/index.ts`, one unreadable. Both come back; the missing one
    /// carries its reason and counts nothing. Before, the unreadable repo was dropped and the
    /// estimate priced a smaller job without saying so.
    #[tokio::test]
    async fn an_unreadable_repo_is_reported_not_skipped() {
        let a = tempfile::tempdir().unwrap();
        write(a.path(), "src/index.ts", "export const a = 1;\n");
        let missing = a.path().join("does-not-exist");
        let sources = vec![
            ("acme/a".to_string(), a.path().to_path_buf()),
            ("acme/b".to_string(), missing),
        ];
        let facts = gather_scan_facts(
            &sources,
            &[],
            None,
            &crate::onboard::scope::ScanScope::none(),
        )
        .await;
        assert_eq!(facts.len(), 2, "no repo may be dropped");
        assert_eq!(facts[0].repo, "acme/a");
        assert!(facts[0].read_error.is_none());
        assert!(facts[0].code_chars > 0);
        assert_eq!(facts[1].repo, "acme/b");
        assert!(facts[1].read_error.is_some(), "the reason is kept");
        assert_eq!(facts[1].code_chars, 0);
        assert!(facts[1].files.is_empty());
    }

    #[tokio::test]
    async fn the_same_path_in_two_repos_is_counted_in_each() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        write(a.path(), "src/index.ts", "export const a = 1;\n");
        write(b.path(), "src/index.ts", "export const b = 22222222;\n");
        let sources = vec![
            ("acme/a".to_string(), a.path().to_path_buf()),
            ("acme/b".to_string(), b.path().to_path_buf()),
        ];
        let facts = gather_scan_facts(
            &sources,
            &[],
            None,
            &crate::onboard::scope::ScanScope::none(),
        )
        .await;
        let sizes = repo_sizes(&["acme/a".into(), "acme/b".into()], &facts, &[], None);
        assert_eq!(sizes.len(), 2);
        assert_eq!(sizes[0].files, 1);
        assert_eq!(sizes[1].files, 1);
        assert!(
            sizes[1].code_chars > sizes[0].code_chars,
            "counted per repo, not merged"
        );
        assert!(sizes.iter().all(|s| s.error.is_none()));
    }

    /// A repo that never resolved to a folder is a row with the reason from the resolver.
    #[test]
    fn a_repo_with_no_local_folder_is_a_row_with_its_reason() {
        let sizes = repo_sizes(
            &["acme/a".into(), " ".into(), "acme/gone".into()],
            &[],
            &[(
                "acme/gone".to_string(),
                "no local folder is set".to_string(),
            )],
            None,
        );
        let names: Vec<&str> = sizes.iter().map(|s| s.repo.as_str()).collect();
        assert_eq!(
            names,
            ["acme/a", "acme/gone"],
            "blank entries are not repos"
        );
        assert_eq!(
            sizes[1].error.as_deref(),
            Some("no local folder is set"),
            "the reason is the resolver's own, with no prefix to strip"
        );
        assert!(
            sizes[0].error.is_some(),
            "an unlisted repo is still reported"
        );
    }

    /// Item 31 step 6: the wire carries every file over the read limit, with its size and the
    /// limit's own words, and a file excluded by agreement is not on it.
    #[tokio::test]
    async fn the_wire_lists_files_over_the_read_limit_until_they_are_excluded() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "src/a.rs", "fn a() {}\n");
        write(
            dir.path(),
            "seeds/data.js",
            &"x".repeat(crate::onboard::files::MAX_FILE_BYTES + 200),
        );
        let sources = vec![("acme/api".to_string(), dir.path().to_path_buf())];

        let facts = gather_scan_facts(
            &sources,
            &[],
            None,
            &crate::onboard::scope::ScanScope::none(),
        )
        .await;
        let sizes = repo_sizes(&["acme/api".into()], &facts, &[], None);
        assert_eq!(
            sizes[0].over_limit,
            [crate::onboard::files::OverLimitFile {
                path: "seeds/data.js".to_string(),
                bytes: crate::onboard::files::MAX_FILE_BYTES as u64 + 200,
                display: "api/seeds/data.js".to_string(),
                reason: String::new(),
            }]
        );
        assert_eq!(sizes[0].read_limit, "1 MB");
        let wire = serde_json::to_value(&sizes[0]).unwrap();
        assert_eq!(wire["over_limit"][0]["path"], "seeds/data.js");
        assert_eq!(wire["read_limit"], "1 MB");

        let scope =
            crate::onboard::scope::ScanScope::from_patterns(&["api/seeds/data.js".to_string()])
                .unwrap();
        let facts = gather_scan_facts(&sources, &[], None, &scope).await;
        let sizes = repo_sizes(&["acme/api".into()], &facts, &[], None);
        assert!(
            sizes[0].over_limit.is_empty(),
            "excluded by agreement, so nothing blocks"
        );
        assert_eq!(sizes[0].files, 1);
    }

    /// GitHub #693, #715: a caller that names no model, and a model the registry cannot price,
    /// get the pooled token fit at the default finder model's prices, marked less certain. A named
    /// model is priced at its own registry prices.
    #[test]
    fn an_estimate_with_no_model_is_the_pooled_fit_at_the_default_finder_models_prices() {
        use crate::ai_audit::agent_finder::DEFAULT_FINDER_MODEL;
        let rates = camerata_llm::model_registry::rates_for(DEFAULT_FINDER_MODEL, u64::MAX)
            .expect("the default finder model is priced");
        for pricing in [
            agent_finder_pricing(None),
            agent_finder_pricing(Some("  ")),
            agent_finder_pricing(Some("acme-unpriced-model")),
        ] {
            assert_eq!(pricing.model, None);
            assert_eq!(
                pricing.fit().0,
                &camerata_ui_core::scan::AGENT_FINDER_POOLED_FIT
            );
            assert!(pricing.less_certain());
            assert!((pricing.prices.input - rates.input).abs() < 1e-15);
            assert!((pricing.prices.cache_read - rates.cache_read).abs() < 1e-15);
            assert!((pricing.prices.cache_write - rates.cache_write_5m).abs() < 1e-15);
            assert!((pricing.prices.output - rates.output).abs() < 1e-15);
        }
        // The old caller's figure is the default model's figure when the default has no fit of
        // its own.
        let named = agent_finder_pricing(Some(DEFAULT_FINDER_MODEL));
        assert!(
            (named.piece_usd(3_000) - agent_finder_pricing(None).piece_usd(3_000)).abs() < 1e-12
        );
        let (own, _) = camerata_ui_core::scan::AGENT_FINDER_MODEL_FITS[0];
        let own_rates = camerata_llm::model_registry::rates_for(own, 0).expect("priced");
        let own_pricing = agent_finder_pricing(Some(own));
        assert_eq!(own_pricing.model, Some(own));
        assert!(!own_pricing.less_certain());
        assert!((own_pricing.prices.output - own_rates.output).abs() < 1e-15);
    }

    /// GitHub #693: a model with a long-prompt tier is priced at that tier, because a piece's
    /// prompt is above its threshold. Haiku 5.5 is that model today.
    #[test]
    fn a_model_with_a_long_prompt_tier_is_priced_at_the_long_tier() {
        let id = "claude-haiku-5-5";
        let short = camerata_llm::model_registry::rates_for(id, 0).expect("priced");
        let long = camerata_llm::model_registry::rates_for(id, u64::MAX).expect("priced");
        assert!(long.input > short.input, "the model has a long-prompt tier");
        let p = agent_finder_pricing(Some(id));
        assert!(
            (p.prices.input - long.input).abs() < 1e-15,
            "{:?}",
            p.prices
        );
        assert!((p.prices.output - long.output).abs() < 1e-15);
        assert!((p.prices.cache_read - long.cache_read).abs() < 1e-15);
        assert!((p.prices.cache_write - long.cache_write_5m).abs() < 1e-15);
    }
}
