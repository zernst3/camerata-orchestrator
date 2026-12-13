//! Each inspection stage's effort setting (#673) defaults to the effort the stage asked for before
//! it was a setting: the `scan::*_EFFORT` constants the server's `stage_effort` reads today. The
//! registry lives in `camerata_api_types::limits`, which cannot read these constants, so this test
//! keeps the two equal.

use camerata_api_types::limits::{InspectionStage, EFFORT_LEVELS};

use crate::scan;

#[test]
fn each_stage_effort_default_is_the_stages_effort_today() {
    for stage in InspectionStage::ALL {
        let today = match stage {
            InspectionStage::ScanPass => scan::SCAN_EFFORT,
            InspectionStage::Alternatives => scan::ALTERNATIVES_EFFORT,
            InspectionStage::DetailRegeneration => scan::DETAIL_EFFORT,
            InspectionStage::Calibration => scan::CALIBRATION_EFFORT,
            InspectionStage::GroupReview => scan::GROUP_REVIEW_EFFORT,
            InspectionStage::FixGeneration => scan::FIX_EFFORT,
            InspectionStage::RuleFit => scan::RULE_FIT_EFFORT,
        };
        assert_eq!(stage.default_effort(), today, "{stage:?}");
        assert!(EFFORT_LEVELS.contains(&today), "{stage:?}: {today}");
    }
}
