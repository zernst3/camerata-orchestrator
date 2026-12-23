use serde_json::{json, Value};

use super::differ::Counts;
use super::test_runs::{ai, compared, floor, run};
use super::Comparison;

fn two(a: Vec<Value>, b: Vec<Value>) -> Comparison {
    compared(&[run("run-a", a), run("run-b", b)], false).expect("compared")
}

#[test]
fn same_moved_and_alone_are_told_apart() {
    let done = two(
        vec![
            ai("ACME-ONE-1", "a.ts", 3, "high", "stays();"),
            ai("ACME-ONE-1", "a.ts", 40, "high", "moves();"),
            ai("ACME-TWO-1", "b.ts", 9, "low", "goes();"),
        ],
        vec![
            ai("ACME-ONE-1", "a.ts", 3, "high", "stays();"),
            ai("ACME-ONE-1", "a.ts", 90, "medium", "moves();"),
            ai("ACME-TWO-1", "b.ts", 70, "critical", "comes();"),
            ai("ACME-TWO-1", "b.ts", 90, "low", "comes too();"),
        ],
    );
    let p = &done.pairs[0];
    assert_eq!(
        p.counts,
        Counts {
            same: 1,
            moved: 1,
            only_first: 1,
            only_second: 2,
            severity_differs: 1,
            held_differs: 0,
        }
    );
    assert_eq!(p.moved[0].second.line, 90);
    assert_eq!(p.severity_differs[0].second.severity, "medium");
    // The tables add up to the totals, and the shared row counts under its graver severity.
    for table in [&p.by_severity, &p.by_tier, &p.by_rule] {
        assert_eq!(table.iter().map(|r| r.counts.same).sum::<usize>(), 1);
        assert_eq!(table.iter().map(|r| r.counts.moved).sum::<usize>(), 1);
        assert_eq!(table.iter().map(|r| r.counts.only_second).sum::<usize>(), 2);
    }
    let high = p.by_severity.iter().find(|r| r.key == "high").unwrap();
    assert_eq!((high.counts.same, high.counts.moved), (1, 1));
    assert_eq!(p.by_severity[0].key, "critical");
    assert_eq!(
        done.exit_code, 0,
        "a difference of the model's tier is no failure"
    );
}

#[test]
fn a_copy_of_a_line_leaves_the_right_copy_without_a_partner() {
    let at = |line| ai("ACME-ONE-1", "a.ts", line, "high", "copied();");
    let done = two(vec![at(10), at(50), at(90)], vec![at(50), at(90)]);
    let p = &done.pairs[0];
    assert_eq!((p.counts.same, p.counts.moved), (2, 0));
    assert_eq!(p.only_first[0].line, 10);
}

#[test]
fn another_rule_at_the_same_place_is_never_the_same() {
    let done = two(
        vec![ai("ACME-ONE-1", "a.ts", 3, "high", "x();")],
        vec![ai("ACME-TWO-1", "a.ts", 3, "high", "x();")],
    );
    let p = &done.pairs[0];
    assert_eq!((p.counts.same, p.counts.moved), (0, 0));
    assert_eq!((p.counts.only_first, p.counts.only_second), (1, 1));
    assert_eq!(p.same_place_other_rule.len(), 1);
    assert_eq!(p.same_place_other_rule[0].second.rule, "ACME-TWO-1");
}

#[test]
fn a_row_held_in_one_run_only_is_named_with_the_run() {
    let mut held = ai("ACME-ONE-1", "a.ts", 3, "high", "x();");
    held["captures"] =
        json!({camerata_server::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE: "x"});
    let done = two(
        vec![ai("ACME-ONE-1", "a.ts", 3, "high", "x();")],
        vec![held],
    );
    let p = &done.pairs[0];
    assert_eq!(p.counts.held_differs, 1);
    assert_eq!(p.held_differs[0].held_in, 2);
}

#[test]
fn a_convention_row_is_no_problem() {
    let mut row = ai("ACME-ONE-1", "a.ts", 3, "low", "x();");
    row["kind"] = json!("no_convention");
    row["observed_options"] = json!([]);
    let done = two(vec![row], vec![]);
    assert_eq!(done.pairs[0].counts, Counts::default());
    assert_eq!(done.runs[0].other_rows, 1);
}

#[test]
fn a_difference_in_the_deterministic_tier_fails_the_comparison() {
    let row = floor("ACME-ONE-1", "a.ts", 3, "high", "x();");
    let done = two(vec![row.clone()], vec![]);
    assert!(!done.deterministic_equal);
    assert_eq!(done.exit_code, 1);
    let d = &done.deterministic_differences[0];
    assert_eq!((d.in_run, d.not_in_run), (1, 2));

    // A copy too many differs as well.
    let done = two(vec![row.clone(), row.clone()], vec![row]);
    assert_eq!(done.deterministic_differences.len(), 1);
}

#[test]
fn a_deterministic_row_another_row_took_in_is_still_there() {
    let row = floor("ACME-ONE-1", "a.ts", 3, "high", "x();");
    let mut survivor = ai("ACME-TWO-1", "a.ts", 3, "high", "x();");
    survivor["flagged_by"] = json!([{
        "rule_id": "ACME-ONE-1", "tool": null, "site_key": "k", "path": "a.ts", "line": 3,
    }]);
    let done = two(vec![row.clone()], vec![survivor]);
    assert!(
        done.deterministic_equal,
        "{:?}",
        done.deterministic_differences
    );

    let mut aside = run("run-b", vec![]);
    aside.report["discarded"] = json!([row.clone()]);
    let done = compared(&[run("run-a", vec![row]), aside], false).expect("compared");
    assert!(done.deterministic_equal);
}

#[test]
fn rows_that_follow_a_model_or_a_daily_list_need_not_be_equal() {
    let clone = {
        let mut r = floor("ARCH-SINGLE-SOURCE-LOGIC-1", "a.ts", 3, "low", "x();");
        r["preview_tool"] = json!("camerata-arch");
        r
    };
    let known = floor(
        camerata_server::dep_audit::DEP_AUDIT_RULE_ID,
        "package-lock.json",
        1,
        "high",
        "acme-lib 1.0.0",
    );
    let done = two(vec![clone, known], vec![]);
    assert!(done.deterministic_equal);
    let tiers: Vec<&str> = done.pairs[0]
        .by_tier
        .iter()
        .map(|r| r.key.as_str())
        .collect();
    assert_eq!(tiers, ["judged copies", "vulnerability data"]);
}

#[test]
fn three_runs_say_in_how_many_each_problem_was_found() {
    let row = |line, code: &str| ai("ACME-ONE-1", "a.ts", line, "high", code);
    let done = compared(
        &[
            run("run-a", vec![row(3, "all();"), row(20, "first();")]),
            run("run-b", vec![row(3, "all();"), row(40, "later();")]),
            run("run-c", vec![row(4, "all();"), row(40, "later();")]),
        ],
        false,
    )
    .expect("compared");
    let found: Vec<(usize, &[usize])> = done
        .presence
        .iter()
        .map(|p| (p.place.line, p.found_in.as_slice()))
        .collect();
    assert_eq!(found, [(3, &[1, 2, 3][..]), (20, &[1]), (40, &[2, 3])]);
    assert_eq!(done.pairs.len(), 3);
    let two = two(vec![row(3, "all();")], vec![]);
    assert!(two.presence.is_empty(), "two runs need no such list");
}
