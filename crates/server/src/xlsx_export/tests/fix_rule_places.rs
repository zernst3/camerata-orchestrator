//! What a Fix says beside its number of places (#1772): where each of its rules is, and how many
//! places it shares with another Fix. Both count the places to do, as the number does.

use super::*;
use crate::review_view::test_support::{row, sealed};

/// A rule at every line of the file, one at four of them, and one at two of them and elsewhere.
/// The first two are one change, the third shares two places with it.
const ALL: &str = "ACME-ALL-1";
const SOME: &str = "ACME-SOME-1";
const OTHER: &str = "ACME-OTHER-1";

fn at(rule: &str, path: &str, line: usize) -> Finding {
    let mut f = row(rule, path, line, "medium");
    f.group_path = vec![
        "cat:x".to_string(),
        format!("rule:{rule}"),
        format!("sub:{rule}/1"),
    ];
    f
}

/// The Fix plan once the risks at `accepted` are accepted.
fn plan(accepted: &[Finding]) -> Vec<subgroups::FixFacts> {
    let mut rows: Vec<Finding> = (1..=5).map(|line| at(ALL, "src/a.ts", line)).collect();
    rows.extend((1..=4).map(|line| at(SOME, "src/a.ts", line)));
    rows.extend([at(OTHER, "src/a.ts", 1), at(OTHER, "src/a.ts", 5)]);
    rows.push(at(OTHER, "src/b.ts", 9));
    let report = sealed(rows, |report| {
        let findings = report.findings.clone();
        let tree = report.tree.as_mut().expect("a tree");
        tree.refresh_fixes(&findings);
    });
    let ruled: HashMap<String, DispositionWire> = accepted
        .iter()
        .map(|f| {
            let wire = DispositionWire {
                state: "Ignored".to_string(),
                confirmed_by_client: true,
                reason: "The risk is small".to_string(),
                ..DispositionWire::default()
            };
            (finding_key(f), wire)
        })
        .collect();
    let reviewed = ReviewedReport::unreviewed(&report, &ruled);
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    subgroups::plan_facts(&reviewed, &rows, &deps, None)
}

fn fix_of<'a>(plan: &'a [subgroups::FixFacts], rule: &str) -> &'a subgroups::FixFacts {
    let has = |f: &&subgroups::FixFacts| f.rules.iter().any(|r| r.rule_id == rule);
    plan.iter().find(has).expect("a Fix of the rule")
}

fn line_of(fix: &subgroups::FixFacts, rule: &str) -> String {
    let rule = fix.rules.iter().find(|r| r.rule_id == rule).unwrap();
    rule.line(fix.to_do_places.len())
}

#[test]
fn a_rule_line_counts_the_places_of_the_fix_that_are_to_do() {
    let open = plan(&[]);
    assert_eq!(open.len(), 2, "two rules are one change");
    let fix = fix_of(&open, SOME);
    assert_eq!(fix.to_do_places.len(), 5);
    let line = line_of(fix, SOME);
    assert!(line.ends_with(": at 4 of 5 places only"), "{line}");

    // What is accepted is no place of the rule here, and a rule with nothing to do has no line.
    let four: Vec<Finding> = (1..=4).map(|line| at(SOME, "src/a.ts", line)).collect();
    let accepted = plan(&four[..1]);
    let fix = fix_of(&accepted, SOME);
    assert_eq!(
        fix.to_do_places.len(),
        5,
        "the other rule is still at each line"
    );
    let line = line_of(fix, SOME);
    let three = ": at src/a.ts:2, src/a.ts:3, src/a.ts:4 only";
    assert!(line.ends_with(three), "{line}");
    let accepted = plan(&four);
    let fix = fix_of(&accepted, ALL);
    assert_eq!(fix.to_do_places.len(), 5);
    assert!(fix.rules.iter().all(|r| r.rule_id != SOME));
}

#[test]
fn two_fixes_share_the_places_that_both_still_have_to_do() {
    let shares = |plan: &[subgroups::FixFacts]| {
        let (one, other) = (fix_of(plan, ALL), fix_of(plan, OTHER));
        let said = |fix: &subgroups::FixFacts, of: &subgroups::FixFacts| {
            let line = fix.shares.join("\n");
            line.strip_suffix(&format!(" with {} ({})", of.label, of.id))
                .map_or(line.clone(), str::to_string)
        };
        [said(one, other), said(other, one)]
    };
    assert_eq!(shares(&plan(&[])), ["2 places", "2 places"]);
    let first = at(OTHER, "src/a.ts", 1);
    let last = at(OTHER, "src/a.ts", 5);
    assert_eq!(
        shares(&plan(std::slice::from_ref(&first))),
        ["1 place", "1 place"]
    );
    assert_eq!(shares(&plan(&[first, last])), ["", ""]);
}

/// The number is about the places of the first list, so it is never above how many it has (#1801).
#[test]
fn a_whole_file_place_is_shared_at_every_line_of_the_file() {
    let of = |path: &str, line| crate::onboard::site_place("acme/app", path, line, ALL, "");
    let file = [of("src/a.ts", 0)];
    let lines = [of("src/a.ts", 3), of("src/a.ts", 6), of("src/b.ts", 3)];
    assert_eq!(subgroups::shared_places(&file, &lines), 1);
    assert_eq!(subgroups::shared_places(&lines, &file), 2);
    assert_eq!(subgroups::shared_places(&file, &file), 1);
    assert_eq!(subgroups::shared_places(&lines[..1], &lines[1..]), 0);
}

/// The whole file and one of its lines, against the whole file under another rule.
#[test]
fn a_fix_with_one_place_shares_one() {
    let of = |rule: &str, line| crate::onboard::site_place("acme/app", "src/a.ts", line, rule, "");
    let two = [of(ALL, 0), of(ALL, 3)];
    let one = [of(OTHER, 0)];
    assert_eq!(subgroups::shared_places(&one, &two), 1);
    assert_eq!(subgroups::shared_places(&two, &one), 2);
}
