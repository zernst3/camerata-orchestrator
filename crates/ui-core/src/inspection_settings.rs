//! The Inspection settings component's logic (settings overhaul, work order A), with no rendering
//! framework.
//!
//! One component, mounted on the inspection start screen, in Settings > This project and in
//! Review > Settings, holds every setting an inspection reads. Everything it decides lives here,
//! one function per judgment: which rows show for which finder and in what order, each row's
//! label, hint and "(not set)" text, the hidden-row button, the CLI with client engagement
//! conflict line, the read-only "each run" lines and the one-line summary. The screen
//! (`camerata-ui`'s `cockpit/inspection_settings.rs`) only chooses words and pixels.
//!
//! The "(not set: <name>)" text names the built-in default through
//! [`camerata_api_types::project::model_display_name`] of the SAME constant the engine resolves,
//! so the screen cannot drift from the engine.

use camerata_api_types::model_lock::{InspectionModelLock, InspectionRole, RowOrigin};
use camerata_api_types::project::{
    is_anthropic_model_id, model_display_name, ProjectBackend, ProjectFinder, ReviewSettings,
    StepModels, CLONE_JUDGE_DEFAULT_MODEL, DEFAULT_MODEL, DUP_CHECK_DEFAULT_MODEL,
    FINDER_DEFAULT_MODEL, FIX_STAGE_HAIKU_MODEL, RULE_FIT_DEFAULT_MODEL, STAGE1_DEFAULT_MODEL,
    STAGE2_DEFAULT_MODEL,
};

use crate::models::{chat_model_groups, ModelOption, ModelsResp};

/// The finder choices the row offers: the word the route takes and what a person reads.
pub const FINDER_CHOICES: [(&str, &str); 2] = [
    ("agent", "Agent (one model reviews each part)"),
    ("engine", "Engine (rule by rule)"),
];

/// The rule index choices (#787): the word the route takes and what a person reads. Off first:
/// it is the default.
pub const RULE_INDEX_CHOICES: [(&str, &str); 2] = [
    ("off", "Off (the whole checklist)"),
    (
        "on",
        "On (experimental: an index, each rule opened when relevant)",
    ),
];

/// One row of the "Finder and models" block, in the order the screen shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Not a model: the project's finder (`agent` or `engine`). It rides the same route.
    Finder,
    /// The agent finder's model.
    FinderModel,
    /// Not a model: the agent finder's rule index switch (`on` or `off`, #787). Experimental and
    /// off by default. It rides the same route.
    RuleIndex,
    /// The engine finder's scan model.
    Scan,
    /// The engine finder's stage 1 (calibration) model.
    Calibration,
    /// Stage 2: the group reviewer.
    GroupReview,
    /// The fix stage's model.
    Fix,
    /// The rule fit judge's model (#616).
    RuleFit,
    /// The possible-duplicate check's model.
    DuplicateCheck,
    /// The clone judge's model.
    CloneJudge,
    /// The chat assistant's model while the project is open (#454).
    Chat,
}

impl Stage {
    /// Every row in the order the screen shows them.
    pub const ALL: [Stage; 11] = [
        Stage::Finder,
        Stage::FinderModel,
        Stage::RuleIndex,
        Stage::Scan,
        Stage::Calibration,
        Stage::GroupReview,
        Stage::Fix,
        Stage::RuleFit,
        Stage::DuplicateCheck,
        Stage::CloneJudge,
        Stage::Chat,
    ];

    /// The `step` the step-models route takes for this row.
    pub fn step_key(self) -> &'static str {
        match self {
            Stage::Finder => "finder",
            Stage::FinderModel => "finder_model",
            Stage::RuleIndex => "finder_rule_index",
            Stage::Scan => "audit",
            Stage::Calibration => "calibration",
            Stage::GroupReview => "group_review",
            Stage::Fix => "fix",
            Stage::RuleFit => "rule_fit",
            Stage::DuplicateCheck => "duplicate_check",
            Stage::CloneJudge => "clone_judge",
            Stage::Chat => "chat",
        }
    }

    /// The row label.
    pub fn label(self) -> &'static str {
        match self {
            Stage::Finder => "Finder",
            Stage::FinderModel => "Finder model",
            Stage::RuleIndex => "Rule index",
            Stage::Scan => "Scan model",
            Stage::Calibration => "Calibration model",
            Stage::GroupReview => "Group review model",
            Stage::Fix => "Fix model",
            Stage::RuleFit => "Rule fit model",
            Stage::DuplicateCheck => "Duplicate check model",
            Stage::CloneJudge => "Clone judge model",
            Stage::Chat => "Chat model",
        }
    }

    /// The built-in default a blank row resolves to, for the rows that may be blank. `None` for
    /// the finder (not a model) and for Scan model and Calibration model, which are always
    /// stored: a blank there is refused by the route.
    pub fn unset_default(self) -> Option<&'static str> {
        match self {
            Stage::FinderModel => Some(FINDER_DEFAULT_MODEL),
            Stage::GroupReview => Some(STAGE2_DEFAULT_MODEL),
            Stage::Fix => Some(FIX_STAGE_HAIKU_MODEL),
            Stage::RuleFit => Some(RULE_FIT_DEFAULT_MODEL),
            Stage::DuplicateCheck => Some(DUP_CHECK_DEFAULT_MODEL),
            Stage::CloneJudge => Some(CLONE_JUDGE_DEFAULT_MODEL),
            // Unset, the chat uses the app's chat model ([`Stage::unset_option`] says so), and
            // only then this floor.
            Stage::Chat => Some(DEFAULT_MODEL),
            Stage::Finder | Stage::RuleIndex | Stage::Scan | Stage::Calibration => None,
        }
    }

    /// The first option of a row that can be unset: "(not set: Claude Opus 5.5)".
    pub fn unset_option(self) -> Option<String> {
        if self == Stage::Chat {
            return Some("(not set: the app's chat model)".to_string());
        }
        self.unset_default()
            .map(|id| format!("(not set: {})", model_display_name(id)))
    }

    /// The one-line hint beside the row.
    pub fn hint(self) -> String {
        match self {
            Stage::Finder => "Decides which model rows below are used.".to_string(),
            Stage::FinderModel => "Reviews each part of the code and writes what it found.".into(),
            Stage::RuleIndex => "Experimental, off by default. On, the finder gets a short index \
                 of its rules and opens a rule's full text only when the rule is relevant; an \
                 answer that needs the text counts only once the rule was opened."
                .to_string(),
            Stage::Scan => format!(
                "Engine finder: checks the code rule by rule. Built-in default: {}.",
                model_display_name(DEFAULT_MODEL)
            ),
            Stage::Calibration => format!(
                "Engine finder, stage 1: sets severity and real or not for each place. \
                 Built-in default: {}.",
                model_display_name(STAGE1_DEFAULT_MODEL)
            ),
            Stage::GroupReview => "Stage 2: one call per rule, in real time.".to_string(),
            Stage::Fix => format!(
                "Writes one fix per problem. Not set: {}, or the calibration model when the \
                 Haiku fix switch is off.",
                model_display_name(FIX_STAGE_HAIKU_MODEL)
            ),
            Stage::RuleFit => {
                "Asks whether a finding the finder named itself is what a library rule describes."
                    .to_string()
            }
            Stage::DuplicateCheck => "Asks whether two write-ups are the same problem.".to_string(),
            Stage::CloneJudge => "Used only when a clone rule is selected.".to_string(),
            Stage::Chat => format!(
                "Answers the reviewer's questions in the chat while this project is open. Not \
                 set: the app's chat model, else {}.",
                model_display_name(DEFAULT_MODEL)
            ),
        }
    }

    /// Which finder uses this row, or `None` when both do.
    pub fn only_for(self) -> Option<ProjectFinder> {
        match self {
            Stage::FinderModel | Stage::RuleIndex => Some(ProjectFinder::Agent),
            Stage::Scan | Stage::Calibration => Some(ProjectFinder::Engine),
            _ => None,
        }
    }

    /// The fixed choices of a row that is not a model (the finder, the rule index): the word the
    /// route takes and what a person reads. `None` for every model row.
    pub fn choices(self) -> Option<&'static [(&'static str, &'static str)]> {
        match self {
            Stage::Finder => Some(&FINDER_CHOICES),
            Stage::RuleIndex => Some(&RULE_INDEX_CHOICES),
            _ => None,
        }
    }

    /// The inspection role this row sets, `None` for a row no inspection model comes from.
    pub fn role(self) -> Option<InspectionRole> {
        InspectionRole::from_step_key(self.step_key())
    }

    /// Whether the row holds a model id (every row without fixed choices).
    pub fn is_model(self) -> bool {
        self.choices().is_none()
    }

    /// Whether the finder in effect uses this row.
    pub fn used_by(self, finder: ProjectFinder) -> bool {
        self.only_for().is_none_or(|f| f == finder)
    }
}

/// The word a person reads for a finder, in a sentence.
pub fn finder_word(finder: ProjectFinder) -> &'static str {
    match finder {
        ProjectFinder::Agent => "Agent",
        ProjectFinder::Engine => "Engine",
    }
}

/// Every value the component shows, read from the project.
#[derive(Debug, Clone, PartialEq)]
pub struct InspectionValues {
    pub finder: ProjectFinder,
    pub finder_model: String,
    /// The agent finder's rule index switch (#787).
    pub rule_index: bool,
    pub scan: String,
    pub calibration: String,
    pub group_review: String,
    pub fix: String,
    pub rule_fit: String,
    pub duplicate_check: String,
    pub clone_judge: String,
    pub chat: String,
    pub backend: ProjectBackend,
    pub client_engagement: bool,
    /// The mark of a project locked to the models of its first inspection (#1612).
    pub lock: Option<InspectionModelLock>,
}

impl InspectionValues {
    /// The values with the project's model lock, when it has one.
    pub fn with_lock(mut self, lock: Option<InspectionModelLock>) -> Self {
        self.lock = lock;
        self
    }

    /// The values of a project's review settings, step models, backend and engagement flag.
    pub fn of_project(
        review: &ReviewSettings,
        step_models: &StepModels,
        backend: ProjectBackend,
        client_engagement: bool,
    ) -> Self {
        Self {
            finder: review.finder,
            finder_model: review.finder_model.clone(),
            rule_index: review.finder_rule_index,
            scan: step_models.audit.clone(),
            calibration: step_models.calibration.clone(),
            group_review: review.group_review_model.clone(),
            fix: step_models.fix.clone(),
            rule_fit: review.rule_fit_model.clone(),
            duplicate_check: review.dup_check_model.clone(),
            clone_judge: review.clone_judge_model.clone(),
            chat: review.chat_model.clone(),
            backend,
            client_engagement,
            lock: None,
        }
    }

    /// What the project holds for `stage` (a model id, the finder word, `on` or `off` for the rule
    /// index, or empty for not set).
    pub fn current(&self, stage: Stage) -> &str {
        match stage {
            Stage::Finder => self.finder.as_str(),
            Stage::FinderModel => &self.finder_model,
            Stage::RuleIndex => {
                if self.rule_index {
                    "on"
                } else {
                    "off"
                }
            }
            Stage::Scan => &self.scan,
            Stage::Calibration => &self.calibration,
            Stage::GroupReview => &self.group_review,
            Stage::Fix => &self.fix,
            Stage::RuleFit => &self.rule_fit,
            Stage::DuplicateCheck => &self.duplicate_check,
            Stage::CloneJudge => &self.clone_judge,
            Stage::Chat => &self.chat,
        }
    }

    /// The model a run would use for `stage`: what is stored, else the built-in default.
    fn effective_model(&self, stage: Stage) -> String {
        let stored = self.current(stage).trim();
        if !stored.is_empty() {
            return stored.to_string();
        }
        stage.unset_default().unwrap_or_default().to_string()
    }
}

/// One row as the screen draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowSpec {
    pub stage: Stage,
    pub label: &'static str,
    pub hint: String,
    /// The stored value: a model id, the finder word, or empty for not set.
    pub current: String,
    /// The first option of a row that can be unset ("(not set: Claude Opus 5.5)").
    pub unset_option: Option<String>,
    /// Set on a row the finder in effect does not use, shown only after the reveal button.
    pub unused_note: Option<String>,
    /// On a locked row: who set the model, or when it was changed by hand (#1612).
    pub lock_line: Option<String>,
}

/// A model as a person reads it: the display name of an Anthropic id, any other id as it is.
fn model_name(id: &str) -> String {
    if is_anthropic_model_id(id) {
        model_display_name(id)
    } else {
        id.to_string()
    }
}

/// The line beside a locked row (#1612): the latest change by hand that was not taken back, else
/// where the row's model came from. It says the first inspection set it only where that is so.
/// `None` for a project that has no lock.
pub fn lock_line(lock: Option<&InspectionModelLock>, role: InspectionRole) -> Option<String> {
    let lock = lock?;
    let origin = lock.origins.get(&role);
    let none = "The latest inspection recorded no model here.";
    Some(match lock.standing_change(role) {
        Some(change) => {
            let used = if change.inspections_used.is_empty() {
                &change.old_model
            } else {
                &change.inspections_used
            };
            let used = model_name(used);
            let on = &change.changed_on;
            match origin {
                Some(RowOrigin::Inspection { .. }) | None => {
                    format!("Changed on {on}. Earlier inspections used {used}.")
                }
                Some(_) => format!("Changed on {on}. It was {used} before."),
            }
        }
        None => match origin {
            None => format!("Set by the first inspection on {}.", lock.set_on),
            Some(RowOrigin::Inspection { on }) => format!("Taken from the inspection of {on}."),
            Some(RowOrigin::Settings) => format!("{none} The project's own pick was kept."),
            Some(RowOrigin::Calibration) => format!("{none} It is the calibration model."),
            Some(RowOrigin::BuiltInDefault) => format!("{none} It is the built-in default."),
        },
    })
}

/// The title of the confirmation of a change to a locked model.
pub const CHANGE_MODEL_TITLE: &str = "Change the model for this project?";
/// The button that confirms the change.
pub const CHANGE_MODEL_CONFIRM: &str = "Change model";
/// The button that keeps the model.
pub const CHANGE_MODEL_CANCEL: &str = "Cancel";

/// The body of the confirmation: what the inspections used and what the next one will use.
pub fn change_model_body(old_model: &str, new_model: &str) -> String {
    format!(
        "This project's inspections used {}. The next inspection will use {}, so its results may \
         differ from earlier ones.",
        model_name(old_model),
        model_name(new_model)
    )
}

/// The models of the server's 409 for an unconfirmed change (the first change it names), `None`
/// when the answer is not one.
pub fn confirm_needed(body: &serde_json::Value) -> Option<(String, String)> {
    if body.get("confirm_required")?.as_bool()? {
        let change = body.get("changes")?.get(0)?;
        let model = |key: &str| change.get(key).and_then(|m| m.as_str()).map(str::to_string);
        return Some((model("old_model")?, model("new_model")?));
    }
    None
}

/// The rows the screen draws, in order. The rows the finder in effect does not use are left out
/// unless `show_unused` is on, and then they carry [`RowSpec::unused_note`].
pub fn rows(values: &InspectionValues, show_unused: bool) -> Vec<RowSpec> {
    Stage::ALL
        .into_iter()
        .filter_map(|stage| {
            let used = stage.used_by(values.finder);
            if !used && !show_unused {
                return None;
            }
            let current = values.current(stage).to_string();
            let lock_line = stage
                .role()
                .and_then(|role| lock_line(values.lock.as_ref(), role));
            // A locked row always holds an exact model, so it offers no "(not set)".
            let unset_option = stage
                .unset_option()
                .filter(|_| lock_line.is_none() || current.is_empty());
            Some(RowSpec {
                stage,
                label: stage.label(),
                hint: stage.hint(),
                current,
                unset_option,
                lock_line,
                unused_note: (!used)
                    .then(|| format!("not used by the {} finder", finder_word(values.finder))),
            })
        })
        .collect()
}

/// Why a model write did not come back as a confirmed save. The three are different to the
/// operator: a refusal changed nothing, an unconfirmed write may or may not have landed, and a
/// write that landed but whose answer could not be read did save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveFailure {
    /// The server answered and refused. Carries the server's own reason, which is never shown raw.
    Refused(String),
    /// The write could not be confirmed: the server could not be reached, or its answer was not
    /// readable at all.
    Unconfirmed,
    /// The server said it saved, but the project it sent back could not be read.
    SavedUnreadable,
    /// The project is locked to the models of its first inspection (#1612) and the change was not
    /// confirmed: nothing was saved, and the operator is asked.
    ConfirmNeeded {
        old_model: String,
        new_model: String,
    },
}

/// The plain reason for a server refusal. Known refusals have their own words; any other refusal
/// gets one generic sentence, never the server's string.
fn refusal_reason(server: &str) -> &'static str {
    match server.trim().trim_end_matches('.').to_lowercase().as_str() {
        "model must not be empty" => "a model must be chosen",
        "unknown step" => "this is not a setting the server knows",
        "no such project" => "the project was not found",
        "the finder must be agent or engine" => "the finder must be Agent or Engine",
        "the rule index must be on or off" => "the rule index must be On or Off",
        _ => "the server refused the change",
    }
}

/// The one operator line for a refused model write: names the row, says why in plain words, and
/// says the previous value was kept. The server's own string is never shown.
pub fn save_error_line(stage: Stage, server: &str) -> String {
    format!(
        "Not saved. {}: {}. The previous value was kept.",
        stage.label(),
        refusal_reason(server)
    )
}

/// The operator line for a model write that did not come back as a confirmed save, honest about
/// whether the value changed.
pub fn save_failure_line(stage: Stage, failure: &SaveFailure) -> String {
    match failure {
        SaveFailure::Refused(server) => save_error_line(stage, server),
        SaveFailure::Unconfirmed => format!(
            "{}: the change could not be confirmed. It may or may not have been saved. Reload to \
             see the current value.",
            stage.label()
        ),
        SaveFailure::SavedUnreadable => format!(
            "{}: saved, but the server's answer could not be read. Reload to see the new value.",
            stage.label()
        ),
        SaveFailure::ConfirmNeeded { .. } => {
            format!(
                "{}: the change was not confirmed, so nothing changed.",
                stage.label()
            )
        }
    }
}

/// The rows the finder in effect does not use.
pub fn unused_rows(finder: ProjectFinder) -> Vec<Stage> {
    Stage::ALL
        .into_iter()
        .filter(|s| !s.used_by(finder))
        .collect()
}

/// The text of the reveal button, or `None` when it is open ("Show the 2 rows the Engine finder
/// uses" for an Agent project, "Show the 2 rows the Agent finder uses" for an Engine one).
pub fn unused_rows_button(finder: ProjectFinder, open: bool) -> Option<String> {
    if open {
        return None;
    }
    let n = unused_rows(finder).len();
    let other = match finder {
        ProjectFinder::Agent => ProjectFinder::Engine,
        ProjectFinder::Engine => ProjectFinder::Agent,
    };
    let noun = if n == 1 { "row" } else { "rows" };
    Some(format!(
        "Show the {n} {noun} the {} finder uses",
        finder_word(other)
    ))
}

/// The sentence under the model rows: where a model may come from. It says where models do NOT
/// come from; the component never suggests any other source.
pub const MODELS_NOTE: &str = "Models come from this project, never the environment. The model per stage is recorded in the ledger and disclosed in the methodology section.";

/// The note shown while a run is in flight.
pub const RUN_IN_FLIGHT_NOTE: &str =
    "A run is in flight, so these settings are locked until it finishes.";

/// The one line under the Finder row for a project saved before the finder setting existed: it
/// now opens on the Agent finder. `None` once the operator has picked a finder.
pub fn finder_moved_note(review: &ReviewSettings) -> Option<&'static str> {
    review
        .finder_moved_to_agent
        .then_some(camerata_api_types::project::FINDER_MOVED_NOTE)
}

/// The conflict line: shown when the backend is CLI and Client engagement is on. A pure function
/// of the two values; the server's pre-flight stays the authority.
pub fn conflict_line(backend: ProjectBackend, client_engagement: bool) -> Option<&'static str> {
    (backend == ProjectBackend::Cli && client_engagement).then_some(
        "A client engagement runs on the API only. Choose API, or turn Client engagement off \
         for an internal run.",
    )
}

/// One line per model row that is set to a non-Anthropic model while Client engagement is on: a
/// client engagement runs only Anthropic models, and only the run-time pre-flight refuses
/// otherwise. Rows the finder in effect does not use are not checked, and an unset row names a
/// built-in Anthropic default.
pub fn engagement_model_conflicts(values: &InspectionValues) -> Vec<String> {
    if !values.client_engagement {
        return Vec::new();
    }
    Stage::ALL
        .into_iter()
        .filter(|s| s.is_model() && s.used_by(values.finder))
        .filter_map(|stage| {
            let model = values.current(stage).trim();
            (!model.is_empty() && !is_anthropic_model_id(model)).then(|| {
                format!(
                    "This project is a client engagement: only Anthropic models may run. {} is \
                     set to {model}.",
                    stage.label()
                )
            })
        })
        .collect()
}

/// The read-only "Each run" lines: what is chosen per run on the Inspection screen, and the
/// stored escalation numbers that Review > Settings edits once an inspection has finished.
pub fn each_run_lines(finder: ProjectFinder, review: &ReviewSettings) -> Vec<String> {
    let full = match finder {
        ProjectFinder::Agent => "Full inspection: Always. The Agent finder inspects every file.",
        ProjectFinder::Engine => "Full inspection: Chosen per run on the Inspection screen.",
    };
    vec![
        full.to_string(),
        "Spend limit, Checks to run: Chosen per run on the Inspection screen.".to_string(),
        format!(
            "Escalation budget and Engine Check sample: {} per 1,000 lines, floor {}, sample {}. \
             Change them in Review > Settings once an inspection has finished.",
            review.escalation_rate_per_kloc, review.escalation_floor, review.sample_size_per_run
        ),
    ]
}

/// The one-line summary of the recipe, for a collapsed section:
/// "Agent finder, Claude Opus 5.5, group review Claude Opus 5.5, CLI, internal".
pub fn summary_line(values: &InspectionValues) -> String {
    let name = |stage: Stage| model_display_name(&values.effective_model(stage));
    let finder = match values.finder {
        ProjectFinder::Agent => format!("Agent finder, {}", name(Stage::FinderModel)),
        ProjectFinder::Engine => format!(
            "Engine finder, scan {}, calibration {}",
            name(Stage::Scan),
            name(Stage::Calibration)
        ),
    };
    let backend = match values.backend {
        ProjectBackend::Cli => "CLI",
        ProjectBackend::Api => "API",
    };
    let engagement = if values.client_engagement {
        "client engagement"
    } else {
        "internal"
    };
    format!(
        "{finder}, group review {}, {backend}, {engagement}",
        name(Stage::GroupReview)
    )
}

/// The option groups for a row's select: the registry's models, with the row's current model
/// always among them so the select never shows a model that is not there and never renders
/// empty while the registry loads.
///
/// `loading` is whether the registry fetch is still in flight. The id-less placeholder a blank
/// model gets with no registry says "Loading models" only while it is loading, and "No model list
/// available" once the fetch has finished without one.
pub fn model_groups(
    models: &Option<ModelsResp>,
    current: &str,
    loading: bool,
) -> Vec<(String, Vec<ModelOption>)> {
    let mut groups = chat_model_groups(models, current);
    let placeholder = if loading {
        "Loading models\u{2026}"
    } else {
        "No model list available"
    };
    for (_, options) in &mut groups {
        for option in options.iter_mut().filter(|o| o.id.is_empty()) {
            option.label = placeholder.to_string();
        }
    }
    let listed = groups
        .iter()
        .any(|(_, options)| options.iter().any(|m| m.id == current));
    if !current.trim().is_empty() && !listed {
        groups.push((
            "Current".to_string(),
            vec![ModelOption {
                label: current.to_string(),
                id: current.to_string(),
                provider: String::new(),
            }],
        ));
    }
    groups
}

#[cfg(test)]
mod tests;
