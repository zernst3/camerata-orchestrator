//! Which run limits travel in a project export (#877), and the check an import makes.
//!
//! One rule for every Run limits row. A row is either project policy or the operator's own:
//!
//! - [`Travel::WithProject`]: the row travels in a project export. An import checks it against
//!   its bounds like a save, and refuses the whole file, naming the field, the value and the
//!   range, when it is out of range. The Loop guard was the first such row (#673).
//! - [`Travel::StaysOnMachine`]: the row is money for one engagement on one machine. It is never
//!   written into an export, and an import never reads it: a new project starts with no value (no
//!   default amount), and an overwrite keeps the value this machine already holds.
//!
//! The money rows stay: the engagement budget, the per-unit budget and the scheduled inspection
//! spend limit. Every other row travels.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{LimitKey, SavedLimits};

/// Whether a run limit travels in a project export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Travel {
    /// Project policy: exported, checked against its bounds on import.
    WithProject,
    /// The operator's or the engagement's: never exported, never imported.
    StaysOnMachine,
}

impl LimitKey {
    /// Whether this limit travels in a project export (#877). Every key is listed by name, so a
    /// new limit cannot be added without deciding.
    pub fn travel(self) -> Travel {
        match self {
            // Money for one engagement on one machine.
            LimitKey::EngagementBudgetDollars
            | LimitKey::PerUnitBudgetDollars
            | LimitKey::ScheduledInspectionSpendDollars => Travel::StaysOnMachine,
            LimitKey::AgentsAtOnce
            | LimitKey::CompilingAgents
            | LimitKey::ReviewRounds
            | LimitKey::LoopGuard
            | LimitKey::MessagesPerAgent
            | LimitKey::OpenQuestions
            | LimitKey::AgentTurns
            | LimitKey::CliTurns
            | LimitKey::CliTimeMinutes
            | LimitKey::CliDailyTokens
            | LimitKey::EscalationSteps
            | LimitKey::ContainerTimeoutMinutes
            | LimitKey::WorkInProgress
            | LimitKey::UsageLinePercent
            | LimitKey::RenameLimit
            | LimitKey::ImporterFiles
            | LimitKey::BatchHighlightBudgetSeconds => Travel::WithProject,
        }
    }
}

/// One travelling limit an import set: away from its default on a new project, or to a new value
/// on an overwrite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BroughtIn {
    pub key: LimitKey,
    /// The row name in Settings.
    pub label: String,
    pub value: u64,
    /// What the number counts.
    pub unit: String,
    /// On an overwrite, the value this machine held before it (`None` when the row was not set).
    /// Always `None` on a new project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<u64>,
}

/// What an import did with the run limits in its file, for the import summary.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedLimits {
    /// The travelling limits the file set away from their defaults, in Settings order.
    #[serde(default)]
    pub brought_in: Vec<BroughtIn>,
    /// The limits that stay on each machine that the file carried anyway (an older export), by
    /// row name, in Settings order. None of them was imported.
    #[serde(default)]
    pub left_out: Vec<String>,
    /// Whether the import overwrote a project on this machine: then `brought_in` lists every
    /// travelling limit whose value changed, a row sent back to its default included.
    #[serde(default)]
    pub overwrite: bool,
    /// Whether the file carried effort settings (an export made before #993). They are never
    /// read: this machine's effort settings apply, and the summary says so.
    #[serde(default)]
    pub effort_left_out: bool,
}

/// The import summary's line for a file that carried effort settings (#993, PO ruling).
pub const EFFORT_NOT_IMPORTED: &str =
    "Effort settings were not brought in: this machine's effort settings apply.";

impl ImportedLimits {
    /// The sentences the import summary shows about limits.
    pub fn summary(&self) -> String {
        let listed: Vec<String> = self
            .brought_in
            .iter()
            .map(|b| match (self.overwrite, b.was) {
                (true, Some(was)) => format!("{} {} {} (was {was})", b.label, b.value, b.unit),
                (true, None) => format!("{} {} {} (was not set)", b.label, b.value, b.unit),
                (false, _) => format!("{} {} {}", b.label, b.value, b.unit),
            })
            .collect();
        let mut summary = match (self.overwrite, listed.is_empty()) {
            // A file with no limits block brings in nothing and leaves every row at its default.
            (false, true) => "No limits brought in: every limit is at its default.".to_string(),
            (false, false) => format!("Limits brought in: {}.", listed.join(", ")),
            (true, true) => "No limits changed.".to_string(),
            // The count first, so a long list reads at a glance in the toast.
            (true, false) => format!("Limits changed ({}): {}.", listed.len(), listed.join(", ")),
        };
        if !self.left_out.is_empty() {
            summary.push_str(&format!(
                " Not imported, each machine sets its own: {}.",
                self.left_out.join(", ")
            ));
        }
        if self.effort_left_out {
            summary.push(' ');
            summary.push_str(EFFORT_NOT_IMPORTED);
        }
        summary
    }
}

/// A checked import: the travelling run limits to save, and what to tell the operator.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckedImport {
    /// The travelling run limits from the file, checked, by [`LimitKey::id`].
    pub run: BTreeMap<String, Value>,
    pub summary: ImportedLimits,
}

/// Check the run limits an import file carries, by [`LimitKey::id`]. The caller puts the file's
/// Loop guard (`max_iterations`) under `loop_guard` and its per-unit budget, if any, under
/// `per_unit_budget_dollars`. Refused, with the field, the value and the range, when a
/// travelling limit is out of its bounds or not a whole number, or when the file names a limit
/// this version does not know.
pub fn check_import(run: &BTreeMap<String, Value>) -> Result<CheckedImport, String> {
    const FIX: &str = "Nothing was imported. Fix the value in the file and import again.";
    if let Some(unknown) = run.keys().find(|id| LimitKey::from_id(id).is_none()) {
        return Err(format!(
            "This import has a limit \"{unknown}\" that this version of Camerata does not know. \
             Nothing was imported. Remove it from the file and import again."
        ));
    }
    let mut checked = CheckedImport::default();
    // Settings order, so the summary lists the rows the way Settings shows them.
    for key in LimitKey::ALL {
        let Some(raw) = run.get(key.id()) else {
            continue;
        };
        let spec = key.spec();
        if key.travel() == Travel::StaysOnMachine {
            // Never read: not checked, not kept. Named so the operator knows it was left out.
            if !raw.is_null() {
                checked.summary.left_out.push(spec.label.to_string());
            }
            continue;
        }
        let value = match raw
            .as_i64()
            .map(i128::from)
            .or(raw.as_u64().map(i128::from))
        {
            Some(n) => n,
            None => {
                return Err(format!(
                    "The {} in this import is {raw}, which is not a whole number from {} to {}. \
                     {FIX}",
                    spec.label, spec.min, spec.max
                ))
            }
        };
        let in_bounds = u64::try_from(value)
            .ok()
            .filter(|v| spec.check(Some(*v)).is_ok());
        let Some(value) = in_bounds else {
            return Err(format!(
                "The {} in this import is {value}, which is outside {} to {}. {FIX}",
                spec.label, spec.min, spec.max
            ));
        };
        checked.run.insert(key.id().to_string(), Value::from(value));
        if spec.default != Some(value) {
            checked.summary.brought_in.push(BroughtIn {
                key,
                label: spec.label.to_string(),
                value,
                unit: spec.unit.to_string(),
                was: None,
            });
        }
    }
    Ok(checked)
}

impl CheckedImport {
    /// What an overwrite did to the project's limits on this machine: every travelling row whose
    /// value changed, a row the file leaves out and so sends back to its default included.
    /// `before` holds the project's run limits as they were before the overwrite, by
    /// [`LimitKey::id`], with its Loop guard (`max_iterations`) under `loop_guard`. A row with
    /// no saved value counts as its default.
    pub fn overwrite_summary(&self, before: &BTreeMap<String, Value>) -> ImportedLimits {
        let value_in = |run: &BTreeMap<String, Value>, key: LimitKey| {
            run.get(key.id())
                .and_then(Value::as_u64)
                .or(key.spec().default)
        };
        let brought_in = LimitKey::ALL
            .into_iter()
            .filter(|key| key.travel() == Travel::WithProject)
            .filter_map(|key| {
                let was = value_in(before, key);
                let now = value_in(&self.run, key)?;
                (was != Some(now)).then(|| {
                    let spec = key.spec();
                    BroughtIn {
                        key,
                        label: spec.label.to_string(),
                        value: now,
                        unit: spec.unit.to_string(),
                        was,
                    }
                })
            })
            .collect();
        ImportedLimits {
            brought_in,
            left_out: self.summary.left_out.clone(),
            overwrite: true,
            effort_left_out: self.summary.effort_left_out,
        }
    }
}

impl SavedLimits {
    /// These limits as an export carries them: without the rows that stay on each machine and
    /// without the effort settings, which no import reads (#993, PO ruling).
    pub fn for_export(&self) -> SavedLimits {
        SavedLimits {
            run: self
                .run
                .iter()
                .filter(|(id, _)| travels(id))
                .map(|(id, v)| (id.clone(), v.clone()))
                .collect(),
            automatic_effort: None,
            tier_effort: BTreeMap::new(),
            stage_effort: BTreeMap::new(),
        }
    }

    /// Whether these limits, read from an import file, carry any effort setting (an export made
    /// before #993). The import never reads them; its summary says so.
    pub fn carries_effort(&self) -> bool {
        self.automatic_effort.is_some()
            || !self.tier_effort.is_empty()
            || !self.stage_effort.is_empty()
    }

    /// These limits after an import: this machine's own values for the rows that stay and the
    /// effort settings, with the import's travelling `run` limits in place of its own.
    pub fn with_imported_run(&self, run: &BTreeMap<String, Value>) -> SavedLimits {
        let mut merged = self.clone();
        merged.run.retain(|id, _| !travels(id));
        merged.run.extend(
            run.iter()
                .filter(|(id, _)| travels(id))
                // The Loop guard is the project's own `max_iterations`, never a map entry.
                .filter(|(id, _)| id.as_str() != LimitKey::LoopGuard.id())
                .map(|(id, v)| (id.clone(), v.clone())),
        );
        merged
    }
}

/// Whether the limit saved under `id` travels. A key this version does not know is kept out of
/// an export and an import alike (the import refuses it first).
fn travels(id: &str) -> bool {
    LimitKey::from_id(id).is_some_and(|k| k.travel() == Travel::WithProject)
}

#[cfg(test)]
#[path = "travel_tests.rs"]
mod tests;
