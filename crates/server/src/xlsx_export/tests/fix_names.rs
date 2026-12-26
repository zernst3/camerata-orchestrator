//! What a Fix is called: by one of its rule groups, the same one on the review screen and in the
//! workbook, and by a name in every place that points to it.

use super::*;
use crate::review_view::test_support::{compose, row, sealed, Stores};

const ONE: &str = "ACME-FIRST-1";
const TWO: &str = "ACME-SECOND-1";

fn at(repo: &str, rule: &str, line: usize, severity: &str) -> Finding {
    let mut f = row(rule, "src/a.ts", line, severity);
    f.repo = repo.to_string();
    f.group_path = vec![
        "cat:x".to_string(),
        format!("rule:{rule}"),
        format!("sub:{rule}/1"),
    ];
    f
}

fn reviewed_of(rows: Vec<Finding>, accepted: &[(&str, usize)]) -> ReviewedReport {
    let report = sealed(rows, |report| {
        report.repos = vec!["acme/app".to_string(), "acme/web".to_string()];
        let findings = report.findings.clone();
        let tree = report.tree.as_mut().expect("a tree");
        for node in &mut tree.nodes {
            if let Some(rule) = node.id.strip_prefix("sub:") {
                node.label = format!("The group of {rule}");
            }
        }
        tree.refresh_fixes(&findings);
    });
    let ruled: HashMap<String, DispositionWire> = report
        .findings
        .iter()
        .filter(|f| accepted.contains(&(f.repo.as_str(), f.line)))
        .map(|f| {
            let wire = DispositionWire {
                state: "Ignored".to_string(),
                reason: "The risk is small".to_string(),
                ..DispositionWire::default()
            };
            (finding_key(f), wire)
        })
        .collect();
    assert_eq!(ruled.len(), accepted.len());
    ReviewedReport::unreviewed(&report, &ruled)
}

fn plan(reviewed: &ReviewedReport) -> Vec<subgroups::FixFacts> {
    let (rows, deps) = partition_rows_for(reviewed, None, &HashMap::new(), false);
    subgroups::plan_facts(reviewed, &rows, &deps, None)
}

/// The name of each Fix on the review screen, by its id.
fn on_screen(reviewed: &ReviewedReport) -> HashMap<String, String> {
    let view = compose(reviewed, &Stores::default(), |c| c.tree());
    let bare = |id: String| id.trim_start_matches("fix:").to_string();
    view.fix_names
        .into_iter()
        .map(|(id, name)| (bare(id), name))
        .collect()
}

#[test]
fn a_fix_with_two_rule_groups_is_named_by_the_worst_on_the_screen_and_in_the_workbook() {
    let app = "acme/app";
    for (one, two, worst) in [
        ("high", "medium", ONE),
        ("medium", "high", TWO),
        ("low", "critical", TWO),
        // Equal: the same one in both places.
        ("medium", "medium", ONE),
    ] {
        let rows = vec![at(app, ONE, 4, one), at(app, TWO, 4, two)];
        let reviewed = reviewed_of(rows, &[]);
        let plan = plan(&reviewed);
        assert_eq!(plan.len(), 1, "one change");
        let name = format!("The group of {worst}/1");
        assert_eq!(plan[0].label, name, "the workbook, {one} and {two}");
        assert_eq!(
            on_screen(&reviewed)[&plan[0].id],
            name,
            "the screen, {one} and {two}"
        );
    }
}

/// A group with nothing left to do leaves the plan's Fix. The name follows it on both sides.
#[test]
fn a_group_that_is_accepted_or_ruled_out_does_not_name_the_fix() {
    let app = "acme/app";
    let rows = vec![at(app, ONE, 4, "medium"), at(app, TWO, 4, "high")];
    let open = reviewed_of(rows, &[]);
    let before = plan(&open);
    assert_eq!(before[0].label, format!("The group of {TWO}/1"));
    let row = open.report().findings.iter().find(|f| f.rule_id == TWO);
    let key = finding_key(row.expect("the row"));
    for state in ["Ignored", "FalsePositive"] {
        let wire = DispositionWire {
            state: state.to_string(),
            reason: "The helper is only for tests".to_string(),
            ..DispositionWire::default()
        };
        let ruled = HashMap::from([(key.clone(), wire)]);
        let reviewed = ReviewedReport::unreviewed(open.report(), &ruled);
        let plan = plan(&reviewed);
        assert_eq!(plan[0].id, before[0].id);
        assert_eq!(plan[0].label, format!("The group of {ONE}/1"), "{state}");
        assert_eq!(on_screen(&reviewed)[&plan[0].id], plan[0].label, "{state}");
    }
}

/// "Same change in" names the other Fix also when nothing is left to do there, and so the plan
/// does not list it.
#[test]
fn the_same_change_with_nothing_left_to_do_is_still_named() {
    let rows = vec![
        at("acme/app", ONE, 4, "medium"),
        at("acme/web", ONE, 7, "medium"),
    ];
    let open = plan(&reviewed_of(rows.clone(), &[]));
    assert_eq!(open.len(), 2, "one Fix for each repository");
    let reviewed = reviewed_of(rows, &[("acme/web", 7)]);
    let plan = plan(&reviewed);
    assert_eq!(plan.len(), 1, "the other has nothing left to do");
    let other = open.iter().find(|f| f.id != plan[0].id).expect("the other");
    assert_eq!(
        plan[0].siblings,
        vec![format!("acme/web: The group of {ONE}/1 ({})", other.id)]
    );
}
