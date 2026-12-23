use serde_json::{json, Value};
use tempfile::TempDir;

use super::load::load;
use super::test_runs::{ai, compared, failed, run, SavedRun};
use super::{compare, ordered};

/// The refusal of a second run changed by `change`.
fn refusal(change: impl Fn(&mut SavedRun)) -> String {
    let mut second = run("run-b", vec![]);
    change(&mut second);
    compared(&[run("run-a", vec![]), second], false)
        .expect_err("the pair is refused")
        .to_string()
}

#[test]
fn two_equal_settings_and_another_backend_or_model_compare() {
    let mut other = run("run-b", vec![]);
    other.record["models"]["backend"] = json!("api");
    other.record["models"]["audit"] = json!("model-z");
    let done = compared(&[run("run-a", vec![]), other], false).expect("compared");
    assert_eq!(done.exit_code, 0);
    assert_eq!(done.runs[1].backend, "api");
    assert!(done.runs[1].models.contains(&"audit: model-z".to_string()));
}

#[test]
fn another_commit_or_other_uncommitted_changes_are_refused() {
    let other = "2222222222222222222222222222222222222222";
    let said = refusal(|r| r.record["repos"][0]["commit"] = json!(other));
    assert!(
        said.contains("two commits") && said.contains(other),
        "{said}"
    );
    let said = refusal(|r| {
        r.record["repos"][0]["clean"] = json!(false);
        r.record["repos"][0]["tree_at_start"] = json!("tree-2");
    });
    assert!(said.contains("other uncommitted changes"), "{said}");
    let said = refusal(|r| r.record["repos"][0]["commit"] = Value::Null);
    assert!(said.contains("not recorded"), "{said}");
    let said = refusal(|r| r.record["repos"][0]["name"] = json!("acme-api"));
    assert!(said.contains("other repositories"), "{said}");
}

#[test]
fn another_library_or_rule_selection_is_refused() {
    let said = refusal(|r| r.record["pin"]["corpus_version"] = json!("library-2"));
    assert!(said.contains("library-1 and library-2"), "{said}");
    let said = refusal(|r| r.report["provenance"]["audited_rule_ids"] = json!(["ACME-ONE-1"]));
    assert!(said.contains("only in the first: ACME-TWO-1"), "{said}");
    let said = refusal(|r| r.report["provenance"]["rules_fingerprint"] = json!("rules-2"));
    assert!(said.contains("other rule texts"), "{said}");
    let said = refusal(|r| r.record["models"]["scan_exclusions"] = json!(["docs/**"]));
    assert!(said.contains("--exclude"), "{said}");
}

#[test]
fn an_unfinished_run_is_refused_with_the_reason() {
    let said = refusal(|r| r.record["status"] = json!("running"));
    assert!(said.contains("still running"), "{said}");
    let said = refusal(|r| {
        r.record["status"] = json!("incomplete");
        r.record["incomplete_reasons"] = json!(["the spend limit was reached"]);
        r.report["failed_passes"] = json!([failed("scan pass 1", &["src/a.ts"], "spend_limit")]);
    });
    assert!(said.contains("the spend limit was reached"), "{said}");
    let said = refusal(|r| {
        r.record["status"] = json!("incomplete");
        r.record["plan"][0]["status"] = json!("pending");
    });
    assert!(said.contains("did not run"), "{said}");
    let said = refusal(|r| r.report["ai_error"] = json!("no key"));
    assert!(said.contains("AI review did not run (no key)"), "{said}");
}

#[test]
fn a_run_with_only_its_export_held_is_finished() {
    let mut held = run("run-b", vec![]);
    held.record["status"] = json!("incomplete");
    held.record["export_held"] = json!(true);
    held.record["plan"][1]["status"] = json!("pending");
    assert!(compared(&[run("run-a", vec![]), held], false).is_ok());
}

#[test]
fn a_part_that_failed_is_shown_and_not_refused() {
    let mut second = run("run-b", vec![]);
    second.record["status"] = json!("incomplete");
    second.report["failed_passes"] = json!([failed("scan pass 1", &["src/a.ts"], "content")]);
    let done = compared(&[run("run-a", vec![]), second], false).expect("compared");
    assert_eq!(done.runs[1].failed_parts.len(), 1);
    assert!(done.runs[1].failed_parts[0].contains("scan pass 1 failed"));
    assert!(done.runs[1].failed_part_changes_problems);
}

#[test]
fn the_same_run_twice_is_refused_in_every_form() {
    let root = TempDir::new().unwrap();
    let a = run("run-a", vec![ai("ACME-ONE-1", "a.ts", 3, "high", "x")]).save(&root);
    let said = compare(&[a.clone(), format!("{a}/report.json")], None)
        .expect_err("refused")
        .to_string();
    assert!(said.contains("the same run id run-a"), "{said}");
}

#[test]
fn what_cannot_be_proven_is_refused() {
    let root = TempDir::new().unwrap();
    let a = run("run-a", vec![]).save(&root);
    std::fs::remove_file(root.path().join("run-a/run.json")).unwrap();
    let said = load(1, &a).expect_err("no record").to_string();
    assert!(said.contains("run.json is not beside"), "{said}");

    let rows = root.path().join("all-findings.json");
    std::fs::write(&rows, "[]").unwrap();
    let said = load(1, &rows.display().to_string())
        .expect_err("rows only")
        .to_string();
    assert!(said.contains("exported rows only"), "{said}");

    for (origin, name) in [
        ("repeatability", "repeatability command"),
        ("rule_proof", "prove-rule command"),
    ] {
        let mut pass = run("run-b", vec![]);
        pass.record["origin"] = json!(origin);
        let said = load(1, &pass.save(&root))
            .expect_err("a measurement")
            .to_string();
        assert!(said.contains(name), "{said}");
    }

    let said = load(1, "../run-b").expect_err("no such run").to_string();
    assert!(said.contains("no saved run with this id"), "{said}");
}

#[test]
fn too_few_runs_are_refused() {
    let two = [run("run-a", vec![]), run("run-b", vec![])];
    assert!(compared(&two[..1], false).is_err());
    let said = compared(&two, true).expect_err("refused").to_string();
    assert!(
        said.contains("needs another run to put beside it"),
        "{said}"
    );
}

#[test]
fn the_baseline_comes_first_and_is_taken_once() {
    let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        ordered(words(&["a", "b", "c"]), &words(&["b", "a"])),
        words(&["b", "a", "c"])
    );
    // A run given twice outside the baseline stays, so the check refuses it.
    assert_eq!(ordered(words(&["c", "c"]), &[]), words(&["c", "c"]));
}
