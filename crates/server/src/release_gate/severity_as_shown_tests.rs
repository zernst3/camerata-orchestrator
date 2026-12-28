//! A row whose severity a rule's bound would still move at export is refused, by name.

use super::problems;
use crate::onboard::Finding;
use camerata_api_types::audit::FindingKind;

fn rules() -> camerata_rules::RuleSet {
    let mut rule = camerata_rules::bare_rule("FLOOR-1", "test-fixture");
    rule.min_severity = Some("high".to_string());
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule);
    set
}

fn row(severity: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: "src/a.rs".to_string(),
        line: 3,
        rule_id: "FLOOR-1".to_string(),
        severity: severity.to_string(),
        kind: Some(FindingKind::Defect),
        ..Finding::default()
    }
}

#[test]
fn a_row_a_bound_would_still_move_is_refused_and_a_settled_one_is_not() {
    let found = problems(&[row("medium"), row("high")], Some(&rules()));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].location, "src/a.rs line 3");
    assert!(
        found[0].message.contains(
            "shows this finding at medium severity and its rule would make the package say high"
        ),
        "{}",
        found[0].message
    );
    assert!(problems(&[row("medium")], None).is_empty());
}
