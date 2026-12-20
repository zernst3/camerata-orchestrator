//! The client-engagement lock: client work runs only on the Anthropic commercial API, and a
//! client's own tooling (code that builds or runs the client's repository) is never executed
//! unless the operator opted in for that engagement.
//!
//! # What a client engagement is
//!
//! A flag on the inspection setup: `Project::client_engagement` in the app (on for every new,
//! imported or legacy project until the operator turns it off), and `camerata inspect`'s default
//! (turned off only by `--internal`, the maintainer's own development). It is the one input every
//! decision here takes.
//!
//! # The backend lock (MASTER-SEQUENCE 22a, hardening H2 item 1)
//!
//! A client engagement refuses, before any file is read or any model is called:
//! - the `cli` backend (the operator's personal Claude Code subscription, consumer terms), and
//! - any model that is not a first-party Anthropic API model, which is how an OpenRouter model
//!   (`deepseek/deepseek-chat`, `anthropic/claude-sonnet-4`, `qwen/qwen3-coder:free`) would
//!   reach client code.
//!
//! The check is an allowlist on the model id's SHAPE ([`is_anthropic_api_model`]), not a lookup
//! in the model registry: the registry only knows the OpenRouter catalog once it has been
//! fetched, so a registry-based check would let an OpenRouter id through whenever that cache is
//! empty. Every Anthropic API model id starts with `claude-` and carries no `/` or `:`; every
//! OpenRouter id carries a `/` (vendor prefix).
//!
//! # The tooling lock (hardening H2 item 2)
//!
//! [`client_tooling_allowed`] decides whether a step that EXECUTES the client's code may run.
//! Today two such steps exist: the `cargo clippy` scan preview (it compiles the crate, which runs
//! the repository's `build.rs` scripts and procedural macros and honours its
//! `.cargo/config.toml`, including a `rustc-wrapper`), and the governed dev loop's layer-2 checks
//! (`cargo test`, `npm` scripts, `.camerata/checks.toml` shell commands). Every other inspection
//! step reads the repository as data. See `scan_tools::ScanTool::executes_repo_code`.

use serde::{Deserialize, Serialize};

use crate::llm::ProjectBackend;

/// True when `model` is a first-party Anthropic API model id (`claude-sonnet-5`,
/// `claude-haiku-4-5-20251001`). False for every OpenRouter id (`vendor/model`, `vendor/model:free`)
/// and for an empty id. See the module docs for why this is an allowlist on the id's shape.
pub fn is_anthropic_api_model(model: &str) -> bool {
    camerata_api_types::project::is_anthropic_model_id(model)
}

/// The reason a client engagement must not run with `backend` and `models` (each a
/// `(role, model id)` pair, e.g. from [`crate::cost_cap::models_the_run_will_use`]), or `None`
/// when it may. A run that is not a client engagement is never refused here.
///
/// The text names what was refused and why; callers append the fix for their own surface (a
/// command-line flag, an app setting).
pub fn refusal(
    client_engagement: bool,
    backend: ProjectBackend,
    models: &[(String, String)],
) -> Option<String> {
    if !client_engagement {
        return None;
    }
    if backend == ProjectBackend::Cli {
        return Some(
            "This is a client engagement, so it runs only on the Anthropic API under Anthropic's \
             commercial terms. The `cli` backend (the Claude Code subscription) is refused for \
             client work. Nothing was read and no model was called."
                .to_string(),
        );
    }
    let refused: Vec<String> = models
        .iter()
        .filter(|(_, model)| !is_anthropic_api_model(model))
        .map(|(role, model)| format!("{role} is set to `{model}`"))
        .collect();
    if refused.is_empty() {
        return None;
    }
    Some(format!(
        "This is a client engagement, so every model must be an Anthropic API model (an id \
         starting with `claude-`). OpenRouter and other providers are refused for client work: {}. \
         Nothing was read and no model was called.",
        refused.join("; ")
    ))
}

/// Why [`refusal_for_run_models`] refused, so each resume caller words the fix that fits
/// (#885): a refused backend or model, or the rule index the run keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunModelsRefusal {
    /// The backend or a model is not allowed for client work. The text says which; the caller
    /// adds what to change on its surface.
    Models(String),
    /// The agent finder's rule index is on for the run being resumed ([`RULE_INDEX_REASON`]).
    RuleIndex,
}

impl RunModelsRefusal {
    /// The refusal as the operator reads it on a resume: a model refusal followed by
    /// `model_fix`, or [`RULE_INDEX_REASON`] followed by `rule_index_fix`, each the caller's own
    /// words for its surface. The rule index fix is a resume's: the run keeps the setting it
    /// started with, so the fresh start's "set Rule index to Off" in [`RULE_INDEX_REFUSAL`] would
    /// send the operator to a setting that is already Off, or on the Engine finder, on this path (with
    /// it On the lock at the start of the job refuses first), and the model fix would be wrong too.
    pub fn worded(&self, model_fix: &str, rule_index_fix: &str) -> String {
        match self {
            Self::Models(why) => format!("{why} {model_fix}"),
            Self::RuleIndex => format!("{RULE_INDEX_REASON} {rule_index_fix}"),
        }
    }
}

/// The reason a client engagement must not run with `backend` and the models `controls` hold
/// RIGHT NOW, or `None`. [`models_a_scan_may_use`] checks the picks before the run opens; a
/// resume swaps in the models the saved run started on after that check, so it asks this
/// once more on the controls it will actually run with, before any model call. Models are
/// checked first; the rule index only when every model is allowed.
pub fn refusal_for_run_models(
    client_engagement: bool,
    backend: ProjectBackend,
    model: Option<&str>,
    calibration_model: Option<&str>,
    deep: bool,
    selected_rule_ids: &[&str],
    controls: &crate::cost_cap::RunControls,
) -> Option<RunModelsRefusal> {
    let models = crate::cost_cap::models_the_run_will_use(
        model,
        calibration_model,
        deep,
        selected_rule_ids,
        controls,
    );
    if let Some(why) = refusal(client_engagement, backend, &models) {
        return Some(RunModelsRefusal::Models(why));
    }
    rule_index_refusal(client_engagement, controls).map(|_| RunModelsRefusal::RuleIndex)
}

/// The refusal of the agent finder's rule index (#787) on a client engagement, or `None`. The
/// index is experimental: it changes what the finder reads, and it stays on internal runs until
/// graded runs show it finds as much as the whole checklist. Only an agent finder run with the
/// setting on is refused; the engine never reads the checklist. For a fresh start the text names the
/// fix on both surfaces, so a caller appends nothing; a resume swaps in its own fix instead
/// ([`RunModelsRefusal::worded`]).
pub fn rule_index_refusal(
    client_engagement: bool,
    controls: &crate::cost_cap::RunControls,
) -> Option<String> {
    let on = controls.finder == crate::ai_audit::agent_finder::FinderChoice::Agent
        && controls.review.finder_rule_index;
    (client_engagement && on).then(|| RULE_INDEX_REFUSAL.to_string())
}

/// Why a client engagement refuses the rule index, without a fix: [`RULE_INDEX_REFUSAL`] adds the
/// fresh start's fix and a resume adds its own ([`RunModelsRefusal::worded`]). It starts with
/// the prefix the desktop matches.
pub const RULE_INDEX_REASON: &str = "This is a client engagement, so the agent finder's rule \
     index is refused: it is experimental and stays on internal runs until graded runs show it \
     finds as much as the whole checklist. Nothing was read and no model was called.";

/// What the app tells the operator to change when a cockpit resume is refused for the rule
/// index (#885): the run keeps the setting it started with, so only a new inspection or the
/// engagement can change it.
pub const APP_RESUME_RULE_INDEX_FIX: &str = "The run being resumed keeps the rule index it \
     started with (on). Start a new inspection with Rule index Off, or turn off Client engagement \
     if this is your own development and not client work.";

/// What [`rule_index_refusal`] says: [`RULE_INDEX_REASON`] and the fresh start's fix. It starts
/// with the prefix the desktop matches.
pub const RULE_INDEX_REFUSAL: &str = "This is a client engagement, so the agent finder's rule \
     index is refused: it is experimental and stays on internal runs until graded runs show it \
     finds as much as the whole checklist. Nothing was read and no model was called. Set Rule \
     index to Off in Inspection settings (on the command line, leave out --finder-rule-index), \
     or turn off Client engagement if this is your own development and not client work.";

/// Every model a scan may use, by role, for the lock to check BEFORE the scan starts: the
/// models the run's own `controls` will call (the scan, calibration, group review, fix, duplicate
/// check, the finder when it is the agent finder, and the deep tier when it is on), plus the
/// clone judge (always included, because which rules are selected is only known once files have
/// been read, and the lock must decide before that). They come from `models_the_run_will_use`,
/// so the models checked are the models called.
pub fn models_a_scan_may_use(
    model: Option<&str>,
    calibration_model: Option<&str>,
    deep: bool,
    controls: &crate::cost_cap::RunControls,
) -> Vec<(String, String)> {
    crate::cost_cap::models_the_run_will_use(
        model,
        calibration_model,
        deep,
        camerata_checks::clone_rules::RULE_IDS,
        controls,
    )
}

/// Whether a step that executes the client's own code (builds it, runs its scripts or tests)
/// may run: always outside a client engagement, and inside one only with the operator's
/// explicit opt-in for that engagement.
pub fn client_tooling_allowed(client_engagement: bool, client_tooling_opt_in: bool) -> bool {
    !client_engagement || client_tooling_opt_in
}

/// The client-tooling decision a scan carries into its preview pass, its ledger and its report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ClientTooling {
    /// The run is a client engagement.
    pub client_engagement: bool,
    /// The operator opted in to running the client's own tooling for this engagement.
    pub opt_in: bool,
}

impl ClientTooling {
    /// Not a client engagement: the client's tooling may run (the maintainer's own development,
    /// and every caller that predates the lock).
    pub const INTERNAL: Self = Self {
        client_engagement: false,
        opt_in: false,
    };

    pub fn new(client_engagement: bool, opt_in: bool) -> Self {
        Self {
            client_engagement,
            opt_in,
        }
    }

    /// See [`client_tooling_allowed`].
    pub fn allowed(self) -> bool {
        client_tooling_allowed(self.client_engagement, self.opt_in)
    }
}

/// One model a run used, by role (`the inspection`, `calibration`, ...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRole {
    pub role: String,
    pub model: String,
}

/// What the scan ledger records about the engagement a run was made under: whether it was a
/// client engagement, the backend and provider, every model by role, and the client-tooling
/// decision. Operator-facing; the export carries the backend, provider and models through
/// [`crate::ModelRecord`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngagementRecord {
    pub client_engagement: bool,
    /// `ProjectBackend::provenance_name()`: `api` or `cli`.
    pub backend: String,
    pub provider: String,
    pub models: Vec<ModelRole>,
    /// True when the operator opted in to running the client's own tooling.
    pub client_tooling_opt_in: bool,
    /// True when a step that executes the client's code was allowed to run (not a client
    /// engagement, or opted in).
    pub client_tooling_allowed: bool,
}

impl EngagementRecord {
    /// The record for a scan whose model provenance is `model` (the export's
    /// [`crate::ModelRecord`], with the models that ran already filled in).
    pub fn new(model: &crate::ModelRecord, tooling: ClientTooling) -> Self {
        Self {
            client_engagement: tooling.client_engagement,
            backend: model.backend.clone(),
            provider: model.provider.clone(),
            models: model.models.clone(),
            client_tooling_opt_in: tooling.opt_in,
            client_tooling_allowed: tooling.allowed(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn models(ids: &[(&str, &str)]) -> Vec<(String, String)> {
        ids.iter()
            .map(|(r, m)| (r.to_string(), m.to_string()))
            .collect()
    }

    #[test]
    fn anthropic_api_ids_pass_and_openrouter_ids_do_not() {
        for ok in [
            "claude-sonnet-5",
            "claude-haiku-4-5-20251001",
            " claude-opus-5-5 ",
        ] {
            assert!(is_anthropic_api_model(ok), "{ok}");
        }
        for refused in [
            "deepseek/deepseek-chat",
            "anthropic/claude-sonnet-4",
            "qwen/qwen3-coder:free",
            "claude-sonnet-5:free",
            "gpt-4o",
            "",
        ] {
            assert!(!is_anthropic_api_model(refused), "{refused}");
        }
    }

    #[test]
    fn a_client_engagement_on_the_cli_backend_is_refused() {
        let why = refusal(
            true,
            ProjectBackend::Cli,
            &models(&[("the scan", "claude-sonnet-5")]),
        )
        .expect("cli must be refused for a client engagement");
        assert!(why.contains("`cli` backend"), "{why}");
        assert!(why.contains("Nothing was read"), "{why}");
    }

    #[test]
    fn a_client_engagement_with_an_openrouter_model_is_refused_naming_it() {
        let why = refusal(
            true,
            ProjectBackend::Api,
            &models(&[
                ("the scan", "claude-sonnet-5"),
                ("calibration", "deepseek/deepseek-chat"),
            ]),
        )
        .expect("an OpenRouter model must be refused for a client engagement");
        assert!(
            why.contains("calibration is set to `deepseek/deepseek-chat`"),
            "{why}"
        );
        assert!(!why.contains("the scan is set"), "{why}");
    }

    #[test]
    fn a_client_engagement_on_the_api_with_claude_models_passes() {
        assert_eq!(
            refusal(
                true,
                ProjectBackend::Api,
                &models(&[
                    ("the scan", "claude-sonnet-5"),
                    ("calibration", "claude-opus-5")
                ]),
            ),
            None
        );
    }

    #[test]
    fn internal_development_keeps_the_cli_and_any_model() {
        assert_eq!(
            refusal(
                false,
                ProjectBackend::Cli,
                &models(&[("the scan", "deepseek/deepseek-chat")]),
            ),
            None
        );
    }

    #[test]
    fn client_tooling_runs_outside_an_engagement_or_with_an_opt_in_only() {
        assert!(client_tooling_allowed(false, false));
        assert!(client_tooling_allowed(true, true));
        assert!(!client_tooling_allowed(true, false));
        assert!(ClientTooling::INTERNAL.allowed());
        assert!(!ClientTooling::new(true, false).allowed());
    }

    #[test]
    fn the_engagement_record_states_backend_models_and_the_tooling_decision() {
        let mut model = crate::ModelRecord::anthropic(ProjectBackend::Api);
        model.models = vec![ModelRole {
            role: "the scan".to_string(),
            model: "claude-sonnet-5".to_string(),
        }];
        let r = EngagementRecord::new(&model, ClientTooling::new(true, false));
        assert!(r.client_engagement);
        assert_eq!(r.backend, "api");
        assert_eq!(r.provider, "anthropic");
        assert_eq!(r.models[0].model, "claude-sonnet-5");
        assert!(!r.client_tooling_opt_in);
        assert!(!r.client_tooling_allowed);
    }
}

#[cfg(test)]
mod refusal_prefix_tests {
    use super::*;

    /// The desktop recognises a client-lock refusal of a scan by this prefix
    /// (`crates/ui/src/cockpit/scan/banners_panels.rs`, `job_failure_kind`) and shows the
    /// server's text under its own heading, with no backend-setup hint. Every refusal text must
    /// keep it.
    #[test]
    fn every_scan_lock_refusal_starts_with_the_prefix_the_screen_matches() {
        const PREFIX: &str = "This is a client engagement";
        let cli = refusal(true, ProjectBackend::Cli, &[]).expect("cli is refused");
        assert!(cli.starts_with(PREFIX), "{cli}");
        let models = [(
            "the scan".to_string(),
            "some-other-provider/model".to_string(),
        )];
        let other = refusal(true, ProjectBackend::Api, &models).expect("a non-Anthropic model");
        assert!(other.starts_with(PREFIX), "{other}");
        assert_eq!(refusal(false, ProjectBackend::Cli, &[]), None);
        assert!(
            RULE_INDEX_REFUSAL.starts_with(PREFIX),
            "{RULE_INDEX_REFUSAL}"
        );
    }
}

#[cfg(test)]
mod rule_index_tests {
    use super::*;
    use crate::ai_audit::agent_finder::FinderChoice;

    fn controls(finder: FinderChoice, on: bool) -> crate::cost_cap::RunControls {
        let mut c = crate::cost_cap::RunControls {
            scope: Default::default(),
            finder,
            ..crate::cost_cap::RunControls::default()
        };
        c.review.finder_rule_index = on;
        c
    }

    /// #787 round 2, question 2: a client engagement refuses the rule index until it is graded;
    /// an internal run, a run with it off and an engine run are not refused.
    #[test]
    fn a_client_engagement_refuses_the_rule_index_on_the_agent_finder_only() {
        assert_eq!(
            rule_index_refusal(true, &controls(FinderChoice::Agent, true)).as_deref(),
            Some(RULE_INDEX_REFUSAL)
        );
        assert_eq!(
            rule_index_refusal(false, &controls(FinderChoice::Agent, true)),
            None
        );
        assert_eq!(
            rule_index_refusal(true, &controls(FinderChoice::Agent, false)),
            None
        );
        assert_eq!(
            rule_index_refusal(true, &controls(FinderChoice::Engine, true)),
            None
        );
    }

    /// A resume checks the controls it will run with: a run started internal with the index on,
    /// resumed while the project is a client engagement, is refused before any model call.
    #[test]
    fn a_resume_on_a_client_engagement_with_the_rule_index_kept_on_is_refused() {
        let why = refusal_for_run_models(
            true,
            ProjectBackend::Api,
            Some("claude-a"),
            Some("claude-a"),
            false,
            &[],
            &controls(FinderChoice::Agent, true),
        );
        assert_eq!(why, Some(RunModelsRefusal::RuleIndex));
        assert_eq!(
            why.unwrap().worded("Change the models.", "Start again."),
            format!("{RULE_INDEX_REASON} Start again."),
            "the rule index reason and the resume's own fix, no model fix"
        );
    }

    /// #885: a refused model is a model refusal even with the rule index on (models are checked
    /// first), and only a model refusal takes the caller's model fix.
    #[test]
    fn a_refused_model_is_a_model_refusal_and_takes_the_model_fix() {
        let mut c = controls(FinderChoice::Agent, true);
        c.review.group_review_model = "vendor/x".to_string();
        let why = refusal_for_run_models(
            true,
            ProjectBackend::Api,
            Some("claude-a"),
            Some("claude-a"),
            false,
            &[],
            &c,
        )
        .expect("the group review model is refused");
        let RunModelsRefusal::Models(text) = &why else {
            panic!("a model refusal: {why:?}");
        };
        assert!(text.contains("vendor/x"), "{text}");
        assert_eq!(
            why.worded("Change the models.", "Start again."),
            format!("{text} Change the models.")
        );
    }

    /// The fresh start's refusal is the reason plus its own fix, and both start with the prefix
    /// the desktop matches, so a resume refusal is recognised the same way.
    #[test]
    fn the_rule_index_refusal_is_the_reason_and_both_carry_the_desktop_prefix() {
        // The prefix `job_failure_kind` matches (`crates/ui/src/cockpit/scan/banners_panels.rs`).
        const PREFIX: &str = "This is a client engagement";
        let fix = RULE_INDEX_REFUSAL
            .strip_prefix(RULE_INDEX_REASON)
            .expect("the refusal starts with the reason");
        assert!(fix.starts_with(" Set Rule index to Off"), "{fix}");
        assert!(RULE_INDEX_REASON.starts_with(PREFIX), "{RULE_INDEX_REASON}");
        assert!(RunModelsRefusal::RuleIndex
            .worded("", APP_RESUME_RULE_INDEX_FIX)
            .starts_with(PREFIX));
    }
}
