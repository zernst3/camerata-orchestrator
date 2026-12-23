use serde_json::{json, Value};

use super::differ::{Counts, Share};
use super::test_runs::{ai, compared, failed, floor, run, SavedRun};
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
    assert_eq!(
        p.share_all,
        Share {
            without_partner: 3,
            of: 7
        }
    );
    // Critical and high: two in the first, one shared and one alone in the second.
    assert_eq!(
        p.share_critical_high,
        Share {
            without_partner: 1,
            of: 4
        }
    );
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

/// A run with the shared rows but `missing` of them, and `extra` rows of its own.
fn of_ten(id: &str, missing: usize, extra: usize) -> SavedRun {
    let mut rows: Vec<Value> = (missing..10)
        .map(|n| {
            ai(
                "ACME-ONE-1",
                "a.ts",
                10 * n + 1,
                "high",
                &format!("shared{n}();"),
            )
        })
        .collect();
    rows.extend((0..extra).map(|n| {
        ai(
            "ACME-ONE-1",
            "b.ts",
            10 * n + 1,
            "high",
            &format!("{}{n}();", id.replace('-', "_")),
        )
    }));
    run(id, rows)
}

#[test]
fn the_baseline_verdict_follows_the_shares_without_a_partner() {
    let judge = |third: SavedRun| {
        compared(&[of_ten("run-a", 0, 0), of_ten("run-b", 1, 1), third], true).expect("compared")
    };
    let within = judge(of_ten("run-c", 1, 0));
    assert_eq!(within.baseline[0].within, Some(true));
    assert_eq!(within.exit_code, 0);
    assert_eq!(
        within.baseline[0].groups[0].baseline,
        Share {
            without_partner: 2,
            of: 20
        }
    );
    // Equal is within; one more is outside.
    assert_eq!(judge(of_ten("run-c", 0, 0)).exit_code, 0);
    let outside = judge(of_ten("run-c", 0, 4));
    assert_eq!(outside.baseline[0].within, Some(false));
    assert_eq!(outside.exit_code, 1);
}

#[test]
fn a_difference_in_high_alone_is_outside_when_the_whole_is_within() {
    // The baseline differs in three low rows, the third run in one high row.
    let low = |n: usize| {
        ai(
            "ACME-TWO-1",
            "l.ts",
            10 * n + 1,
            "low",
            &format!("low{n}();"),
        )
    };
    let high = |n: usize| {
        ai(
            "ACME-ONE-1",
            "h.ts",
            10 * n + 1,
            "high",
            &format!("high{n}();"),
        )
    };
    let a: Vec<Value> = (0..6).map(low).chain((0..4).map(high)).collect();
    let b: Vec<Value> = (3..6).map(low).chain((0..4).map(high)).collect();
    let c: Vec<Value> = (2..6).map(low).chain((1..4).map(high)).collect();
    let done = compared(&[run("run-a", a), run("run-b", b), run("run-c", c)], true).unwrap();
    let groups = &done.baseline[0].groups;
    assert!(!groups[0].within && groups[0].severities == "critical and high");
    assert!(groups[1].within, "{groups:?}");
    assert_eq!(done.exit_code, 1);
}

#[test]
fn no_verdict_when_a_part_was_not_read_or_answers_were_reused() {
    let runs = |third: SavedRun| [of_ten("run-a", 0, 0), of_ten("run-b", 1, 1), third];
    let mut third = of_ten("run-c", 1, 0);
    third.report["failed_passes"] = json!([failed("scan pass 1", &["a.ts"], "content")]);
    let done = compared(&runs(third), true).unwrap();
    assert_eq!(done.baseline[0].within, None);
    assert_eq!(done.exit_code, 2);
    // The one row the third run lacks is in the file it did not read.
    assert_eq!(done.pairs[1].only_first_not_read_in_second, 1);

    let mut third = of_ten("run-c", 1, 0);
    let mut ledger =
        serde_json::to_value(camerata_server::scan_ledger::ScanLedger::default()).unwrap();
    ledger["incremental"] = json!({"changed": 0, "carried_files": 2});
    third.report["ledger"] = ledger;
    let done = compared(&runs(third), true).unwrap();
    assert_eq!(done.runs[2].files_reused, 2);
    assert_eq!(done.exit_code, 2);

    // A failed fix text changes no problem.
    let mut third = of_ten("run-c", 1, 0);
    third.report["failed_passes"] = json!([failed("fix-specific generation", &[], "content")]);
    assert_eq!(compared(&runs(third), true).unwrap().exit_code, 0);
}

#[test]
fn a_share_of_nothing_is_no_difference() {
    let none = Share {
        without_partner: 0,
        of: 0,
    };
    let some = Share {
        without_partner: 1,
        of: 9,
    };
    assert!(none.within(&none) && none.within(&some) && !some.within(&none));
    assert_eq!(none.percent(), 0.0);
}
