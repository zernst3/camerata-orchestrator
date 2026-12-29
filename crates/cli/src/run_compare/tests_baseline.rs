//! `--baseline`: which runs may be one, and what the table and the lists count.

use serde_json::{json, Value};

use super::report::text;
use super::test_runs::{ai, compared, failed, floor, loaded, run, SavedRun, REPO};
use super::{compare_loaded, CompareError, Comparison};

/// Six problems, all rated `severity`.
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

type Done = Result<Comparison, CompareError>;

fn beside(a: SavedRun, b: SavedRun, c: SavedRun) -> Done {
    compared(&[a, b, c], true)
}

/// Three equal runs, the second changed by `change`.
fn second(change: impl Fn(&mut SavedRun)) -> Done {
    let mut b = run("run-b", six("critical"));
    change(&mut b);
    beside(
        run("run-a", six("critical")),
        b,
        run("run-c", six("critical")),
    )
}

/// Refused, and the reason names `parts`.
fn refused(done: &Done, parts: &[&str]) {
    let why = match done {
        Ok(done) => panic!("{parts:?} is not refused: {}", text(done)),
        Err(why) => why.to_string(),
    };
    for part in parts {
        assert!(why.contains(part), "`{part}` is not in: {why}");
    }
}

fn accepted(done: Done) -> Comparison {
    let done = done.expect("compared");
    assert_eq!(done.exit_code, 0, "{}", text(&done));
    done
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
        (
            "compare_app_and_server",
            json!(true),
            "app and server compared (off and on)",
        ),
        (
            "app_and_server_nothing_to_compare",
            json!(true),
            "app and server compared (off and nothing to compare)",
        ),
        (
            "compare_app_and_database",
            json!(true),
            "app and database compared (off and on)",
        ),
        (
            "trace_open_questions",
            json!(true),
            "open questions traced (off and on)",
        ),
    ] {
        refused(&other(key, value), &[named, "runs 1 and 2"]);
    }
    let more_ends = json!({ "messages": true, "ai_tools": true });
    refused(
        &second(|r| r.record["more_ends"] = more_ends.clone()),
        &["other comparisons (none and AI tools, messages)"],
    );
    refused(
        &second(|r| r.record["text_per_place"] = json!(true)),
        &["a text for each place (off and on)"],
    );
    for (key, named) in [
        ("clone_judge_model", "clone judge model"),
        ("rule_fit_model", "rule fit model"),
    ] {
        refused(
            &second(|r| r.record["pin"][key] = json!("model-z")),
            &[named],
        );
    }
    let other_commit = json!("4444444444444444444444444444444444444444");
    refused(
        &second(|r| r.report["provenance"]["scanned_with"]["commit"] = other_commit.clone()),
        &["build", "333333333333", "444444444444"],
    );
    refused(
        &second(|r| r.report["ledger"]["efficiency"]["terse_output"] = json!(false)),
        &["efficiency measures", "terse_output"],
    );
    refused(
        &second(|r| r.record["args"] = json!({"consensus": true})),
        &["consensus"],
    );
}

#[test]
fn what_the_run_was_switched_to_is_a_setting() {
    refused(
        &second(|r| r.record["raw_model_input"] = json!(true)),
        &["keys hidden from the model (yes and no)"],
    );
    refused(
        &second(|r| r.record["raw_model_input"] = Value::Null),
        &["keys hidden from the model (not recorded by run 2)"],
    );
    refused(
        &second(|r| r.record["pin"]["parked_languages"] = json!(["acme-lang"])),
        &["languages switched off (none and acme-lang)"],
    );
    refused(
        &second(|r| {
            r.report["ledger"]["rule_options"] =
                json!([{"repo": REPO, "rule_id": "ACME-ONE-1", "option_id": "strict"}])
        }),
        &["rule options (all default and ACME-ONE-1 strict in acme-shop)"],
    );
    refused(
        &second(|r| r.report["ledger"]["engagement"]["client_tooling_allowed"] = json!(true)),
        &["client's own tools run (no and yes)"],
    );
    refused(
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
        refused(
            &second(|r| r.report["provenance"][key] = value.clone()),
            &[named],
        );
    }
}

#[test]
fn a_setting_a_run_does_not_record_is_named_as_unknown() {
    refused(
        &second(|r| r.record["pin"] = Value::Null),
        &["clone judge model (not recorded by run 2)"],
    );
    refused(
        &second(|r| r.report["provenance"]["scanned_with"]["commit"] = Value::Null),
        &["build (not recorded by run 2)"],
    );
    // Two builds with uncommitted changes at one commit need not be the same build.
    let dirty = |mut r: SavedRun| {
        r.report["provenance"]["scanned_with"]["dirty"] = json!(true);
        r
    };
    refused(
        &beside(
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
    accepted(beside(
        run("run-a", six("critical")),
        run("run-b", six("critical")),
        c,
    ));
}

/// Three equal runs, where those in `runs` say they did not assess a rule, for `reason`.
fn not_assessed_in(runs: &[usize], reason: &str) -> Done {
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
    beside(
        run("run-a", rows_of(1)),
        run("run-b", rows_of(2)),
        run("run-c", rows_of(3)),
    )
}

#[test]
fn a_run_that_did_not_assess_a_rule_is_refused() {
    for at in 1..=3 {
        for reason in ["pass_failed", "no_files_matched"] {
            let done = not_assessed_in(&[at], reason);
            refused(&done, &[&format!("run {at}"), "ACME-TWO-1"]);
        }
    }
    for reason in ["pass_failed", "tool_failed", "model_declined"] {
        refused(&not_assessed_in(&[1, 2, 3], reason), &["ACME-TWO-1"]);
    }
}

#[test]
fn a_rule_that_no_file_is_for_in_any_run_is_accepted() {
    let done = accepted(not_assessed_in(&[1, 2, 3], "no_files_matched"));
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
fn a_fact_about_the_code_that_every_run_holds_is_accepted() {
    let judge = |lines: [usize; 3], tool: &str, rule: &str, reason: &str| {
        let [a, b, c] = lines.map(|line| {
            let mut rows = six("critical");
            rows.push(not_assessed_row(tool, rule, line, reason));
            run(&format!("run-{line}-{}", rows.len()), rows)
        });
        let [mut a, mut b, mut c] = [a, b, c];
        for (r, id) in [(&mut a, "run-a"), (&mut b, "run-b"), (&mut c, "run-c")] {
            r.record["run_id"] = json!(id);
            r.report["run_id"] = json!(id);
        }
        beside(a, b, c)
    };
    let own = "camerata-arch";
    let done = accepted(judge([7, 7, 7], own, "ACME-AI-1", "pass_failed"));
    assert!(text(&done).contains("not assessed: ACME-AI-1"));
    // Another place in one run is another row.
    for lines in [[7, 7, 8], [7, 8, 7]] {
        refused(
            &judge(lines, own, "ACME-AI-1", "pass_failed"),
            &["ACME-AI-1"],
        );
    }
    // Copied code is judged by a model under the same tool name, so its row follows a failed call.
    let copies = camerata_checks::clone_rules::CloneRule::ALL[0].id();
    refused(&judge([7, 7, 7], own, copies, "pass_failed"), &[copies]);
    // A tool that failed and a model that declined, in every run alike.
    refused(
        &judge([7, 7, 7], own, "ACME-AI-1", "tool_failed"),
        &["ACME-AI-1"],
    );
    refused(
        &judge([7, 7, 7], own, "ACME-AI-1", "model_declined"),
        &["ACME-AI-1"],
    );
    refused(
        &judge([7, 7, 7], "acme-lint", "ACME-AI-1", "pass_failed"),
        &["ACME-AI-1"],
    );
}

#[test]
fn a_part_that_was_not_read_and_reused_answers_are_refused() {
    let third = |key: &str, value: Value| {
        let mut c = run("run-c", six("critical"));
        match key {
            "failed_passes" => c.report[key] = value,
            _ => c.report["ledger"][key] = value,
        }
        beside(
            run("run-a", six("critical")),
            run("run-b", six("critical")),
            c,
        )
    };
    let part = json!([failed("scan pass 1", &["a.ts"], "content")]);
    refused(&third("failed_passes", part), &["a part of run 3 failed"]);
    let reused = json!({"changed": 0, "carried_files": 2});
    refused(&third("incremental", reused), &["run 3", "2 files"]);
    // A failed fix text changes no problem.
    let part = json!([failed("fix-specific generation", &[], "content")]);
    accepted(third("failed_passes", part));
}

#[test]
fn what_the_automatic_checks_were_compared_by_is_said() {
    let row = || vec![floor("ACME-ONE-1", "a.ts", 3, "high", "x();")];
    let said = text(&compared(&[run("run-a", row()), run("run-b", row())], false).unwrap());
    for part in ["severity", "other tools", "same"] {
        assert!(said.lines().take(3).any(|l| l.contains(part)), "{said}");
    }
}

/// A run made by another build than [`run`] names.
fn other_build(id: &str, rows: Vec<Value>) -> SavedRun {
    let mut r = run(id, rows);
    r.report["provenance"]["scanned_with"]["commit"] =
        json!("4444444444444444444444444444444444444444");
    r
}

#[test]
fn a_difference_of_the_checks_between_two_builds_is_shown_and_no_fault() {
    let row = || vec![floor("ACME-ONE-1", "a.ts", 3, "high", "x();")];
    let runs = [run("run-a", row()), other_build("run-b", vec![])];
    let done = compared(&runs, false).unwrap();
    assert_eq!(done.exit_code, 0);
    let said = text(&done);
    assert!(said.starts_with("THE DETERMINISTIC TIER DIFFERS"), "{said}");
    assert!(!said.contains("bug in Camerata"), "{said}");
    assert!(said.contains("two builds"), "{said}");
    // The second and the third run are of one build, whatever the first is.
    let runs = [
        run("run-a", row()),
        other_build("run-b", row()),
        other_build("run-c", vec![]),
    ];
    let done = compared(&runs, false).unwrap();
    assert_eq!(done.exit_code, 1);
    let said = text(&done);
    assert!(
        said.contains("in run 2, not in run 3: acme-shop/a.ts:3"),
        "{said}"
    );
}

/// Ten problems, the first six critical and the rest low, changed by `change` (its number, its
/// row), with the numbers in `without` left out.
fn ten(id: &str, without: &[usize], change: impl Fn(usize, &mut Value)) -> SavedRun {
    let rows = (0..10).filter(|n| !without.contains(n)).map(|n| {
        let severity = if n < 6 { "critical" } else { "low" };
        let code = format!("x{n}();");
        let mut row = ai("ACME-ONE-1", "a.ts", 10 * n + 1, severity, &code);
        change(n, &mut row);
        row
    });
    run(id, rows.collect())
}

/// A judged run that lacks 0 and 9, rates 1 low, rates 2 high, holds 3, and rates 4 low and holds
/// it, beside two runs of which the second lacks 5 and has one of its own.
fn beside_two() -> Comparison {
    let mut b = ten("run-b", &[5], |_, _| {});
    let own = ai("ACME-ONE-1", "b.ts", 1, "high", "own();");
    b.report["findings"].as_array_mut().unwrap().push(own);
    let c = ten("run-c", &[0, 9], |n, row| {
        match n {
            1 | 4 => row["severity"] = json!("low"),
            2 => row["severity"] = json!("high"),
            _ => {}
        }
        if n == 3 || n == 4 {
            row["needs_review"] = json!(true);
        }
    });
    accepted(beside(ten("run-a", &[], |_, _| {}), b, c))
}

/// The seven counts of a row of the result, for one group of severities.
fn counts(row: &Value, group: &str) -> [u64; 7] {
    [
        "reports",
        "others_have",
        "lacks",
        "other_side",
        "holds",
        "any_of_the_three",
        "only_it",
    ]
    .map(|key| row[group][key].as_u64().expect(key))
}

/// The rows of the table, with which run each is of and against which it is measured.
fn table(done: &Comparison) -> (Vec<Value>, Vec<(u64, Vec<u64>)>) {
    let v = serde_json::to_value(done).unwrap();
    let rows = v["baseline"]["rows"].as_array().expect("rows").clone();
    let numbers = |v: &Value| -> Vec<u64> {
        let all = v.as_array().expect("runs").iter();
        all.map(|n| n.as_u64().expect("a number")).collect()
    };
    let of = rows
        .iter()
        .map(|r| (r["run"].as_u64().expect("a run"), numbers(&r["others"])))
        .collect();
    (rows, of)
}

#[test]
fn a_further_run_stands_beside_each_baseline_run_as_they_beside_each_other() {
    let (rows, of) = table(&beside_two());
    let pairs = [(1, vec![2]), (2, vec![1]), (3, vec![1]), (3, vec![2])];
    assert_eq!(of, pairs);
    let of = |row: usize, group: &str| counts(&rows[row], group);
    // Run 1 lacks the one of run 2 alone, and has the one run 2 lacks.
    assert_eq!(of(0, "critical_and_high"), [6, 6, 1, 0, 0, 1, 1]);
    assert_eq!(of(0, "all_severities"), [10, 10, 1, 0, 0, 1, 1]);
    assert_eq!(of(1, "critical_and_high"), [6, 6, 1, 0, 0, 1, 1]);
    // Of 0 to 5 it lacks 0, rates 1 and 4 low and holds 3 and 4: four problems, 4 counted once.
    assert_eq!(of(2, "critical_and_high"), [3, 6, 1, 2, 2, 4, 0]);
    assert_eq!(of(2, "all_severities"), [8, 10, 2, 2, 2, 5, 0]);
    // Run 2 has one of its own and lacks 5, which the third run has.
    assert_eq!(of(3, "critical_and_high"), [3, 6, 2, 2, 2, 5, 1]);
    assert_eq!(of(3, "all_severities"), [8, 10, 3, 2, 2, 6, 1]);
}

#[test]
fn runs_with_equal_gaps_have_equal_numbers_in_all_rows() {
    // Run number `n` lacks one problem, rates one low, holds one and has one of its own. Each run
    // does so with other problems, and with as many.
    let gaps = |n: usize| {
        let rows = (0..20).filter(|i| *i != n).map(|i| {
            let code = format!("x{i}();");
            let mut row = ai("ACME-ONE-1", "a.ts", 10 * i + 1, "critical", &code);
            if i == 5 + n {
                row["severity"] = json!("low");
            }
            if i == 10 + n {
                row["needs_review"] = json!(true);
            }
            row
        });
        let own = ai(
            "ACME-ONE-1",
            "own.ts",
            10 * n + 1,
            "high",
            &format!("own{n}();"),
        );
        run(&format!("run-{n}"), rows.chain([own]).collect())
    };
    for baseline in [2, 3] {
        let runs: Vec<SavedRun> = (0..=baseline).map(gaps).collect();
        let done = compare_loaded(&loaded(&runs), Some(baseline)).unwrap();
        let (rows, of) = table(&done);
        // One row for each baseline run, and as many for the further run.
        assert_eq!(rows.len(), 2 * baseline, "{of:?}");
        assert!(of.iter().all(|(_, others)| others.len() == baseline - 1));
        for group in ["critical_and_high", "all_severities"] {
            let first = counts(&rows[0], group);
            assert!(first[2..].iter().all(|n| *n > 0), "{group}: {first:?}");
            for (row, of) in rows.iter().zip(&of) {
                assert_eq!(counts(row, group), first, "{group} of {of:?}");
            }
        }
    }
}

#[test]
fn each_run_names_what_it_lacks_rates_lower_or_holds() {
    let done = beside_two();
    let v = serde_json::to_value(&done).unwrap();
    let named = |run: usize| -> Vec<(u64, bool, String, bool)> {
        let rows = &v["baseline"]["by_name"][run - 1]["problems"];
        rows.as_array()
            .expect("a list")
            .iter()
            .map(|r| {
                (
                    r["line"].as_u64().unwrap(),
                    r["lacks"].as_bool().unwrap(),
                    r["rates_lower"].as_str().unwrap_or_default().to_string(),
                    r["holds"].as_bool().unwrap(),
                )
            })
            .collect()
    };
    let low = || "low".to_string();
    assert_eq!(
        named(3),
        [
            (1, true, String::new(), false),
            (11, false, low(), false),
            (21, false, "high".to_string(), false),
            (31, false, String::new(), true),
            (41, false, low(), true),
            // Those only one of the others has come last.
            (1, true, String::new(), false),
        ]
    );
    assert_eq!(named(1), [(1, true, String::new(), false)]);
    assert_eq!(named(2), [(51, true, String::new(), false)]);
    let said = text(&done);
    for line in [
        "rates it high: acme-shop/a.ts:21 ACME-ONE-1 [critical, ai] (in runs 1 and 2)",
        "rates it low and holds it: acme-shop/a.ts:41",
        "lacks it: acme-shop/b.ts:1 ACME-ONE-1 [high, ai] (in run 2 only)",
    ] {
        assert!(said.contains(line), "{line} is not in: {said}");
    }
}

#[test]
fn the_result_is_a_count_and_says_so() {
    let said = text(&beside_two());
    let last = said.trim_end().lines().last().unwrap_or_default();
    assert!(last.starts_with("This is a count, not a verdict"), "{said}");
    assert!(
        said.contains("Every row is measured against one run of the baseline"),
        "{said}"
    );
    assert!(!said.contains("look better"), "{said}");
    let small = said.to_lowercase();
    for word in [
        "within",
        "outside",
        "same quality",
        "pass",
        "too few",
        "margin",
    ] {
        assert!(!small.contains(word), "`{word}` is in: {said}");
    }
    assert!(!said.contains('\u{2014}') && !said.contains('\u{2013}'));
}

#[test]
fn a_baseline_may_have_more_than_two_runs() {
    let run_of = |id: &str, without: &[usize]| ten(id, without, |_, _| {});
    let mut runs = vec![
        run_of("run-a", &[]),
        run_of("run-b", &[0]),
        run_of("run-c", &[1]),
        run_of("run-d", &[2, 3]),
    ];
    let done = compare_loaded(&loaded(&runs), Some(3)).unwrap();
    let (rows, of) = table(&done);
    let each = [
        (1, vec![2, 3]),
        (2, vec![1, 3]),
        (3, vec![1, 2]),
        (4, vec![1, 2]),
        (4, vec![1, 3]),
        (4, vec![2, 3]),
    ];
    assert_eq!(of, each);
    let shared_and_lacks = |row: usize| {
        let all = counts(&rows[row], "all_severities");
        (all[1], all[2])
    };
    assert_eq!(shared_and_lacks(1), (9, 1));
    // Runs 2 and 3 lack one each, so both together share eight.
    assert_eq!([3, 4, 5].map(shared_and_lacks), [(9, 2), (9, 2), (8, 2)]);
    let said = text(&done);
    assert!(
        said.contains("Every row is measured against 2 runs of the baseline"),
        "{said}"
    );
    // Every run of the baseline must agree with the first.
    runs[2].record["models"]["audit"] = json!("model-z");
    let done = compare_loaded(&loaded(&runs), Some(3));
    refused(&done, &["runs 1 and 3 are no baseline", "audit model"]);
}

#[test]
fn a_row_of_two_baseline_runs_equals_the_pair_section() {
    // One problem with other quoted code in each run: lines 10 and 14 pair, and 14 and 18, but not
    // 10 and 18. So what one run shares with the first says nothing about the second.
    for lines in [[10, 18, 14], [14, 10, 18], [10, 14, 18], [18, 10, 14]] {
        let [a, b, c] = [("run-a", 0), ("run-b", 1), ("run-c", 2)].map(|(id, n)| {
            let code = format!("code{n}();");
            run(
                id,
                vec![ai("ACME-ONE-1", "a.ts", lines[n], "critical", &code)],
            )
        });
        let done = accepted(beside(a, b, c));
        let (rows, of) = table(&done);
        for (row, (run, others)) in rows.iter().zip(&of) {
            let (run, other) = (*run as usize, others[0] as usize);
            let pair = done
                .pairs
                .iter()
                .find(|p| (p.first, p.second) == (run.min(other), run.max(other)))
                .expect("the pair");
            let (only_it, lacks) = if run < other {
                (pair.counts.only_first, pair.counts.only_second)
            } else {
                (pair.counts.only_second, pair.counts.only_first)
            };
            let [_, _, row_lacks, _, _, _, row_only] = counts(row, "all_severities");
            assert_eq!(
                (row_lacks as usize, row_only as usize),
                (lacks, only_it),
                "run {run} against {other} at {lines:?}"
            );
        }
        // The list by name says of the third run what its own two pairs say.
        let lacks: Vec<usize> = done.pairs[1..]
            .iter()
            .filter(|p| p.counts.only_first == 1)
            .map(|p| p.first)
            .collect();
        let v = serde_json::to_value(&done).unwrap();
        let named = v["baseline"]["by_name"][2]["problems"].as_array().unwrap();
        let named: Vec<&Value> = named.iter().map(|n| &n["reported_by"]).collect();
        let expected: Vec<Value> = lacks.iter().map(|n| json!([n])).collect();
        assert_eq!(named, expected.iter().collect::<Vec<_>>(), "at {lines:?}");
    }
}

#[test]
fn only_it_counts_no_problem_that_some_of_the_others_have() {
    let with = |id: &str, own: &[usize]| {
        let shared = ten(id, &[], |_, _| {});
        let mut r = shared;
        for n in own {
            let row = ai(
                "ACME-ONE-1",
                "own.ts",
                10 * n + 1,
                "high",
                &format!("own{n}();"),
            );
            r.report["findings"].as_array_mut().unwrap().push(row);
        }
        r
    };
    // 1 is in runs 1 and 2, 2 in run 1 alone, 3 in runs 1 and 4, 4 in run 4 alone.
    let runs = [
        with("run-a", &[1, 2, 3]),
        with("run-b", &[1]),
        with("run-c", &[]),
        with("run-d", &[3, 4]),
    ];
    let done = compare_loaded(&loaded(&runs), Some(3)).unwrap();
    let (rows, of) = table(&done);
    let only: Vec<(u64, Vec<u64>, u64)> = rows
        .iter()
        .zip(of)
        .map(|(row, (run, others))| (run, others, counts(row, "critical_and_high")[6]))
        .collect();
    assert_eq!(
        only,
        [
            (1, vec![2, 3], 2),
            (2, vec![1, 3], 0),
            (3, vec![1, 2], 0),
            (4, vec![1, 2], 1),
            (4, vec![1, 3], 1),
            (4, vec![2, 3], 2),
        ]
    );
}

#[test]
fn how_the_critical_and_high_columns_count_is_said() {
    let said = text(&beside_two());
    assert!(
        said.contains("critical and high: under reports and only it those the run rates so"),
        "{said}"
    );
}
