//! The effort each priced stage runs at, as the run estimate prices it (#866).
//!
//! Each inspection stage's effort is a project setting (#673), and the owner ruling on #661 says
//! the pre-flight estimate prices each stage's output from its effort. The stage's figures in the
//! estimate were measured at the stage's default effort (the `*_EFFORT` constants), so a stage at
//! its default is priced as it always was. A stage raised above its default thinks more on every
//! call, and the estimate adds that thinking, as output, to every call the stage makes
//! ([`extra_thinking_tokens_per_call`]). A stage set below its default keeps its default's figure:
//! the measured output holds thinking and text together and cannot be split, so lowering it could
//! price a stage under what it writes. The estimate then errs high, never low.

use camerata_api_types::limits::{InspectionStage, StageEfforts, EFFORT_LEVELS};

use super::{
    thinking_allowance_tokens, ALTERNATIVES_EFFORT, CALIBRATION_EFFORT, DETAIL_EFFORT, FIX_EFFORT,
    GROUP_REVIEW_EFFORT, RULE_FIT_EFFORT, SCAN_EFFORT,
};

/// The effort of every stage the run estimate prices, read from the same settings the run uses
/// (`camerata_api_types::limits::StageEfforts`). The rule fit judge is priced from the assumed
/// problems, so its effort is here too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunEfforts {
    pub scan: &'static str,
    pub alternatives: &'static str,
    pub detail: &'static str,
    pub calibration: &'static str,
    pub group_review: &'static str,
    pub rule_fit: &'static str,
    pub fix: &'static str,
}

impl Default for RunEfforts {
    /// Every stage at the effort it used before it was a setting: what a run with no project
    /// (`camerata inspect`) asks for.
    fn default() -> Self {
        Self {
            scan: SCAN_EFFORT,
            alternatives: ALTERNATIVES_EFFORT,
            detail: DETAIL_EFFORT,
            calibration: CALIBRATION_EFFORT,
            group_review: GROUP_REVIEW_EFFORT,
            rule_fit: RULE_FIT_EFFORT,
            fix: FIX_EFFORT,
        }
    }
}

/// The stages [`RunEfforts`] holds, in the order the Limits settings list them.
pub const PRICED_STAGES: [InspectionStage; 7] = [
    InspectionStage::ScanPass,
    InspectionStage::Alternatives,
    InspectionStage::DetailRegeneration,
    InspectionStage::Calibration,
    InspectionStage::GroupReview,
    InspectionStage::FixGeneration,
    InspectionStage::RuleFit,
];

impl RunEfforts {
    /// The efforts a run with `efforts` asks for.
    pub fn of(efforts: &StageEfforts) -> Self {
        Self {
            scan: efforts.get(InspectionStage::ScanPass),
            alternatives: efforts.get(InspectionStage::Alternatives),
            detail: efforts.get(InspectionStage::DetailRegeneration),
            calibration: efforts.get(InspectionStage::Calibration),
            group_review: efforts.get(InspectionStage::GroupReview),
            rule_fit: efforts.get(InspectionStage::RuleFit),
            fix: efforts.get(InspectionStage::FixGeneration),
        }
    }

    /// The effort `stage` runs at. A stage the estimate does not price gets its default.
    pub fn get(&self, stage: InspectionStage) -> &'static str {
        match stage {
            InspectionStage::ScanPass => self.scan,
            InspectionStage::Alternatives => self.alternatives,
            InspectionStage::DetailRegeneration => self.detail,
            InspectionStage::Calibration => self.calibration,
            InspectionStage::GroupReview => self.group_review,
            InspectionStage::FixGeneration => self.fix,
            InspectionStage::RuleFit => self.rule_fit,
        }
    }

    /// The output tokens each call of `stage` adds at its effort
    /// ([`extra_thinking_tokens_per_call`] against the stage's default).
    pub fn extra_tokens_per_call(&self, stage: InspectionStage) -> f64 {
        extra_thinking_tokens_per_call(self.get(stage), stage.default_effort())
    }

    /// The stages raised above their default, each as "Calibration at high", in the order the
    /// settings list them: what the pre-flight names so the figure says what it priced.
    pub fn raised(&self) -> Vec<String> {
        PRICED_STAGES
            .into_iter()
            .filter(|s| self.extra_tokens_per_call(*s) > 0.0)
            .map(|s| format!("{} at {}", s.label(), self.get(s)))
            .collect()
    }
}

/// The fix stage's model for the estimate, read through the same resolver the run uses
/// (`camerata_api_types::project::resolve_fix_model`): an explicit fix model wins, else Haiku
/// while `fix_on_haiku` is on, else the calibration model, else the scan model. The server
/// resolves the cockpit's fix model through this rule and the same setting the run reads and
/// reports it on the models response; the screen names and prices only that reported model and
/// never reads the setting itself, so the two agree while it is reported and a missing field
/// fails closed as unknown.
pub fn fix_model_for_estimate<'a>(
    explicit: Option<&'a str>,
    fix_on_haiku: bool,
    scan: Option<&'a str>,
    calibration: Option<&'a str>,
) -> Option<&'a str> {
    camerata_api_types::project::resolve_fix_model(explicit, fix_on_haiku, scan, calibration)
}

/// Where `effort` stands among the levels. An effort the levels do not know counts as the highest,
/// so it is priced high, never low.
fn rank(effort: &str) -> usize {
    EFFORT_LEVELS
        .iter()
        .position(|l| *l == effort)
        .unwrap_or(EFFORT_LEVELS.len())
}

/// The output tokens one call adds, as thinking, when its stage runs at `effort` instead of the
/// `default` its figures were measured at.
///
/// * At or below the default: nothing (see the module comment).
/// * Above it, up to `high`: the difference between the two thinking allowances
///   ([`thinking_allowance_tokens`], the table the run sizes each request's cap from), the most
///   more a call may think at the higher effort.
/// * Above `high` (`xhigh`, `max`): the whole allowance. The run gives these the `high` cap, and
///   the default's figures were measured as an average under its cap, so the estimate prices
///   every call thinking up to its cap, on top of what the default measured.
pub fn extra_thinking_tokens_per_call(effort: &str, default: &str) -> f64 {
    let (at, base) = (rank(effort), rank(default));
    if at <= base {
        return 0.0;
    }
    let allowance = f64::from(thinking_allowance_tokens(effort));
    if at <= rank("high") {
        (allowance - f64::from(thinking_allowance_tokens(default))).max(0.0)
    } else {
        allowance
    }
}
