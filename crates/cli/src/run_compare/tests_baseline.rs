//! The verdict of `--baseline`: which runs may be a baseline, and what is judged.

use serde_json::{json, Value};

use super::report::text;
use super::test_runs::{ai, compared, floor, run, SavedRun, REPO};
use super::Comparison;

/// Six critical problems, all rated `severity`.
fn six(severity: &str) -> Vec<Value> {
    (0..6)
        .map(|n| {
            ai(
                "ACME-ONE-1",
                "a.ts",
                10 * n + 1,
                severity,
                &format!("x{n}();"),
            )
        })
        .collect()
}

fn held(mut rows: Vec<Value>) -> Vec<Value> {
    for row in &mut rows {
        row["needs_review"] = json!(true);
    }
    rows
}

fn judged(a: SavedRun, b: SavedRun, c: SavedRun) -> Comparison {
    compared(&[a, b, c], true).expect("compared")
}

/// Three equal runs, the second changed by `change`.
fn second(change: impl Fn(&mut SavedRun)) -> Comparison {
    let mut b = run("run-b", six("critical"));
    change(&mut b);
    judged(
        run("run-a", six("critical")),
        b,
        run("run-c", six("critical")),
    )
}

/// No verdict, exit 2, and the reason names `parts`.
fn no_verdict(done: &Comparison, parts: &[&str]) {
    let why = done.baseline[0].not_judged.clone().unwrap_or_default();
    assert_eq!(done.baseline[0].within, None, "{parts:?}");
    assert_eq!(done.exit_code, 2, "{parts:?}");
    for part in parts {
        assert!(why.contains(part), "`{part}` is not in: {why}");
    }
}

#[test]
fn two_runs_with_other_settings_are_no_baseline() {
    let other =
        |key: &'static str, value: Value| second(move |r| r.record["models"][key] = value.clone());
    for (key, value, named) in [
        ("backend", json!("api"), "backend (cli and api)"),
        ("mode", json!("batch"), "mode (parallel and batch)"),
        ("finder", json!("engine"), "finder (agent and engine)"),
        (
            "finder_model",
            json!("model-z"),
            "finder model (model-f and model-z)",
        ),
        ("audit", json!("model-z"), "audit model"),
        ("calibration", json!("model-z"), "calibration model"),
        ("fix", json!("model-z"), "fix model"),
        ("group_review", json!("model-z"), "group review model"),
        ("finder_rule_index", json!(true), "rule index (off and on)"),
    ] {
        no_verdict(&other(key, value), &[named, "runs 1 and 2"]);
    }
    for (key, named) in [
        ("clone_judge_model", "clone judge model"),
        ("rule_fit_model", "rule fit model"),
    ] {
        no_verdict(
            &second(|r| r.record["pin"][key] = json!("model-z")),
            &[named],
        );
    }
    let other_commit = json!("4444444444444444444444444444444444444444");
    no_verdict(
        &second(|r| r.report["provenance"]["scanned_with"]["commit"] = other_commit.clone()),
        &["build", "333333333333", "444444444444"],
    );
    no_verdict(
        &second(|r| r.report["ledger"]["efficiency"]["terse_output"] = json!(false)),
        &["efficiency measures", "terse_output"],
    );
    no_verdict(
        &second(|r| r.record["args"] = json!({"consensus": true})),
        &["consensus"],
    );
}

#[test]
fn a_setting_a_run_does_not_record_is_named_as_unknown() {
    no_verdict(
        &second(|r| r.record["pin"] = Value::Null),
        &["clone judge model (not recorded by run 2)"],
    );
    no_verdict(
        &second(|r| r.report["provenance"]["scanned_with"]["commit"] = Value::Null),
        &["build (not recorded by run 2)"],
    );
    // Two builds with uncommitted changes at one commit need not be the same build.
    let dirty = |mut r: SavedRun| {
        r.report["provenance"]["scanned_with"]["dirty"] = json!(true);
        r
    };
    no_verdict(
        &judged(
            dirty(run("run-a", six("critical"))),
            dirty(run("run-b", six("critical"))),
            run("run-c", six("critical")),
        ),
        &["build (not known for run 1 and run 2: it had uncommitted changes)"],
    );
}

#[test]
fn the_judged_run_may_have_other_settings() {
    let mut c = run("run-c", six("critical"));
    c.record["models"]["backend"] = json!("api");
    c.record["models"]["audit"] = json!("model-z");
    c.record["pin"] = Value::Null;
    let done = judged(
        run("run-a", six("critical")),
        run("run-b", six("critical")),
        c,
    );
    assert_eq!(done.baseline[0].within, Some(true), "{:?}", done.baseline);
    assert_eq!(done.exit_code, 0);
}

#[test]
fn problems_rated_low_and_held_are_outside() {
    let judge = |third: Vec<Value>| {
        judged(
            run("run-a", six("critical")),
            run("run-b", six("critical")),
            run("run-c", third),
        )
    };
    for (what, third) in [
        ("low and held", held(six("low"))),
        ("low", six("low")),
        ("held", held(six("critical"))),
        ("high for critical", six("high")),
    ] {
        let done = judge(third);
        assert_eq!(done.baseline[0].within, Some(false), "{what}");
        assert_eq!(done.exit_code, 1, "{what}");
        assert!(text(&done).contains("OUTSIDE THE BASELINE"), "{what}");
    }
}

#[test]
fn a_critical_problem_rated_low_is_a_difference_of_the_critical_and_high() {
    // The baseline differs as often in severity, but between critical and high only.
    let done = judged(
        run("run-a", six("critical")),
        run("run-b", six("high")),
        run("run-c", six("low")),
    );
    assert_eq!(done.baseline[0].within, Some(false), "{:?}", done.baseline);
    // The same crossing in the baseline is allowed as often in the third run.
    let mut one_lower = six("critical");
    one_lower[0]["severity"] = json!("low");
    let done = judged(
        run("run-a", six("critical")),
        run("run-b", one_lower.clone()),
        run("run-c", one_lower),
    );
    assert_eq!(done.baseline[0].within, Some(true), "{:?}", done.baseline);
}

/// Three equal runs, where those in `runs` say they did not assess a rule, for `reason`.
fn not_assessed_in(runs: &[usize], reason: &str) -> Comparison {
    let mut rows = six("critical");
    rows.push(json!({
        "repo": REPO, "path": "", "line": 0, "rule_id": "ACME-TWO-1", "severity": "info",
        "snippet": "", "detail": "Made up for the test.", "status": "active",
        "kind": "not_assessed", "reason": reason, "reason_detail": "made up",
    }));
    let rows_of = |n: usize| {
        if runs.contains(&n) {
            rows.clone()
        } else {
            six("critical")
        }
    };
    judged(
        run("run-a", rows_of(1)),
        run("run-b", rows_of(2)),
        run("run-c", rows_of(3)),
    )
}

#[test]
fn no_verdict_when_a_run_did_not_assess_a_rule() {
    for at in 1..=3 {
        for reason in ["pass_failed", "no_files_matched"] {
            let done = not_assessed_in(&[at], reason);
            no_verdict(&done, &[&format!("run {at}"), "ACME-TWO-1"]);
        }
    }
    for reason in ["pass_failed", "tool_failed", "model_declined"] {
        no_verdict(&not_assessed_in(&[1, 2, 3], reason), &["ACME-TWO-1"]);
    }
}

#[test]
fn a_rule_that_no_file_is_for_in_any_run_does_not_stop_the_verdict() {
    let done = not_assessed_in(&[1, 2, 3], "no_files_matched");
    assert_eq!(done.baseline[0].within, Some(true), "{:?}", done.baseline);
    // It still stands above the numbers.
    assert!(text(&done).contains("not assessed: ACME-TWO-1"));
}

#[test]
fn what_the_automatic_checks_were_compared_by_is_said() {
    let row = || vec![floor("ACME-ONE-1", "a.ts", 3, "high", "x();")];
    let said = text(&compared(&[run("run-a", row()), run("run-b", row())], false).unwrap());
    for part in ["severity", "other tools", "same"] {
        assert!(said.lines().take(3).any(|l| l.contains(part)), "{said}");
    }
    // Between two builds a difference can come from the change between them.
    let mut other = run("run-b", vec![]);
    other.report["provenance"]["scanned_with"]["commit"] =
        json!("4444444444444444444444444444444444444444");
    let done = compared(&[run("run-a", row()), other], false).unwrap();
    assert_eq!(done.exit_code, 1);
    let said = text(&done);
    assert!(!said.contains("bug in Camerata"), "{said}");
    assert!(said.contains("two builds"), "{said}");
}
