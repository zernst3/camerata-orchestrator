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

/// The report of `rows`, with the state in `ruled` (and after a blank its bucket) on every row at
/// that repository and line.
fn reviewed_of(rows: Vec<Finding>, ruled: &[(&str, usize, &str)]) -> ReviewedReport {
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
    let wires: HashMap<String, DispositionWire> = report
        .findings
        .iter()
        .filter_map(|f| {
            let at = |r: &&(&str, usize, &str)| (r.0, r.1) == (f.repo.as_str(), f.line);
            let (_, _, state) = ruled.iter().find(at)?;
            let (state, bucket) = state.split_once(' ').unwrap_or((state, ""));
            let wire = DispositionWire {
                state: state.to_string(),
                confirmed_by_client: state == "Ignored",
                bucket: bucket.to_string(),
                reason: "The risk is small".to_string(),
                ..DispositionWire::default()
            };
            Some((finding_key(f), wire))
        })
        .collect();
    assert!(wires.len() >= ruled.len());
    ReviewedReport::unreviewed(&report, &wires)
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
            confirmed_by_client: state == "Ignored",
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
    let reviewed = reviewed_of(rows, &[("acme/web", 7, "Ignored")]);
    let plan = plan(&reviewed);
    assert_eq!(plan.len(), 1, "the other has nothing left to do");
    let other = open.iter().find(|f| f.id != plan[0].id).expect("the other");
    assert_eq!(
        plan[0].siblings,
        vec![format!("acme/web: The group of {ONE}/1 ({})", other.id)]
    );
}

/// The workbook puts the group the name comes from first, also when another equally severe group
/// comes first by the fix order.
#[test]
fn an_equally_severe_group_with_an_earlier_fix_order_does_not_name_the_fix() {
    let app = "acme/app";
    // The second group is also at line 5, the only place that is to be fixed now.
    let rows = vec![
        at(app, ONE, 4, "medium"),
        at(app, TWO, 4, "medium"),
        at(app, TWO, 5, "medium"),
    ];
    let ruled = [(app, 4, "TechDebt Later"), (app, 5, "TechDebt Now")];
    let reviewed = reviewed_of(rows, &ruled);
    let plan = plan(&reviewed);
    assert_eq!(plan.len(), 1, "one change");
    assert_eq!(
        plan[0].class,
        crate::review_tree::FixClass::Order(crate::review_tree::FixOrder::First)
    );
    let name = format!("The group of {ONE}/1");
    assert_eq!(on_screen(&reviewed)[&plan[0].id], name, "the screen");
    assert_eq!(plan[0].label, name, "the workbook");
}

/// A Fix split over two repositories is named by its own rows: a group that is severe in the other
/// repository only does not lead it.
#[test]
fn a_split_fix_is_named_by_the_rows_of_its_own_repository() {
    let (app, web) = ("acme/app", "acme/web");
    let rows = vec![
        at(app, ONE, 4, "medium"),
        at(app, TWO, 4, "low"),
        at(web, ONE, 7, "medium"),
        at(web, TWO, 7, "high"),
    ];
    let reviewed = reviewed_of(rows, &[]);
    let plan = plan(&reviewed);
    assert_eq!(plan.len(), 2, "one Fix for each repository");
    for (repo, worst) in [(app, ONE), (web, TWO)] {
        let fix = plan.iter().find(|f| f.repo == repo).expect("its Fix");
        let name = format!("The group of {worst}/1");
        assert_eq!(on_screen(&reviewed)[&fix.id], name, "the screen, {repo}");
        assert_eq!(fix.label, name, "the workbook, {repo}");
    }
}

/// The names in a report none of whose rule groups has a name of its own, by the Fix's id: the
/// screen's, and the workbook's.
fn nameless(
    rows: Vec<Finding>,
    ruled: &[(&str, usize, &str)],
) -> (HashMap<String, String>, HashMap<String, String>) {
    let named = reviewed_of(rows, ruled);
    let mut report = named.report().as_scan_report().clone();
    for node in &mut report.tree.as_mut().expect("a tree").nodes {
        if node.level == crate::review_tree::NodeLevel::Subgroup {
            node.label = "All".to_string();
        }
    }
    let reviewed = ReviewedReport::unreviewed(&report.seal(), named.dispositions());
    let workbook = plan(&reviewed)
        .into_iter()
        .map(|f| (f.id, vocabulary::name_of_fix(&f.label, &f.rule_title)))
        .collect();
    (on_screen(&reviewed), workbook)
}

/// A Fix whose rule group has no name of its own has the title of the rule its first row counts
/// under, and not the name of the drawer the tree keeps that row in.
#[test]
fn a_fix_of_a_group_with_no_name_has_the_title_of_its_rows_rule() {
    let lint = |rule: &str, path: &str| {
        let mut f = row(rule, path, 4, "low");
        f.preview = true;
        f.preview_tool = Some("eslint".to_string());
        f
    };
    let mut made_up = row("AI-RAW-SQL", "src/a.ts", 4, "medium");
    made_up.confidence = Some("high".to_string());
    let mut dependency = row(DEP_AUDIT_RULE_ID, "package.json", 0, "medium");
    dependency.snippet = "lodash@4.17.0".to_string();
    let rows = [
        made_up,
        lint("quotes", "src/b.ts"),
        lint("prefer-const", "src/c.ts"),
        dependency,
    ];
    let expected = [
        "Raw sql",
        "Quotes",
        "Prefer const",
        "Known vulnerable dependency",
    ];
    let (screen, workbook): (Vec<_>, Vec<_>) = rows
        .into_iter()
        .map(|found| nameless(vec![found], &[]))
        .map(|(s, w)| (s.into_values().collect(), w.into_values().collect()))
        .map(|(s, w): (Vec<String>, Vec<String>)| (s.join(", "), w.join(", ")))
        .unzip();
    assert_eq!(workbook, expected, "the workbook");
    assert_eq!(screen, expected, "the screen");
}

/// The row that heads a group of several rules: the one the grouping put first while something is
/// left to do there, then the first of the others in the workbook's order (severity, then what the
/// rule cites, then the place). Each repository of a split Fix has its own.
#[test]
fn the_row_that_heads_a_group_with_no_name_is_the_same_on_both_sides() {
    let of = |repo: &str, rule: &str, line: usize, severity: &str| {
        let mut f = at(repo, ONE, line, severity);
        f.rule_id = rule.to_string();
        f
    };
    let (app, web) = ("acme/app", "acme/web");
    let mut lint = of(app, "quotes", 9, "low");
    lint.preview = true;
    lint.preview_tool = Some("eslint".to_string());
    // The grouping puts the first of the most severe rows first, whatever its line.
    let rows = vec![
        of(app, "ACME-GAMMA-1", 6, "medium"),
        of(app, "ACME-BETA-1", 5, "medium"),
        of(app, "ACME-ALPHA-1", 4, "low"),
        lint,
        of(web, "ACME-DELTA-1", 7, "low"),
    ];
    for (ruled, head) in [
        (vec![], "Acme gamma"),
        (vec![(app, 6, "Ignored")], "Acme beta"),
        (vec![(app, 6, "FalsePositive")], "Acme beta"),
        (vec![(app, 6, "Ignored"), (app, 5, "Ignored")], "Quotes"),
    ] {
        let (screen, workbook) = nameless(rows.clone(), &ruled);
        let names: std::collections::BTreeSet<&str> =
            workbook.values().map(String::as_str).collect();
        assert_eq!(names, [head, "Acme delta"].into(), "{ruled:?}");
        assert_eq!(screen, workbook, "{ruled:?}");
    }
}
