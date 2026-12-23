//! The verdict of `--baseline`: which runs may be a baseline, and what is judged.

use serde_json::{json, Value};

use super::report::text;
use super::test_runs::{ai, compared, floor, run, SavedRun, REPO};
use super::verdict::Answer;
use super::Comparison;

/// Eighty problems, all rated `severity`: enough for a verdict.
fn many(severity: &str) -> Vec<Value> {
    (0..80)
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
    let mut b = run("run-b", many("critical"));
    change(&mut b);
    judged(
        run("run-a", many("critical")),
        b,
        run("run-c", many("critical")),
    )
}

/// No verdict, exit 2, and the reason names `parts`.
fn no_verdict(done: &Comparison, parts: &[&str]) {
    let why = done.baseline[0].not_judged.clone().unwrap_or_default();
    assert_eq!(done.baseline[0].answer, None, "{parts:?}");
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
fn what_the_run_was_switched_to_is_a_setting() {
    no_verdict(
        &second(|r| r.record["raw_model_input"] = json!(true)),
        &["keys hidden from the model (yes and no)"],
    );
    no_verdict(
        &second(|r| r.record["raw_model_input"] = Value::Null),
        &["keys hidden from the model (not recorded by run 2)"],
    );
    no_verdict(
        &second(|r| r.record["pin"]["parked_languages"] = json!(["acme-lang"])),
        &["languages switched off (none and acme-lang)"],
    );
    no_verdict(
        &second(|r| {
            r.report["ledger"]["rule_options"] =
                json!([{"repo": REPO, "rule_id": "ACME-ONE-1", "option_id": "strict"}])
        }),
        &["rule options (all default and ACME-ONE-1 strict in acme-shop)"],
    );
    no_verdict(
        &second(|r| r.report["ledger"]["engagement"]["client_tooling_allowed"] = json!(true)),
        &["client's own tools run (no and yes)"],
    );
    no_verdict(
        &second(|r| r.report["ledger"]["engagement"]["client_engagement"] = json!(true)),
        &["client engagement (no and yes)"],
    );
    for (key, value, named) in [
        (
            "osv_scanner_version",
            json!("9.9.9"),
            "vulnerability scanner (none and 9.9.9)",
        ),
        (
            "batch_highlight_budget_seconds",
            json!(30),
            "time limit of the automatic checks per file (none and 30 seconds)",
        ),
        ("thorough", json!(true), "thorough (off and on)"),
        ("deep", json!(true), "deep (off and on)"),
    ] {
        no_verdict(
            &second(|r| r.report["provenance"][key] = value.clone()),
            &[named],
        );
    }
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
            dirty(run("run-a", many("critical"))),
            dirty(run("run-b", many("critical"))),
            run("run-c", many("critical")),
        ),
        &["build (not known for run 1 and run 2: it had uncommitted changes)"],
    );
}

#[test]
fn the_judged_run_may_have_other_settings() {
    let mut c = run("run-c", many("critical"));
    c.record["models"]["backend"] = json!("api");
    c.record["models"]["audit"] = json!("model-z");
    c.record["pin"] = Value::Null;
    let done = judged(
        run("run-a", many("critical")),
        run("run-b", many("critical")),
        c,
    );
    assert_eq!(
        done.baseline[0].answer,
        Some(Answer::Within),
        "{:?}",
        done.baseline
    );
    assert_eq!(done.exit_code, 0);
}

#[test]
fn problems_rated_low_and_held_are_outside() {
    let judge = |third: Vec<Value>| {
        judged(
            run("run-a", many("critical")),
            run("run-b", many("critical")),
            run("run-c", third),
        )
    };
    for (what, third) in [
        ("low and held", held(many("low"))),
        ("low", many("low")),
        ("held", held(many("critical"))),
    ] {
        let done = judge(third);
        assert_eq!(done.baseline[0].answer, Some(Answer::Outside), "{what}");
        assert_eq!(done.exit_code, 1, "{what}");
        assert!(text(&done).contains("OUTSIDE THE BASELINE"), "{what}");
    }
}

#[test]
fn a_critical_problem_rated_high_crosses_no_line() {
    let done = judged(
        run("run-a", many("critical")),
        run("run-b", many("critical")),
        run("run-c", many("high")),
    );
    assert_eq!(done.exit_code, 0, "{}", text(&done));
    // The table names every one of them.
    assert_eq!(done.pairs[1].severity_differs.len(), 80);
}

/// Three equal runs, where those in `runs` say they did not assess a rule, for `reason`.
fn not_assessed_in(runs: &[usize], reason: &str) -> Comparison {
    let mut rows = many("critical");
    rows.push(json!({
        "repo": REPO, "path": "", "line": 0, "rule_id": "ACME-TWO-1", "severity": "info",
        "snippet": "", "detail": "Made up for the test.", "status": "active",
        "kind": "not_assessed", "reason": reason, "reason_detail": "made up",
    }));
    let rows_of = |n: usize| {
        if runs.contains(&n) {
            rows.clone()
        } else {
            many("critical")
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
    assert_eq!(
        done.baseline[0].answer,
        Some(Answer::Within),
        "{:?}",
        done.baseline
    );
    // It still stands above the numbers.
    assert!(text(&done).contains("not assessed: ACME-TWO-1"));
}

/// A row of `tool` that says a rule was not assessed at one place.
fn not_assessed_row(tool: &str, rule: &str, line: usize, reason: &str) -> Value {
    json!({
        "repo": REPO, "path": "api/chat.ts", "line": line, "rule_id": rule, "severity": "info",
        "snippet": "", "detail": "Made up for the test.", "status": "active", "preview": true,
        "preview_tool": tool, "kind": "not_assessed", "reason": reason,
        "reason_detail": "the options of this call are not shown in full",
    })
}

#[test]
fn a_fact_about_the_code_that_every_run_holds_does_not_stop_the_verdict() {
    let judge = |lines: [usize; 3], tool: &str, rule: &str, reason: &str| {
        let [a, b, c] = lines.map(|line| {
            let mut rows = many("critical");
            rows.push(not_assessed_row(tool, rule, line, reason));
            run(&format!("run-{line}-{}", rows.len()), rows)
        });
        let [mut a, mut b, mut c] = [a, b, c];
        for (r, id) in [(&mut a, "run-a"), (&mut b, "run-b"), (&mut c, "run-c")] {
            r.record["run_id"] = json!(id);
            r.report["run_id"] = json!(id);
        }
        judged(a, b, c)
    };
    let own = "camerata-arch";
    let done = judge([7, 7, 7], own, "ACME-AI-1", "pass_failed");
    assert_eq!(done.exit_code, 0, "{:?}", done.baseline[0]);
    assert!(text(&done).contains("not assessed: ACME-AI-1"));
    // Another place in one run is another row.
    for lines in [[7, 7, 8], [7, 8, 7]] {
        no_verdict(
            &judge(lines, own, "ACME-AI-1", "pass_failed"),
            &["ACME-AI-1"],
        );
    }
    // Copied code is judged by a model under the same tool name, so its row follows a failed call.
    let copies = camerata_checks::clone_rules::CloneRule::ALL[0].id();
    no_verdict(&judge([7, 7, 7], own, copies, "pass_failed"), &[copies]);
    // A tool that failed and a model that declined, in every run alike.
    no_verdict(
        &judge([7, 7, 7], own, "ACME-AI-1", "tool_failed"),
        &["ACME-AI-1"],
    );
    no_verdict(
        &judge([7, 7, 7], own, "ACME-AI-1", "model_declined"),
        &["ACME-AI-1"],
    );
    no_verdict(
        &judge([7, 7, 7], "acme-lint", "ACME-AI-1", "pass_failed"),
        &["ACME-AI-1"],
    );
}

#[test]
fn one_more_lost_problem_than_the_baseline_is_no_other_behavior() {
    let without = |id: &str, lost: std::ops::Range<usize>| {
        let mut rows = many("critical");
        rows.drain(lost);
        run(id, rows)
    };
    let done = judged(
        without("run-a", 0..4),
        without("run-b", 10..14),
        without("run-c", 20..25),
    );
    assert_eq!(done.exit_code, 0, "{}", text(&done));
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
