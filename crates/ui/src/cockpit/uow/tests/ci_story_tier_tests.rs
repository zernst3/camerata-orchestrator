//! Tests for the CI story tier of a rule item.

use super::{ci_story_tier_for, CiRuleItem, VCS_METADATA_RULE_IDS};

fn item(id: &str, enforcement: &str) -> CiRuleItem {
    CiRuleItem {
        id: id.to_string(),
        title: "t".to_string(),
        enforcement: enforcement.to_string(),
        linter: None,
    }
}

#[test]
fn process_metadata_rules_route_to_vcs_metadata_tier() {
    for id in VCS_METADATA_RULE_IDS {
        // Even though their corpus enforcement is "architectural", they route
        // to the vcs-metadata tier — not the architectural custom-checker story.
        assert_eq!(
            ci_story_tier_for(&item(id, "architectural")),
            "vcs-metadata",
            "{id} must route to the vcs-metadata tier"
        );
    }
}

#[test]
fn mechanical_rule_stays_mechanical() {
    assert_eq!(
        ci_story_tier_for(&item("LINT-NO-ANY-1", "mechanical")),
        "mechanical"
    );
}

#[test]
fn architectural_rule_stays_architectural() {
    assert_eq!(
        ci_story_tier_for(&item("ARCH-API-LAYERING-1", "architectural")),
        "architectural"
    );
}
