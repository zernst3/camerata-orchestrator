//! Which model each model-calling stage of a run ran on, as the run itself recorded it (#584).
//!
//! The client report's "How this was done" page lists every model stage the run used with the
//! model it ran on. That list must come from the run's own record, never from today's defaults
//! or settings, so a re-export of a saved run years later still names what actually ran.
//!
//! The per-call record is [`crate::stage_telemetry::StageUsage::models`] (the API backend's
//! served model, or the CLI backend's requested one), [`crate::stage_telemetry::StageUsage::
//! modes`] (batch or live) and [`crate::stage_telemetry::StageUsage::efforts`] (the reasoning
//! effort the call was sent at, #661). That telemetry is operator-only and carries cost figures, so it is
//! never read by an exporter. This module is the client-facing copy of the part a client may
//! read: per stage, the model ids, the modes and the efforts, and nothing else. The pipeline
//! writes it on the scan ledger at the same points it writes the telemetry
//! ([`RecordedStageModels::from_telemetry`] and [`RecordedStageModels::absorb`]), and the export
//! reads only this.
//!
//! A ledger written before this record existed has `None`; the export then falls back to the
//! single-model fields of [`crate::onboard::ScanProvenance`] and says "not recorded" for every
//! stage it cannot name (`report_export::model_stages`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::stage_telemetry::{Stage, StageTelemetry};

/// One model stage of a run: the models its calls ran on and the modes they ran in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageModelRecord {
    pub stage: Stage,
    /// Calls per model, keyed as [`crate::stage_telemetry::StageUsage::models`] keys them (a CLI
    /// call's key ends ` (requested)`).
    pub models: BTreeMap<String, u64>,
    /// Calls per mode (`batch`, `live`). Empty when the telemetry the record was copied from did
    /// not record modes.
    #[serde(default)]
    pub modes: BTreeMap<String, u64>,
    /// Calls per reasoning effort, keyed as [`crate::stage_telemetry::StageUsage::efforts`] keys
    /// them (`default` for a call that set none). Empty for a record written before the effort
    /// was recorded (#661): the report then says nothing about the stage's effort.
    #[serde(default)]
    pub efforts: BTreeMap<String, u64>,
}

/// Every model stage a run made at least one call in, in pipeline order ([`Stage::ALL`]). An
/// empty list is a run that made no model call.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedStageModels {
    pub stages: Vec<StageModelRecord>,
    /// Findings the fix stage asked the model for that ended on the rule's standard fix (the
    /// model's fix never passed the self-check, the spend limit stopped it or every call failed).
    /// `None` when the fix stage made no call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_fix_fallbacks: Option<u64>,
    /// True for a run saved before this record existed, when a newer build later ran one of its
    /// stages (the duplicate check, the group review, a recheck's clone check part): the record
    /// holds only those stages, and the export lists the run's other stages as an older run's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub partial: bool,
}

impl RecordedStageModels {
    /// The client-facing part of a telemetry snapshot: each stage's models and modes, and the
    /// fix stage's fallbacks.
    pub fn from_telemetry(telemetry: &StageTelemetry) -> Self {
        let stages: Vec<StageModelRecord> = telemetry
            .stages
            .iter()
            .filter(|s| s.usage.calls > 0)
            .map(|s| StageModelRecord {
                stage: s.stage,
                models: s.usage.models.clone(),
                modes: s.usage.modes.clone(),
                efforts: s.usage.efforts.clone(),
            })
            .collect();
        let fix_ran = stages.iter().any(|s| s.stage == Stage::FixGeneration);
        let standard_fix_fallbacks = fix_ran.then(|| {
            telemetry.fix_outcome.map_or(0, |o| {
                o.gave_up
                    .saturating_add(o.cap_stopped)
                    .saturating_add(o.transport_failed)
            })
        });
        Self {
            stages,
            standard_fix_fallbacks,
            partial: false,
        }
    }

    /// Fold a later stage's telemetry (the group review, the duplicate check) into this record:
    /// a stage the fresh snapshot carries replaces the same stage here, a new one is added, and
    /// the list stays in pipeline order.
    pub fn absorb(&mut self, fresh: &StageTelemetry) {
        let fresh = Self::from_telemetry(fresh);
        for record in fresh.stages {
            match self.stages.iter_mut().find(|s| s.stage == record.stage) {
                Some(have) => *have = record,
                None => self.stages.push(record),
            }
        }
        self.stages
            .sort_by_key(|s| Stage::ALL.iter().position(|a| *a == s.stage));
        if fresh.standard_fix_fallbacks.is_some() {
            self.standard_fix_fallbacks = fresh.standard_fix_fallbacks;
        }
    }

    /// The record a newer build starts for a run saved before this record existed: no stage
    /// yet, and [`Self::partial`] set.
    pub fn partial() -> Self {
        Self {
            partial: true,
            ..Self::default()
        }
    }

    /// Add `calls` calls of `stage` on the model keyed `model` (named as
    /// [`crate::stage_telemetry::model_key_of`] names it) in `mode` at `effort` (keyed as
    /// [`crate::stage_telemetry::effort_key_of`] keys it): a call counted outside the stage
    /// meter, such as a recheck's re-asked part. Adds to what the stage already holds. An empty
    /// `effort` (a reply that named no model, [`crate::stage_telemetry::call_effort_key`]) is not
    /// counted.
    pub fn add_calls(&mut self, stage: Stage, model: &str, mode: &str, effort: &str, calls: u64) {
        if calls == 0 {
            return;
        }
        if self.stage(stage).is_none() {
            self.stages.push(StageModelRecord {
                stage,
                models: BTreeMap::new(),
                modes: BTreeMap::new(),
                efforts: BTreeMap::new(),
            });
            self.stages
                .sort_by_key(|s| Stage::ALL.iter().position(|a| *a == s.stage));
        }
        if let Some(record) = self.stages.iter_mut().find(|s| s.stage == stage) {
            *record.models.entry(model.to_string()).or_default() += calls;
            *record.modes.entry(mode.to_string()).or_default() += calls;
            if !effort.is_empty() {
                *record.efforts.entry(effort.to_string()).or_default() += calls;
            }
        }
    }

    /// The record of a saved run after later work on it that re-ran some of its stages for a few
    /// rules (the app's rescan of alternatives): each stage's calls are ADDED to what the run
    /// already holds, so the models the first build used stay listed beside the new ones. A run
    /// saved before this record existed starts a [`Self::partial`] record. Contrast
    /// [`Self::absorb`], for a stage that is run again as a whole and replaces its record.
    pub fn with_later_calls(saved: Option<&Self>, fresh: &StageTelemetry) -> Self {
        let mut record = saved.cloned().unwrap_or_else(Self::partial);
        let fresh = Self::from_telemetry(fresh);
        for later in fresh.stages {
            for (model, calls) in &later.models {
                // Counted once per call: the modes are added below, from the same calls.
                record.add_model_calls(later.stage, model, *calls);
            }
            for (mode, calls) in &later.modes {
                record.add_mode_calls(later.stage, mode, *calls);
            }
            for (effort, calls) in &later.efforts {
                record.add_effort_calls(later.stage, effort, *calls);
            }
        }
        if let Some(n) = fresh.standard_fix_fallbacks {
            record.standard_fix_fallbacks =
                Some(record.standard_fix_fallbacks.unwrap_or(0).saturating_add(n));
        }
        record
    }

    /// The stage's record, added in pipeline order when the run had none.
    fn stage_entry(&mut self, stage: Stage) -> &mut StageModelRecord {
        let index = match self.stages.iter().position(|s| s.stage == stage) {
            Some(i) => i,
            None => {
                let order = |s: Stage| Stage::ALL.iter().position(|a| *a == s);
                let at = self
                    .stages
                    .iter()
                    .position(|s| order(s.stage) > order(stage))
                    .unwrap_or(self.stages.len());
                self.stages.insert(
                    at,
                    StageModelRecord {
                        stage,
                        models: BTreeMap::new(),
                        modes: BTreeMap::new(),
                        efforts: BTreeMap::new(),
                    },
                );
                at
            }
        };
        &mut self.stages[index]
    }

    fn add_model_calls(&mut self, stage: Stage, model: &str, calls: u64) {
        if calls > 0 {
            *self
                .stage_entry(stage)
                .models
                .entry(model.to_string())
                .or_default() += calls;
        }
    }

    fn add_mode_calls(&mut self, stage: Stage, mode: &str, calls: u64) {
        if calls > 0 {
            *self
                .stage_entry(stage)
                .modes
                .entry(mode.to_string())
                .or_default() += calls;
        }
    }

    fn add_effort_calls(&mut self, stage: Stage, effort: &str, calls: u64) {
        if calls > 0 {
            *self
                .stage_entry(stage)
                .efforts
                .entry(effort.to_string())
                .or_default() += calls;
        }
    }

    /// The record of `stage`, when the run made a call in it.
    pub fn stage(&self, stage: Stage) -> Option<&StageModelRecord> {
        self.stages.iter().find(|s| s.stage == stage)
    }
}

#[cfg(test)]
mod tests;
