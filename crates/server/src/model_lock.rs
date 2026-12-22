//! The model lock (#1612): a project keeps the models of its first inspection until the operator
//! changes them himself.
//!
//! The lock is not a second place models are read from. It writes the exact model id of every
//! role an inspection calls into the project's own settings (the review settings and the step
//! models), so the run, the estimate, the settings screen and a later inspection all read the one
//! saved value, whatever the built-in defaults become. [`InspectionModelLock`] is the mark beside
//! it.
//!
//! A project inspected before the lock existed is read through [`effective_project`], which
//! derives its models from the latest finished inspection's record. Deriving saves nothing:
//! [`crate::AppState::lock_inspected_project`] saves it when something is about to use or change
//! the models.

use std::collections::BTreeMap;

use camerata_api_types::model_lock::{
    InspectionModelLock, InspectionRole, LockingInspectionId, ModelChange, RowOrigin,
};
use camerata_api_types::project as defaults;

use crate::ai_audit::agent_finder::FinderChoice;
use crate::inspections::{InspectionEntry, InspectionStore};
use crate::project::Project;
use crate::run_store::ModelsRecord;
use crate::stage_telemetry::Stage;

/// What a start says when the lock cannot be saved.
pub const NOT_SAVED: &str =
    "The inspection did not start: this project's models could not be saved.";

/// What a start says when a locked model is no longer in the model registry.
pub fn retired_refusal(model: &str, role: InspectionRole) -> String {
    format!(
        "The inspection did not start: {model} is no longer available. Pick another model for {} \
         in the inspection settings.",
        role.row_label()
    )
}

/// The model each role gets when its row is not set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectionDefaults {
    pub finder: String,
    pub audit: String,
    pub calibration: String,
    pub group_review: String,
    /// The fix model when the `fix_on_haiku` measure is on; off, the fix stage follows the
    /// calibration model.
    pub fix_on_haiku: String,
    pub rule_fit: String,
    pub duplicate_check: String,
    pub clone_judge: String,
}

impl InspectionDefaults {
    /// The built-in defaults in force.
    pub fn built_in() -> Self {
        Self {
            finder: defaults::FINDER_DEFAULT_MODEL.to_string(),
            audit: defaults::DEFAULT_MODEL.to_string(),
            calibration: defaults::STAGE1_DEFAULT_MODEL.to_string(),
            group_review: defaults::STAGE2_DEFAULT_MODEL.to_string(),
            fix_on_haiku: defaults::FIX_STAGE_HAIKU_MODEL.to_string(),
            rule_fit: defaults::RULE_FIT_DEFAULT_MODEL.to_string(),
            duplicate_check: defaults::DUP_CHECK_DEFAULT_MODEL.to_string(),
            clone_judge: defaults::CLONE_JUDGE_DEFAULT_MODEL.to_string(),
        }
    }

    /// The built-in defaults in force when the lock shipped: what a role of a project inspected
    /// before it gets when neither its record nor its settings name a model. Literals on purpose.
    /// A later change of the built-in defaults must not reach such a project, however long after
    /// the change it is next loaded. Never edit these.
    pub fn before_the_lock() -> Self {
        Self {
            finder: "claude-opus-5-5".to_string(),
            audit: "claude-sonnet-5-5".to_string(),
            calibration: "claude-opus-5-5".to_string(),
            group_review: "claude-opus-5-5".to_string(),
            fix_on_haiku: "claude-haiku-5-5".to_string(),
            rule_fit: "claude-sonnet-5-5".to_string(),
            duplicate_check: "claude-sonnet-5-5".to_string(),
            clone_judge: "claude-haiku-5-5".to_string(),
        }
    }

    /// The default of `role` (for the fix role, the one of the `fix_on_haiku` measure).
    pub fn model(&self, role: InspectionRole) -> &str {
        match role {
            InspectionRole::Finder => &self.finder,
            InspectionRole::Audit => &self.audit,
            InspectionRole::Calibration => &self.calibration,
            InspectionRole::GroupReview => &self.group_review,
            InspectionRole::Fix => &self.fix_on_haiku,
            InspectionRole::RuleFit => &self.rule_fit,
            InspectionRole::DuplicateCheck => &self.duplicate_check,
            InspectionRole::CloneJudge => &self.clone_judge,
        }
    }
}

impl Default for InspectionDefaults {
    fn default() -> Self {
        Self::built_in()
    }
}

/// What the project's settings hold for `role`, trimmed. Empty is not set.
pub fn role_model(project: &Project, role: InspectionRole) -> &str {
    match role {
        InspectionRole::Finder => &project.review.finder_model,
        InspectionRole::Audit => &project.step_models.audit,
        InspectionRole::Calibration => &project.step_models.calibration,
        InspectionRole::GroupReview => &project.review.group_review_model,
        InspectionRole::Fix => &project.step_models.fix,
        InspectionRole::RuleFit => &project.review.rule_fit_model,
        InspectionRole::DuplicateCheck => &project.review.dup_check_model,
        InspectionRole::CloneJudge => &project.review.clone_judge_model,
    }
    .trim()
}

/// Write `model` into the project's settings for `role`.
pub fn set_role_model(project: &mut Project, role: InspectionRole, model: &str) {
    let slot = match role {
        InspectionRole::Finder => &mut project.review.finder_model,
        InspectionRole::Audit => &mut project.step_models.audit,
        InspectionRole::Calibration => &mut project.step_models.calibration,
        InspectionRole::GroupReview => &mut project.review.group_review_model,
        InspectionRole::Fix => &mut project.step_models.fix,
        InspectionRole::RuleFit => &mut project.review.rule_fit_model,
        InspectionRole::DuplicateCheck => &mut project.review.dup_check_model,
        InspectionRole::CloneJudge => &mut project.review.clone_judge_model,
    };
    *slot = model.trim().to_string();
}

/// The model each role of the project's settings holds now.
pub fn role_models(project: &Project) -> BTreeMap<InspectionRole, String> {
    InspectionRole::ALL
        .into_iter()
        .map(|r| (r, role_model(project, r).to_string()))
        .collect()
}

/// The models the start request itself picks; a pick wins over the project's setting.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestPicks<'a> {
    pub audit: Option<&'a str>,
    pub calibration: Option<&'a str>,
}

fn non_blank(model: Option<&str>) -> Option<&str> {
    model.map(str::trim).filter(|m| !m.is_empty())
}

/// The models the first inspection of a never inspected project runs on: the request's pick,
/// else the project's setting, else the built-in default. An unset fix row follows the
/// `fix_on_haiku` measure, and the model it picks is the one locked.
pub fn first_inspection_models(
    project: &Project,
    picks: RequestPicks<'_>,
    fix_on_haiku: bool,
    built_in: &InspectionDefaults,
) -> BTreeMap<InspectionRole, String> {
    let resolve = |role: InspectionRole| {
        let pick = match role {
            InspectionRole::Audit => non_blank(picks.audit),
            InspectionRole::Calibration => non_blank(picks.calibration),
            _ => None,
        };
        pick.or_else(|| non_blank(Some(role_model(project, role))))
            .map(str::to_string)
    };
    let mut models: BTreeMap<InspectionRole, String> = InspectionRole::ALL
        .into_iter()
        .filter(|r| *r != InspectionRole::Fix)
        .map(|r| {
            (
                r,
                resolve(r).unwrap_or_else(|| built_in.model(r).to_string()),
            )
        })
        .collect();
    let fix = resolve(InspectionRole::Fix).unwrap_or_else(|| {
        if fix_on_haiku {
            built_in.fix_on_haiku.clone()
        } else {
            models
                .get(&InspectionRole::Calibration)
                .cloned()
                .unwrap_or_else(|| built_in.calibration.clone())
        }
    });
    models.insert(InspectionRole::Fix, fix);
    models
}

/// Whether the inspection called a model at all: a deterministic-only inspection locks nothing.
pub fn called_a_model(entry: &InspectionEntry) -> bool {
    let p = &entry.report.provenance;
    p.audit_model.is_some()
        || p.calibration_model.is_some()
        || p.group_review_model.is_some()
        || p.clone_judge_model.is_some()
        || entry
            .report
            .ledger
            .model_stages()
            .is_some_and(|m| !m.stages.is_empty())
        || !entry.report.ledger.finder_coverage().is_empty()
}

/// The model most of `stage`'s calls ran on, without the CLI backend's ` (requested)` mark.
fn stage_model(entry: &InspectionEntry, stage: Stage) -> Option<String> {
    let record = entry.report.ledger.model_stages()?.stage(stage)?;
    record
        .models
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
        .map(|(model, _)| model.trim_end_matches(" (requested)").trim().to_string())
        .filter(|m| !m.is_empty())
}

/// What a finished inspection's record says each role ran on: the stages it recorded, then its
/// provenance, then the saved run's own record (`run`). A role nothing names is left out.
pub fn recorded_models(
    entry: &InspectionEntry,
    run: Option<&ModelsRecord>,
) -> BTreeMap<InspectionRole, String> {
    let p = &entry.report.provenance;
    let owned = |m: &str| non_blank(Some(m)).map(str::to_string);
    let from_run = |pick: fn(&ModelsRecord) -> &str| run.and_then(|r| owned(pick(r)));
    let from_provenance = |m: &Option<String>| m.as_deref().and_then(owned);
    let agent_finder = run.is_some_and(|r| r.finder.trim() == "agent")
        || !entry.report.ledger.finder_coverage().is_empty()
        || stage_model(entry, Stage::Finder).is_some();
    let found = [
        (
            InspectionRole::Finder,
            stage_model(entry, Stage::Finder)
                .or_else(|| from_run(|r| &r.finder_model))
                // The model the resume code assumes for a run that recorded none.
                .or_else(|| {
                    agent_finder.then(|| crate::run_store::LEGACY_FINDER_MODEL.to_string())
                }),
        ),
        (
            InspectionRole::Audit,
            stage_model(entry, Stage::ScanPass)
                .or_else(|| from_provenance(&p.audit_model))
                .or_else(|| from_run(|r| &r.audit)),
        ),
        (
            InspectionRole::Calibration,
            stage_model(entry, Stage::Calibration)
                .or_else(|| from_provenance(&p.calibration_model))
                .or_else(|| from_run(|r| &r.calibration)),
        ),
        (
            InspectionRole::GroupReview,
            stage_model(entry, Stage::GroupReview)
                .or_else(|| from_provenance(&p.group_review_model))
                .or_else(|| from_run(|r| &r.group_review)),
        ),
        (
            InspectionRole::Fix,
            stage_model(entry, Stage::FixGeneration).or_else(|| from_run(|r| &r.fix)),
        ),
        (InspectionRole::RuleFit, stage_model(entry, Stage::RuleFit)),
        (
            InspectionRole::DuplicateCheck,
            stage_model(entry, Stage::DuplicateCheck),
        ),
        (
            InspectionRole::CloneJudge,
            stage_model(entry, Stage::CloneJudge).or_else(|| from_provenance(&p.clone_judge_model)),
        ),
    ];
    found
        .into_iter()
        .filter_map(|(role, model)| Some((role, model?)))
        .collect()
}

/// The project's own saved pick for `role`, if a person made one.
fn own_pick(
    project: &Project,
    built_in: &InspectionDefaults,
    role: InspectionRole,
) -> Option<String> {
    // These three rows are filled with the built-in default when nothing was picked, so one that
    // holds it names no choice of the operator's. A blank row is the unset state of the others.
    let seeded = matches!(
        role,
        InspectionRole::Audit | InspectionRole::Calibration | InspectionRole::GroupReview
    );
    non_blank(Some(role_model(project, role)))
        .filter(|m| !(seeded && *m == built_in.model(role)))
        .map(str::to_string)
}

/// Where each row of an older project's lock came from, for the rows the first inspection did not
/// set: the lock takes its models from the latest inspection, and a row may only say the first
/// one set it where `at_first` and `at_latest` recorded the same model. `project` is as saved,
/// before the lock is written into it.
fn row_origins(
    project: &Project,
    at_first: &BTreeMap<InspectionRole, String>,
    at_latest: &BTreeMap<InspectionRole, String>,
    latest_day: &str,
    built_in: &InspectionDefaults,
    fix_on_haiku: bool,
) -> BTreeMap<InspectionRole, RowOrigin> {
    InspectionRole::ALL
        .into_iter()
        .filter_map(|role| {
            let origin = match at_latest.get(&role) {
                Some(model) if at_first.get(&role) == Some(model) => return None,
                Some(_) => RowOrigin::Inspection {
                    on: latest_day.to_string(),
                },
                None if own_pick(project, built_in, role).is_some() => RowOrigin::Settings,
                None if role == InspectionRole::Fix && !fix_on_haiku => RowOrigin::Calibration,
                None => RowOrigin::BuiltInDefault,
            };
            Some((role, origin))
        })
        .collect()
}

/// The models a project is locked to from an inspection's record. Each role: what `recorded`
/// names; else the project's own setting when it is a pick of its own (set, and not just the
/// built-in default the project was seeded with); else `unrecorded`'s: for a project inspected
/// before the lock, the defaults in force when the lock shipped
/// ([`InspectionDefaults::before_the_lock`]).
pub fn models_from_record(
    project: &Project,
    recorded: &BTreeMap<InspectionRole, String>,
    built_in: &InspectionDefaults,
    unrecorded: &InspectionDefaults,
    fix_on_haiku: bool,
) -> BTreeMap<InspectionRole, String> {
    let own_pick = |role: InspectionRole| own_pick(project, built_in, role);
    let mut models: BTreeMap<InspectionRole, String> = InspectionRole::ALL
        .into_iter()
        .filter(|r| *r != InspectionRole::Fix)
        .map(|role| {
            let model = recorded
                .get(&role)
                .cloned()
                .or_else(|| own_pick(role))
                .unwrap_or_else(|| unrecorded.model(role).to_string());
            (role, model)
        })
        .collect();
    let fix = recorded
        .get(&InspectionRole::Fix)
        .cloned()
        .or_else(|| own_pick(InspectionRole::Fix))
        .unwrap_or_else(|| {
            if fix_on_haiku {
                unrecorded.fix_on_haiku.clone()
            } else {
                models
                    .get(&InspectionRole::Calibration)
                    .cloned()
                    .unwrap_or_else(|| unrecorded.calibration.clone())
            }
        });
    models.insert(InspectionRole::Fix, fix);
    models
}

/// Write `models` into the project's settings and mark it as set by `set_by` on `set_on`.
pub fn apply_lock(
    project: &mut Project,
    models: &BTreeMap<InspectionRole, String>,
    set_by: LockingInspectionId,
    set_on: &str,
) {
    for (role, model) in models {
        set_role_model(project, *role, model);
    }
    project.inspection_models = Some(InspectionModelLock {
        set_by,
        set_on: set_on.to_string(),
        inspected_with: models.clone(),
        origins: BTreeMap::new(),
        changes: Vec::new(),
    });
}

/// The day of an RFC 3339 time (`YYYY-MM-DD`).
fn day(rfc3339: &str) -> String {
    rfc3339.chars().take(10).collect()
}

/// Today (UTC), as the lock and its changes record it.
pub fn today() -> String {
    day(&crate::run_clock::now().to_rfc3339())
}

/// `project` as an inspection loads it: one inspected before the lock reads as locked from its
/// latest inspection's record. A project that has the mark, or no inspection that called a
/// model, is returned as it is. Saves nothing.
pub fn effective_project(
    inspections: &InspectionStore,
    built_in: &InspectionDefaults,
    mut project: Project,
) -> Project {
    if project.inspection_models.is_some() {
        return project;
    }
    // Read in place: a saved report holds thousands of findings, and every read of the project
    // list comes through here.
    let found = inspections.read_entries(&project.id, |entries| {
        let first = entries.iter().find(|e| called_a_model(e))?;
        let latest = entries.iter().rev().find(|e| called_a_model(e))?;
        let set_by = first
            .report
            .run_id
            .clone()
            .unwrap_or_else(|| first.id.clone());
        Some((
            (first.report.run_id.clone(), day(&first.started_at)),
            (latest.report.run_id.clone(), day(&latest.started_at)),
            set_by,
        ))
    });
    let Some(((first_run, set_on), (latest_run, latest_day), set_by)) = found else {
        return project;
    };
    let record = |run_id: &Option<String>| {
        run_id
            .as_deref()
            .and_then(|id| crate::run_store::read_record(id).ok())
            .map(|r| r.models)
    };
    let at_latest_run = record(&latest_run);
    let at_first_run = if first_run == latest_run {
        None
    } else {
        record(&first_run)
    };
    let at_first_run = at_first_run
        .as_ref()
        .or(at_latest_run.as_ref().filter(|_| first_run == latest_run));
    let (at_first, at_latest) = inspections.read_entries(&project.id, |entries| {
        let first = entries.iter().find(|e| called_a_model(e));
        let latest = entries.iter().rev().find(|e| called_a_model(e));
        (
            first
                .map(|e| recorded_models(e, at_first_run))
                .unwrap_or_default(),
            latest
                .map(|e| recorded_models(e, at_latest_run.as_ref()))
                .unwrap_or_default(),
        )
    });
    let fix_on_haiku = crate::efficiency::EfficiencyConfig::from_env_or_default().fix_on_haiku;
    let models = models_from_record(
        &project,
        &at_latest,
        built_in,
        &InspectionDefaults::before_the_lock(),
        fix_on_haiku,
    );
    let origins = row_origins(
        &project,
        &at_first,
        &at_latest,
        &latest_day,
        built_in,
        fix_on_haiku,
    );
    apply_lock(&mut project, &models, LockingInspectionId(set_by), &set_on);
    if let Some(lock) = project.inspection_models.as_mut() {
        lock.origins = origins;
    }
    project
}

impl crate::AppState {
    /// `project` as an inspection loads it ([`effective_project`]). Saves nothing.
    pub(crate) fn inspection_view(&self, project: Project) -> Project {
        effective_project(
            &self.inspections,
            &self.projects.inspection_defaults(),
            project,
        )
    }

    /// What a first lock resolves unset rows with. A project whose history was set aside as
    /// damaged was inspected before, so it never takes a default newer than the lock.
    pub(crate) fn first_lock_defaults(&self, project_id: &str) -> InspectionDefaults {
        if self.inspections.history_set_aside(project_id) {
            InspectionDefaults::before_the_lock()
        } else {
            self.projects.inspection_defaults()
        }
    }

    /// Save the lock of a project inspected before it existed, before something uses or changes
    /// its models. A project never inspected, or already locked, is returned as it is. `Ok(None)`
    /// when no project has that id.
    pub(crate) fn lock_inspected_project(&self, id: &str) -> std::io::Result<Option<Project>> {
        let Some(stored) = self.projects.get(id) else {
            return Ok(None);
        };
        if stored.inspection_models.is_some() {
            return Ok(Some(stored));
        }
        let view = self.inspection_view(stored.clone());
        if view.inspection_models.is_none() {
            return Ok(Some(stored));
        }
        self.projects.update_checked(id, |p| {
            if p.inspection_models.is_none() {
                copy_lock(p, &view);
            }
        })
    }

    /// Save the lock of a run about to make its first model call: `run_project` is the project as
    /// the run read it, its models being the ones the run calls. A first inspection's lock is
    /// named by `inspection_id`; a project already locked only records what this inspection
    /// started with. `as_read` is the project as it was stored when the run read it: a row that
    /// is different now was picked while the run prepared, so a first lock keeps that pick and
    /// records it as a change from the run's model.
    pub(crate) fn commit_inspection_lock(
        &self,
        run_project: &Project,
        as_read: &Project,
        inspection_id: &str,
    ) -> std::io::Result<()> {
        let defaults = self.first_lock_defaults(&run_project.id);
        let saved = self.projects.update_checked(&run_project.id, |p| {
            let mut picked = Vec::new();
            if p.inspection_models.is_none() {
                for role in InspectionRole::ALL {
                    if role_model(p, role) != role_model(as_read, role) {
                        picked.push((role, role_model(p, role).to_string()));
                    }
                }
                copy_lock(p, run_project);
            }
            if let Some(lock) = p.inspection_models.as_mut() {
                if lock.set_by.0.is_empty() {
                    lock.set_by = LockingInspectionId(inspection_id.to_string());
                }
                lock.inspected_with = role_models(run_project);
            }
            let before = p.clone();
            for (role, pick) in picked {
                // A row cleared in that time stands for its default: a locked row is never blank.
                let model = if pick.is_empty() {
                    blank_pick_model(run_project, &defaults, role)
                } else {
                    pick
                };
                set_role_model(p, role, &model);
            }
            let changes = changes_between(&before, p);
            record_changes(p, &changes, &today());
        })?;
        saved
            .map(|_| ())
            .ok_or_else(|| std::io::Error::other("the project is no longer there"))
    }

    /// Lock a project for a command line run imported into it, before the run is recorded: a
    /// project inspected before is locked from its own record first; one this is the first
    /// inspection of is locked to the models the run recorded.
    pub(crate) fn lock_for_import(
        &self,
        project_id: &str,
        report: &crate::onboard::ScanReport,
        run: &ModelsRecord,
    ) -> std::io::Result<()> {
        let Some(mut project) = self.lock_inspected_project(project_id)? else {
            return Ok(());
        };
        if project.inspection_models.is_some() {
            return Ok(());
        }
        let entry = InspectionEntry::from_report(
            project_id,
            report.clone(),
            crate::inspections::InspectionKind::Full,
        );
        if !called_a_model(&entry) {
            return Ok(());
        }
        let built_in = self.projects.inspection_defaults();
        let fix_on_haiku = crate::efficiency::EfficiencyConfig::from_env_or_default().fix_on_haiku;
        let models = models_from_record(
            &project,
            &recorded_models(&entry, Some(run)),
            &built_in,
            &built_in,
            fix_on_haiku,
        );
        let set_by = entry.report.run_id.clone().unwrap_or_default();
        apply_lock(
            &mut project,
            &models,
            LockingInspectionId(set_by),
            &day(&entry.started_at),
        );
        self.projects
            .update_checked(project_id, |p| {
                if p.inspection_models.is_none() {
                    copy_lock(p, &project);
                }
            })
            .map(|_| ())
    }

    /// Whether `model` is still available, as far as the model registry can say. A retired model
    /// is one the registry answers for and no longer lists: a Claude id in neither the built-in
    /// catalog nor the fetched Anthropic list, or a `provider/model` id missing from the
    /// OpenRouter list this process fetched. An id of any other shape was typed by hand and the
    /// registry never listed it, so it says nothing about it.
    pub(crate) fn model_is_listed(&self, model: &str) -> bool {
        let listed = crate::model_registry::registry_entry_for(model).is_some()
            || self
                .model_registry
                .all_entries()
                .iter()
                .chain(&self.model_registry.claude_entries_for_backend(true))
                .any(|entry| entry.id == model);
        if listed {
            return true;
        }
        if defaults::is_anthropic_model_id(model) {
            return false;
        }
        // A list that was never fetched, or came back empty, cannot show a model was removed.
        let fetched = self.model_registry.all_entries();
        let has_provider_list = fetched.iter().any(|entry| entry.id.contains('/'));
        !(model.contains('/') && has_provider_list)
    }
}

/// The model a blank pick on a locked row of `project` stands for: the built-in default, or for
/// the fix stage with the `fix_on_haiku` measure off, the calibration model it follows.
pub fn blank_pick_model(
    project: &Project,
    defaults: &InspectionDefaults,
    role: InspectionRole,
) -> String {
    if role == InspectionRole::Fix
        && !crate::efficiency::EfficiencyConfig::from_env_or_default().fix_on_haiku
    {
        role_model(project, InspectionRole::Calibration).to_string()
    } else {
        defaults.model(role).to_string()
    }
}

/// Whether applying `changes` to `project` must be asked about: at least one role would end on
/// another model than the project's inspections used.
pub fn changes_need_confirmation(
    project: &Project,
    changes: &[(InspectionRole, String, String)],
) -> bool {
    let lock = project.inspection_models.as_ref();
    changes
        .iter()
        .any(|(role, _, new)| lock.and_then(|l| l.used(*role)) != Some(new.as_str()))
}

/// Copy `from`'s locked models and its mark onto `to`.
fn copy_lock(to: &mut Project, from: &Project) {
    for role in InspectionRole::ALL {
        set_role_model(to, role, role_model(from, role));
    }
    to.inspection_models.clone_from(&from.inspection_models);
}

/// The roles an inspection calls a model in.
pub fn roles_called(finder: FinderChoice, deep: bool, clone_rules: bool) -> Vec<InspectionRole> {
    let mut roles = match finder {
        FinderChoice::Agent => vec![InspectionRole::Finder],
        FinderChoice::Engine => vec![InspectionRole::Audit, InspectionRole::Calibration],
    };
    roles.extend([
        InspectionRole::GroupReview,
        InspectionRole::Fix,
        InspectionRole::RuleFit,
        InspectionRole::DuplicateCheck,
    ]);
    // The deep tier runs on the scan model.
    if deep && !roles.contains(&InspectionRole::Audit) {
        roles.push(InspectionRole::Audit);
    }
    if clone_rules {
        roles.push(InspectionRole::CloneJudge);
    }
    roles
}

/// The refusal of a locked project whose model for one of `roles` the registry no longer lists.
/// `None` for a project without the lock: nothing is locked yet.
pub fn retired_model_refusal(
    project: &Project,
    roles: &[InspectionRole],
    is_listed: impl Fn(&str) -> bool,
) -> Option<String> {
    project.inspection_models.as_ref()?;
    roles.iter().find_map(|role| {
        let model = role_model(project, *role);
        (!model.is_empty() && !is_listed(model)).then(|| retired_refusal(model, *role))
    })
}

/// The refusal of a start whose request names another scan or calibration model than the one the
/// project is locked to. A locked model changes only by a confirmed change in the settings.
pub fn request_pick_refusal(project: &Project, picks: RequestPicks<'_>) -> Option<String> {
    project.inspection_models.as_ref()?;
    [
        (InspectionRole::Audit, non_blank(picks.audit)),
        (InspectionRole::Calibration, non_blank(picks.calibration)),
    ]
    .into_iter()
    .find_map(|(role, pick)| {
        let pick = pick?;
        let locked = role_model(project, role);
        (!locked.is_empty() && pick != locked).then(|| {
            format!(
                "The inspection did not start: this project's {} is {locked}, and the request \
                 asks for {pick}. Change it in the inspection settings.",
                role.row_label()
            )
        })
    })
}

/// The roles whose model differs between `before` and `after`, with both models.
pub fn changes_between(before: &Project, after: &Project) -> Vec<(InspectionRole, String, String)> {
    InspectionRole::ALL
        .into_iter()
        .filter_map(|role| {
            let old = role_model(before, role);
            let new = role_model(after, role);
            (old != new).then(|| (role, old.to_string(), new.to_string()))
        })
        .collect()
}

/// Record the confirmed `changes` on the project's mark. No mark, nothing to record.
pub fn record_changes(
    project: &mut Project,
    changes: &[(InspectionRole, String, String)],
    changed_on: &str,
) {
    if let Some(lock) = project.inspection_models.as_mut() {
        for (role, old, new) in changes {
            let inspections_used = lock.used(*role).unwrap_or(old).to_string();
            lock.changes.push(ModelChange {
                role: *role,
                old_model: old.clone(),
                new_model: new.clone(),
                inspections_used,
                changed_on: changed_on.to_string(),
            });
        }
    }
}

#[cfg(test)]
mod tests;
