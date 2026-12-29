//! The pre-flight cost estimate `camerata inspect` prints BEFORE its first model call, and the
//! app shows before Start (through [`crate::run_plan`]). Moved here from the command line crate
//! so both paths word it from one place.
//!
//! The arithmetic is `camerata_ui_core::scan::estimate_run_cost_by_repo` and `agent_later_stages`,
//! the estimators the cockpit shows, at API prices on either backend (GitHub #336); this module only feeds it the facts the scan will actually use
//! ([`crate::preflight`]) and words the result. It is an ESTIMATE and says so, with
//! its basis, because a number shown before a spend decision that reads like a quote is worse
//! than none.

use crate::llm::ProjectBackend;
use crate::preflight::{ExactSample, RepoScanFacts};
use camerata_ui_core::scan::inspection_run::{run_figure, EstimateKind};
use camerata_ui_core::scan::{
    estimate_run_cost_by_repo, human_tokens, PricedModel, RepoEstimate, RunFlags, RunModels,
    RunRepoInput,
};

/// Everything the wording needs.
pub struct PreflightInputs<'a> {
    pub backend: ProjectBackend,
    pub batch: bool,
    /// The resolved audit model and calibration model ids.
    pub model: String,
    /// Stage 1, the per-site first reviewer.
    pub calibration_model: String,
    /// Stage 2, the group reviewer. Priced in the figure.
    pub group_review_model: String,
    /// The rule fit judge's model (#616). Priced in the figure.
    pub rule_fit_model: String,
    /// The possible-duplicate check's model. Priced in the figure.
    pub duplicate_check_model: String,
    /// The model the fix stage will call (`None` when it does not run). Priced in the figure.
    pub fix_model: Option<String>,
    /// The clone judge's model, when a clone rule is selected (`None` otherwise). Priced too.
    pub clone_judge_model: Option<String>,
    pub repos: &'a [RepoScanFacts],
    /// A previous scan's cache will be tried (the estimate prices a full scan; a rerun costs less).
    pub incremental: bool,
    pub cap_usd: Option<f64>,
    /// The exact size of one scan pass, when the API backend could count it.
    pub exact: Option<ExactSample>,
    /// The `terse_output` measure is on: the full detail of each surviving finding is written by
    /// a separate step after the scan, which the estimate then includes.
    pub terse_output: bool,
    /// The three-pass consensus option is on: the whole AI audit runs
    /// `crate::consensus::CONSENSUS_PASSES` times.
    pub consensus: bool,
    /// The effort each stage of the run asks for, from the same settings the run reads (#866): the
    /// project's saved stage efforts, or every stage's default for a run with no project. A stage
    /// above its default is priced with the more each of its calls may think.
    pub efforts: camerata_api_types::limits::StageEfforts,
    /// What the run compares (#1776). The agent finder's pieces write more for an app and its
    /// server, and more calls follow for both.
    pub compares: super::Compares,
}

impl PreflightInputs<'_> {
    /// The efforts as the estimator prices them.
    fn run_efforts(&self) -> camerata_ui_core::scan::RunEfforts {
        camerata_ui_core::scan::RunEfforts::of(&self.efforts)
    }

    /// The line that names the stages priced above their default effort, or `None` when every
    /// stage is at its default (the figures were measured there).
    fn efforts_line(&self) -> Option<String> {
        let raised = self.run_efforts().raised();
        (!raised.is_empty()).then(|| {
            format!(
                "  stage efforts above their default, priced: {}. Each call of such a stage is \
                 priced with the more it may think at that effort",
                join_and(&raised)
            )
        })
    }
}

/// `a`, `a and b`, `a, b and c` (no serial comma).
fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The wording, and the number the batch spend-cap gate is given.
pub struct Preflight {
    pub text: String,
    /// The estimated dollars for the whole run; `None` when a model is unpriced.
    pub estimate_usd: Option<f64>,
    /// Whether `estimate_usd` is the figure, its lower bound, or no figure at all.
    pub estimate_kind: EstimateKind,
}

fn price_of(model: &str) -> Option<(f64, f64)> {
    crate::llm::models()
        .into_iter()
        .find(|m| m.id == model)
        .map(|m| (m.price_in, m.price_out))
}

/// Each readable repo as the run estimate takes it. The rule router splits each repo into groups
/// (the rules of one scope share one file subset), and each group has its own rule batches, so the
/// pass count follows the group count. A repo that could not be read counts nothing.
fn run_repo_inputs(repos: &[RepoScanFacts]) -> Vec<RunRepoInput> {
    repos
        .iter()
        .filter(|r| r.read_error.is_none())
        .map(|r| RunRepoInput {
            repo: r.repo.clone(),
            code_chars: r.code_chars,
            files: r.files.len(),
            selected: r.semantic.len(),
            multi_option_selected: r.multi_option_rules,
            routing_groups: crate::scan_routing::plan_routes(
                &crate::scan_routing::rules_from_pairs(&r.semantic),
                &r.files,
                true,
            )
            .groups
            .len()
            .max(1),
        })
        .collect()
}

pub fn build(inputs: &PreflightInputs<'_>) -> Preflight {
    use std::fmt::Write as _;
    let mode = if inputs.batch { "batch" } else { "parallel" };
    let backend = match inputs.backend {
        ProjectBackend::Api => "api",
        ProjectBackend::Cli => "cli",
    };
    let code_chars: usize = inputs.repos.iter().map(|r| r.code_chars).sum();
    let files: usize = inputs.repos.iter().map(|r| r.files.len()).sum();
    let rules: usize = inputs
        .repos
        .iter()
        .map(|r| r.semantic.len())
        .max()
        .unwrap_or(0);
    let multi: usize = inputs
        .repos
        .iter()
        .map(|r| r.multi_option_rules)
        .max()
        .unwrap_or(0);

    let prices = price_of(&inputs.model).zip(price_of(&inputs.calibration_model));
    // One estimate per repo, summed: the scan reads and chunks each repo on its own. A repo
    // that could not be read counts nothing and is named in the output instead. The rule router
    // splits each repo into groups (the rules of one scope share one file subset), and each
    // group has its own rule batches, so the pass count follows the group count.
    let est_inputs = run_repo_inputs(inputs.repos);
    // Consensus runs the whole AI audit several times over the same inputs.
    let runs = if inputs.consensus {
        crate::consensus::CONSENSUS_PASSES
    } else {
        1
    };
    // The fix stage's model and the clone judge's, when the run uses them. A model with no list
    // price leaves its stage out of the figure (the figure says when a price is missing).
    let fix_price = inputs
        .fix_model
        .as_deref()
        .and_then(|id| price_of(id).map(|(price_in, price_out)| (id, price_in, price_out)));
    let judge_price = inputs
        .clone_judge_model
        .as_deref()
        .and_then(|id| price_of(id).map(|(price_in, price_out)| (id, price_in, price_out)));
    // The group reviewer (stage 2), the rule fit judge and the duplicate check are model calls
    // the run makes on their own models; a model with no list price leaves its stage out of the
    // figure, which the figure then says.
    let group_review_price = price_of(&inputs.group_review_model)
        .map(|(price_in, price_out)| (inputs.group_review_model.as_str(), price_in, price_out));
    let rule_fit_price = price_of(&inputs.rule_fit_model)
        .map(|(price_in, price_out)| (inputs.rule_fit_model.as_str(), price_in, price_out));
    let duplicate_check_price = price_of(&inputs.duplicate_check_model)
        .map(|(price_in, price_out)| (inputs.duplicate_check_model.as_str(), price_in, price_out));
    let estimate = prices.map(|((a_in, a_out), (c_in, c_out))| {
        let piece = |id, price_in, price_out| PricedModel {
            id,
            price_in,
            price_out,
        };
        let models = RunModels {
            scan: piece(inputs.model.as_str(), a_in, a_out),
            calibration: piece(inputs.calibration_model.as_str(), c_in, c_out),
            group_review: group_review_price.map(|(id, i, o)| piece(id, i, o)),
            rule_fit: rule_fit_price.map(|(id, i, o)| piece(id, i, o)),
            duplicate_check: duplicate_check_price.map(|(id, i, o)| piece(id, i, o)),
            fix: fix_price.map(|(id, i, o)| piece(id, i, o)),
            clone_judge: judge_price.map(|(id, i, o)| piece(id, i, o)),
        };
        let e = estimate_run_cost_by_repo(
            &est_inputs,
            mode,
            &models,
            RunFlags {
                deep: false,
                backend: inputs.backend,
                terse_output: inputs.terse_output,
                efforts: inputs.run_efforts(),
            },
        );
        let rows: Vec<RepoEstimate> = e
            .rows
            .into_iter()
            .map(|r| RepoEstimate {
                tokens: r.tokens * runs as u64,
                dollars: r.dollars * runs as f64,
                passes: r.passes * runs,
                ceiling_usd: r.ceiling_usd * runs as f64,
                ..r
            })
            .collect();
        (
            e.tokens * runs as u64,
            e.dollars * runs as f64,
            e.passes * runs,
            rows,
            e.ceiling_usd * runs as f64,
        )
    });

    let mut out = String::new();
    writeln!(
        out,
        "== PRE-FLIGHT ESTIMATE (printed before any model call; an estimate, not a quote) =="
    )
    .ok();
    match estimate {
        Some((tokens, dollars, passes, _, ceiling)) => {
            writeln!(
                out,
                "  estimated cost: about ${dollars:.2} ({} tokens over about {passes} model calls)",
                human_tokens(tokens)
            )
            .ok();
            if ceiling_is_above(dollars, ceiling) {
                writeln!(
                    out,
                    "  at most ${ceiling:.2} if the scan reports sites at the highest rate seen and the \
                     detail step needs every repeat round on every finding (the usual run pays \
                     for its first round only)"
                )
                .ok();
            }
        }
        None => {
            writeln!(
                out,
                "  estimated cost: unavailable (no list price is known for model {} / {})",
                inputs.model, inputs.calibration_model
            )
            .ok();
        }
    }
    writeln!(
        out,
        "  basis: {code_chars} characters of code in {files} file(s), {rules} rule(s) checked by the \
         model ({multi} with alternatives), audit model {}, calibration model {}, group review model {}, \
         {mode} mode, {backend} backend; at API prices with prompt caching, from a characters-per-token heuristic",
        inputs.model, inputs.calibration_model, inputs.group_review_model
    )
    .ok();
    if let Some(line) = inputs.efforts_line() {
        writeln!(out, "{line}").ok();
    }
    if group_review_price.is_none() {
        writeln!(
            out,
            "  the group review model {} has no known list price, so the group review is NOT in \
             this figure",
            inputs.group_review_model
        )
        .ok();
    }
    if !inputs.rule_fit_model.trim().is_empty() && rule_fit_price.is_none() {
        writeln!(
            out,
            "  the rule fit judge model {} has no known list price, so the rule fit judge is NOT \
             in this figure",
            inputs.rule_fit_model
        )
        .ok();
    }
    if !inputs.duplicate_check_model.trim().is_empty() && duplicate_check_price.is_none() {
        writeln!(
            out,
            "  the duplicate check model {} has no known list price, so the duplicate check is \
             NOT in this figure",
            inputs.duplicate_check_model
        )
        .ok();
    }
    if inputs.repos.len() > 1 {
        writeln!(out, "  per repo:").ok();
        for repo in inputs.repos {
            match (&repo.read_error, estimate.as_ref()) {
                (Some(why), _) => {
                    writeln!(
                        out,
                        "    {}: could not be read ({why}); it is NOT in this estimate",
                        repo.repo
                    )
                    .ok();
                }
                (None, Some((_, _, _, rows, _))) => {
                    if let Some(row) = rows.iter().find(|r| r.repo == repo.repo) {
                        writeln!(
                            out,
                            "    {}: {} characters of code in {} file(s), {} rule(s), about ${:.2} ({} model calls)",
                            repo.repo,
                            repo.code_chars,
                            repo.files.len(),
                            repo.semantic.len(),
                            row.dollars,
                            row.passes
                        )
                        .ok();
                    }
                }
                (None, None) => {
                    writeln!(
                        out,
                        "    {}: {} characters of code in {} file(s), {} rule(s)",
                        repo.repo,
                        repo.code_chars,
                        repo.files.len(),
                        repo.semantic.len()
                    )
                    .ok();
                }
            }
        }
    }
    if inputs.terse_output {
        writeln!(
            out,
            "  includes the detail regeneration step (an upper bound); rule routing by declared scope is not modeled, so a scan that skips rules costs less"
        )
        .ok();
    }
    match (&inputs.exact, inputs.backend) {
        (Some(exact), _) => {
            writeln!(
                out,
                "  exact: one scan pass is {} input tokens (counted by the API, not billed); the scan makes \
                 about {} such passes",
                exact.input_tokens, exact.passes
            )
            .ok();
        }
        (None, ProjectBackend::Api) => {
            writeln!(
                out,
                "  exact: the API token count of one scan pass was unavailable; the heuristic above stands alone"
            )
            .ok();
        }
        (None, ProjectBackend::Cli) => {
            writeln!(
                out,
                "  exact: not available on the cli backend (token counts come from the API)"
            )
            .ok();
        }
    }
    if inputs.consensus {
        writeln!(
            out,
            "  consensus: on. The AI audit runs {} times and keeps what {} runs agree on; the \
             figures above include every run.",
            crate::consensus::CONSENSUS_PASSES,
            crate::consensus::CONSENSUS_QUORUM
        )
        .ok();
    }
    if inputs.incremental {
        writeln!(
            out,
            "  note: a previous scan's cache exists; unchanged files reuse its findings, so this run can cost less"
        )
        .ok();
    }
    match inputs.cap_usd {
        Some(cap) => {
            writeln!(
                out,
                "  spend limit: ${cap:.2}. The run stops between passes once actual spend reaches it \
                 and says what was not run; passes already started finish, so it can end about one \
                 pass over the limit."
            )
            .ok();
            if let Some((_, dollars, _, _, ceiling)) = estimate {
                if dollars > cap {
                    writeln!(
                        out,
                        "  WARNING: the estimate is above the spend limit, so this run is expected to stop \
                         before it finishes and its export will be marked incomplete."
                    )
                    .ok();
                } else if ceiling > cap {
                    writeln!(
                        out,
                        "  note: the worst case (${ceiling:.2}) is above the spend limit. The run is \
                         expected to stay under it; if the detail step needs its repeat rounds, the \
                         run stops at the limit and says what was not run."
                    )
                    .ok();
                }
            }
            if inputs.batch {
                writeln!(
                    out,
                    "  batch mode: a submitted batch cannot be cancelled cheaply, so the limit is checked \
                     BEFORE submitting, against the estimate and the exact input size."
                )
                .ok();
            }
        }
        None => {
            writeln!(out, "  spend limit: none (set one with --max-cost-usd)").ok();
        }
    }
    Preflight {
        text: out,
        estimate_kind: if estimate.is_some() {
            EstimateKind::Known
        } else {
            EstimateKind::NotKnown
        },
        estimate_usd: estimate.map(|(_, d, _, _, _)| d),
    }
}

/// What the agent finder's run spends after its pieces, as its pre-flight prices it (#891): the
/// group review, the rule fit judge and the duplicate check (one
/// figure each for the run: they read the whole report once) and the fix stage of each repository,
/// over the problems the run estimate assumes the finder reports, and the clone judge when a clone
/// rule is selected (it runs before the finder). Each is priced by the same arithmetic as the
/// engine finder's figure, at each stage's effort and at API prices.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AgentLaterStages {
    /// The problems the figures assume: the sites the run estimate expects for the files read.
    pub problems: usize,
    /// The group review, then the fix stage of each readable repository.
    pub stages: Vec<crate::cost_checkpoint::LaterStageFigure>,
    /// The rule fit judge's model and figure (`None` figure: the model has no list price).
    pub rule_fit: (String, Option<f64>),
    /// The duplicate check's model and figure (`None` figure: the model has no list price).
    pub duplicate_check: (String, Option<f64>),
    /// The clone judge's model and figure, when a clone rule is selected (`None` figure: the model
    /// has no list price).
    pub clone_judge: Option<(String, Option<f64>)>,
}

impl AgentLaterStages {
    /// The report-wide checks as the checkpoint plan keeps them (a check with no model chosen is
    /// left out: it does not run).
    pub(crate) fn report_checks(&self) -> Vec<crate::cost_checkpoint::ReportCheckFigure> {
        use crate::cost_checkpoint::{ReportCheck, ReportCheckFigure};
        [
            (ReportCheck::RuleFit, Some(&self.rule_fit)),
            (ReportCheck::DuplicateCheck, Some(&self.duplicate_check)),
            (ReportCheck::CloneJudge, self.clone_judge.as_ref()),
        ]
        .into_iter()
        .filter_map(|(check, figure)| {
            let (model, usd) = figure?;
            (!model.trim().is_empty()).then(|| ReportCheckFigure {
                check,
                model: model.clone(),
                usd: *usd,
            })
        })
        .collect()
    }

    /// What the priced stages after the finder add up to.
    pub fn after_finder_usd(&self) -> f64 {
        self.stages.iter().filter_map(|s| s.usd).sum::<f64>()
            + self.rule_fit.1.unwrap_or(0.0)
            + self.duplicate_check.1.unwrap_or(0.0)
    }

    /// Everything priced beside the finder's pieces: the stages after it and the clone judge.
    pub fn priced_usd(&self) -> f64 {
        self.after_finder_usd()
            + self
                .clone_judge
                .as_ref()
                .and_then(|(_, usd)| *usd)
                .unwrap_or(0.0)
    }

    /// Every stage and check after the finder's pieces, `None` for one with no list price.
    fn parts(&self) -> impl Iterator<Item = Option<f64>> + '_ {
        self.stages
            .iter()
            .map(|s| s.usd)
            .chain([self.rule_fit.1, self.duplicate_check.1])
            .chain(self.clone_judge.as_ref().map(|(_, usd)| *usd))
    }

    /// One sentence per stage the figure could not price, naming the model with no list price.
    pub fn not_priced(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut fix_models: Vec<&str> = Vec::new();
        for s in self.stages.iter().filter(|s| s.usd.is_none()) {
            match s.kind {
                crate::run_store::PartKind::Fix => {
                    if !fix_models.contains(&s.model.as_str()) {
                        fix_models.push(&s.model);
                    }
                }
                _ => out.push(format!(
                    "the group review model {} has no known list price, so the group review is \
                     NOT in this figure",
                    s.model
                )),
            }
        }
        if self.rule_fit.1.is_none() && !self.rule_fit.0.trim().is_empty() {
            out.push(format!(
                "the rule fit judge model {} has no known list price, so the rule fit judge is \
                 NOT in this figure",
                self.rule_fit.0
            ));
        }
        if self.duplicate_check.1.is_none() && !self.duplicate_check.0.trim().is_empty() {
            out.push(format!(
                "the duplicate check model {} has no known list price, so the duplicate check \
                 is NOT in this figure",
                self.duplicate_check.0
            ));
        }
        for m in fix_models {
            out.push(format!(
                "the fix model {m} has no known list price, so the fix stage is NOT in this figure"
            ));
        }
        if let Some((m, None)) = &self.clone_judge {
            out.push(format!(
                "the clone judge model {m} has no known list price, so the clone judge is NOT in \
                 this figure"
            ));
        }
        out
    }

    /// The group review's figure.
    fn group_review_usd(&self) -> Option<f64> {
        self.stages
            .iter()
            .find(|s| s.kind == crate::run_store::PartKind::GroupReview)
            .and_then(|s| s.usd)
    }

    /// The rule fit judge's figure.
    fn rule_fit_usd(&self) -> Option<f64> {
        self.rule_fit.1
    }

    /// The duplicate check's figure.
    fn duplicate_check_usd(&self) -> Option<f64> {
        self.duplicate_check.1
    }

    /// The fix stage's figure over every repository, when each was priced; `None` too when the
    /// fix stage does not run (no row).
    fn fix_usd(&self) -> Option<f64> {
        let rows: Vec<Option<f64>> = self
            .stages
            .iter()
            .filter(|s| s.kind == crate::run_store::PartKind::Fix)
            .map(|s| s.usd)
            .collect();
        if rows.is_empty() {
            return None;
        }
        rows.into_iter().sum()
    }

    /// Whether the fix stage runs at all.
    fn fix_runs(&self) -> bool {
        self.stages
            .iter()
            .any(|s| s.kind == crate::run_store::PartKind::Fix)
    }
}

/// [`AgentLaterStages`] for the run `inputs` describes, from the figures the screen shows
/// (`camerata_ui_core::scan::agent_later_stages`): at API prices on either backend (GitHub #336).
pub(crate) fn agent_later_stages(inputs: &PreflightInputs<'_>) -> AgentLaterStages {
    use crate::run_store::PartKind;
    use camerata_ui_core::scan::{agent_later_stages, estimated_sites};
    let mode = if inputs.batch { "batch" } else { "parallel" };
    fn priced(id: &str) -> Option<PricedModel<'_>> {
        price_of(id).map(|(price_in, price_out)| PricedModel {
            id,
            price_in,
            price_out,
        })
    }
    // The scan's own figure is the finder's: no stage below reads these two.
    let not_read = PricedModel {
        id: "",
        price_in: 0.0,
        price_out: 0.0,
    };
    let fix_model = inputs.fix_model.as_deref();
    let models = RunModels {
        scan: not_read,
        calibration: not_read,
        group_review: priced(&inputs.group_review_model),
        rule_fit: priced(&inputs.rule_fit_model),
        duplicate_check: priced(&inputs.duplicate_check_model),
        fix: fix_model.and_then(priced),
        clone_judge: inputs.clone_judge_model.as_deref().and_then(priced),
    };
    let flags = RunFlags {
        deep: false,
        backend: inputs.backend,
        // The agent finder writes each finding's detail itself: there is no detail step.
        terse_output: false,
        efforts: inputs.run_efforts(),
    };
    // A stage has a figure exactly when its model has a list price, for every repository or none.
    let start = |m: &Option<PricedModel<'_>>| m.as_ref().map(|_| 0.0f64);
    let mut group_review = start(&models.group_review);
    let mut rule_fit = start(&models.rule_fit);
    let mut duplicate_check = start(&models.duplicate_check);
    let mut judge = start(&models.clone_judge);
    let add = |sum: &mut Option<f64>, repo: Option<f64>| {
        *sum = sum.zip(repo).map(|(a, b)| a + b);
    };
    let mut problems = 0usize;
    let mut fix_rows: Vec<crate::cost_checkpoint::LaterStageFigure> = Vec::new();
    for r in run_repo_inputs(inputs.repos) {
        let d = agent_later_stages(&r, mode, &models, flags);
        if r.selected > 0 {
            problems += estimated_sites(&r, mode, inputs.backend);
        }
        add(&mut group_review, d.group_review);
        add(&mut rule_fit, d.rule_fit);
        add(&mut duplicate_check, d.duplicate_check);
        add(&mut judge, d.clone_judge);
        if let Some(id) = fix_model {
            fix_rows.push(crate::cost_checkpoint::LaterStageFigure {
                kind: PartKind::Fix,
                repo: r.repo.clone(),
                model: id.to_string(),
                usd: d.fix,
            });
        }
    }
    let mut stages = vec![crate::cost_checkpoint::LaterStageFigure {
        kind: PartKind::GroupReview,
        repo: String::new(),
        model: inputs.group_review_model.clone(),
        usd: group_review,
    }];
    stages.extend(fix_rows);
    AgentLaterStages {
        problems,
        stages,
        rule_fit: (inputs.rule_fit_model.clone(), rule_fit),
        duplicate_check: (inputs.duplicate_check_model.clone(), duplicate_check),
        clone_judge: inputs.clone_judge_model.clone().map(|id| (id, judge)),
    }
}

impl PreflightInputs<'_> {
    /// The finder stage of one repository, as this run does it.
    fn finder_estimate(
        &self,
        repo: &RepoScanFacts,
        force_pieces: Option<usize>,
        finder_model: &str,
    ) -> camerata_ui_core::scan::AgentFinderEstimate {
        crate::preflight::agent_finder_estimate_of(
            repo,
            force_pieces,
            Some(finder_model),
            self.compares.for_code(self.repos),
        )
    }
}

/// The pre-flight text when the finder is the agent finder (`--finder agent`). The finder stage is
/// priced by the formula of the agent finder's design (section 7), not by scan passes; the stages
/// after it, the group review, the rule fit judge, the duplicate check and the fix stage, are
/// priced from the same plan by the engine finder's arithmetic ([`agent_later_stages`], #891), and
/// the clone judge when a clone rule is selected. The figure is all of them. `build` is unchanged
/// for the engine finder.
/// `force_pieces` is the internal `--finder-force-pieces` value. `inspect_cmd.rs` prints this text
/// whenever the run's finder is the agent finder (the default), and `build` otherwise.
///
/// `finder_model` is the model the run's finder uses (`agent_finder::finder_model_for`); the
/// finder stage is priced for it (`preflight::agent_finder_pricing`).
pub fn build_agent_finder(
    inputs: &PreflightInputs<'_>,
    force_pieces: Option<usize>,
    finder_model: &str,
) -> Preflight {
    use camerata_ui_core::scan::{
        agent_finder_table_lines, sum_agent_finder, AGENT_FINDER_HIGH_FACTOR,
        AGENT_FINDER_LOW_FACTOR,
    };
    use std::fmt::Write as _;
    let mut out = String::new();
    writeln!(
        out,
        "== PRE-FLIGHT ESTIMATE (printed before any model call; an estimate, not a quote) =="
    )
    .ok();
    let per_repo: Vec<(
        &RepoScanFacts,
        Option<camerata_ui_core::scan::AgentFinderEstimate>,
    )> = inputs
        .repos
        .iter()
        .map(|r| {
            let e = r
                .read_error
                .is_none()
                .then(|| inputs.finder_estimate(r, force_pieces, finder_model));
            (r, e)
        })
        .collect();
    let parts: Vec<_> = per_repo.iter().filter_map(|(_, e)| e.clone()).collect();
    let total = sum_agent_finder(&parts);
    let later = agent_later_stages(inputs);
    let beside = later.priced_usd();
    // The one sum the screen reads too: a part that cannot be known is never counted as nothing.
    let figure = run_figure(
        per_repo
            .iter()
            .map(|(_, e)| e.as_ref().map(|e| e.expected_usd))
            .chain(later.parts()),
    );
    let expected = figure.usd;
    let high = total.high_usd + beside;
    let money = |v: Option<f64>| v.map_or("not priced".to_string(), |v| format!("about ${v:.2}"));
    writeln!(
        out,
        "  finder: agent. Estimated cost: {}. The finder stage is about ${:.2}, \
         most likely between ${:.2} and ${:.2}; the group review {}, the rule fit judge {}, the \
         duplicate check {}, the fix stage {}{}",
        figure.words(),
        total.expected_usd,
        total.low_usd,
        total.high_usd,
        money(later.group_review_usd()),
        money(later.rule_fit_usd()),
        money(later.duplicate_check_usd()),
        if later.fix_runs() {
            money(later.fix_usd())
        } else {
            "does not run".to_string()
        },
        match &later.clone_judge {
            Some((_, usd)) => format!(" and the clone judge {}", money(*usd)),
            None => String::new(),
        }
    )
    .ok();
    writeln!(
        out,
        "  the group review, the rule fit judge, the duplicate check and the fix stage are priced \
         over about {} problem(s), the sites the run estimate expects for the files read",
        later.problems
    )
    .ok();
    let pricing = crate::preflight::agent_finder_pricing(Some(finder_model));
    // A model with no known prices has no fit of its own either: one sentence says both, in the
    // app's words (#614).
    let priced = if pricing.model.is_none() {
        camerata_ui_core::scan::inspection_run::agent_unpriced_line(finder_model)
            .trim_end_matches('.')
            .to_string()
    } else {
        format!("It is priced for {finder_model} at its API prices, from the tokens recorded inspections used")
    };
    writeln!(
        out,
        "  the finder stage's range is {AGENT_FINDER_LOW_FACTOR} to {AGENT_FINDER_HIGH_FACTOR} times its figure. {priced}"
    )
    .ok();
    if pricing.less_certain() && pricing.model.is_some() {
        let line = camerata_ui_core::scan::inspection_run::AGENT_ESTIMATE_LESS_CERTAIN
            .trim_end_matches('.');
        writeln!(out, "  l{}", line.strip_prefix('L').unwrap_or(line)).ok();
    }
    if let Some(line) = inputs.efforts_line() {
        writeln!(out, "{line}").ok();
    }
    for line in later.not_priced() {
        writeln!(out, "  {line}").ok();
    }
    writeln!(out, "  pieces:").ok();
    for line in agent_finder_table_lines(&total) {
        writeln!(out, "    {line}").ok();
    }
    writeln!(
        out,
        "  {} piece(s) and {} joints call(s) in all",
        total.pieces, total.joints_calls
    )
    .ok();
    if total.comparison_calls > 0 {
        writeln!(
            out,
            "  comparing the app with its server is in the finder stage: longer answers of the \
             pieces, and {} more call(s) for about ${:.2}. No recorded inspection has it, so this \
             part is calculated and set on the high side",
            total.comparison_calls, total.comparison_calls_usd
        )
        .ok();
    }
    if total.database_calls > 0 {
        writeln!(
            out,
            "  comparing the app with its database is in the finder stage: {} more call(s) for \
             about ${:.2}, for the differences that the code shows now. No recorded inspection has \
             it, so this part is calculated and set on the high side",
            total.database_calls, total.database_calls_usd
        )
        .ok();
    }
    if total.trace_calls > 0 {
        writeln!(
            out,
            "  tracing open questions is in the finder stage: {} more call(s) for about ${:.2}, half of \
             them for a second reader. How many questions stay open is not known before the run, so this part is calculated from \
             the number of files",
            total.trace_calls, total.trace_calls_usd
        )
        .ok();
    }
    writeln!(
        out,
        "  the finder stage is not batched: each piece is a live conversation, so --batch does not apply to it"
    )
    .ok();
    if inputs.repos.len() > 1 {
        writeln!(out, "  per repo:").ok();
        for (repo, est) in &per_repo {
            match est {
                Some(e) => {
                    let fix = later
                        .stages
                        .iter()
                        .find(|s| s.kind == crate::run_store::PartKind::Fix && s.repo == repo.repo)
                        .map(|s| format!(", fix stage {}", money(s.usd)))
                        .unwrap_or_default();
                    writeln!(
                        out,
                        "    {}: {} piece(s), finder stage about ${:.2}{fix}",
                        repo.repo, e.pieces, e.expected_usd
                    )
                    .ok();
                }
                None => {
                    writeln!(
                        out,
                        "    {}: could not be read ({}); it is NOT in this estimate",
                        repo.repo,
                        repo.read_error.as_deref().unwrap_or("unknown")
                    )
                    .ok();
                }
            }
        }
    }
    match inputs.cap_usd {
        Some(cap) => {
            writeln!(out, "  spend limit: ${cap:.2}").ok();
            if expected > cap {
                writeln!(
                    out,
                    "  WARNING: the estimate is above the spend limit, so this run is expected to stop before it finishes and its export will be marked incomplete."
                )
                .ok();
            } else if high > cap {
                writeln!(
                    out,
                    "  note: the high end (${high:.2}, the finder stage at its high end) is above the spend limit"
                )
                .ok();
            }
        }
        None => {
            writeln!(out, "  spend limit: none (set one with --max-cost-usd)").ok();
        }
    }
    Preflight {
        text: out,
        estimate_kind: figure.kind,
        estimate_usd: (!parts.is_empty()).then_some(expected),
    }
}

/// The cost checkpoint's plan for an agent finder run: the cost of one piece, from the finder's
/// own estimate, the joints calls that follow the pieces, and the stages after the finder (the
/// group review and the fix stage, [`agent_later_stages`], #891) with the problems they assume, so
/// the checkpoint and a resume price the whole run. `None` when no piece is planned. Only the one
/// producer, [`crate::preflight::checkpoint_plan_for_run`], calls it (#635): `camerata inspect`,
/// `--plan-only` and the app's fresh run all get their plan there, so the plan's spend-limit check
/// runs on the real run's own figures. Crate-private so nothing new builds the plan inline.
pub(crate) fn agent_finder_checkpoint_plan(
    inputs: &PreflightInputs<'_>,
    force_pieces: Option<usize>,
    finder_model: &str,
) -> Option<crate::cost_checkpoint::CheckpointPlan> {
    let parts: Vec<_> = inputs
        .repos
        .iter()
        .map(|r| inputs.finder_estimate(r, force_pieces, finder_model))
        .collect();
    let total = camerata_ui_core::scan::sum_agent_finder(&parts);
    if total.pieces == 0 {
        return None;
    }
    // The calls that compare the app with its server and its database follow the pieces too, and so
    // do those that trace the open questions.
    let joints = total.joints_calls as f64
        * camerata_ui_core::scan::AGENT_FINDER_USD_PER_JOINTS_CALL
        + total.comparison_calls_usd
        + total.database_calls_usd
        + total.trace_calls_usd;
    let later = agent_later_stages(inputs);
    Some(crate::cost_checkpoint::CheckpointPlan {
        pieces: total.pieces,
        per_piece_usd: ((total.expected_usd - joints) / total.pieces as f64).max(0.0),
        joints_usd: joints,
        later_stages_usd: later.after_finder_usd(),
        assumed_problems: (later.problems > 0).then_some(later.problems),
        report_checks: later.report_checks(),
        later_stages: later.stages,
    })
}

/// Whether the ceiling is worth a line of its own: more than a cent above the expected figure.
fn ceiling_is_above(expected: f64, ceiling: f64) -> bool {
    ceiling - expected > 0.005
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(chars: usize, rules: usize) -> RepoScanFacts {
        RepoScanFacts {
            repo: "acme/api".into(),
            // About as many files as real code of this size has (the saved runs average 740
            // characters a file); the estimate's sites follow the file count.
            files: (0..(chars / 740).max(1))
                .map(|i| (format!("f{i}.rs"), "x".repeat(chars / (chars / 740).max(1))))
                .collect(),
            code_chars: chars,
            semantic: (0..rules)
                .map(|i| (format!("R-{i}"), "do it".to_string()))
                .collect(),
            multi_option_rules: 2,
            read_error: None,
            over_limit: Vec::new(),
            generated_files: 0,
            generated_lines: 0,
            generated_paths: Vec::new(),
            not_inspected_paths: Vec::new(),
            unrecognized_paths: Vec::new(),
            general_rules_only: Vec::new(),
            left_out: Default::default(),
            left_out_may_answer: false,
            matched_patterns: Vec::new(),
        }
    }

    fn named(name: &str, chars: usize, rules: usize) -> RepoScanFacts {
        RepoScanFacts {
            repo: name.into(),
            ..repo(chars, rules)
        }
    }

    fn inputs<'a>(repos: &'a [RepoScanFacts], cap: Option<f64>) -> PreflightInputs<'a> {
        PreflightInputs {
            backend: ProjectBackend::Api,
            batch: false,
            model: "claude-sonnet-5".into(),
            calibration_model: "claude-sonnet-5".into(),
            group_review_model: "claude-sonnet-5".into(),
            rule_fit_model: "claude-sonnet-5".into(),
            duplicate_check_model: "claude-sonnet-5".into(),
            fix_model: None,
            clone_judge_model: None,
            repos,
            incremental: false,
            cap_usd: cap,
            exact: None,
            terse_output: false,
            consensus: false,
            efforts: camerata_api_types::limits::StageEfforts::default(),
            compares: Default::default(),
        }
    }

    /// The operator reads the expected cost; the ceiling (every regeneration round on every
    /// finding) is shown beside it as "at most". The spend-limit WARNING is about the expected
    /// cost; a limit between the two gets a note about the worst case instead, and the number the
    /// batch gate is given is the expected one.
    /// The screen decides whether the clone judge is in its figure from its own copy of the rule
    /// ids the judge runs for.
    #[test]
    fn the_screens_clone_rules_are_the_checkers() {
        assert_eq!(
            camerata_ui_core::scan::inspection_run::CLONE_RULE_IDS.as_slice(),
            camerata_checks::clone_rules::RULE_IDS
        );
    }

    #[test]
    fn the_preflight_shows_the_expected_cost_with_the_ceiling_beside_it() {
        let repos = [repo(400_000, 30)];
        let mut on = inputs(&repos, None);
        on.terse_output = true;
        let p = build(&on);
        assert!(p.text.contains("at most $"), "{}", p.text);
        let expected = p.estimate_usd.unwrap();

        let mut between = inputs(&repos, Some(expected + 1.0));
        between.terse_output = true;
        let p = build(&between);
        assert!(
            !p.text
                .contains("WARNING: the estimate is above the spend limit"),
            "{}",
            p.text
        );
        assert!(p.text.contains("worst case"), "{}", p.text);
        assert_eq!(
            p.estimate_usd.unwrap(),
            expected,
            "the gate's figure is the expected cost"
        );

        // With the stage off the ceiling is still above the figure: it is quoted on the highest
        // site rate seen as well as on the repeat rounds, so the "at most" line stays.
        let p = build(&inputs(&repos, None));
        assert!(p.text.contains("at most $"), "{}", p.text);
    }

    #[test]
    fn consensus_triples_the_estimate_and_says_so() {
        let repos = [repo(400_000, 30)];
        let single = build(&inputs(&repos, None));
        let mut on = inputs(&repos, None);
        on.consensus = true;
        let triple = build(&on);
        let (one, three) = (single.estimate_usd.unwrap(), triple.estimate_usd.unwrap());
        assert!((three - 3.0 * one).abs() < 1e-9, "{one} x3 != {three}");
        assert!(triple.text.contains("consensus: on"), "{}", triple.text);
        assert!(!single.text.contains("consensus"), "{}", single.text);
    }

    #[test]
    fn it_states_an_estimate_with_its_basis_and_no_em_dash() {
        let repos = [repo(400_000, 30)];
        let p = build(&inputs(&repos, None));
        assert!(p.estimate_usd.is_some_and(|d| d > 0.0), "{}", p.text);
        assert!(p.text.contains("PRE-FLIGHT ESTIMATE"));
        assert!(p.text.contains("an estimate, not a quote"));
        assert!(p.text.contains("400000 characters of code"), "{}", p.text);
        assert!(p.text.contains("30 rule(s)") && p.text.contains("2 with alternatives"));
        assert!(p.text.contains("spend limit: none"));
        assert!(
            !p.text.contains('\u{2014}'),
            "no em-dashes in user-facing text"
        );
    }

    #[test]
    fn the_exact_count_is_shown_when_the_api_gave_one_and_its_absence_is_stated() {
        let repos = [repo(1_000, 3)];
        let mut with = inputs(&repos, None);
        with.exact = Some(ExactSample {
            input_tokens: 41_203,
            passes: 7,
        });
        let text = build(&with).text;
        assert!(
            text.contains("41203 input tokens") && text.contains("about 7 such passes"),
            "{text}"
        );

        let without = build(&inputs(&repos, None)).text;
        assert!(without.contains("was unavailable"), "{without}");

        let mut cli = inputs(&repos, None);
        cli.backend = ProjectBackend::Cli;
        assert!(build(&cli)
            .text
            .contains("not available on the cli backend"));
    }

    #[test]
    fn a_cap_below_the_estimate_warns_and_the_bound_is_stated() {
        let repos = [repo(400_000, 30)];
        let p = build(&inputs(&repos, Some(0.01)));
        assert!(p.text.contains("spend limit: $0.01"), "{}", p.text);
        assert!(p.text.contains("about one pass over the limit"));
        assert!(p.text.contains("WARNING"), "{}", p.text);
        let roomy = build(&inputs(&repos, Some(10_000.0))).text;
        assert!(!roomy.contains("WARNING"), "{roomy}");
    }

    #[test]
    fn an_unpriced_model_says_so_instead_of_printing_zero() {
        let repos = [repo(1_000, 3)];
        let mut unpriced = inputs(&repos, None);
        unpriced.model = "some-unlisted-model".into();
        let p = build(&unpriced);
        assert!(p.estimate_usd.is_none());
        assert!(p.text.contains("unavailable (no list price"), "{}", p.text);
    }

    /// Rank 4: with `terse_output` on the estimate (and so the hint the batch spend-limit gate
    /// is given) includes the detail-regeneration step; with it off it does not.
    #[test]
    fn the_estimate_includes_detail_regeneration_only_with_terse_output_on() {
        let repos = [repo(400_000, 30)];
        let off = build(&inputs(&repos, None));
        let mut on_inputs = inputs(&repos, None);
        on_inputs.terse_output = true;
        let on = build(&on_inputs);
        let (off_usd, on_usd) = (off.estimate_usd.unwrap(), on.estimate_usd.unwrap());
        assert!(on_usd > off_usd, "on {on_usd} must exceed off {off_usd}");
        assert!(on.text.contains("detail regeneration"), "{}", on.text);
        assert!(!off.text.contains("detail regeneration"), "{}", off.text);
        assert!(
            !on.text.contains('\u{2014}'),
            "no em-dashes in user-facing text"
        );
    }

    #[test]
    fn batch_mode_explains_the_check_happens_before_submitting() {
        let repos = [repo(1_000, 3)];
        let mut batch = inputs(&repos, Some(5.0));
        batch.batch = true;
        assert!(build(&batch).text.contains("cannot be cancelled cheaply"));
    }

    /// M1: a project of several repos is priced per repo (each is read and chunked on its
    /// own), with one row per repo whose dollars add up to the headline figure.
    #[test]
    fn several_repos_get_one_row_each_and_the_rows_sum_to_the_estimate() {
        let repos = [
            named("acme/api", 360_000, 10),
            named("acme/web", 360_000, 10),
            named("acme/jobs", 20_000, 10),
        ];
        let p = build(&inputs(&repos, None));
        assert!(p.text.contains("per repo:"), "{}", p.text);
        for name in ["acme/api", "acme/web", "acme/jobs"] {
            assert!(p.text.contains(&format!("    {name}: ")), "{}", p.text);
        }
        let row_total: f64 = p
            .text
            .lines()
            .filter(|l| l.starts_with("    acme/"))
            .map(|l| {
                let after = l.split("about $").nth(1).expect("a dollar figure");
                after.split(' ').next().unwrap().parse::<f64>().unwrap()
            })
            .sum();
        let total = p.estimate_usd.unwrap();
        assert!(
            (row_total - total).abs() < 0.02,
            "rows {row_total} vs {total}"
        );
        // And it is more than pricing the same code as one stream.
        let merged = [named("acme/all", 740_000, 10)];
        assert!(total > build(&inputs(&merged, None)).estimate_usd.unwrap());
    }

    #[test]
    fn a_single_repo_prints_no_per_repo_block() {
        let repos = [repo(1_000, 3)];
        assert!(!build(&inputs(&repos, None)).text.contains("per repo:"));
    }

    /// M1: an unreadable repo is named in the estimate, counts nothing, and never reads as free.
    #[test]
    fn an_unreadable_repo_is_named_and_left_out_of_the_total() {
        let mut gone = named("acme/gone", 0, 0);
        gone.read_error = Some("no such folder".into());
        let repos = [named("acme/api", 360_000, 10), gone];
        let p = build(&inputs(&repos, None));
        assert!(
            p.text.contains(
                "acme/gone: could not be read (no such folder); it is NOT in this estimate"
            ),
            "{}",
            p.text
        );
        let alone = [named("acme/api", 360_000, 10)];
        let (with, without) = (
            p.estimate_usd.unwrap(),
            build(&inputs(&alone, None)).estimate_usd.unwrap(),
        );
        assert!((with - without).abs() < 1e-9, "{with} vs {without}");
    }

    /// The group reviewer's default model prices at the registry's Fable 5.2 rates, $8 in and $40
    /// out per million tokens, and the group review part of the figure is 0.8 of what the same run
    /// costs on Fable 5.1 ($10 / $50).
    #[test]
    fn the_group_review_is_priced_at_fable_5_2_rates() {
        assert_eq!(price_of("claude-fable-5-2"), Some((8.0, 40.0)));
        assert_eq!(price_of("claude-fable-5-1"), Some((10.0, 50.0)));
        let repos = [repo(26_544, 152)];
        let estimate_with = |group_review: &str| {
            let mut i = inputs(&repos, None);
            i.model = "claude-sonnet-5-5".into();
            i.calibration_model = "claude-sonnet-5-5".into();
            i.group_review_model = group_review.into();
            build(&i).estimate_usd.unwrap()
        };
        let left_out = estimate_with("some-model-without-a-price");
        let on_5_1 = estimate_with("claude-fable-5-1") - left_out;
        let on_5_2 = estimate_with("claude-fable-5-2") - left_out;
        assert!(on_5_2 > 0.0, "the group review is in the figure");
        assert!(
            (on_5_2 - 0.8 * on_5_1).abs() < 1e-9,
            "{on_5_2} vs 0.8 x {on_5_1}"
        );
    }

    /// A13: the figure counts both reviewers, each on its own model. The group reviewer is priced
    /// at its model (Fable 5.2 is dearer than Sonnet), shows in the basis, and is left out, with
    /// a line saying so, when its model has no list price.
    #[test]
    fn the_group_review_stage_is_priced_at_its_own_model_and_named_in_the_basis() {
        let repos = [repo(26_544, 152)];
        let mut cheap = inputs(&repos, None);
        cheap.model = "claude-sonnet-5-5".into();
        cheap.calibration_model = "claude-sonnet-5-5".into();
        cheap.group_review_model = "claude-sonnet-5-5".into();
        let cheap_p = build(&cheap);
        let mut dear = inputs(&repos, None);
        dear.model = "claude-sonnet-5-5".into();
        dear.calibration_model = "claude-sonnet-5-5".into();
        dear.group_review_model = "claude-fable-5-2".into();
        let dear_p = build(&dear);
        assert!(
            dear_p.estimate_usd.unwrap() > cheap_p.estimate_usd.unwrap() + 0.01,
            "stage 2 is priced at its own model: {:?} vs {:?}",
            cheap_p.estimate_usd,
            dear_p.estimate_usd
        );
        assert!(
            dear_p.text.contains("group review model claude-fable-5-2"),
            "{}",
            dear_p.text
        );
        // Both stage models are named.
        assert!(dear_p.text.contains("calibration model claude-sonnet-5-5"));

        // No list price: left out of the figure, and the figure says so.
        let mut unpriced = dear;
        unpriced.group_review_model = "some-model-without-a-price".into();
        let un = build(&unpriced);
        assert!(
            un.text.contains("group review is NOT in this figure"),
            "{}",
            un.text
        );
        assert!(
            (un.estimate_usd.unwrap() - cheap_p.estimate_usd.unwrap()).abs() < 0.01
                || un.estimate_usd.unwrap() < dear_p.estimate_usd.unwrap(),
            "the unpriced stage adds nothing"
        );
    }

    /// The figure counts what the run does: the fix stage (on its own model) and the clone judge
    /// are priced when the run uses them, and left out when it does not.
    #[test]
    fn the_fix_stage_and_the_clone_judge_are_in_the_figure_when_the_run_uses_them() {
        let repos = [repo(26_544, 152)];
        let mut bare = inputs(&repos, None);
        bare.model = "claude-sonnet-5-5".into();
        bare.calibration_model = "claude-sonnet-5-5".into();
        bare.terse_output = true;
        let without = build(&bare).estimate_usd.unwrap();

        let mut full = inputs(&repos, None);
        full.model = "claude-sonnet-5-5".into();
        full.calibration_model = "claude-sonnet-5-5".into();
        full.terse_output = true;
        full.fix_model = Some("claude-haiku-5-5".into());
        full.clone_judge_model = Some("claude-haiku-4-5-20251001".into());
        let with = build(&full).estimate_usd.unwrap();
        assert!(
            with > without + 0.03,
            "fix and judge are priced: {without} -> {with}"
        );
        // A fix model with no list price is left out of the figure, not guessed at.
        full.fix_model = Some("some-model-without-a-price".into());
        full.clone_judge_model = None;
        let unpriced = build(&full).estimate_usd.unwrap();
        assert!((unpriced - without).abs() < 1e-9, "{unpriced} vs {without}");
    }

    /// The Engine finder's figure prices the rule fit judge and the duplicate check at their own
    /// models, and names an unpriced stage instead of counting it as free.
    #[test]
    fn the_engine_estimate_prices_the_rule_fit_judge_and_the_duplicate_check() {
        let repos = [repo(26_544, 20)];
        let base = build(&inputs(&repos, None));
        let mut dear_rule_fit = inputs(&repos, None);
        dear_rule_fit.rule_fit_model = "claude-opus-5-5".into();
        let with_dear_rule_fit = build(&dear_rule_fit);
        assert!(
            with_dear_rule_fit.estimate_usd.unwrap() > base.estimate_usd.unwrap(),
            "the rule fit judge's model prices its share"
        );
        let mut dear_dup = inputs(&repos, None);
        dear_dup.duplicate_check_model = "claude-opus-5-5".into();
        let with_dear_dup = build(&dear_dup);
        assert!(
            with_dear_dup.estimate_usd.unwrap() > base.estimate_usd.unwrap(),
            "the duplicate check's model prices its share"
        );

        let mut unpriced = inputs(&repos, None);
        unpriced.rule_fit_model = "acme-unpriced-rule-fit".into();
        unpriced.duplicate_check_model = "acme-unpriced-dup".into();
        let un = build(&unpriced);
        assert!(
            un.text.contains(
                "the rule fit judge model acme-unpriced-rule-fit has no known list price, so the \
                 rule fit judge is NOT in this figure"
            ),
            "{}",
            un.text
        );
        assert!(
            un.text.contains(
                "the duplicate check model acme-unpriced-dup has no known list price, so the \
                 duplicate check is NOT in this figure"
            ),
            "{}",
            un.text
        );
        assert!(
            un.estimate_usd.unwrap() < base.estimate_usd.unwrap(),
            "an unpriced stage is left out, never counted as free"
        );
    }

    /// A repository of `files` files and `chars` characters, as the pre-flight reads it.
    fn with_files(files: usize, chars: usize, rules: usize) -> RepoScanFacts {
        RepoScanFacts {
            files: (0..files)
                .map(|i| (format!("f{i}.rs"), "x".repeat(chars / files)))
                .collect(),
            ..repo(chars, rules)
        }
    }

    /// The cli figure follows the files the scan reads (the sites stage 1 calibrates follow them),
    /// where two repositories of one code size used to be quoted the same; so does the API figure
    /// (the site count is the scan's, not the transport's).
    #[test]
    fn both_backends_estimates_follow_the_files() {
        let few = [with_files(20, 26_544, 152)];
        let many = [with_files(60, 26_544, 152)];
        let cli = |repos| {
            let mut i = inputs(repos, None);
            i.backend = ProjectBackend::Cli;
            build(&i).estimate_usd.unwrap()
        };
        assert!(cli(&few) < cli(&many), "{} vs {}", cli(&few), cli(&many));
        let api = |repos| build(&inputs(repos, None)).estimate_usd.unwrap();
        assert!(api(&few) < api(&many), "{} vs {}", api(&few), api(&many));
    }

    /// GitHub #336: the pre-flight is at API prices on either backend, for both finders and at any
    /// size, and names no stage as not priced that the other backend prices. The run is the same
    /// real time run on both, so the figures are the same.
    #[test]
    fn the_backend_changes_no_figure_of_the_pre_flight() {
        for (files, chars, rules) in [(1, 800, 1), (20, 26_544, 152), (60, 400_000, 311)] {
            let repos = [
                with_files(files, chars, rules),
                named("acme/web", chars / 3, rules),
            ];
            let on = |backend| PreflightInputs {
                backend,
                terse_output: true,
                fix_model: Some("claude-haiku-5-5".into()),
                clone_judge_model: Some("claude-haiku-5-5".into()),
                ..agent_inputs(&repos, None)
            };
            let (api, cli) = (on(ProjectBackend::Api), on(ProjectBackend::Cli));
            let engine = build(&cli).estimate_usd.expect("priced");
            assert_eq!(Some(engine), build(&api).estimate_usd, "{files} files");
            assert_eq!(
                build_agent_finder(&cli, None, FINDER).text,
                build_agent_finder(&api, None, FINDER).text
            );
            assert_eq!(
                agent_finder_checkpoint_plan(&cli, None, FINDER),
                agent_finder_checkpoint_plan(&api, None, FINDER)
            );
        }
        // A fix model with a list price is priced on the CLI too when the calibration model has none.
        let repos = [repo(1_000, 3)];
        let later = agent_later_stages(&PreflightInputs {
            backend: ProjectBackend::Cli,
            fix_model: Some("claude-haiku-5-5".into()),
            calibration_model: "acme-unpriced-model".into(),
            ..agent_inputs(&repos, None)
        });
        assert!(later.fix_usd().is_some(), "{later:?}");
        assert_eq!(later.not_priced(), Vec::<String>::new());
    }

    /// A repo of `n` files of `lines` lines each, so the planner cuts it by size.
    fn code_repo(name: &str, n: usize, lines: usize) -> RepoScanFacts {
        let files: Vec<(String, String)> = (0..n)
            .map(|i| {
                (
                    format!("src/m{i:03}/f.rs"),
                    (0..lines).map(|l| format!("let v{l} = {l};\n")).collect(),
                )
            })
            .collect();
        RepoScanFacts {
            repo: name.into(),
            code_chars: files.iter().map(|(_, t)| t.len()).sum(),
            files,
            semantic: Vec::new(),
            multi_option_rules: 0,
            read_error: None,
            over_limit: Vec::new(),
            generated_files: 0,
            generated_lines: 0,
            generated_paths: Vec::new(),
            not_inspected_paths: Vec::new(),
            unrecognized_paths: Vec::new(),
            general_rules_only: Vec::new(),
            left_out: Default::default(),
            left_out_may_answer: false,
            matched_patterns: Vec::new(),
        }
    }

    #[test]
    fn the_agent_text_prices_two_pieces_by_the_formula_and_shows_the_table() {
        // About 400,000 bytes: two pieces at the 240,000 byte target.
        let repos = [code_repo("acme/api", 8, 3_000)];
        let p = build_agent_finder(&inputs(&repos, None), None, FINDER);
        let pieces = crate::preflight::agent_finder_pieces(&repos[0], None);
        eprintln!("{}", p.text);
        assert_eq!(pieces.len(), 2, "{}", p.text);
        let lines: usize = pieces.iter().map(|(_, n)| n).sum();
        let pricing = crate::preflight::agent_finder_pricing(Some(FINDER));
        let want = lines as f64 / 1000.0 * pricing.usd_per_1000_lines()
            + 2.0 * pricing.usd_per_piece()
            + camerata_ui_core::scan::AGENT_FINDER_USD_PER_JOINTS_CALL;
        assert!(
            (p.estimate_usd.unwrap() - want).abs() < 1e-9,
            "{} vs {want}",
            p.text
        );
        assert!(p.text.contains("finder: agent"), "{}", p.text);
        // The headline figure says in plain words what it covers.
        let headline = p
            .text
            .lines()
            .find(|l| l.contains("finder: agent"))
            .expect("a headline");
        assert!(
            headline.contains("Estimated cost: about $")
                && headline.contains("The finder stage is about $")
                && headline.contains("group review"),
            "{headline}"
        );
        assert!(!p.text.contains("finder stage only"), "{}", p.text);
        assert!(p.text.contains("0.6 to 1.8 times"), "{}", p.text);
        assert!(
            p.text.contains("unit")
                && p.text.contains("pieces")
                && p.text.contains("files")
                && p.text.contains("lines"),
            "{}",
            p.text
        );
        assert!(p.text.contains("acme/api"), "{}", p.text);
        assert!(p.text.contains("not batched"), "{}", p.text);
        assert!(
            !p.text.contains('\u{2014}') && !p.text.contains('\u{2013}'),
            "{}",
            p.text
        );
    }

    /// A repo whose files carry blank lines and whitespace-only lines, as real code does.
    fn spaced_repo(name: &str) -> RepoScanFacts {
        // Per file: 3 counted lines, 2 blank and 1 whitespace-only line, so 6 lines in all.
        let text = "let a = 1;\n\n  \nlet b = 2;\n\nlet c = 3;\n";
        let files: Vec<(String, String)> = (0..4)
            .map(|i| (format!("src/m{i:03}/f.rs"), text.to_string()))
            .collect();
        RepoScanFacts {
            code_chars: files.iter().map(|(_, t)| t.len()).sum(),
            files,
            ..code_repo(name, 0, 0)
        }
    }

    /// The estimate and the per-piece spend ceiling size a piece on the same counted lines (a
    /// non-blank line, `onboard::count::counted_lines`), blank lines left out of both.
    #[test]
    fn the_estimate_and_the_ceiling_size_every_piece_on_counted_lines() {
        let repo = spaced_repo("acme/api");
        let table = crate::preflight::agent_finder_pieces(&repo, None);
        let estimate_lines: usize = table.iter().map(|(_, n)| n).sum();
        assert_eq!(
            estimate_lines,
            4 * 3,
            "the estimate's lines are counted lines"
        );
        let selected = [crate::scan_routing::AuditRule::new("ARCH-ONE-1", "do it")];
        let mut corpus = camerata_rules::RuleSet::default();
        corpus.push(camerata_rules::bare_rule("ARCH-ONE-1", "universal"));
        let figures = crate::ai_audit::agent_finder::run::piece_figures(
            &repo.repo,
            &repo.files,
            &repo.left_out,
            &selected,
            &corpus,
            None,
            false,
            false,
            false,
            false,
            "claude-opus-5-5",
        );
        assert_eq!(figures.len(), table.len());
        for (fig, (piece, n)) in figures.iter().zip(&table) {
            assert_eq!(fig.unit, piece.unit);
            assert_eq!(
                fig.lines, *n,
                "the ceiling's lines for a piece are never more than the estimate's"
            );
        }
    }

    /// The comparison of an app with its server (#1776): one more line, and a higher figure.
    /// Without it the text is as before.
    #[test]
    fn the_comparison_of_app_and_server_is_priced_and_said_only_when_it_is_on() {
        let mut repos = [code_repo("acme/web", 40, 60), code_repo("acme/api", 40, 60)];
        let price = |repos: &[RepoScanFacts], on: bool| {
            let with = PreflightInputs {
                compares: crate::preflight::Compares {
                    app_and_server: on,
                    ..Default::default()
                },
                ..inputs(repos, None)
            };
            build_agent_finder(&with, None, FINDER)
        };
        // An app whose server is not there has nothing to compare, so it costs nothing more.
        repos[0].files[0].1.push_str("fetch('/orders');\n");
        for (path, _) in &mut repos[0].files {
            *path = path.replace(".rs", ".ts");
        }
        let app = &repos[..1];
        assert_eq!(price(app, true).text, price(app, false).text);
        // Unless its server may stand in a file that is left out.
        repos[0].left_out_may_answer = true;
        let app = &repos[..1];
        assert!(price(app, true).estimate_usd > price(app, false).estimate_usd);
        repos[0].left_out_may_answer = false;
        repos[1].files[0].0 = "src/server.js".to_string();
        let route = "app.get('/orders', (req, res) => res.json([]));\n";
        repos[1].files[0].1.push_str(route);
        let (off, on) = (price(&repos, false), price(&repos, true));
        assert!(on.estimate_usd.unwrap() > off.estimate_usd.unwrap());
        let said = "comparing the app with its server is in the finder stage";
        assert!(!off.text.contains(said), "{}", off.text);
        assert!(on.text.contains(said), "{}", on.text);
        assert!(on.text.contains("and 2 more call(s)"), "{}", on.text);
    }

    /// The comparison of an app with its database: reading costs nothing, so only the call for the
    /// differences that are there is priced, and an app that fits its database costs nothing.
    #[test]
    fn the_comparison_of_app_and_database_is_priced_by_what_differs() {
        let shop = |column: &str| {
            let mut repo = code_repo("acme/shop", 40, 60);
            let code = format!(
                "import {{ createClient }} from '@supabase/supabase-js';\n\
                 const db = createClient(url, key);\n\
                 export const a = () => db.from('orders').select('{column}');\n"
            );
            let sql = "create table orders (id int);".to_string();
            repo.files.push(("src/db.ts".to_string(), code));
            let migration = "supabase/migrations/0001_a.sql".to_string();
            repo.files.push((migration, sql));
            repo
        };
        let with = |repos: &[RepoScanFacts], on: bool| {
            let compares = crate::preflight::Compares {
                app_and_database: on,
                ..Default::default()
            };
            let inputs = PreflightInputs {
                compares,
                ..inputs(repos, None)
            };
            build_agent_finder(&inputs, None, FINDER)
        };
        let said = "comparing the app with its database is in the finder stage: 1 more call(s)";
        let (wrong, right) = ([shop("colour")], [shop("id")]);
        assert_eq!(with(&right, true).text, with(&right, false).text);
        assert!(!with(&wrong, false).text.contains(said));
        let on = with(&wrong, true);
        assert!(on.text.contains(said), "{}", on.text);
        assert!(on.estimate_usd.unwrap() > with(&wrong, false).estimate_usd.unwrap());
    }

    /// Tracing open questions: a line, a higher figure, and its cost in the checkpoint's plan with
    /// what follows the pieces, not in the price of a piece.
    #[test]
    fn tracing_open_questions_is_priced_and_planned_only_when_it_is_on() {
        let repos = [code_repo("acme/api", 100, 60)];
        let with = |on: bool| PreflightInputs {
            compares: crate::preflight::Compares {
                open_questions: on,
                ..Default::default()
            },
            ..inputs(&repos, None)
        };
        let text = |on| build_agent_finder(&with(on), None, FINDER);
        let said = "tracing open questions is in the finder stage: 8 more call(s) for about $";
        assert!(!text(false).text.contains("tracing"));
        assert!(text(true).text.contains(said), "{}", text(true).text);
        assert!(text(true).estimate_usd > text(false).estimate_usd);
        let plan = |on| agent_finder_checkpoint_plan(&with(on), None, FINDER).unwrap();
        let (off, on) = (plan(false), plan(true));
        assert!(on.joints_usd > off.joints_usd);
        assert!((on.per_piece_usd - off.per_piece_usd).abs() < 1e-9);
    }

    #[test]
    fn a_one_piece_repository_prices_no_joints_call() {
        let repos = [code_repo("acme/api", 2, 100)];
        let p = build_agent_finder(&inputs(&repos, None), None, FINDER);
        let lines: usize = crate::preflight::agent_finder_pieces(&repos[0], None)
            .iter()
            .map(|(_, n)| n)
            .sum();
        let want = crate::preflight::agent_finder_pricing(Some(FINDER)).piece_usd(lines);
        assert!((p.estimate_usd.unwrap() - want).abs() < 1e-9, "{}", p.text);
        assert!(p.text.contains("0 joints call"), "{}", p.text);
    }

    #[test]
    fn the_table_pieces_are_the_pieces_the_planner_returns_for_the_same_files() {
        use crate::ai_audit::agent_finder::pieces::{plan_pieces, units_for, TARGET_BYTES};
        let repos = [code_repo("acme/api", 8, 3_000)];
        // Plain synthetic code: redaction changes nothing in it.
        let files = repos[0].files.clone();
        let planned = plan_pieces(&units_for("acme/api", &files), &files, TARGET_BYTES, None);
        let table = crate::preflight::agent_finder_pieces(&repos[0], None);
        assert_eq!(
            planned.iter().map(|p| p.files.clone()).collect::<Vec<_>>(),
            table
                .iter()
                .map(|(p, _)| p.files.clone())
                .collect::<Vec<_>>()
        );
        let forced = crate::preflight::agent_finder_pieces(&repos[0], Some(4));
        assert!(forced.len() >= 4);
    }

    #[test]
    fn the_engine_text_is_unchanged_and_has_no_agent_lines() {
        let repos = [repo(400_000, 30)];
        let p = build(&inputs(&repos, None));
        for word in ["finder: agent", "joints", "pieces:", "not batched"] {
            assert!(!p.text.contains(word), "{word} in {}", p.text);
        }
    }

    #[test]
    fn an_unreadable_repo_is_named_and_left_out_of_the_agent_figure() {
        let mut gone = code_repo("acme/gone", 1, 10);
        gone.read_error = Some("no such folder".into());
        let repos = [code_repo("acme/api", 2, 100), gone];
        let p = build_agent_finder(&inputs(&repos, None), None, FINDER);
        assert!(
            p.text
                .contains("acme/gone: could not be read (no such folder)"),
            "{}",
            p.text
        );
    }

    #[test]
    fn the_cockpit_wire_carries_the_same_figures_as_the_command_line() {
        let repos = [code_repo("acme/api", 8, 3_000)];
        let wire =
            crate::preflight::repo_sizes(&["acme/api".to_string()], &repos, &[], Some(FINDER));
        let figures = wire[0]
            .agent_finder
            .clone()
            .expect("figures for a readable repo");
        let p = build_agent_finder(&inputs(&repos, None), None, FINDER);
        assert!((figures.expected_usd - p.estimate_usd.unwrap()).abs() < 1e-9);
        assert_eq!(figures.pieces, 2);
        assert!((figures.low_usd - figures.expected_usd * 0.6).abs() < 1e-9);
        assert!(
            figures.less_certain,
            "the default finder model has no fit of its own"
        );
    }

    /// The default finder model, which the command line prices the agent finder for when no
    /// `--finder-model` is given.
    const FINDER: &str = crate::ai_audit::agent_finder::DEFAULT_FINDER_MODEL;

    /// GitHub #693, #715: the command line names the model the figure is priced for and, for a
    /// model with no token fit of its own, says the figure is less certain. A model with its own
    /// fit prints no such line, and the two models' figures differ.
    #[test]
    fn the_agent_text_names_the_finder_model_and_says_when_it_is_less_certain() {
        let repos = [code_repo("acme/api", 8, 3_000)];
        let pooled = build_agent_finder(&inputs(&repos, None), None, FINDER);
        assert!(
            pooled
                .text
                .contains(&format!("priced for {FINDER} at its API prices")),
            "{}",
            pooled.text
        );
        assert!(
            pooled.text.contains(
                "less certain for this model: few recorded inspections used it, so the figure is fitted on the recorded inspections of every model"
            ),
            "{}",
            pooled.text
        );
        let (own_model, _) = camerata_ui_core::scan::AGENT_FINDER_MODEL_FITS[0];
        let own = build_agent_finder(&inputs(&repos, None), None, own_model);
        assert!(!own.text.contains("less certain"), "{}", own.text);
        assert!(
            (own.estimate_usd.unwrap() - pooled.estimate_usd.unwrap()).abs() > 0.01,
            "each model is priced at its own prices"
        );
    }

    /// #614: for a model with no known prices the command line says, in one sentence and in the
    /// app's words (the Finder model, the recorded inspections), whose prices and which fit the
    /// figure uses. It said the default finder model's prices, then "priced at its rates".
    #[test]
    fn the_agent_text_for_a_model_with_no_known_prices_is_one_sentence_that_names_the_prices_used()
    {
        let repos = [code_repo("acme/api", 8, 3_000)];
        let unpriced = build_agent_finder(&inputs(&repos, None), None, "acme-unpriced-model");
        let line = unpriced
            .text
            .lines()
            .find(|l| l.contains("times its figure"))
            .expect("the pricing line");
        assert!(
            line.ends_with(
                "times its figure. No prices are known for acme-unpriced-model and few recorded \
                 inspections used it, so this figure is less certain: it is fitted on the recorded \
                 inspections of every model and priced at the default Finder model's API prices"
            ),
            "{line}"
        );
        assert!(
            !unpriced.text.contains("its rates") && !unpriced.text.contains("shared figures"),
            "{}",
            unpriced.text
        );
        assert!(
            !unpriced.text.contains("less certain for this model"),
            "the one sentence already says it: {}",
            unpriced.text
        );
        assert!(
            !unpriced.text.contains("recorded runs"),
            "{}",
            unpriced.text
        );
        // Priced at the default Finder model's prices, so the figure is the default's pooled one.
        let default = build_agent_finder(&inputs(&repos, None), None, FINDER);
        assert!(
            (unpriced.estimate_usd.unwrap() - default.estimate_usd.unwrap()).abs() < 1e-9,
            "the default Finder model's prices"
        );
    }

    /// `code_repo` with `rules` semantic rules, so the run estimate expects problems in it.
    fn ruled_repo(name: &str, rules: usize) -> RepoScanFacts {
        RepoScanFacts {
            semantic: (0..rules)
                .map(|i| (format!("R-{i}"), "do it".to_string()))
                .collect(),
            ..code_repo(name, 8, 3_000)
        }
    }

    /// The inputs of an agent finder run that runs the fix stage on a priced model.
    fn agent_inputs<'a>(repos: &'a [RepoScanFacts], cap: Option<f64>) -> PreflightInputs<'a> {
        PreflightInputs {
            fix_model: Some("claude-haiku-5-5".into()),
            ..inputs(repos, cap)
        }
    }

    /// The group review and the fix stage as the run estimate prices them for `repo`.
    fn later_of(inputs: &PreflightInputs<'_>, repo: &RepoScanFacts) -> (f64, f64, usize) {
        let r = &run_repo_inputs(std::slice::from_ref(repo))[0];
        let price = |id: &str| {
            let (price_in, price_out) = price_of(id).expect("priced");
            camerata_ui_core::scan::PricedModel {
                id: "",
                price_in,
                price_out,
            }
        };
        let models = RunModels {
            scan: PricedModel {
                id: &inputs.model,
                ..price(&inputs.model)
            },
            calibration: PricedModel {
                id: &inputs.calibration_model,
                ..price(&inputs.calibration_model)
            },
            group_review: Some(PricedModel {
                id: &inputs.group_review_model,
                ..price(&inputs.group_review_model)
            }),
            rule_fit: None,
            duplicate_check: None,
            fix: inputs
                .fix_model
                .as_deref()
                .map(|id| PricedModel { id, ..price(id) }),
            clone_judge: None,
        };
        let d = camerata_ui_core::scan::estimate_run_stage_dollars(
            r,
            "parallel",
            &models,
            RunFlags {
                deep: false,
                backend: inputs.backend,
                terse_output: false,
                efforts: inputs.run_efforts(),
            },
        );
        (
            d.group_review,
            d.fix,
            camerata_ui_core::scan::estimated_sites(r, "parallel", inputs.backend),
        )
    }

    /// #891: the agent finder's pre-flight figure is the finder stage, the group review, the rule
    /// fit judge, the duplicate check and the fix stage, the later stages priced by the engine
    /// finder's arithmetic over the problems the run estimate expects; the text names each, and
    /// no longer says "finder stage only" or that the rule fit judge and duplicate check are not
    /// in the figure.
    #[test]
    fn the_agent_figure_prices_the_group_review_and_the_fix_stage() {
        let repos = [ruled_repo("acme/api", 20)];
        let pf_inputs = agent_inputs(&repos, None);
        let p = build_agent_finder(&pf_inputs, None, FINDER);
        let finder = crate::preflight::agent_finder_estimate(&repos[0], None, Some(FINDER));
        let (gr, fix, problems) = later_of(&pf_inputs, &repos[0]);
        let later = agent_later_stages(&pf_inputs);
        let rule_fit = later.rule_fit_usd().expect("priced rule fit judge");
        let duplicate_check = later.duplicate_check_usd().expect("priced duplicate check");
        assert!(
            gr > 0.0 && fix > 0.0 && problems > 0 && rule_fit > 0.0 && duplicate_check > 0.0,
            "{gr} {fix} {problems} {rule_fit} {duplicate_check}"
        );
        assert!(
            (p.estimate_usd.unwrap()
                - (finder.expected_usd + gr + fix + rule_fit + duplicate_check))
                .abs()
                < 1e-9,
            "{}",
            p.text
        );
        assert!(
            p.text.contains(&format!("the group review about ${gr:.2}"))
                && p.text.contains(&format!("the fix stage about ${fix:.2}"))
                && p.text
                    .contains(&format!("the rule fit judge about ${rule_fit:.2}"))
                && p.text
                    .contains(&format!("the duplicate check about ${duplicate_check:.2}")),
            "{}",
            p.text
        );
        assert!(
            p.text
                .contains(&format!("priced over about {problems} problem(s)")),
            "{}",
            p.text
        );
        assert!(
            !p.text
                .contains("the rule fit judge and the duplicate check are not in this figure"),
            "{}",
            p.text
        );
        for gone in [
            "finder stage only",
            "are extra and are not in this figure",
            "not in this figure",
        ] {
            assert!(!p.text.contains(gone), "{gone}: {}", p.text);
        }
        assert!(!p.text.contains('\u{2014}'), "{}", p.text);
    }

    /// The expected dollars of a stage that sends `calls` calls at the API prices of `model`.
    fn stage_cost(calls: usize, input_per_call: f64, output_per_call: f64, model: &str) -> f64 {
        let (price_in, price_out) = price_of(model).expect("priced");
        (calls as f64 * input_per_call * price_in + calls as f64 * output_per_call * price_out)
            / 1_000_000.0
    }

    /// Each judge call, the check of the rules it names, and five more of each in a hundred for
    /// the second calls about items a reply left open.
    fn rule_fit_cost(calls: usize, model: &str) -> f64 {
        1.05 * (stage_cost(calls, 11_000.0, 1_000.0, model)
            + stage_cost(calls, 14_000.0, 1_400.0, model))
    }

    /// The pre-flight estimate prices the rule fit judge from the assumed problems, at the model
    /// the stage calls and the tokens its calls use, and names its share in the text.
    #[test]
    fn the_estimate_prices_the_rule_fit_judge_from_assumed_problems() {
        use camerata_ui_core::scan::{DUPLICATE_CHECK_FIT, RULE_FIT_IDS_PER_CALL};
        let repos = [repo(26_544, 20)];
        let pf_inputs = agent_inputs(&repos, None);
        let p = build_agent_finder(&pf_inputs, None, FINDER);
        let (gr, fix, problems) = later_of(&pf_inputs, &repos[0]);
        assert!(problems > 0, "the assumed problems: {problems}");
        let calls = problems.div_ceil(RULE_FIT_IDS_PER_CALL);
        let want = rule_fit_cost(calls, &pf_inputs.rule_fit_model);
        let dup = stage_cost(
            DUPLICATE_CHECK_FIT.calls(problems),
            DUPLICATE_CHECK_FIT.input_tokens_per_call,
            DUPLICATE_CHECK_FIT.output_tokens_per_call,
            &pf_inputs.duplicate_check_model,
        );
        let finder =
            crate::preflight::agent_finder_estimate(&repos[0], None, Some(FINDER)).expected_usd;
        let total = finder + gr + fix + want + dup;
        assert!(
            p.text
                .contains(&format!("the rule fit judge about ${want:.2}")),
            "expected the rule fit judge at ${want:.2} in:\n{}",
            p.text
        );
        assert!(
            (p.estimate_usd.unwrap() - total).abs() < 1e-9,
            "estimate {} vs {total} (finder {finder}, group review {gr}, fix {fix}, rule fit {want}, duplicate check {dup})",
            p.estimate_usd.unwrap()
        );
        // A dearer model raises the rule fit judge's share, and more assumed problems mean more
        // calls at the same model.
        let mut dear = agent_inputs(&repos, None);
        dear.rule_fit_model = "claude-opus-5-5".into();
        let dear_p = build_agent_finder(&dear, None, FINDER);
        let dear_want = rule_fit_cost(calls, "claude-opus-5-5");
        assert!(dear_want > want);
        assert!(
            dear_p
                .text
                .contains(&format!("the rule fit judge about ${dear_want:.2}")),
            "{}",
            dear_p.text
        );
        assert!(dear_p.estimate_usd.unwrap() > p.estimate_usd.unwrap());

        let bigger = [repo(53_088, 20)];
        let bigger_inputs = agent_inputs(&bigger, None);
        let (_, _, more_problems) = later_of(&bigger_inputs, &bigger[0]);
        assert!(more_problems > problems);
        let more_calls = more_problems.div_ceil(RULE_FIT_IDS_PER_CALL);
        let more_want = rule_fit_cost(more_calls, &bigger_inputs.rule_fit_model);
        assert!(more_want > want);
        let bigger_p = build_agent_finder(&bigger_inputs, None, FINDER);
        assert!(
            bigger_p
                .text
                .contains(&format!("the rule fit judge about ${more_want:.2}")),
            "{}",
            bigger_p.text
        );
        assert!(
            !p.text
                .contains("the rule fit judge and the duplicate check are not in this figure"),
            "{}",
            p.text
        );
    }

    /// The pre-flight estimate prices the duplicate check from the assumed problems, at the model
    /// the stage calls and the tokens its calls use, and names its share in the text.
    #[test]
    fn the_estimate_prices_the_duplicate_check_from_assumed_problems() {
        use camerata_ui_core::scan::{DUPLICATE_CHECK_FIT, RULE_FIT_IDS_PER_CALL};
        let repos = [repo(26_544, 20)];
        let pf_inputs = agent_inputs(&repos, None);
        let p = build_agent_finder(&pf_inputs, None, FINDER);
        let (gr, fix, problems) = later_of(&pf_inputs, &repos[0]);
        let calls = DUPLICATE_CHECK_FIT.calls(problems);
        let want = stage_cost(
            calls,
            DUPLICATE_CHECK_FIT.input_tokens_per_call,
            DUPLICATE_CHECK_FIT.output_tokens_per_call,
            &pf_inputs.duplicate_check_model,
        );
        let rule_fit = rule_fit_cost(
            problems.div_ceil(RULE_FIT_IDS_PER_CALL),
            &pf_inputs.rule_fit_model,
        );
        let finder =
            crate::preflight::agent_finder_estimate(&repos[0], None, Some(FINDER)).expected_usd;
        let total = finder + gr + fix + rule_fit + want;
        assert!(
            p.text
                .contains(&format!("the duplicate check about ${want:.2}")),
            "expected the duplicate check at ${want:.2} in:\n{}",
            p.text
        );
        assert!(
            (p.estimate_usd.unwrap() - total).abs() < 1e-9,
            "estimate {} vs {total} (finder {finder}, group review {gr}, fix {fix}, rule fit {rule_fit}, duplicate check {want})",
            p.estimate_usd.unwrap()
        );
        let mut dear = agent_inputs(&repos, None);
        dear.duplicate_check_model = "claude-opus-5-5".into();
        let dear_p = build_agent_finder(&dear, None, FINDER);
        let dear_want = stage_cost(
            calls,
            DUPLICATE_CHECK_FIT.input_tokens_per_call,
            DUPLICATE_CHECK_FIT.output_tokens_per_call,
            "claude-opus-5-5",
        );
        assert!(dear_want > want);
        assert!(
            dear_p
                .text
                .contains(&format!("the duplicate check about ${dear_want:.2}")),
            "{}",
            dear_p.text
        );
        assert!(dear_p.estimate_usd.unwrap() > p.estimate_usd.unwrap());

        let bigger = [repo(53_088, 20)];
        let bigger_inputs = agent_inputs(&bigger, None);
        let (_, _, more_problems) = later_of(&bigger_inputs, &bigger[0]);
        let more_calls = DUPLICATE_CHECK_FIT.calls(more_problems);
        let more_want = stage_cost(
            more_calls,
            DUPLICATE_CHECK_FIT.input_tokens_per_call,
            DUPLICATE_CHECK_FIT.output_tokens_per_call,
            &bigger_inputs.duplicate_check_model,
        );
        assert!(more_want > want);
        let bigger_p = build_agent_finder(&bigger_inputs, None, FINDER);
        assert!(
            bigger_p
                .text
                .contains(&format!("the duplicate check about ${more_want:.2}")),
            "{}",
            bigger_p.text
        );
    }

    /// Fail closed: a stage whose model has no list price reads "not priced" and is named as not
    /// in the figure, never shown as $0.00; a priced stage beside it keeps its figure and the old
    /// combined line is gone.
    #[test]
    fn a_stage_with_no_price_reads_not_priced_never_zero() {
        let repos = [repo(26_544, 20)];
        let mut pf_inputs = agent_inputs(&repos, None);
        pf_inputs.rule_fit_model = "acme-unpriced-rule-fit".into();
        pf_inputs.duplicate_check_model = "acme-unpriced-dup".into();
        let p = build_agent_finder(&pf_inputs, None, FINDER);
        assert!(
            p.text.contains("the rule fit judge not priced"),
            "{}",
            p.text
        );
        assert!(
            p.text.contains("the duplicate check not priced"),
            "{}",
            p.text
        );
        assert!(!p.text.contains("the rule fit judge about $"), "{}", p.text);
        assert!(
            !p.text.contains("the duplicate check about $"),
            "{}",
            p.text
        );
        assert!(!p.text.contains("$0.00"), "{}", p.text);
        assert!(
            p.text.contains(
                "the rule fit judge model acme-unpriced-rule-fit has no known list price, so the \
                 rule fit judge is NOT in this figure"
            ),
            "{}",
            p.text
        );
        assert!(
            p.text.contains(
                "the duplicate check model acme-unpriced-dup has no known list price, so the \
                 duplicate check is NOT in this figure"
            ),
            "{}",
            p.text
        );
        assert!(
            !p.text
                .contains("the rule fit judge and the duplicate check are not in this figure"),
            "{}",
            p.text
        );
        let finder =
            crate::preflight::agent_finder_estimate(&repos[0], None, Some(FINDER)).expected_usd;
        let (gr, fix, _) = later_of(&agent_inputs(&repos, None), &repos[0]);
        assert!(
            (p.estimate_usd.unwrap() - (finder + gr + fix)).abs() < 1e-9,
            "the unpriced stages add nothing and are not counted: {}",
            p.text
        );

        // One priced, one unpriced: the priced stage keeps its figure; only the unpriced stage is
        // named as not in the figure.
        let mut mixed = agent_inputs(&repos, None);
        mixed.duplicate_check_model = "acme-unpriced-dup".into();
        let mixed_p = build_agent_finder(&mixed, None, FINDER);
        assert!(
            mixed_p.text.contains("the rule fit judge about $"),
            "{}",
            mixed_p.text
        );
        assert!(
            mixed_p.text.contains("the duplicate check not priced"),
            "{}",
            mixed_p.text
        );
        assert!(
            !mixed_p
                .text
                .contains("the rule fit judge is NOT in this figure"),
            "{}",
            mixed_p.text
        );
        assert!(
            mixed_p
                .text
                .contains("the duplicate check is NOT in this figure"),
            "{}",
            mixed_p.text
        );
        assert!(
            !mixed_p
                .text
                .contains("the rule fit judge and the duplicate check are not in this figure"),
            "{}",
            mixed_p.text
        );
    }

    /// #891: the cost checkpoint's plan carries the same later stages, stage by stage, with the
    /// problems they assume, so the checkpoint and a resume price them.
    #[test]
    fn the_checkpoint_plan_carries_the_later_stages_and_the_problems_they_assume() {
        let repos = [ruled_repo("acme/api", 20), ruled_repo("acme/web", 10)];
        let pf_inputs = agent_inputs(&repos, None);
        let plan = agent_finder_checkpoint_plan(&pf_inputs, None, FINDER).expect("pieces");
        let (gr_a, fix_a, problems_a) = later_of(&pf_inputs, &repos[0]);
        let (gr_b, fix_b, problems_b) = later_of(&pf_inputs, &repos[1]);
        let later = agent_later_stages(&pf_inputs);
        let rule_fit = later.rule_fit_usd().expect("priced rule fit judge");
        let duplicate_check = later.duplicate_check_usd().expect("priced duplicate check");
        assert!(rule_fit > 0.0 && duplicate_check > 0.0);
        assert_eq!(plan.assumed_problems, Some(problems_a + problems_b));
        assert!(
            (plan.later_stages_usd - (gr_a + gr_b + fix_a + fix_b + rule_fit + duplicate_check))
                .abs()
                < 1e-9,
            "{plan:?}"
        );
        use crate::run_store::PartKind;
        let kinds: Vec<(PartKind, &str)> = plan
            .later_stages
            .iter()
            .map(|s| (s.kind, s.repo.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                (PartKind::GroupReview, ""),
                (PartKind::Fix, "acme/api"),
                (PartKind::Fix, "acme/web")
            ]
        );
        assert!(plan.later_stages.iter().all(|s| s.usd.is_some()));
        // The pre-flight figure and the plan agree.
        let p = build_agent_finder(&pf_inputs, None, FINDER);
        let finder: f64 = repos
            .iter()
            .map(|r| crate::preflight::agent_finder_estimate(r, None, Some(FINDER)).expected_usd)
            .sum();
        assert!((p.estimate_usd.unwrap() - finder - plan.later_stages_usd).abs() < 1e-9);
    }

    /// A later stage whose model has no list price is named and left out, never priced at
    /// nothing; the plan keeps it with no figure so a resume names it too.
    #[test]
    fn a_later_stage_with_no_list_price_is_named_and_left_out() {
        let repos = [ruled_repo("acme/api", 20)];
        let mut pf_inputs = agent_inputs(&repos, None);
        pf_inputs.group_review_model = "acme-unpriced-model".into();
        let p = build_agent_finder(&pf_inputs, None, FINDER);
        assert!(
            p.text.contains(
                "the group review model acme-unpriced-model has no known list price, so the group \
                 review is NOT in this figure"
            ),
            "{}",
            p.text
        );
        assert!(p.text.contains("the group review not priced"), "{}", p.text);
        let finder = crate::preflight::agent_finder_estimate(&repos[0], None, Some(FINDER));
        let priced_inputs = agent_inputs(&repos, None);
        let later = agent_later_stages(&priced_inputs);
        let fix = later.fix_usd().expect("priced fix stage");
        let rule_fit = later.rule_fit_usd().expect("priced rule fit judge");
        let duplicate_check = later.duplicate_check_usd().expect("priced duplicate check");
        assert!(
            (p.estimate_usd.unwrap() - finder.expected_usd - fix - rule_fit - duplicate_check)
                .abs()
                < 1e-9
        );
        let plan = agent_finder_checkpoint_plan(&pf_inputs, None, FINDER).expect("pieces");
        assert_eq!(plan.later_stages[0].usd, None);
        assert_eq!(plan.later_stages[0].model, "acme-unpriced-model");
        assert!((plan.later_stages_usd - (fix + rule_fit + duplicate_check)).abs() < 1e-9);
    }

    /// #866: the pre-flight prices each stage at the effort the run will ask for. A raised stage
    /// raises the figure and is named; every stage at its default prints no effort line.
    #[test]
    fn a_raised_stage_effort_raises_the_preflight_and_is_named() {
        use camerata_api_types::limits::{InspectionStage, SaveLimitsReq};
        let raised = |stage: InspectionStage, effort: &str| {
            let mut req = SaveLimitsReq::defaults();
            req.stage_effort
                .insert(stage.id().to_string(), effort.to_string());
            req.to_saved()
                .resolve()
                .expect("a valid saved effort")
                .stage_efforts()
        };
        let repos = [repo(400_000, 30)];
        let mut engine = inputs(&repos, None);
        engine.terse_output = true;
        let base = build(&engine);
        assert!(!base.text.contains("stage efforts"), "{}", base.text);
        engine.efforts = raised(InspectionStage::Calibration, "high");
        let up = build(&engine);
        assert!(
            up.estimate_usd.unwrap() > base.estimate_usd.unwrap(),
            "{} vs {}",
            up.text,
            base.text
        );
        assert!(
            up.text.contains(
                "stage efforts above their default, priced: Calibration at high. Each call"
            ),
            "{}",
            up.text
        );

        let ruled = [ruled_repo("acme/api", 20)];
        let mut agent = agent_inputs(&ruled, None);
        let base = build_agent_finder(&agent, None, FINDER);
        agent.efforts = raised(InspectionStage::GroupReview, "xhigh");
        let up = build_agent_finder(&agent, None, FINDER);
        assert!(up.estimate_usd.unwrap() > base.estimate_usd.unwrap());
        assert!(up.text.contains("Group review at xhigh"), "{}", up.text);
        let plan_base = agent_finder_checkpoint_plan(&agent_inputs(&ruled, None), None, FINDER)
            .expect("pieces");
        let plan_up = agent_finder_checkpoint_plan(&agent, None, FINDER).expect("pieces");
        assert!(plan_up.later_stages_usd > plan_base.later_stages_usd);
        assert_eq!(
            plan_up.per_piece_usd, plan_base.per_piece_usd,
            "the finder has no effort"
        );
    }
}
