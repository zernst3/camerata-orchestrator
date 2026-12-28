//! The words and rules of the Inspection screen's "This run" block (settings overhaul, work order
//! C): the Checks to run options and the request flags each sends, the Full inspection state for
//! each finder, the Run mode options (Engine finder only), the Agent finder's estimate and the
//! sentence that says it is not available. Pure functions with no rendering framework, so the
//! screen only chooses pixels and a test needs no browser.

use camerata_api_types::project::ProjectFinder;

/// What the "Checks to run" select offers: which of the two kinds of check a run makes. One
/// select, so there is no "untick both" case, and it sends the same two request flags the two
/// checkboxes it replaces did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksToRun {
    /// The security floor, the mechanical linters and the model review. The default.
    All,
    /// The model review only.
    AiOnly,
    /// The security floor and the mechanical linters only. Calls no model, so it costs nothing.
    DeterministicOnly,
}

impl ChecksToRun {
    /// The options in the order the select shows them.
    pub const OPTIONS: [ChecksToRun; 3] = [
        ChecksToRun::All,
        ChecksToRun::AiOnly,
        ChecksToRun::DeterministicOnly,
    ];

    /// The select's option value.
    pub fn value(self) -> &'static str {
        match self {
            ChecksToRun::All => "all",
            ChecksToRun::AiOnly => "ai",
            ChecksToRun::DeterministicOnly => "deterministic",
        }
    }

    /// What a person reads in the select.
    pub fn label(self) -> &'static str {
        match self {
            ChecksToRun::All => "All checks",
            ChecksToRun::AiOnly => "AI review only",
            ChecksToRun::DeterministicOnly => "Deterministic checks only",
        }
    }

    /// The choice a select value names, or the default for anything else.
    pub fn from_value(value: &str) -> ChecksToRun {
        ChecksToRun::OPTIONS
            .into_iter()
            .find(|c| c.value() == value)
            .unwrap_or(ChecksToRun::All)
    }

    /// The two request flags, `(run_ai_review, run_deterministic)`.
    pub fn flags(self) -> (bool, bool) {
        match self {
            ChecksToRun::All => (true, true),
            ChecksToRun::AiOnly => (true, false),
            ChecksToRun::DeterministicOnly => (false, true),
        }
    }

    /// Whether the run makes any model call.
    pub fn uses_a_model(self) -> bool {
        self.flags().0
    }

    /// The one short line beside the select where an operator needs it to act. The long
    /// explanation is the "Checks to run" help topic.
    pub fn inline_line(self) -> Option<&'static str> {
        match self {
            ChecksToRun::DeterministicOnly => Some("Calls no model and costs nothing."),
            ChecksToRun::AiOnly => Some("The security floor and the linters are skipped."),
            ChecksToRun::All => None,
        }
    }
}

/// The estimate line for a run that calls no model, for either finder.
pub const DETERMINISTIC_ONLY_ESTIMATE: &str = "$0, no model calls";

/// How the "Full inspection" control looks for the finder in effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FullInspectionState {
    /// Whether the box shows ticked.
    pub checked: bool,
    /// Whether the operator cannot change it.
    pub locked: bool,
}

/// The one line shown beside the locked box for the Agent finder.
pub const AGENT_FULL_INSPECTION_LINE: &str = "The Agent finder always inspects every file.";

/// The Full inspection box: the Agent finder always inspects every file, so it is ticked and
/// locked; the Engine finder keeps the operator's own tick, free to change.
pub fn full_inspection(finder: ProjectFinder, ticked: bool) -> FullInspectionState {
    match finder {
        ProjectFinder::Agent => FullInspectionState {
            checked: true,
            locked: true,
        },
        ProjectFinder::Engine => FullInspectionState {
            checked: ticked,
            locked: false,
        },
    }
}

/// The choices of the next inspection in one line, for the page: they are made in the settings.
/// `mode` is the run mode in effect, `limit` the spend limit as typed.
pub fn this_run_line(
    finder: ProjectFinder,
    checks: ChecksToRun,
    full_ticked: bool,
    mode: &str,
    limit: &str,
    deep: bool,
) -> String {
    let mut parts = vec![checks.label().to_string()];
    parts.push(if full_inspection(finder, full_ticked).checked {
        "every file".to_string()
    } else {
        "only what changed since the last inspection".to_string()
    });
    if checks != ChecksToRun::DeterministicOnly {
        if finder == ProjectFinder::Engine {
            if let Some((_, label)) = RUN_MODES.iter().find(|(value, _)| *value == mode) {
                parts.push(format!("run mode {label}"));
            }
        }
        parts.push(match super::parse_spend_limit(limit) {
            Ok(None) => "no spend limit".to_string(),
            Ok(Some(_)) => format!("spend limit ${}", limit.trim().trim_start_matches('$')),
            Err(_) => format!("spend limit \u{201c}{}\u{201d}", limit.trim()),
        });
        if deep {
            parts.push("deep security review".to_string());
        }
    }
    parts.join(", ")
}

/// The request's `incremental` flag. Always false for the Agent finder, whatever the box held
/// before the finder changed, because the Agent finder refuses an incremental run.
pub fn incremental_flag(finder: ProjectFinder, ticked: bool) -> bool {
    !full_inspection(finder, ticked).checked
}

/// The Run mode options (Engine finder only): the value the request carries and what a person
/// reads. Every mode runs as a saved job; the mode decides how the model is called.
pub const RUN_MODES: [(&str, &str); 5] = [
    ("auto", "Default (batch on the API backend, else parallel)"),
    ("parallel", "Parallel (real time)"),
    ("sequential", "Sequential (real time, slower, gentlest)"),
    ("job", "Large inspection (same as Default)"),
    ("batch", "Batch (half price, API key required)"),
];

/// The Engine finder's one line under "Run mode".
pub const RUN_MODE_INLINE_LINE: &str =
    "Every inspection is saved, so Run what remains can finish it.";

/// The sentence when the Agent finder has no estimate. Always followed by the reason.
pub const AGENT_ESTIMATE_UNAVAILABLE: &str = "Estimate not available for the Agent finder";

/// "Estimate not available for the Agent finder. <reason>".
pub fn agent_estimate_unavailable(reason: &str) -> String {
    let reason = reason.trim();
    if reason.is_empty() {
        format!("{AGENT_ESTIMATE_UNAVAILABLE}.")
    } else {
        format!("{AGENT_ESTIMATE_UNAVAILABLE}. {reason}")
    }
}

/// The Engine finder's estimate when it cannot be shown, with the reason: a saved limit the run
/// reads (each stage's effort, #866) cannot be read, so the run would refuse to start.
pub const ESTIMATE_UNAVAILABLE: &str = "Estimate not available";

/// The sentence for [`ESTIMATE_UNAVAILABLE`], with the reason after it.
pub fn estimate_unavailable(reason: &str) -> String {
    let reason = reason.trim();
    if reason.is_empty() {
        format!("{ESTIMATE_UNAVAILABLE}.")
    } else {
        format!("{ESTIMATE_UNAVAILABLE}. {reason}")
    }
}

/// One repository's Agent finder figures, as the preflight route sends them.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentRepoFigure {
    pub repo: String,
    pub pieces: usize,
    pub joints_calls: usize,
    pub expected_usd: f64,
    pub low_usd: f64,
    pub high_usd: f64,
    /// The Finder model has too few recorded runs for a fit of its own, so the figure is less
    /// certain (`camerata_ui_core::scan::AgentFinderEstimate::less_certain`).
    pub less_certain: bool,
    /// The registry has no prices for the Finder model, so the figure uses the default finder
    /// model's prices.
    pub default_prices: bool,
    /// This repository's share of the group review, the rule fit judge, the duplicate check and
    /// its fix stage (#891), priced by the run estimate's arithmetic over the sites it expects
    /// for the files read ([`super::agent_later_stages`]). `None` when the stage could not be
    /// priced (its model has no list price, or the repository's rule choice is not known yet):
    /// the screen then says the stage is not in the figure, never that it is free.
    pub group_review_usd: Option<f64>,
    pub rule_fit_usd: Option<f64>,
    pub duplicate_check_usd: Option<f64>,
    pub fix_usd: Option<f64>,
    /// This repository's share of the clone judge. `None` when no clone rule is selected, so it
    /// does not run; `Some(None)` when its model has no list price.
    pub clone_judge_usd: Option<Option<f64>>,
}

impl AgentRepoFigure {
    /// Every part of this repository's share, as [`run_figure`] adds them.
    fn parts(&self) -> Vec<Option<f64>> {
        let mut parts = vec![
            Some(self.expected_usd),
            self.group_review_usd,
            self.rule_fit_usd,
            self.duplicate_check_usd,
            self.fix_usd,
        ];
        parts.extend(self.clone_judge_usd);
        parts
    }
}

/// The Agent finder's estimate as the screen shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentEstimateText {
    /// "Estimated cost".
    pub label: &'static str,
    /// "about $4.20".
    pub value: String,
    /// "Priced for Claude Opus 5.5 at its API prices." ([`agent_model_line`]), with the sentence
    /// that the figure is less certain when few recorded inspections used that model.
    pub model_line: String,
    /// The fix stage's model as the server reported it for the run ([`fix_model_line`]): "Fix
    /// stage on Claude Haiku 5.5." A fix model with no list price says "not priced", and a model
    /// the server did not report says the model is unknown and prices no fix stage.
    pub fix_model_line: String,
    /// "3 pieces, 1 joints call".
    pub calls: String,
    /// What the figure holds, stage by stage: "Finder stage about $4.20, group review about $0.31,
    /// rule fit judge about $0.05, duplicate check about $0.02, fix stage about $0.85." A stage
    /// that could not be priced says "not priced".
    pub stages: String,
    /// The line that names what the figure leaves out: the stages it cannot price.
    pub extra: String,
    /// What the figure is priced on ([`AGENT_ESTIMATE_BASIS`]).
    pub basis: &'static str,
    /// One line for each repository, only when there are several.
    pub repo_lines: Vec<String>,
}

/// The label over the Agent finder's figure.
pub const AGENT_ESTIMATE_LABEL: &str = "Estimated cost";

/// The sentence for a stage after the finder that could not be priced (#891).
pub fn agent_stage_not_priced(stage: &str) -> String {
    format!(
        "The {stage} is not in the figure: its model has no list price or the rules are not chosen yet."
    )
}

/// The sentence for the fix stage when the server did not report its model: no fix-stage price,
/// and the line says why. Fail closed, never a guessed model or a dollar figure.
pub const AGENT_FIX_MODEL_UNKNOWN: &str =
    "The fix stage is not in the figure: its model is unknown.";

/// What the Agent finder's figure is priced on (GitHub #336).
pub const AGENT_ESTIMATE_BASIS: &str =
    "At API prices. The finder stage is not batched: each piece is a live conversation.";

/// What the Engine finder's figure is priced on (GitHub #336), for the mode it is priced in
/// ([`super::priced_mode`]): API prices with prompt caching, and the batch discount exactly when
/// the mode is batch.
pub fn engine_basis_line(priced_mode: &str) -> &'static str {
    if priced_mode == "batch" {
        "At API prices with prompt caching. The batch discount is applied: the scan is half price."
    } else {
        "At API prices with prompt caching. The run is real time, so the scan is full price."
    }
}

/// What the estimate block shows for the Agent finder.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEstimateView {
    Figure(AgentEstimateText),
    /// The whole sentence, reason included. No dollar figure.
    Unavailable(String),
}

fn money(usd: f64) -> String {
    if usd < 0.01 {
        "<$0.01".to_string()
    } else {
        format!("${usd:.2}")
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub use camerata_api_types::inspection_estimate::EstimateKind;

/// The rules the clone judge runs for (the check's own list, `camerata_checks::clone_rules`).
pub const CLONE_RULE_IDS: [&str; 3] = [
    "ARCH-SINGLE-SOURCE-LOGIC-1",
    "ARCH-NAMING-ONE-CONCEPT-1",
    "UI-SHARED-PRIMITIVE-1",
];

/// What a run is expected to cost before it starts: one sum, which the screen, the pre-flight and
/// the command line all read, so they show one number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunFigure {
    /// The parts that can be priced, added up, in US dollars.
    pub usd: f64,
    /// Whether that is the figure, its lower bound, or nothing.
    pub kind: EstimateKind,
}

/// Add up the parts of a run. `None` is a part that cannot be known: a model with no list price or
/// a repository that could not be read. It is never counted as nothing.
pub fn run_figure(parts: impl IntoIterator<Item = Option<f64>>) -> RunFigure {
    let mut usd = 0.0;
    let mut unknown = false;
    let mut known = false;
    for part in parts {
        match part {
            Some(part) => {
                usd += part;
                known = true;
            }
            None => unknown = true,
        }
    }
    let kind = match (known, unknown) {
        (true, false) => EstimateKind::Known,
        (true, true) if usd >= 0.005 => EstimateKind::AtLeast,
        _ => EstimateKind::NotKnown,
    };
    RunFigure { usd, kind }
}

impl RunFigure {
    /// "about $4.20", "less than $0.01", "at least $4.20" or "not known".
    pub fn words(&self) -> String {
        match self.kind {
            EstimateKind::Known if self.usd < 0.01 => "less than $0.01".to_string(),
            EstimateKind::Known => format!("about ${:.2}", self.usd),
            EstimateKind::AtLeast => format!("at least ${:.2}", self.usd),
            EstimateKind::NotKnown => "not known".to_string(),
        }
    }
}

/// The Agent finder's estimate from the repositories whose figures came back. `unreadable` names
/// the repositories that could not be read, each with its reason; they are not in the figure and
/// the lines say so. With no figure at all the answer is [`AgentEstimateView::Unavailable`].
pub fn agent_estimate_view(
    figures: &[AgentRepoFigure],
    unreadable: &[(String, String)],
    finder_model: &str,
    fix_model: &str,
) -> AgentEstimateView {
    if figures.is_empty() {
        let reason = match unreadable.first() {
            Some((repo, why)) => format!("{repo} could not be read: {why}"),
            None => "No repository size came back.".to_string(),
        };
        return AgentEstimateView::Unavailable(agent_estimate_unavailable(&reason));
    }
    let finder: f64 = figures.iter().map(|f| f.expected_usd).sum();
    // A stage is priced when every repository's share of it is.
    let group_review: Option<f64> = figures.iter().map(|f| f.group_review_usd).sum();
    let rule_fit: Option<f64> = figures.iter().map(|f| f.rule_fit_usd).sum();
    let duplicate_check: Option<f64> = figures.iter().map(|f| f.duplicate_check_usd).sum();
    let fix: Option<f64> = figures.iter().map(|f| f.fix_usd).sum();
    let clone_judge: Option<Option<f64>> = figures
        .iter()
        .any(|f| f.clone_judge_usd.is_some())
        .then(|| {
            figures
                .iter()
                .filter_map(|f| f.clone_judge_usd)
                .sum::<Option<f64>>()
        });
    // A repository that could not be read is a part that cannot be known.
    let figure = run_figure(
        figures
            .iter()
            .flat_map(AgentRepoFigure::parts)
            .chain(unreadable.iter().map(|_| None)),
    );
    let pieces: usize = figures.iter().map(|f| f.pieces).sum();
    let joints: usize = figures.iter().map(|f| f.joints_calls).sum();
    let stage =
        |usd: Option<f64>| usd.map_or("not priced".to_string(), |v| format!("about {}", money(v)));
    let mut extra: Vec<String> = Vec::new();
    for (usd, stage) in [
        (group_review, "group review"),
        (rule_fit, "rule fit judge"),
        (duplicate_check, "duplicate check"),
    ] {
        if usd.is_none() {
            extra.push(agent_stage_not_priced(stage));
        }
    }
    if clone_judge == Some(None) {
        extra.push(agent_stage_not_priced("clone judge"));
    }
    if fix.is_none() {
        if fix_model.trim().is_empty() {
            extra.push(AGENT_FIX_MODEL_UNKNOWN.to_string());
        } else {
            extra.push(agent_stage_not_priced("fix stage"));
        }
    }
    let mut repo_lines = Vec::new();
    if figures.len() + unreadable.len() > 1 {
        for f in figures {
            repo_lines.push(format!(
                "{}: {}, {}",
                f.repo,
                run_figure(f.parts()).words(),
                plural(f.pieces, "piece", "pieces")
            ));
        }
        for (repo, why) in unreadable {
            repo_lines.push(super::unreadable_repo_line(repo, why));
        }
    }
    AgentEstimateView::Figure(AgentEstimateText {
        label: AGENT_ESTIMATE_LABEL,
        value: figure.words(),
        model_line: agent_model_line(
            finder_model,
            figures.iter().any(|f| f.less_certain),
            figures.iter().any(|f| f.default_prices),
        ),
        fix_model_line: fix_model_line(fix_model, fix.is_some()),
        calls: format!(
            "{}, {}",
            plural(pieces, "piece", "pieces"),
            plural(joints, "joints call", "joints calls")
        ),
        stages: format!(
            "Finder stage about {}, group review {}, rule fit judge {}, duplicate check {}, fix \
             stage {}{}.",
            money(finder),
            stage(group_review),
            stage(rule_fit),
            stage(duplicate_check),
            stage(fix),
            clone_judge.map_or_else(String::new, |usd| format!(", clone judge {}", stage(usd)))
        ),
        extra: extra.join(" "),
        basis: AGENT_ESTIMATE_BASIS,
        repo_lines,
    })
}

/// The line naming the fix stage's model, as the server reported it for the run. A fix model
/// with no list price is named as not priced, never shown as $0.00. When the server did not
/// report the model (blank), the line says the model is unknown and prices no fix stage.
pub fn fix_model_line(fix_model: &str, priced: bool) -> String {
    let name = fix_model.trim();
    if name.is_empty() {
        return "Fix stage model unknown, so the fix stage is not priced.".to_string();
    }
    if priced {
        format!("Fix stage on {name}.")
    } else {
        format!("Fix stage on {name} is not priced.")
    }
}

/// The inline line that names the model the figure is priced for (GitHub #693, #715): the token
/// use fitted on recorded inspections, priced at that model's API prices. When few recorded
/// inspections used the model (`less_certain`), the figure is fitted on the inspections of every
/// model and the line says it is less certain. A model with no known prices (`default_prices`) is
/// always such a model, and its one sentence says both (#614).
pub fn agent_model_line(finder_model: &str, less_certain: bool, default_prices: bool) -> String {
    if default_prices {
        return agent_unpriced_line(finder_model);
    }
    let base = format!("Priced for {finder_model} at its API prices.");
    if less_certain {
        format!("{base} {AGENT_ESTIMATE_LESS_CERTAIN}")
    } else {
        base
    }
}

/// The one sentence for a Finder model with no known prices: it has no fit of its own either, so
/// the figure is the fit of every model's recorded inspections at the default Finder model's
/// prices.
pub fn agent_unpriced_line(finder_model: &str) -> String {
    format!(
        "No prices are known for {finder_model} and few recorded inspections used it, so this \
         figure is less certain: it is fitted on the recorded inspections of every model and \
         priced at the default Finder model's API prices."
    )
}

/// The sentence the Agent finder's estimate adds when few recorded inspections used the Finder
/// model.
pub const AGENT_ESTIMATE_LESS_CERTAIN: &str =
    "Less certain for this model: few recorded inspections used it, so the figure is fitted on the recorded inspections of every model.";

/// The Engine finder's scope line under its estimate: what the figure is priced over.
pub fn engine_scope_line(incremental: bool) -> &'static str {
    if incremental {
        "Priced over every file. An incremental inspection usually costs less."
    } else {
        "Priced over every file."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn figure(repo: &str, pieces: usize, joints: usize, usd: f64) -> AgentRepoFigure {
        AgentRepoFigure {
            clone_judge_usd: None,
            repo: repo.to_string(),
            pieces,
            joints_calls: joints,
            expected_usd: usd,
            low_usd: usd * 0.6,
            high_usd: usd * 1.8,
            less_certain: false,
            default_prices: false,
            group_review_usd: Some(0.3),
            rule_fit_usd: Some(0.05),
            duplicate_check_usd: Some(0.02),
            fix_usd: Some(0.5),
        }
    }

    #[test]
    fn the_three_checks_send_the_same_flag_pairs_the_two_checkboxes_did() {
        assert_eq!(ChecksToRun::All.flags(), (true, true));
        assert_eq!(ChecksToRun::AiOnly.flags(), (true, false));
        assert_eq!(ChecksToRun::DeterministicOnly.flags(), (false, true));
        // Never the pair that was coerced back to both.
        for c in ChecksToRun::OPTIONS {
            assert_ne!(c.flags(), (false, false), "{c:?}");
            assert_eq!(ChecksToRun::from_value(c.value()), c);
        }
        assert_eq!(ChecksToRun::from_value("anything else"), ChecksToRun::All);
        assert!(!ChecksToRun::DeterministicOnly.uses_a_model());
        assert!(ChecksToRun::All.uses_a_model());
    }

    #[test]
    fn full_inspection_is_locked_on_for_the_agent_finder_and_free_for_the_engine() {
        let agent = full_inspection(ProjectFinder::Agent, false);
        assert!(agent.checked && agent.locked);
        let engine_off = full_inspection(ProjectFinder::Engine, false);
        assert!(!engine_off.checked && !engine_off.locked);
        let engine_on = full_inspection(ProjectFinder::Engine, true);
        assert!(engine_on.checked && !engine_on.locked);
    }

    #[test]
    fn the_request_is_never_incremental_for_the_agent_finder_whatever_the_box_holds() {
        assert!(!incremental_flag(ProjectFinder::Agent, false));
        assert!(!incremental_flag(ProjectFinder::Agent, true));
        assert!(incremental_flag(ProjectFinder::Engine, false));
        assert!(!incremental_flag(ProjectFinder::Engine, true));
    }

    /// #891 with #1357: the Agent finder's figure is the finder stage, the group review, the
    /// rule fit judge, the duplicate check and the fix stage, so nothing is left to name as extra.
    #[test]
    fn the_agent_estimate_prices_every_stage_after_the_finder_and_leaves_nothing_out() {
        let AgentEstimateView::Figure(text) = agent_estimate_view(
            &[figure("acme/api", 3, 1, 4.2)],
            &[],
            "Claude Opus 5.5",
            "Claude Haiku 5.5",
        ) else {
            panic!("a figure was given");
        };
        assert_eq!(text.label, "Estimated cost");
        assert_eq!(text.value, "about $5.07");
        assert_eq!(
            text.stages,
            "Finder stage about $4.20, group review about $0.30, rule fit judge about $0.05, \
             duplicate check about $0.02, fix stage about $0.50."
        );
        // The figure is priced for the chosen model, and the screen names it. No range is shown.
        assert_eq!(
            text.model_line,
            "Priced for Claude Opus 5.5 at its API prices."
        );
        assert_eq!(text.fix_model_line, "Fix stage on Claude Haiku 5.5.");
        assert!(!text.model_line.contains("most likely"));
        assert_eq!(text.calls, "3 pieces, 1 joints call");
        assert_eq!(text.extra, "", "every stage is in the figure");
        assert!(text.repo_lines.is_empty(), "one repository needs no list");
        // The finder's own words, never the engine's. The rule fit judge is an agent finder
        // stage, so its name is taken out before the engine's words are looked for.
        let all =
            format!("{} {} {}", text.value, text.calls, text.stages).replace("rule fit judge", "");
        for engine_word in ["token", "pass", "rule"] {
            assert!(!all.contains(engine_word), "{engine_word}: {all}");
        }
    }

    /// Spend guard: a fix model with no list price is named as not priced, never $0.00; a
    /// missing model says it is unknown and prices no fix stage.
    #[test]
    fn an_unpriced_fix_model_line_says_not_priced() {
        assert_eq!(
            fix_model_line("Claude Opus 5.5", false),
            "Fix stage on Claude Opus 5.5 is not priced."
        );
        assert_eq!(
            fix_model_line("", true),
            "Fix stage model unknown, so the fix stage is not priced."
        );
    }

    /// Fail closed: a missing fix model on the Agent figure says the model is unknown and the
    /// fix stage is not in the figure, never guessed.
    #[test]
    fn a_missing_fix_model_says_unknown_and_is_left_out_of_the_agent_figure() {
        let mut unpriced = figure("acme/api", 3, 1, 4.2);
        unpriced.fix_usd = None;
        let AgentEstimateView::Figure(text) =
            agent_estimate_view(&[unpriced], &[], "Claude Opus 5.5", "")
        else {
            panic!("a figure was given");
        };
        assert_eq!(
            text.fix_model_line,
            "Fix stage model unknown, so the fix stage is not priced."
        );
        assert!(
            text.stages.contains("fix stage not priced"),
            "{}",
            text.stages
        );
        assert!(
            text.extra.contains(AGENT_FIX_MODEL_UNKNOWN),
            "{}",
            text.extra
        );
        assert_eq!(text.value, "at least $4.57");
    }

    /// #891: a stage after the finder that could not be priced is named as not priced and left
    /// out of the figure, never shown as free.
    #[test]
    fn a_later_stage_that_cannot_be_priced_is_named_and_left_out_never_free() {
        let mut unpriced = figure("acme/api", 3, 1, 4.2);
        unpriced.group_review_usd = None;
        let AgentEstimateView::Figure(text) = agent_estimate_view(
            &[unpriced, figure("acme/web", 1, 0, 1.0)],
            &[],
            "Claude Opus 5.5",
            "Claude Haiku 5.5",
        ) else {
            panic!("a figure was given");
        };
        // 4.2 + 0.07 + 0.5 and 1.0 + 0.3 + 0.07 + 0.5: the unpriced share is not counted.
        assert_eq!(text.value, "at least $6.64");
        assert!(
            text.stages.contains("group review not priced"),
            "{}",
            text.stages
        );
        assert!(
            text.stages.contains("fix stage about $1.00"),
            "{}",
            text.stages
        );
        assert!(
            text.extra
                .starts_with("The group review is not in the figure: its model has no list price"),
            "{}",
            text.extra
        );
        assert_eq!(text.repo_lines[0], "acme/api: at least $4.77, 3 pieces");
        assert_eq!(text.repo_lines[1], "acme/web: about $1.87, 1 piece");
    }

    /// A rule fit judge or a duplicate check whose model has no list price is named and left out.
    #[test]
    fn an_unpriced_rule_fit_judge_or_duplicate_check_is_named_never_free() {
        let mut unpriced = figure("acme/api", 3, 1, 4.2);
        unpriced.rule_fit_usd = None;
        unpriced.duplicate_check_usd = None;
        let AgentEstimateView::Figure(text) =
            agent_estimate_view(&[unpriced], &[], "Claude Opus 5.5", "Claude Haiku 5.5")
        else {
            panic!("a figure was given");
        };
        assert_eq!(text.value, "at least $5.00");
        assert!(
            text.stages
                .contains("rule fit judge not priced, duplicate check not priced"),
            "{}",
            text.stages
        );
        assert_eq!(
            text.extra,
            format!(
                "{} {}",
                agent_stage_not_priced("rule fit judge"),
                agent_stage_not_priced("duplicate check")
            )
        );
    }

    /// GitHub #715: a Finder model with too few recorded runs of its own is priced on the runs of
    /// every model, and the line says in plain words that the figure is less certain.
    #[test]
    fn the_agent_estimate_says_when_its_figure_is_less_certain_for_the_model() {
        let mut less = figure("acme/api", 3, 1, 4.2);
        less.less_certain = true;
        let AgentEstimateView::Figure(text) = agent_estimate_view(
            &[figure("acme/web", 1, 0, 1.0), less],
            &[],
            "Claude Opus 5.5",
            "Claude Haiku 5.5",
        ) else {
            panic!("a figure was given");
        };
        assert_eq!(
            text.model_line,
            "Priced for Claude Opus 5.5 at its API prices. Less certain for this model: few recorded inspections used it, so the figure is fitted on the recorded inspections of every model."
        );
    }

    /// GitHub #336: every estimate label shows its basis. API prices always, the batch discount
    /// exactly when the run is priced as a batch, and never command line prices.
    #[test]
    fn each_estimate_says_it_is_at_api_prices_and_names_the_batch_discount_only_for_batch() {
        let batch = engine_basis_line("batch");
        assert!(batch.contains("API prices"), "{batch}");
        assert!(batch.contains("prompt caching"), "{batch}");
        assert!(batch.contains("batch discount"), "{batch}");
        assert!(batch.contains("half price"), "{batch}");
        for real_time in ["parallel", "sequential"] {
            let line = engine_basis_line(real_time);
            assert!(line.contains("API prices"), "{line}");
            assert!(line.contains("prompt caching"), "{line}");
            assert!(!line.contains("batch discount"), "{line}");
            assert!(!line.contains("half price"), "{line}");
        }
        let AgentEstimateView::Figure(text) = agent_estimate_view(
            &[figure("acme/api", 3, 1, 4.2)],
            &[],
            "Claude Opus 5.5",
            "Claude Haiku 5.5",
        ) else {
            panic!("a figure was given");
        };
        assert!(text.basis.contains("API prices"), "{}", text.basis);
        assert!(text.basis.contains("not batched"), "{}", text.basis);
        for line in [batch, engine_basis_line("parallel"), text.basis] {
            assert!(
                !line.to_lowercase().contains("command line price"),
                "{line}"
            );
        }
    }

    #[test]
    fn several_repositories_add_up_and_each_unreadable_one_is_named() {
        let AgentEstimateView::Figure(text) = agent_estimate_view(
            &[figure("acme/api", 1, 0, 2.0), figure("acme/web", 2, 1, 3.0)],
            &[("acme/old".to_string(), "no local folder set".to_string())],
            "Claude Opus 5.5",
            "Claude Haiku 5.5",
        ) else {
            panic!("figures were given");
        };
        assert_eq!(text.value, "at least $6.74");
        assert_eq!(text.calls, "3 pieces, 1 joints call");
        assert_eq!(text.repo_lines.len(), 3, "{:?}", text.repo_lines);
        assert!(text.repo_lines[2].contains("acme/old"));
        assert!(text.repo_lines[2].contains("not in this estimate"));
    }

    #[test]
    fn with_no_figure_the_sentence_is_all_there_is_and_no_dollar_figure_is_made_up() {
        let AgentEstimateView::Unavailable(text) =
            agent_estimate_view(&[], &[], "Claude Opus 5.5", "Claude Haiku 5.5")
        else {
            panic!("no figure");
        };
        assert!(text.starts_with("Estimate not available for the Agent finder"));
        assert!(!text.contains('$'), "{text}");
        let AgentEstimateView::Unavailable(why) = agent_estimate_view(
            &[],
            &[("acme/api".to_string(), "no local folder set".to_string())],
            "Claude Opus 5.5",
            "Claude Haiku 5.5",
        ) else {
            panic!("no figure");
        };
        assert!(
            why.contains("acme/api") && why.contains("no local folder set"),
            "{why}"
        );
        assert_eq!(
            agent_estimate_unavailable(""),
            "Estimate not available for the Agent finder."
        );
    }

    #[test]
    fn deterministic_only_costs_nothing_and_says_so() {
        assert_eq!(DETERMINISTIC_ONLY_ESTIMATE, "$0, no model calls");
        assert!(ChecksToRun::DeterministicOnly.inline_line().is_some());
        assert!(ChecksToRun::All.inline_line().is_none());
    }

    #[test]
    fn no_word_here_has_a_dash_a_serial_comma_or_the_retired_verb() {
        let mut words: Vec<String> = vec![
            AGENT_FULL_INSPECTION_LINE.to_string(),
            RUN_MODE_INLINE_LINE.to_string(),
            AGENT_ESTIMATE_UNAVAILABLE.to_string(),
            AGENT_ESTIMATE_LABEL.to_string(),
            agent_stage_not_priced("rule fit judge"),
            fix_model_line("Claude Haiku 5.5", true),
            fix_model_line("Claude Haiku 5.5", false),
            fix_model_line("", true),
            AGENT_FIX_MODEL_UNKNOWN.to_string(),
            agent_stage_not_priced("group review"),
            AGENT_ESTIMATE_BASIS.to_string(),
            engine_basis_line("batch").to_string(),
            engine_basis_line("parallel").to_string(),
            DETERMINISTIC_ONLY_ESTIMATE.to_string(),
            engine_scope_line(true).to_string(),
            engine_scope_line(false).to_string(),
        ];
        for c in ChecksToRun::OPTIONS {
            words.push(c.label().to_string());
            words.extend(c.inline_line().map(str::to_string));
        }
        words.extend(RUN_MODES.iter().map(|(_, l)| (*l).to_string()));
        for w in words {
            assert!(!w.contains(['\u{2013}', '\u{2014}']), "{w}");
            assert!(!w.contains(", and "), "{w}");
            assert!(!w.to_lowercase().contains("audit"), "{w}");
        }
    }

    #[test]
    fn this_run_in_one_line_says_what_will_be_sent() {
        use ChecksToRun::{All, DeterministicOnly};
        use ProjectFinder::{Agent, Engine};
        assert_eq!(
            this_run_line(Agent, All, false, "parallel", " 25 ", false),
            "All checks, every file, spend limit $25"
        );
        assert_eq!(
            this_run_line(Engine, All, false, "parallel", "", true),
            "All checks, only what changed since the last inspection, run mode Parallel (real \
             time), no spend limit, deep security review"
        );
        assert_eq!(
            this_run_line(Engine, DeterministicOnly, true, "auto", "25", true),
            "Deterministic checks only, every file",
            "a run that calls no model spends nothing"
        );
        assert!(
            this_run_line(Agent, All, false, "auto", "a lot", false).contains("a lot"),
            "a limit that is no number is not called no limit"
        );
    }
}
