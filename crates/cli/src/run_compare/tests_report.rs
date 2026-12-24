use serde_json::json;

use super::report::text;
use super::test_runs::{ai, compared, failed, floor, run, SavedRun};

#[test]
fn a_deterministic_difference_comes_first() {
    let row = floor("ACME-ONE-1", "a.ts", 3, "high", "x();");
    let done = compared(&[run("run-a", vec![row]), run("run-b", vec![])], false).unwrap();
    let said = text(&done);
    assert!(said.starts_with("THE DETERMINISTIC TIER DIFFERS"), "{said}");
    assert!(said.contains("that is a bug in Camerata"), "{said}");
    assert!(
        said.contains("in run 1, not in run 2: acme-shop/a.ts:3 ACME-ONE-1"),
        "{said}"
    );
}

#[test]
fn a_failed_part_stands_above_the_numbers() {
    let mut second = run("run-b", vec![]);
    second.report["failed_passes"] = json!([failed("scan pass 1", &["a.ts"], "content")]);
    let first = run("run-a", vec![ai("ACME-ONE-1", "a.ts", 3, "high", "x();")]);
    let said = text(&compared(&[first, second], false).unwrap());
    let note = said.find("scan pass 1 failed").expect("the part is named");
    let numbers = said.find("Run 1 and run 2").expect("the numbers");
    assert!(note < numbers, "{said}");
    assert!(
        said.contains("1 in files a failed part of run 2 did not read"),
        "{said}"
    );
}

#[test]
fn the_json_holds_the_same_facts() {
    let row = ai("ACME-ONE-1", "a.ts", 3, "high", "x();");
    let done = compared(&[run("run-a", vec![row]), run("run-b", vec![])], false).unwrap();
    let v = serde_json::to_value(&done).unwrap();
    assert_eq!(v["pairs"][0]["counts"]["only_first"], 1);
    assert_eq!(v["pairs"][0]["only_first"][0]["rule"], "ACME-ONE-1");
    assert_eq!(v["deterministic_equal"], true);
    assert_eq!(v["exit_code"], 0);
}

#[test]
fn the_settings_a_run_does_not_share_with_the_first_are_named() {
    let row = || vec![ai("ACME-ONE-1", "a.ts", 3, "high", "x();")];
    type Change = fn(&mut SavedRun);
    let changes: [(Change, &str); 8] = [
        (
            |r| r.record["raw_model_input"] = json!(true),
            "keys hidden from the model (yes and no)",
        ),
        (
            |r| r.record["args"] = json!({"consensus": true}),
            "consensus (the default and true)",
        ),
        (
            |r| r.record["models"]["finder_rule_index"] = json!(true),
            "rule index (off and on)",
        ),
        (
            |r| r.record["pin"]["parked_languages"] = json!(["acme-lang"]),
            "languages switched off (none and acme-lang)",
        ),
        (
            |r| {
                r.report["ledger"]["rule_options"] =
                    json!([{"repo": "acme-shop", "rule_id": "ACME-ONE-1", "option_id": "strict"}])
            },
            "rule options (all default and ACME-ONE-1 strict in acme-shop)",
        ),
        (
            |r| r.report["provenance"]["thorough"] = json!(true),
            "thorough (off and on)",
        ),
        (
            |r| r.record["pin"]["clone_judge_model"] = json!("model-z"),
            "clone judge model (model-j and model-z)",
        ),
        (
            |r| r.record["pin"]["rule_fit_model"] = json!("model-z"),
            "rule fit model (model-r and model-z)",
        ),
    ];
    for (change, named) in changes {
        let mut third = run("run-c", row());
        change(&mut third);
        let runs = [run("run-a", row()), run("run-b", row()), third];
        for baseline in [true, false] {
            let said = text(&compared(&runs, baseline).unwrap());
            let line = format!("other settings than run 1: {named}");
            assert_eq!(said.matches(&line).count(), 1, "{line} is not in: {said}");
            // The second run has the settings of the first.
            assert_eq!(said.matches("the settings of run 1").count(), 1, "{said}");
        }
    }
}

#[test]
fn a_problem_without_a_rule_says_so() {
    let first = run("run-a", vec![ai("", "a.ts", 3, "high", "x();")]);
    let said = text(&compared(&[first, run("run-b", vec![])], false).unwrap());
    assert!(said.contains("acme-shop/a.ts:3 (no rule) [high"), "{said}");
    assert!(
        said.lines().any(|l| l.starts_with("  (no rule) ")),
        "{said}"
    );
}
