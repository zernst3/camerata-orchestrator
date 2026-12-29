//! The Inspection screen's "This run" block and its estimate (settings overhaul, work order C).
//!
//! Props-only components, so the screen and the gallery draw the same markup. Every judgment
//! (which options exist, what each sends, the estimate's words) is a pure function in
//! `camerata_ui_core::scan::inspection_run`; the long explanations are help topics in
//! `camerata_ui_core::help::inspection`. This file chooses markup, and each control keeps at most
//! one short line where the operator needs it to act.

use camerata_api_types::project::{ProjectBackend, ProjectFinder};
use camerata_ui_core::help::inspection as help_text;
use camerata_ui_core::scan::actual_cost::{actual_cost_note, RunCalls, RunTokens};
use camerata_ui_core::scan::inspection_run::{
    full_inspection, ChecksToRun, AGENT_FULL_INSPECTION_LINE, RUN_MODES, RUN_MODE_INLINE_LINE,
};
use dioxus::prelude::*;

use crate::cockpit::help::HelpButton;
use crate::cockpit::{ProjectView, ScanReportView};

use super::{ActualUsageView, AuditModelsResp, RepoSizeView, ResumePlanView};

/// The open project as the Inspection settings last left it, so the run block and the estimate
/// follow a change of finder or backend without a remount. `None` until a setting changes: the
/// screen then reads the project it fetched itself.
#[derive(Clone, Copy)]
pub(crate) struct LiveProject(pub Signal<Option<ProjectView>>);

/// Whether the Inspection screen shows an inspection's result (#1188). The results set it while
/// they hold one and clear it when they go. With a result on screen the result's own banner carries
/// **Run what remains** for the run it shows; with none (the proposed rules of a restored draft, a
/// run that died before it wrote a report) the screen offers the saved inspection itself.
#[derive(Clone, Copy)]
pub(crate) struct ResultOnScreen(pub Signal<bool>);

/// The plan **Run what remains** asked for, with the id of its run. The Inspection screen holds the
/// one plan for both buttons: the saved inspection's, and the one in the banner of a result, which
/// takes its place once the result is read. A press on the first is answered under the second.
#[derive(Clone, Copy)]
pub(in crate::cockpit) struct ResumePlanShown(pub Signal<Option<(String, ResumePlanView)>>);

/// Present below the Inspection screen, which shows the Inspection settings at its top. A second
/// copy (Review > Settings) would repeat every control id on the page, so it points to the top
/// panel instead.
#[derive(Clone, Copy)]
pub(crate) struct InspectionPanelOnScreen;

/// The html ids the tests and the walkthrough find the controls by.
pub(crate) const RUN_BLOCK_ID: &str = "inspection-run";
pub(crate) const CHECKS_ID: &str = "inspection-checks";
pub(crate) const RUN_MODE_ID: &str = "inspection-run-mode";
pub(crate) const FULL_ID: &str = "inspection-full";
pub(crate) const SPEND_LIMIT_ID: &str = "inspection-spend-limit";
pub(crate) const ESTIMATE_ID: &str = "inspection-estimate";

/// The controls of one run, drawn from props.
#[derive(Props, Clone, PartialEq)]
pub(crate) struct RunControlsProps {
    pub finder: ProjectFinder,
    pub checks: ChecksToRun,
    pub on_checks: EventHandler<ChecksToRun>,
    /// Run mode (Engine finder only): the value and the one the screen recommends.
    pub run_mode: String,
    pub recommended_mode: String,
    pub on_run_mode: EventHandler<String>,
    /// What the Full inspection box holds before the finder forces it.
    pub full_ticked: bool,
    pub on_full: EventHandler<bool>,
    pub spend_limit: String,
    pub on_spend_limit: EventHandler<String>,
    /// The deep security review tier: shown only when its feature flag is on and the run uses a model.
    pub deep_available: bool,
    pub deep: bool,
    pub on_deep: EventHandler<bool>,
    /// A run is in flight: every control is locked.
    pub busy: bool,
}

#[component]
pub(crate) fn InspectionRunControls(props: RunControlsProps) -> Element {
    let full = full_inspection(props.finder, props.full_ticked);
    let engine = props.finder == ProjectFinder::Engine;
    let checks_value = props.checks.value();
    let on_checks = props.on_checks;
    let on_mode = props.on_run_mode;
    let on_full = props.on_full;
    let on_spend = props.on_spend_limit;
    let on_deep = props.on_deep;
    rsx! {
        div { id: RUN_BLOCK_ID, class: "audit-run",
            p { class: "audit-run-h",
                strong { "This run" }
                HelpButton { topic: help_text::inspect_topic(props.finder) }
            }
            // Checks to run: one select, the same two request flags as before.
            div { class: "audit-model-row",
                label { class: "audit-model-label", r#for: CHECKS_ID, "Checks to run" }
                div { class: "audit-run-control",
                    select {
                        id: CHECKS_ID,
                        class: "audit-model-select",
                        disabled: props.busy,
                        value: "{checks_value}",
                        onchange: move |e| on_checks.call(ChecksToRun::from_value(&e.value())),
                        for option in ChecksToRun::OPTIONS {
                            option {
                                value: option.value(),
                                selected: option.value() == checks_value,
                                "{option.label()}"
                            }
                        }
                    }
                    HelpButton { topic: help_text::checks_topic() }
                }
                if let Some(line) = props.checks.inline_line() {
                    span { class: "audit-model-hint", "{line}" }
                }
            }
            // Run mode: the Engine finder's way of calling the model. The Agent finder has none.
            if engine {
                div { class: "audit-model-row",
                    label { class: "audit-model-label", r#for: RUN_MODE_ID, "Run mode" }
                    div { class: "audit-run-control",
                        select {
                            id: RUN_MODE_ID,
                            class: "audit-model-select",
                            disabled: props.busy,
                            value: "{props.run_mode}",
                            onchange: move |e| on_mode.call(e.value()),
                            for (value , label) in RUN_MODES {
                                option { value, selected: value == props.run_mode.as_str(), "{label}" }
                            }
                        }
                        if props.run_mode == props.recommended_mode {
                            span { class: "audit-mode-rec", "\u{2713} picked for this inspection's size" }
                        }
                        HelpButton { topic: help_text::run_mode_topic() }
                    }
                    span { class: "audit-model-hint", "{RUN_MODE_INLINE_LINE}" }
                }
            }
            // Full inspection: ticked and locked for the Agent finder.
            div { class: "audit-model-row",
                label { class: "audit-model-label", r#for: FULL_ID, "Full inspection" }
                div { class: "audit-run-control",
                    label { class: "audit-thorough-toggle",
                        input {
                            id: FULL_ID,
                            r#type: "checkbox",
                            checked: full.checked,
                            disabled: props.busy || full.locked,
                            onchange: move |e| on_full.call(e.checked()),
                        }
                        span { "Inspect every file" }
                    }
                    HelpButton { topic: help_text::full_inspection_topic() }
                }
                if full.locked {
                    span { class: "audit-model-hint", "{AGENT_FULL_INSPECTION_LINE}" }
                }
            }
            // Spend limit.
            div {
                class: "audit-model-row",
                "data-tour": camerata_ui_core::walkthrough::target::SPEND_LIMIT,
                label { class: "audit-model-label", r#for: SPEND_LIMIT_ID, "Spend limit (USD)" }
                div { class: "audit-run-control",
                    crate::own_text_field::OwnTextField {
                        id: SPEND_LIMIT_ID,
                        placeholder: "no limit",
                        text: props.spend_limit.clone(),
                        disabled: props.busy,
                        on_text: on_spend,
                    }
                    HelpButton { topic: help_text::spend_limit_topic() }
                }
            }
            // Deep security review: opt-in, advisory and the most expensive tier.
            if props.deep_available && crate::features::on(crate::features::Feature::DeepSecurityReview) {
                div { class: "audit-model-row",
                    label { class: "audit-model-label", "Deep security review (opt-in)" }
                    label { class: "audit-thorough-toggle",
                        input {
                            r#type: "checkbox",
                            checked: props.deep,
                            disabled: props.busy,
                            onchange: move |e| on_deep.call(e.checked()),
                        }
                        span { "Run SOC-2 gap analysis, deep security review and threat model" }
                    }
                    span { class: "audit-model-hint deep-tier-warning",
                        "Advisory only, not a SOC-2 report and not a penetration test. Three extra whole-repo passes make it the most expensive tier."
                    }
                }
            }
        }
    }
}

/// What the estimate block shows. The screen decides which; this file only draws it.
#[derive(Clone, PartialEq)]
pub(crate) enum EstimateBlock {
    /// The Engine finder's figure.
    Engine {
        dollars: String,
        meta: String,
        repo_lines: Vec<String>,
        scope_line: &'static str,
        /// What the figure is priced on (GitHub #336): API prices, and the batch discount when
        /// the run is priced as a batch.
        basis_line: &'static str,
        /// The fix stage's model, the one the run will call: "Fix stage on Claude Haiku 5.5."
        fix_model_line: String,
        deep_on: bool,
        finder_backend: (ProjectFinder, ProjectBackend),
    },
    /// The Agent finder's figure.
    Agent {
        text: camerata_ui_core::scan::inspection_run::AgentEstimateText,
        finder_backend: (ProjectFinder, ProjectBackend),
    },
    /// No figure: the sentence says so and why (the Agent finder's sizes are not back, or a saved
    /// limit the run reads cannot be read).
    Unavailable {
        sentence: String,
        finder_backend: (ProjectFinder, ProjectBackend),
    },
    /// Deterministic checks only: no model is called.
    DeterministicOnly,
}

/// The estimate, before a run. After a run the screen shows the actual cost instead.
#[component]
pub(crate) fn InspectionEstimate(block: EstimateBlock) -> Element {
    rsx! {
        div { id: ESTIMATE_ID, class: "audit-cost",
            match block {
                EstimateBlock::Engine { dollars, meta, repo_lines, scope_line, basis_line, fix_model_line, deep_on, finder_backend } => rsx! {
                    div { class: "audit-cost-main",
                        span { class: "audit-cost-label", "Estimated cost" }
                        span { class: "audit-cost-val", "{dollars}" }
                        span { class: "audit-cost-meta", "{meta}" }
                        HelpButton { topic: help_text::estimate_topic(finder_backend.0, finder_backend.1) }
                    }
                    p { class: "audit-cost-range", "{fix_model_line}" }
                    if !repo_lines.is_empty() {
                        ul { class: "audit-cost-repos",
                            for line in repo_lines.iter() {
                                li { key: "{line}", "{line}" }
                            }
                        }
                    }
                    p { class: "audit-cost-note",
                        "{scope_line}"
                        if deep_on {
                            span { class: "audit-cost-deep-note", " The deep tier is on and included." }
                        }
                    }
                    p { class: "audit-cost-basis", "{basis_line}" }
                    CanCostMore { backend: finder_backend.1 }
                },
                EstimateBlock::Agent { text, finder_backend } => rsx! {
                    div { class: "audit-cost-main",
                        span { class: "audit-cost-label", "{text.label}" }
                        span { class: "audit-cost-val", "{text.value}" }
                        span { class: "audit-cost-meta", "{text.calls}" }
                        HelpButton { topic: help_text::estimate_topic(finder_backend.0, finder_backend.1) }
                    }
                    p { class: "audit-cost-range", "{text.model_line}" }
                    p { class: "audit-cost-stages", "{text.stages}" }
                    p { class: "audit-cost-range", "{text.fix_model_line}" }
                    if !text.repo_lines.is_empty() {
                        ul { class: "audit-cost-repos",
                            for line in text.repo_lines.iter() {
                                li { key: "{line}", "{line}" }
                            }
                        }
                    }
                    if !text.extra.is_empty() {
                        p { class: "audit-cost-note", "{text.extra}" }
                    }
                    p { class: "audit-cost-basis", "{text.basis}" }
                    CanCostMore { backend: finder_backend.1 }
                },
                EstimateBlock::Unavailable { sentence, finder_backend } => rsx! {
                    div { class: "audit-cost-main",
                        span { class: "audit-cost-unavailable", role: "status", "{sentence}" }
                        HelpButton { topic: help_text::estimate_topic(finder_backend.0, finder_backend.1) }
                    }
                },
                EstimateBlock::DeterministicOnly => rsx! {
                    div { class: "audit-cost-main",
                        span { class: "audit-cost-label", "Estimated cost" }
                        span { class: "audit-cost-val", "{camerata_ui_core::scan::inspection_run::DETERMINISTIC_ONLY_ESTIMATE}" }
                    }
                },
            }
        }
    }
}

/// The line under the figure of a run on the CLI backend, which can cost more than it.
#[component]
fn CanCostMore(backend: ProjectBackend) -> Element {
    let line = camerata_ui_core::scan::inspection_run::can_cost_more_line(backend);
    rsx! {
        if let Some(line) = line {
            p { class: "audit-cost-basis", "{line}" }
        }
    }
}

/// What a finished run used, in the place of its estimate.
#[component]
pub(in crate::cockpit) fn ActualCost(
    usage: ActualUsageView,
    calls: RunCalls,
    est_was: String,
) -> Element {
    let dollars = if !usage.cost_complete {
        "n/a".to_string()
    } else if usage.cost_usd < 0.01 {
        "<$0.01".to_string()
    } else {
        format!("${:.2}", usage.cost_usd)
    };
    let tokens = camerata_ui_core::scan::human_tokens(usage.input_tokens + usage.output_tokens);
    let used = RunTokens {
        input: usage.input_tokens,
        output: usage.output_tokens,
        cache_written: usage.cache_creation_input_tokens,
        cache_read: usage.cache_read_input_tokens,
    };
    let note = actual_cost_note(used, usage.cost_complete, calls);
    rsx! {
        div { class: "audit-cost",
            div { class: "audit-cost-main",
                span { class: "audit-cost-label", "Actual cost" }
                span { class: "audit-cost-val", "{dollars}" }
                span { class: "audit-cost-meta", "{tokens} tokens \u{b7} {usage.calls} calls \u{b7} est. was {est_was}" }
            }
            p { class: "audit-cost-note", "{note}" }
        }
    }
}

/// An estimate ready to show, and the short form "est. was ..." uses once the real cost is in.
#[derive(Clone, PartialEq)]
pub(crate) struct EstimateShown {
    pub block: EstimateBlock,
    pub short: String,
}

impl EstimateShown {
    /// Deterministic checks only: nothing is called, nothing is spent.
    pub fn deterministic() -> Self {
        Self {
            block: EstimateBlock::DeterministicOnly,
            short: "$0".to_string(),
        }
    }
}

/// The repository sizes as the screen holds them: not back yet (`None`), back but the request
/// failed (`Some(None)`), or back (`Some(Some(..))`).
pub(in crate::cockpit) type SizesState = Option<Option<Vec<RepoSizeView>>>;

/// The Agent finder's estimate from the repository sizes. Never the Engine's figure: with no
/// sizes the answer is the sentence that the estimate is not available, with the reason.
///
/// The figure is the finder stage (the sizes route's own figure) and the stages after it, the
/// group review, the rule fit judge, the duplicate check and the fix stage, priced per repo from
/// the same plan by the run estimate's arithmetic at each stage's effort (#891): the command
/// line's pre-flight figure. A stage the screen cannot price (no list price for its model, or a
/// repo whose rules are not chosen yet) is named as not priced, never shown as free.
#[allow(clippy::too_many_arguments)]
pub(in crate::cockpit) fn agent_estimate_block(
    report: &ScanReportView,
    models: Option<&AuditModelsResp>,
    project: Option<&ProjectView>,
    sizes: &SizesState,
    repo_selection: &std::collections::HashMap<String, Vec<String>>,
    selected: usize,
    run_mode: &str,
    backend: ProjectBackend,
    finder_model: &str,
) -> EstimateShown {
    use camerata_ui_core::scan::inspection_run::{
        agent_estimate_unavailable, agent_estimate_view, AgentEstimateView, AgentRepoFigure,
    };
    use camerata_ui_core::scan::{agent_later_stages, estimate_mode, RunFlags, RunRepoInput};
    let finder_backend = (ProjectFinder::Agent, backend);
    let unavailable = |sentence: String| EstimateShown {
        block: EstimateBlock::Unavailable {
            sentence,
            finder_backend,
        },
        short: "not available".to_string(),
    };
    // The run reads each stage's effort from the project's limits and refuses to start when one
    // cannot be read: the estimate is not shown then either.
    let efforts = match ProjectView::stage_efforts(project) {
        Ok(e) => e,
        Err(why) => return unavailable(agent_estimate_unavailable(&why)),
    };
    let Some(answer) = sizes else {
        return unavailable(agent_estimate_unavailable(
            "The repository sizes are still loading.",
        ));
    };
    let Some(sizes) = answer else {
        return unavailable(agent_estimate_unavailable(
            "The repository sizes could not be read.",
        ));
    };
    let priced = ScreenModels::of(models, project);
    // The clone judge runs when a clone rule is ticked, as the run decides it.
    let judge_runs = repo_selection
        .values()
        .flatten()
        .any(|id| camerata_ui_core::scan::inspection_run::CLONE_RULE_IDS.contains(&id.as_str()));
    let mut run_models = priced.run_models();
    if judge_runs {
        run_models.clone_judge = priced.clone_judge_model();
    }
    let fix_model_name = priced.fix_model_name();
    let est_mode = estimate_mode(run_mode, backend).to_string();
    let flags = RunFlags {
        deep: false,
        backend,
        terse_output: false,
        efforts: camerata_ui_core::scan::RunEfforts::of(&efforts),
    };
    // One repo: the screen's own selection count. Several: each repo's own rules.
    let multi_repo = report.repos.len() > 1;
    let rules_of = |repo: &str| -> Option<usize> {
        if multi_repo {
            repo_selection.get(repo).map(Vec::len)
        } else {
            Some(selected)
        }
    };
    let mut figures = Vec::new();
    let mut unreadable = Vec::new();
    for z in sizes {
        match (&z.error, &z.agent_finder) {
            (None, Some(a)) => {
                let later = match rules_of(&z.repo) {
                    Some(rules) => agent_later_stages(
                        &RunRepoInput {
                            repo: z.repo.clone(),
                            code_chars: z.code_chars,
                            files: z.files,
                            selected: rules,
                            // The Agent finder writes no rule alternatives.
                            multi_option_selected: 0,
                            routing_groups: 1,
                        },
                        &est_mode,
                        &run_models,
                        flags,
                    ),
                    None => Default::default(),
                };
                figures.push(AgentRepoFigure {
                    repo: z.repo.clone(),
                    pieces: a.pieces,
                    joints_calls: a.joints_calls,
                    expected_usd: a.expected_usd,
                    low_usd: a.low_usd,
                    high_usd: a.high_usd,
                    less_certain: a.less_certain,
                    default_prices: a.default_prices,
                    group_review_usd: later.group_review,
                    rule_fit_usd: later.rule_fit,
                    duplicate_check_usd: later.duplicate_check,
                    fix_usd: later.fix,
                    clone_judge_usd: judge_runs.then_some(later.clone_judge),
                })
            }
            (Some(why), _) => unreadable.push((z.repo.clone(), why.clone())),
            (None, None) => {
                unreadable.push((z.repo.clone(), "no figure came back for it".to_string()))
            }
        }
    }
    match agent_estimate_view(&figures, &unreadable, finder_model, &fix_model_name) {
        AgentEstimateView::Figure(text) => EstimateShown {
            short: text.value.clone(),
            block: EstimateBlock::Agent {
                text,
                finder_backend,
            },
        },
        AgentEstimateView::Unavailable(sentence) => unavailable(sentence),
    }
}

/// The models a run uses as the screen knows them, with their list prices: the project's Scan,
/// Calibration, group review, rule fit and duplicate check models (else the built-in defaults) and
/// the fix stage's model the server reported on the models response. The scan and calibration
/// models fall back to a standard price so the Engine figure always shows; the other stages are
/// priced only when the model list prices them, and are never priced at a guess otherwise. When the server did not report the fix model, the screen prices no fix stage
/// and names the model as unknown (fail closed).
struct ScreenModels {
    scan_id: String,
    scan: (f64, f64),
    calibration_id: String,
    calibration: (f64, f64),
    group_review_id: String,
    group_review: Option<(f64, f64)>,
    rule_fit_id: String,
    rule_fit: Option<(f64, f64)>,
    duplicate_check_id: String,
    duplicate_check: Option<(f64, f64)>,
    fix_id: String,
    fix: Option<(f64, f64)>,
    clone_judge_id: String,
    clone_judge: Option<(f64, f64)>,
}

impl ScreenModels {
    fn of(models: Option<&AuditModelsResp>, project: Option<&ProjectView>) -> Self {
        let listed = |id: &str| {
            models.and_then(|m| {
                m.models
                    .iter()
                    .find(|o| o.id == id)
                    .map(|o| (o.price_in, o.price_out))
            })
        };
        let stored = |chosen: Option<&str>, default: &str| -> String {
            chosen
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .unwrap_or(default)
                .to_string()
        };
        let scan_id = stored(
            project.map(|p| p.step_models.audit.as_str()),
            camerata_api_types::project::DEFAULT_MODEL,
        );
        let calibration_id = stored(
            project.map(|p| p.step_models.calibration.as_str()),
            camerata_api_types::project::STAGE1_DEFAULT_MODEL,
        );
        let scan = listed(&scan_id).unwrap_or((3.0, 15.0));
        let calibration = listed(&calibration_id).unwrap_or(scan);
        // The server resolves the fix stage's model with the same resolver and `fix_on_haiku`
        // setting the run reads and reports it on the models response; the screen names and
        // prices only that model and never reads the setting itself. A missing field leaves
        // `fix_id` empty: no fix-stage price, and the line says the model is unknown.
        let fix_id = models
            .and_then(|m| m.fix_model.as_deref())
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .unwrap_or_default()
            .to_string();
        // The group reviewer runs on the project's group review model, else its built-in default.
        let group_review_id = stored(
            project.map(|p| p.review.group_review_model.as_str()),
            camerata_api_types::project::STAGE2_DEFAULT_MODEL,
        );
        let rule_fit_id = stored(
            project.map(|p| p.review.rule_fit_model.as_str()),
            camerata_api_types::project::RULE_FIT_DEFAULT_MODEL,
        );
        let duplicate_check_id = stored(
            project.map(|p| p.review.dup_check_model.as_str()),
            camerata_api_types::project::DUP_CHECK_DEFAULT_MODEL,
        );
        let clone_judge_id = stored(
            project.map(|p| p.review.clone_judge_model.as_str()),
            camerata_api_types::project::CLONE_JUDGE_DEFAULT_MODEL,
        );
        Self {
            clone_judge: listed(&clone_judge_id),
            clone_judge_id,
            scan,
            calibration,
            group_review: listed(&group_review_id),
            rule_fit: listed(&rule_fit_id),
            duplicate_check: listed(&duplicate_check_id),
            rule_fit_id,
            duplicate_check_id,
            fix: (!fix_id.is_empty()).then(|| listed(&fix_id)).flatten(),
            scan_id,
            calibration_id,
            group_review_id,
            fix_id,
        }
    }

    /// The clone judge's model and price, when the model list prices it.
    fn clone_judge_model(&self) -> Option<camerata_ui_core::scan::PricedModel<'_>> {
        self.clone_judge.map(
            |(price_in, price_out)| camerata_ui_core::scan::PricedModel {
                id: &self.clone_judge_id,
                price_in,
                price_out,
            },
        )
    }

    /// The fix stage's model as a person reads it (`Claude Haiku 5.5`), for the estimate line.
    fn fix_model_name(&self) -> String {
        camerata_api_types::project::model_display_name(&self.fix_id)
    }

    fn run_models(&self) -> camerata_ui_core::scan::RunModels<'_> {
        use camerata_ui_core::scan::PricedModel;
        fn priced(id: &str, (price_in, price_out): (f64, f64)) -> PricedModel<'_> {
            PricedModel {
                id,
                price_in,
                price_out,
            }
        }
        camerata_ui_core::scan::RunModels {
            scan: priced(&self.scan_id, self.scan),
            calibration: priced(&self.calibration_id, self.calibration),
            group_review: self.group_review.map(|p| priced(&self.group_review_id, p)),
            rule_fit: self.rule_fit.map(|p| priced(&self.rule_fit_id, p)),
            duplicate_check: self
                .duplicate_check
                .map(|p| priced(&self.duplicate_check_id, p)),
            fix: self.fix.map(|p| priced(&self.fix_id, p)),
            clone_judge: None,
        }
    }
}

/// The Engine finder's estimate: the one run estimate the command line's pre-flight prints from
/// (`camerata_ui_core::scan::estimate_run_cost_by_repo`), over the inputs the screen has. The models
/// priced are the project's own (Inspection settings), the ones the run will use.
#[allow(clippy::too_many_arguments)]
pub(in crate::cockpit) fn engine_estimate_block(
    report: &ScanReportView,
    models: Option<&AuditModelsResp>,
    project: Option<&ProjectView>,
    sizes: &SizesState,
    repo_selection: &std::collections::HashMap<String, Vec<String>>,
    selected: usize,
    run_mode: &str,
    backend: ProjectBackend,
    incremental: bool,
    deep_on: bool,
) -> EstimateShown {
    use camerata_ui_core::scan::{
        estimate_mode, estimate_run_cost_by_repo, repo_estimate_line, unknown_rules_repo_line,
        unreadable_repo_line, RunFlags, RunRepoInput,
    };
    // The run reads each stage's effort from the project's limits and refuses to start when one
    // cannot be read (#866): the estimate is not shown then either.
    let efforts = match ProjectView::stage_efforts(project) {
        Ok(e) => e,
        Err(why) => {
            return EstimateShown {
                block: EstimateBlock::Unavailable {
                    sentence: camerata_ui_core::scan::inspection_run::estimate_unavailable(&why),
                    finder_backend: (ProjectFinder::Engine, backend),
                },
                short: "not available".to_string(),
            }
        }
    };
    let priced_models = ScreenModels::of(models, project);
    let run_models = priced_models.run_models();
    let fix_model_name = priced_models.fix_model_name();
    let fix_model_line = camerata_ui_core::scan::inspection_run::fix_model_line(
        &fix_model_name,
        run_models.fix.is_some(),
    );
    let multi_option_selected = report
        .proposed_rules
        .iter()
        .filter(|r| r.options.len() >= 2)
        .count();
    let est_mode = estimate_mode(run_mode, backend).to_string();
    // The figure is at API prices in the mode the engine really runs (GitHub #336); the label
    // says which, with the batch discount only when that mode is batch.
    let basis_line = camerata_ui_core::scan::inspection_run::engine_basis_line(
        camerata_ui_core::scan::priced_mode(&est_mode, backend),
    );
    // Each stage is priced at the effort the run will use for it (#866).
    let flags = RunFlags {
        deep: deep_on,
        backend,
        terse_output: true,
        efforts: camerata_ui_core::scan::RunEfforts::of(&efforts),
    };
    let run_estimate =
        |inputs: &[RunRepoInput]| estimate_run_cost_by_repo(inputs, &est_mode, &run_models, flags);
    // Several repos: one estimate per repo, summed (each repo is chunked and calibrated on its
    // own). One repo, or sizes not back yet: the one-stream estimate.
    let all_sizes: Option<Vec<RepoSizeView>> = sizes.clone().flatten();
    let multi_repo = report.repos.len() > 1;
    let sized: Option<Vec<RepoSizeView>> = if multi_repo { all_sizes } else { None };
    let mut repo_lines: Vec<String> = Vec::new();
    let (tokens, dollars, passes) = match sized {
        Some(sizes) => {
            // A repo is priced only when its rule choice is known: a guessed rule count would
            // put a made-up figure in front of a spend decision.
            let inputs: Vec<RunRepoInput> = sizes
                .iter()
                .filter(|z| z.error.is_none())
                .filter_map(|z| {
                    let ids = repo_selection.get(&z.repo)?;
                    Some(RunRepoInput {
                        repo: z.repo.clone(),
                        code_chars: z.code_chars,
                        files: z.files,
                        selected: ids.len(),
                        multi_option_selected: report
                            .proposed_rules
                            .iter()
                            .filter(|r| r.options.len() >= 2 && ids.contains(&r.id))
                            .count(),
                        routing_groups: 1,
                    })
                })
                .collect();
            let est = run_estimate(&inputs);
            for z in sizes.iter() {
                match (&z.error, est.rows.iter().find(|r| r.repo == z.repo)) {
                    (Some(why), _) => repo_lines.push(unreadable_repo_line(&z.repo, why)),
                    (None, Some(row)) => {
                        repo_lines.push(repo_estimate_line(&z.repo, z.files, z.code_chars, row))
                    }
                    (None, None) => repo_lines.push(unknown_rules_repo_line(&z.repo)),
                }
            }
            (est.tokens, est.dollars, est.passes)
        }
        None => {
            let est = run_estimate(&[RunRepoInput {
                repo: report.repos.first().cloned().unwrap_or_default(),
                code_chars: report.code_chars,
                files: report.files_scanned,
                selected,
                multi_option_selected,
                routing_groups: 1,
            }]);
            (est.tokens, est.dollars, est.passes)
        }
    };
    let dollar_str = if dollars < 0.01 {
        "<$0.01".to_string()
    } else {
        format!("about ${dollars:.2}")
    };
    EstimateShown {
        short: dollar_str.clone(),
        block: EstimateBlock::Engine {
            dollars: dollar_str,
            meta: format!(
                "~{} tokens \u{b7} {passes} pass(es) \u{b7} {selected} rule(s)",
                camerata_ui_core::scan::human_tokens(tokens)
            ),
            repo_lines,
            scope_line: camerata_ui_core::scan::inspection_run::engine_scope_line(incremental),
            basis_line,
            fix_model_line,
            deep_on,
            finder_backend: (ProjectFinder::Engine, backend),
        },
    }
}
