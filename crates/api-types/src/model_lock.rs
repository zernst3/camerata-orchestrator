//! The models an inspected project is locked to (#1612).
//!
//! A project keeps the models of its first inspection until the operator changes them himself.
//! The lock writes the exact model id of every role an inspection calls into the project's own
//! settings and saves this mark beside them. These are the wire shapes the server saves and the
//! settings screen reads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The id of the inspection that set a project's models: the id of its saved run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LockingInspectionId(pub String);

/// A role an inspection calls a model in. The app chat and the development steps are not
/// inspection roles and are never locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionRole {
    Finder,
    GroupReview,
    DuplicateCheck,
    RuleFit,
    CloneJudge,
    Audit,
    Calibration,
    Fix,
}

impl InspectionRole {
    /// Every inspection role.
    pub const ALL: [InspectionRole; 8] = [
        InspectionRole::Finder,
        InspectionRole::Audit,
        InspectionRole::Calibration,
        InspectionRole::GroupReview,
        InspectionRole::Fix,
        InspectionRole::RuleFit,
        InspectionRole::DuplicateCheck,
        InspectionRole::CloneJudge,
    ];

    /// The `step` the step-models route takes for this role.
    pub fn step_key(self) -> &'static str {
        match self {
            InspectionRole::Finder => "finder_model",
            InspectionRole::Audit => "audit",
            InspectionRole::Calibration => "calibration",
            InspectionRole::GroupReview => "group_review",
            InspectionRole::Fix => "fix",
            InspectionRole::RuleFit => "rule_fit",
            InspectionRole::DuplicateCheck => "duplicate_check",
            InspectionRole::CloneJudge => "clone_judge",
        }
    }

    /// The role a step key of the step-models route names, `None` for a step that is not an
    /// inspection role.
    pub fn from_step_key(step: &str) -> Option<Self> {
        let step = step.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|r| r.step_key() == step)
    }

    /// The name of the role's row in the inspection settings.
    pub fn row_label(self) -> &'static str {
        match self {
            InspectionRole::Finder => "Finder model",
            InspectionRole::Audit => "Scan model",
            InspectionRole::Calibration => "Calibration model",
            InspectionRole::GroupReview => "Group review model",
            InspectionRole::Fix => "Fix model",
            InspectionRole::RuleFit => "Rule fit model",
            InspectionRole::DuplicateCheck => "Duplicate check model",
            InspectionRole::CloneJudge => "Clone judge model",
        }
    }
}

/// One confirmed change by hand to a locked role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelChange {
    pub role: InspectionRole,
    pub old_model: String,
    pub new_model: String,
    /// The model the project's inspections had used for the role when it was changed. Differs
    /// from `old_model` after two changes with no inspection between them.
    #[serde(default)]
    pub inspections_used: String,
    /// `YYYY-MM-DD` (UTC).
    pub changed_on: String,
}

/// Where a row's model came from, when the first inspection did not set it: only a project
/// inspected before the lock has such rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum RowOrigin {
    /// Recorded by a later inspection than the first, made on `on` (`YYYY-MM-DD`).
    Inspection { on: String },
    /// The latest inspection recorded none: the project's own saved pick.
    Settings,
    /// The latest inspection recorded none for the fix stage and nothing was picked: the row
    /// follows the calibration model.
    Calibration,
    /// The latest inspection recorded none and nothing was picked: the built-in default.
    BuiltInDefault,
}

/// The mark "inspection models set by" on a project, with every change made by hand since.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectionModelLock {
    pub set_by: LockingInspectionId,
    /// `YYYY-MM-DD` (UTC).
    pub set_on: String,
    /// The model each role had when the project's last inspection started: what "this project's
    /// inspections used" names, so two changes with no inspection between them never name a
    /// model that no inspection ran on.
    #[serde(default)]
    pub inspected_with: BTreeMap<InspectionRole, String>,
    /// The rows the first inspection did not set. A row not named here was set by it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub origins: BTreeMap<InspectionRole, RowOrigin>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<ModelChange>,
}

impl InspectionModelLock {
    /// The latest change by hand to `role`, if there is one.
    pub fn latest_change(&self, role: InspectionRole) -> Option<&ModelChange> {
        self.changes.iter().rev().find(|c| c.role == role)
    }

    /// The latest change to `role` that was not taken back. When a change leads back to the
    /// model the inspections had used before it, that change and the ones right before it from
    /// the same inspection model are passed over.
    pub fn standing_change(&self, role: InspectionRole) -> Option<&ModelChange> {
        fn used_before(change: &ModelChange) -> &str {
            if change.inspections_used.is_empty() {
                &change.old_model
            } else {
                &change.inspections_used
            }
        }
        let mut changes: Vec<&ModelChange> =
            self.changes.iter().filter(|c| c.role == role).collect();
        while let Some(last) = changes.last() {
            let used = used_before(last);
            if last.new_model != used {
                break;
            }
            while changes.last().is_some_and(|c| used_before(c) == used) {
                changes.pop();
            }
        }
        changes.pop()
    }

    /// The model the project's inspections used for `role`, when recorded.
    pub fn used(&self, role: InspectionRole) -> Option<&str> {
        self.inspected_with.get(&role).map(String::as_str)
    }
}
