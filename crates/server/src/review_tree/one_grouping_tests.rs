//! #285: one producer-side grouping of rows into places ([`group_by_place`]) and one class type
//! ([`FixClass`]) for a place and a Fix. Each case below is a case one of the groupings it
//! replaced handled on its own: `places_of` (the counts, the grid, All problems),
//! `merge_places_where` (the review tree's stored places and the export's carriers), the count of
//! distinct places in [`PlaceMergeBlock::of`] and the "three things" box's own map of buckets by
//! place. Synthetic rows only.

use std::borrow::Cow;

use super::*;
use crate::onboard::Finding;

fn finding(rule: &str, path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: "high".to_string(),
        status: "active".to_string(),
        snippet: snippet.to_string(),
        site_key: format!("key:{rule}:{path}:{line}:{snippet}"),
        ..Finding::default()
    }
}

fn key_of<'a>(f: &&'a Finding) -> PlaceKey<'a> {
    place_key(&f.repo, &f.path, f.line, &f.rule_id, place_subject(f))
}

fn sizes<T>(groups: &[(PlaceKey<'_>, Vec<T>)]) -> Vec<usize> {
    groups.iter().map(|(_, rows)| rows.len()).collect()
}

#[test]
fn the_grouping_keeps_the_order_places_first_appear_and_the_order_rows_arrive() {
    let rows = [
        finding("SYN-A-1", "src/b.rs", 9, "a"),
        finding("SYN-B-1", "src/a.rs", 3, "b"),
        finding("SYN-C-1", "src/b.rs", 9, "c"),
        finding("SYN-D-1", "src/a.rs", 3, "d"),
        finding("SYN-E-1", "src/b.rs", 9, "e"),
    ];
    let groups = group_by_place(rows.iter(), key_of);
    assert_eq!(sizes(&groups), [3, 2]);
    assert_eq!(groups[0].0, ("acme/app", "src/b.rs", 9, Cow::Borrowed("")));
    let rules: Vec<&str> = groups[0].1.iter().map(|f| f.rule_id.as_str()).collect();
    assert_eq!(rules, ["SYN-A-1", "SYN-C-1", "SYN-E-1"]);
}

#[test]
fn the_grouping_drops_no_row_and_makes_no_empty_place() {
    let rows: Vec<Finding> = (0..7)
        .map(|i| finding("SYN-A-1", "src/a.rs", i % 3 + 1, "x"))
        .collect();
    let groups = group_by_place(rows.iter(), key_of);
    assert_eq!(sizes(&groups).iter().sum::<usize>(), rows.len());
    assert!(groups.iter().all(|(_, rows)| !rows.is_empty()));
    assert!(group_by_place(Vec::<&Finding>::new(), key_of).is_empty());
}

#[test]
fn whole_file_rows_are_a_place_for_each_rule_and_never_join_a_line() {
    let rows = [
        finding("SYN-A-1", "src/a.rs", 0, "x"),
        finding("SYN-B-1", "src/a.rs", 0, "x"),
        finding("SYN-A-1", "src/a.rs", 0, "y"),
        finding("SYN-A-1", "src/a.rs", 1, "x"),
        finding("SYN-B-1", "src/a.rs", 1, "x"),
    ];
    // `places_of` and `merge_places_where` both had this key: rule A's file, rule B's file, one line.
    assert_eq!(sizes(&group_by_place(rows.iter(), key_of)), [2, 1, 2]);
}

#[test]
fn a_lockfile_is_a_place_for_each_package_of_the_dependency_rule() {
    let dep = crate::dep_audit::DEP_AUDIT_RULE_ID;
    let rows = [
        finding(dep, "package-lock.json", 0, "left-pad@1.0.0"),
        finding(dep, "package-lock.json", 0, "left-pad@1.0.1"),
        finding(dep, "package-lock.json", 0, "lodash@4.17.0"),
    ];
    assert_eq!(sizes(&group_by_place(rows.iter(), key_of)), [2, 1]);
}

#[test]
fn the_stored_places_are_the_groups_of_two_or_more_rows_in_key_order() {
    let rows = vec![
        finding("SYN-A-1", "src/z.rs", 4, "a"),
        finding("SYN-B-1", "src/z.rs", 4, "b"),
        finding("SYN-C-1", "src/a.rs", 2, "c"),
        finding("SYN-D-1", "src/a.rs", 2, "d"),
        finding("SYN-E-1", "src/m.rs", 1, "e"),
    ];
    let places = merge_places(&ReviewTree::default(), &rows);
    let at: Vec<(&str, usize)> = places.iter().map(|p| (p.path.as_str(), p.line)).collect();
    assert_eq!(at, [("src/a.rs", 2), ("src/z.rs", 4)]);
    let mut groups = group_by_place(rows.iter(), key_of);
    groups.retain(|(_, rows)| rows.len() > 1);
    groups.sort_by(|a, b| a.0.cmp(&b.0));
    for (place, (_, members)) in places.iter().zip(&groups) {
        let mut want: Vec<&str> = members.iter().map(|f| f.site_key.as_str()).collect();
        let mut got: Vec<&str> = place.members.iter().map(String::as_str).collect();
        want.sort_unstable();
        got.sort_unstable();
        assert_eq!(got, want);
    }
}

#[test]
fn the_ledger_counts_one_place_for_each_group_of_problem_rows() {
    let mut rows = vec![
        finding("SYN-A-1", "src/a.rs", 2, "a"),
        finding("SYN-B-1", "src/a.rs", 2, "b"),
        finding("SYN-C-1", "src/a.rs", 0, "c"),
        finding("SYN-D-1", "src/a.rs", 0, "d"),
        finding("SYN-E-1", "src/b.rs", 7, "e"),
    ];
    rows.push(Finding {
        status: "carried-baseline".to_string(),
        ..finding("SYN-F-1", "src/c.rs", 1, "f")
    });
    let places = merge_places(&ReviewTree::default(), &rows);
    let block = PlaceMergeBlock::of(&rows, &places);
    assert_eq!(block.rows_in, 5, "the suppressed row is not a place row");
    assert_eq!(block.places_out, 4);
    assert_eq!(block.carried, 1);
    assert!(block.is_integral());
}

#[test]
fn a_row_left_out_by_the_export_is_in_no_place() {
    let rows = vec![
        finding("SYN-A-1", "src/a.rs", 2, "a"),
        finding("SYN-B-1", "src/a.rs", 2, "b"),
        finding("SYN-C-1", "src/a.rs", 2, "c"),
    ];
    let places = merge_places_where(&ReviewTree::default(), &rows, &|f| f.rule_id == "SYN-A-1");
    assert_eq!(places.len(), 1);
    assert_eq!(places[0].members.len(), 2);
    assert!(
        merge_places_where(&ReviewTree::default(), &rows, &|f| f.rule_id != "SYN-A-1").is_empty()
    );
}

// ── One class type ───────────────────────────────────────────────────────────────────────

#[test]
fn a_place_with_any_held_row_needs_a_decision_whatever_else_is_there() {
    for others in [
        ["do_now", "plan"],
        ["informational", "accepted"],
        ["do_next", "accepted"],
    ] {
        let buckets = [others[0], "held", others[1]];
        assert_eq!(
            class_of_place(buckets),
            FixClass::NeedsDecision,
            "{buckets:?}"
        );
    }
}

#[test]
fn a_place_takes_the_earliest_order_of_its_rows_for_action() {
    assert_eq!(
        class_of_place(["plan", "do_next", "informational"]),
        FixClass::Order(FixOrder::Next)
    );
    assert_eq!(
        class_of_place(["plan", "do_now", "accepted"]),
        FixClass::Order(FixOrder::First)
    );
    assert_eq!(class_of_place(["plan"]), FixClass::Order(FixOrder::Later));
}

#[test]
fn a_place_with_nothing_to_act_on_is_information_only_before_accepted_risk() {
    assert_eq!(
        class_of_place(["accepted", "informational"]),
        FixClass::InformationOnly
    );
    assert_eq!(
        class_of_place(["accepted", "accepted"]),
        FixClass::AcceptedRisk
    );
}

#[test]
fn an_unknown_bucket_or_no_bucket_is_never_settled() {
    assert_eq!(
        class_of_place(["accepted", "mystery"]),
        FixClass::NeedsDecision
    );
    assert_eq!(class_of_place(Vec::<&str>::new()), FixClass::NeedsDecision);
}

#[test]
fn a_fix_takes_the_earliest_order_of_its_places_even_beside_one_that_needs_a_decision() {
    assert_eq!(
        class_of_fix([
            FixClass::NeedsDecision,
            FixClass::Order(FixOrder::Later),
            FixClass::Order(FixOrder::Next),
        ]),
        FixClass::Order(FixOrder::Next)
    );
    assert_eq!(
        class_of_fix([FixClass::InformationOnly, FixClass::NeedsDecision]),
        FixClass::NeedsDecision
    );
    assert_eq!(
        class_of_fix([FixClass::AcceptedRisk, FixClass::InformationOnly]),
        FixClass::InformationOnly
    );
    assert_eq!(
        class_of_fix([FixClass::AcceptedRisk]),
        FixClass::AcceptedRisk
    );
    assert_eq!(class_of_fix([]), FixClass::NeedsDecision);
}

#[test]
fn a_place_class_is_the_class_of_a_fix_of_that_one_place() {
    for buckets in [
        &["held"][..],
        &["do_now"],
        &["do_next"],
        &["plan"],
        &["informational"],
        &["accepted"],
    ] {
        let place = class_of_place(buckets.iter().copied());
        assert_eq!(class_of_fix([place]), place, "{buckets:?}");
    }
}

#[test]
fn only_a_class_with_an_order_is_for_action() {
    for order in [FixOrder::First, FixOrder::Next, FixOrder::Later] {
        assert!(FixClass::Order(order).is_for_action());
    }
    for class in [
        FixClass::NeedsDecision,
        FixClass::InformationOnly,
        FixClass::AcceptedRisk,
    ] {
        assert!(!class.is_for_action());
    }
}

#[test]
fn a_class_left_unset_is_never_settled() {
    assert_eq!(FixClass::default(), FixClass::NeedsDecision);
}
