use serde_json::json;

use super::report::text;
use super::test_runs::{ai, compared, failed, floor, run};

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
