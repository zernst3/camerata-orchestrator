//! The draft store never loses what it was given: a previous copy survives a rewrite, and a
//! file it cannot read is set aside, not overwritten. Each project's draft has its own file,
//! `onboarding-draft-<project>.json`, beside the legacy shared `onboarding-draft.json` name the
//! store is opened at.

use super::draft::DraftStore;

/// The projects that exist in these tests.
fn live() -> Vec<String> {
    ["p1", "p2", "p3"].iter().map(|s| s.to_string()).collect()
}

#[test]
fn a_rewrite_leaves_the_previous_content_as_a_bak() {
    let dir = tempfile::tempdir().unwrap();
    let shared = dir.path().join("onboarding-draft.json");
    let path = dir.path().join("onboarding-draft-p1.json");
    let store = DraftStore::at(shared, &live());
    store.save("p1", serde_json::json!({"scan": 1}));
    store.save("p1", serde_json::json!({"scan": 2}));

    let bak = dir.path().join("onboarding-draft-p1.json.bak");
    let prev: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&bak).expect("a .bak exists")).unwrap();
    assert_eq!(
        prev,
        serde_json::json!({"p1": {"scan": 1}}),
        "the previous write"
    );
    let now: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(now, serde_json::json!({"p1": {"scan": 2}}));
}

fn aside_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().is_some_and(|n| {
                n.to_string_lossy()
                    .starts_with("onboarding-draft-p1.json.unreadable-")
            })
        })
        .collect()
}

#[test]
fn a_file_that_is_not_a_draft_map_is_kept_not_overwritten_and_the_last_good_bak_survives() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("onboarding-draft-p1.json");
    // A good copy from an earlier session, then a file that was torn.
    let good_bak = r#"{"p1":{"scan":{"repos":["a/b"]},"audit":{"findings":[]}}}"#;
    let bak = dir.path().join("onboarding-draft-p1.json.bak");
    std::fs::write(&bak, good_bak).unwrap();
    let torn = r#"{"p1": {"scan": {"repos": ["a/b"]}, "audit": {"findings": ["#;
    std::fs::write(&path, torn).unwrap();

    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &live());
    store.save("p1", serde_json::json!({"scan": 1}));
    store.save("p1", serde_json::json!({"scan": 2}));

    let kept = aside_files(dir.path());
    assert_eq!(
        kept.len(),
        1,
        "the unreadable file was set aside, with a timestamp"
    );
    assert_eq!(std::fs::read_to_string(&kept[0]).unwrap(), torn);
    // The first write after the unreadable start did not copy the torn file over the good .bak:
    // the .bak is the good copy until a readable file is rotated into it.
    let after_first_save: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&bak).unwrap()).unwrap();
    assert_eq!(
        after_first_save,
        serde_json::json!({"p1": {"scan": 1}}),
        "the .bak is a readable draft, never the torn file"
    );
}

#[test]
fn the_good_bak_is_untouched_by_the_first_save_over_an_unreadable_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("onboarding-draft-p1.json");
    let good_bak = r#"{"p1":{"scan":{"repos":["a/b"]},"audit":{"findings":[]}}}"#;
    let bak = dir.path().join("onboarding-draft-p1.json.bak");
    std::fs::write(&bak, good_bak).unwrap();
    std::fs::write(&path, "{ torn").unwrap();

    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &live());
    store.save("p1", serde_json::json!({"scan": 1}));
    assert_eq!(
        std::fs::read_to_string(&bak).unwrap(),
        good_bak,
        "the first write did not rotate the unreadable file over the last good copy"
    );
}

#[test]
fn a_file_that_is_not_utf8_is_set_aside_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("onboarding-draft-p1.json");
    let bytes: Vec<u8> = vec![0xff, 0xfe, 0x7b, 0x00, 0xc3, 0x28];
    std::fs::write(&path, &bytes).unwrap();
    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &live());
    let kept = aside_files(dir.path());
    assert_eq!(kept.len(), 1, "set aside, not treated as no file");
    assert_eq!(std::fs::read(&kept[0]).unwrap(), bytes);
    assert!(store.take_unreadable_notice("p1").is_some());
}

#[test]
fn the_notice_is_told_once_and_names_the_recovery_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("onboarding-draft-p1.json");
    std::fs::write(&path, "{ torn").unwrap();
    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &live());
    let notice = store.take_unreadable_notice("p1").expect("told");
    assert!(notice.contains("onboarding-draft-p1.json.bak"), "{notice}");
    assert!(
        notice.contains("onboarding-draft-p1.json.unreadable-"),
        "{notice}"
    );
    assert!(store.take_unreadable_notice("p1").is_none(), "told once");
}

#[test]
fn a_write_that_failed_does_not_clear_the_notice_and_a_good_one_leaves_no_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("onboarding-draft-p1.json");
    std::fs::write(&path, "{ torn").unwrap();
    // The temp file's name is taken by a directory, so the write cannot happen.
    let tmp = dir.path().join("onboarding-draft-p1.json.tmp");
    std::fs::create_dir(&tmp).unwrap();
    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &live());
    store.save("p1", serde_json::json!({"scan": 1}));
    assert!(
        store.take_unreadable_notice("p1").is_some(),
        "the notice stays while no write has succeeded"
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "{ torn",
        "the file was not touched"
    );

    std::fs::remove_dir(&tmp).unwrap();
    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &live());
    store.save("p1", serde_json::json!({"scan": 1}));
    assert!(
        store.take_unreadable_notice("p1").is_none(),
        "a good write clears it"
    );
    assert!(!tmp.exists(), "the temp file was renamed into place");
    let now: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(now["p1"], serde_json::json!({"scan": 1}));
}

#[test]
fn only_one_previous_copy_is_kept_and_a_projects_deletion_leaves_none() {
    let dir = tempfile::tempdir().unwrap();
    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &live());
    store.save("p1", serde_json::json!({"scan": 1}));
    store.save("p1", serde_json::json!({"scan": 2}));
    store.save("p1", serde_json::json!({"scan": 3}));
    let bak = dir.path().join("onboarding-draft-p1.json.bak");
    let prev: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&bak).unwrap()).unwrap();
    assert_eq!(
        prev,
        serde_json::json!({"p1": {"scan": 2}}),
        "one copy: the write before"
    );

    // A project's deletion leaves no copy of its draft behind, the .bak included.
    store.clear_checked("p1").unwrap();
    assert!(!bak.exists(), "the .bak is gone");
    assert!(!dir.path().join("onboarding-draft-p1.json").exists());
}

// ── adopt_audit, directly ─────────────────────────────────────────────────────────────────

fn repos(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

fn draft_of(names: &[&str]) -> serde_json::Value {
    serde_json::json!({ "scan": { "repos": names }, "audit": null })
}

fn run(at: &str) -> serde_json::Value {
    serde_json::json!({ "provenance": { "finished_at": at }, "findings": ["from the run"] })
}

const T1: &str = "2026-11-19T10:00:00+00:00";
const T2: &str = "2026-11-19T11:00:00+00:00";

#[test]
fn an_audit_the_draft_already_holds_is_never_replaced() {
    let store = DraftStore::new();
    store.save(
        "p1",
        serde_json::json!({ "scan": { "repos": ["a/b"] }, "audit": { "mine": true } }),
    );
    assert!(!store.adopt_audit("p1", &repos(&["a/b"]), T2, || run(T2)));
    assert_eq!(
        store.load("p1").unwrap()["audit"],
        serde_json::json!({"mine": true})
    );
}

#[test]
fn a_draft_with_no_audit_adopts_the_run_when_the_repos_match_exactly() {
    let store = DraftStore::new();
    store.save("p1", draft_of(&["a/b", "c/d"]));
    assert!(store.adopt_audit("p1", &repos(&["a/b", "c/d"]), T1, || run(T1)));
    assert_eq!(store.load("p1").unwrap()["audit"], run(T1));
}

#[test]
fn reordered_repos_are_not_the_same_scan() {
    let store = DraftStore::new();
    store.save("p1", draft_of(&["a/b", "c/d"]));
    assert!(!store.adopt_audit("p1", &repos(&["c/d", "a/b"]), T1, || run(T1)));
    assert!(store.load("p1").unwrap()["audit"].is_null());
}

#[test]
fn a_repo_added_or_removed_is_not_the_same_scan() {
    let store = DraftStore::new();
    store.save("p1", draft_of(&["a/b"]));
    assert!(
        !store.adopt_audit("p1", &repos(&["a/b", "c/d"]), T1, || run(T1)),
        "repo added to the run"
    );
    store.save("p1", draft_of(&["a/b", "c/d"]));
    assert!(
        !store.adopt_audit("p1", &repos(&["a/b"]), T1, || run(T1)),
        "repo removed from the run"
    );
    assert!(store.load("p1").unwrap()["audit"].is_null());
}

#[test]
fn no_draft_and_a_draft_without_a_scan_adopt_nothing() {
    let store = DraftStore::new();
    assert!(
        !store.adopt_audit("p1", &repos(&["a/b"]), T1, || run(T1)),
        "no draft"
    );
    assert!(store.load("p1").is_none(), "no draft was invented");
    store.save("p1", serde_json::json!({ "audit": null }));
    assert!(
        !store.adopt_audit("p1", &repos(&["a/b"]), T1, || run(T1)),
        "no scan"
    );
    assert!(store.load("p1").unwrap()["audit"].is_null());
}

#[test]
fn an_adopted_audit_is_replaced_by_a_newer_run_and_not_by_an_older_one() {
    let store = DraftStore::new();
    store.save("p1", draft_of(&["a/b"]));
    assert!(store.adopt_audit("p1", &repos(&["a/b"]), T1, || run(T1)));
    assert!(
        !store.adopt_audit("p1", &repos(&["a/b"]), T1, || run(T1)),
        "the same run again"
    );
    assert!(
        store.adopt_audit("p1", &repos(&["a/b"]), T2, || run(T2)),
        "a newer run replaces it"
    );
    assert_eq!(store.load("p1").unwrap()["audit"], run(T2));
    assert!(
        !store.adopt_audit("p1", &repos(&["a/b"]), "2026-11-19T09:00:00Z", || run(
            "2026-11-19T09:00:00Z"
        )),
        "an older run does not"
    );
}

#[test]
fn a_run_that_finished_before_the_draft_was_discarded_is_not_adopted_and_a_later_one_is() {
    let store = DraftStore::new();
    store.clear_at("p1", "2026-11-19T10:30:00Z");
    store.save("p1", draft_of(&["a/b"]));
    assert!(
        !store.adopt_audit("p1", &repos(&["a/b"]), T1, || run(T1)),
        "finished before the discard"
    );
    assert!(
        !store.adopt_audit("p1", &repos(&["a/b"]), "unparseable", || run(T1)),
        "no readable time, after a discard"
    );
    assert!(
        store.adopt_audit("p1", &repos(&["a/b"]), T2, || run(T2)),
        "finished after it"
    );
}

#[test]
fn a_draft_with_no_discard_stamp_still_adopts() {
    let store = DraftStore::new();
    store.save("p1", draft_of(&["a/b"]));
    assert!(store.adopt_audit("p1", &repos(&["a/b"]), T1, || run(T1)));
}

// ── opening_draft (#1556): no draft, a finished inspection ──────────────────────────────────

#[test]
fn a_project_with_no_draft_opens_on_its_finished_inspection() {
    let store = DraftStore::new();
    assert_eq!(store.opening_draft("p1", T1, || run(T1)), Some(run(T1)));
    assert!(store.load("p1").is_none(), "nothing is stored");
}

#[test]
fn a_project_with_a_draft_is_not_given_an_opening_draft() {
    let store = DraftStore::new();
    store.save("p1", draft_of(&["a/b"]));
    let built = std::cell::Cell::new(false);
    assert!(store
        .opening_draft("p1", T1, || {
            built.set(true);
            run(T1)
        })
        .is_none());
    assert!(!built.get(), "the inspection is not even serialized");
}

#[test]
fn an_inspection_that_finished_before_a_discard_is_not_opened_and_a_later_one_is() {
    let store = DraftStore::new();
    store.clear_at("p1", "2026-11-19T10:30:00Z");
    assert!(store.opening_draft("p1", T1, || run(T1)).is_none());
    assert!(
        store
            .opening_draft("p1", "unparseable", || run(T1))
            .is_none(),
        "no readable time, after a discard"
    );
    assert_eq!(store.opening_draft("p1", T2, || run(T2)), Some(run(T2)));
    // Another project's discard says nothing about this one.
    assert!(store.opening_draft("p2", T1, || run(T1)).is_some());
}

/// #1602 (was `the_opening_draft_is_the_report_as_both_the_scan_and_the_review`): the review is
/// the report exactly as saved, but the scan's proposed rules are the rule library's proposal for
/// the report's stacks, not the report's own short list built from the findings, and each repo's
/// selection is the inspection's.
#[test]
fn the_opening_draft_carries_the_corpus_proposal_and_each_repos_selection() {
    let mut report = crate::onboard::ScanReport::gated(&["a/b".to_string(), "a/c".to_string()]);
    report.findings = vec![crate::onboard::Finding {
        repo: "a/b".to_string(),
        path: "src/x.rs".to_string(),
        line: 3,
        rule_id: "R-1".to_string(),
        ..crate::onboard::Finding::default()
    }];
    let mut library = camerata_rules::RuleSet::default();
    library.push(camerata_rules::bare_rule("R-1", "universal"));
    library.push(camerata_rules::bare_rule("R-2", "universal"));
    let proposal = crate::onboard::propose_rules_from_library(&library, &[]);
    // The short list the audit report carries: one rule.
    report.proposed_rules = vec![proposal[0].clone()];
    let row = |id: &str, repo: &str| crate::inspections::SelectedRule {
        id: id.to_string(),
        repo: repo.to_string(),
        directive: id.to_string(),
        source: crate::inspections::SelectionSource::Recorded,
    };
    let opening = crate::inspections::OpeningRules {
        proposed: proposal.clone(),
        selected: vec![row("R-1", "a/b"), row("R-2", "a/b")],
    };
    let draft = super::draft::draft_from_inspection("insp-1", &report, &opening);
    assert_eq!(draft["from_inspection"], "insp-1");
    assert_eq!(draft["audit_adopted"], true);
    assert_eq!(draft["audit"], serde_json::to_value(&report).unwrap());
    assert_eq!(draft["scan"]["repos"], serde_json::json!(["a/b", "a/c"]));
    assert_eq!(
        draft["scan"]["proposed_rules"],
        serde_json::to_value(&proposal).unwrap(),
        "the corpus proposal, not the short list"
    );
    assert_ne!(
        draft["scan"]["proposed_rules"],
        draft["audit"]["proposed_rules"]
    );
    // Everything else about the scan is the report's (a trimmed scan could read as refused).
    let mut scan = draft["scan"].clone();
    scan["proposed_rules"] = draft["audit"]["proposed_rules"].clone();
    assert_eq!(scan, draft["audit"]);
    assert_eq!(
        draft["repo_selection"],
        serde_json::json!({ "a/b": ["R-1", "R-2"], "a/c": [] })
    );
    // A recorded selection needs no line above the table.
    assert!(draft.get("rule_selection_note").is_none());
}

fn set_mode(path: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_deletion_that_fails_part_way_leaves_memory_and_disk_agreeing() {
    let dir = tempfile::tempdir().unwrap();
    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &live());
    store.save("p1", serde_json::json!({"scan": 1}));
    store.save("p1", serde_json::json!({"scan": 2}));
    store.save("p2", serde_json::json!({"scan": 3}));
    // The folder will not let a file be removed from it.
    set_mode(dir.path(), 0o555);
    assert!(
        std::fs::write(dir.path().join("probe"), "x").is_err(),
        "run these tests as an ordinary user"
    );

    assert!(
        store.clear_checked("p1").is_err(),
        "the failure is reported"
    );
    assert!(store.load("p1").is_some(), "memory still holds the draft");
    let main = dir.path().join("onboarding-draft-p1.json");
    assert!(
        std::fs::read_to_string(&main).unwrap().contains("p1"),
        "the file still holds it too"
    );

    set_mode(dir.path(), 0o755);
    store.clear_checked("p1").expect("the retry succeeds");
    assert!(store.load("p1").is_none());
    let names = names_in(dir.path());
    assert!(names.iter().all(|n| !n.contains("p1")), "{names:?}");
    assert_eq!(store.load("p2"), Some(serde_json::json!({"scan": 3})));
}

// ── one draft file per project ────────────────────────────────────────────────────────────

fn names_in(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    v.sort();
    v
}

#[test]
fn deleting_one_project_removes_exactly_its_draft_files_and_leaves_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &live());
    store.save("p1", serde_json::json!({"scan": 1}));
    store.save("p1", serde_json::json!({"scan": 2}));
    store.save("p2", serde_json::json!({"scan": 3}));
    store.save("p2", serde_json::json!({"scan": 4}));
    // A set-aside copy of each project's own file.
    std::fs::write(
        dir.path()
            .join("onboarding-draft-p1.json.unreadable-1700000000"),
        "{ torn p1",
    )
    .unwrap();
    std::fs::write(
        dir.path()
            .join("onboarding-draft-p2.json.unreadable-1700000000"),
        "{ torn p2",
    )
    .unwrap();

    store.clear_checked("p1").unwrap();

    let names = names_in(dir.path());
    assert!(
        names.iter().all(|n| !n.contains("p1")),
        "nothing of p1 is left: {names:?}"
    );
    for f in [
        "onboarding-draft-p2.json",
        "onboarding-draft-p2.json.bak",
        "onboarding-draft-p2.json.unreadable-1700000000",
    ] {
        assert!(names.iter().any(|n| n == f), "{f} untouched: {names:?}");
    }
    assert_eq!(store.load("p2"), Some(serde_json::json!({"scan": 4})));
    assert!(store.load("p1").is_none());
}

#[test]
fn a_shared_draft_file_is_split_into_one_file_per_project_and_kept_as_the_backup() {
    let dir = tempfile::tempdir().unwrap();
    let shared = dir.path().join("onboarding-draft.json");
    let text = r#"{"p1":{"scan":1},"p2":{"scan":2},"_cleared_at":{"p1":"2026-11-19T10:00:00Z","p3":"2026-11-19T11:00:00Z"}}"#;
    std::fs::write(&shared, text).unwrap();

    let store = DraftStore::at(shared.clone(), &live());
    assert_eq!(store.load("p1"), Some(serde_json::json!({"scan": 1})));
    assert_eq!(store.load("p2"), Some(serde_json::json!({"scan": 2})));
    let read = |f: &str| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(dir.path().join(f)).unwrap()).unwrap()
    };
    assert_eq!(
        read("onboarding-draft-p1.json"),
        serde_json::json!({"p1": {"scan": 1}, "_cleared_at": {"p1": "2026-11-19T10:00:00Z"}})
    );
    assert_eq!(
        read("onboarding-draft-p2.json"),
        serde_json::json!({"p2": {"scan": 2}})
    );
    assert_eq!(
        read("onboarding-draft-p3.json"),
        serde_json::json!({"_cleared_at": {"p3": "2026-11-19T11:00:00Z"}}),
        "a discard stamp with no draft keeps its own file"
    );
    assert!(!shared.exists(), "the shared name is free");
    let backup = dir.path().join("onboarding-draft.json.shared-backup");
    assert_eq!(
        std::fs::read_to_string(&backup).unwrap(),
        text,
        "the shared file is kept whole as the backup"
    );

    let before = names_in(dir.path());
    let again = DraftStore::at(shared, &live());
    assert_eq!(
        names_in(dir.path()),
        before,
        "a second start changes nothing"
    );
    assert_eq!(again.load("p2"), Some(serde_json::json!({"scan": 2})));
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), text);
}

// ── migration robustness, empty ids, per-project notices, the delete/write race ───────────

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn an_interrupted_migration_does_not_bring_back_a_project_deleted_in_between() {
    let dir = tempfile::tempdir().unwrap();
    // The first start wrote p1's file and was cut off; the shared file is still here, and p2 was
    // deleted before the next start.
    std::fs::write(
        dir.path().join("onboarding-draft-p1.json"),
        r#"{"p1":{"scan":1}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("onboarding-draft.json"),
        r#"{"p1":{"scan":1},"p2":{"scan":2}}"#,
    )
    .unwrap();

    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &ids(&["p1"]));

    let names = names_in(dir.path());
    assert!(
        !names.iter().any(|n| n.contains("p2")),
        "no file was made for the deleted project: {names:?}"
    );
    assert!(store.load("p2").is_none());
    assert_eq!(store.load("p1"), Some(serde_json::json!({"scan": 1})));
}

#[test]
fn a_discard_stamp_in_the_projects_own_file_keeps_a_shared_draft_discarded() {
    let dir = tempfile::tempdir().unwrap();
    let own = r#"{"_cleared_at":{"p1":"2026-11-19T10:00:00Z"}}"#;
    std::fs::write(dir.path().join("onboarding-draft-p1.json"), own).unwrap();
    std::fs::write(
        dir.path().join("onboarding-draft.json"),
        r#"{"p1":{"scan":9}}"#,
    )
    .unwrap();

    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &ids(&["p1"]));

    assert!(store.load("p1").is_none(), "the draft stays discarded");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("onboarding-draft-p1.json")).unwrap(),
        own,
        "its own file is authoritative and untouched"
    );
}

#[test]
fn an_unreadable_own_file_is_replaced_from_the_shared_file_with_the_torn_copy_kept() {
    let dir = tempfile::tempdir().unwrap();
    let own = dir.path().join("onboarding-draft-p1.json");
    std::fs::write(&own, "{ torn").unwrap();
    std::fs::write(
        dir.path().join("onboarding-draft.json"),
        r#"{"p1":{"scan":1}}"#,
    )
    .unwrap();

    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &ids(&["p1"]));

    assert_eq!(store.load("p1"), Some(serde_json::json!({"scan": 1})));
    let now: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&own).unwrap()).unwrap();
    assert_eq!(now, serde_json::json!({"p1": {"scan": 1}}), "written again");
    let kept = aside_files(dir.path());
    assert_eq!(kept.len(), 1, "the torn copy is kept");
    assert_eq!(std::fs::read_to_string(&kept[0]).unwrap(), "{ torn");
}

#[test]
fn an_empty_project_id_never_gets_a_file_named_with_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &[]);
    store.save("", serde_json::json!({"scan": 1}));
    let names = names_in(dir.path());
    assert!(
        !names.iter().any(|n| n == "onboarding-draft-.json"),
        "{names:?}"
    );
}

#[test]
fn the_unreadable_notice_is_for_the_project_whose_file_it_was() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("onboarding-draft-p1.json"), "{ torn").unwrap();
    let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &live());
    assert!(
        store.take_unreadable_notice("p2").is_none(),
        "another project is not told"
    );
    assert!(store.take_unreadable_notice("p1").is_some());
    assert!(store.take_unreadable_notice("p1").is_none(), "told once");
}

#[test]
fn a_write_never_brings_back_a_draft_a_deletion_removed() {
    for _ in 0..200 {
        let dir = tempfile::tempdir().unwrap();
        let store = DraftStore::at(dir.path().join("onboarding-draft.json"), &live());
        store.save("p1", serde_json::json!({"scan": 0}));
        let writer = {
            let s = store.clone();
            std::thread::spawn(move || s.save("p1", serde_json::json!({"scan": 1})))
        };
        let deleter = {
            let s = store.clone();
            std::thread::spawn(move || s.clear_checked("p1").unwrap())
        };
        writer.join().unwrap();
        deleter.join().unwrap();
        let on_disk = dir.path().join("onboarding-draft-p1.json").exists();
        assert_eq!(
            on_disk,
            store.load("p1").is_some(),
            "disk and memory agree whether the draft exists"
        );
    }
}

#[test]
fn drafts_wait_in_the_shared_file_while_the_project_list_is_empty_and_return_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let shared = dir.path().join("onboarding-draft.json");
    let text = r#"{"p1":{"scan":1}}"#;
    std::fs::write(&shared, text).unwrap();

    // projects.json was unreadable: no live ids. Nothing is migrated and nothing is moved.
    let none = DraftStore::at(shared.clone(), &[]);
    assert!(none.load("p1").is_none());
    assert_eq!(
        std::fs::read_to_string(&shared).unwrap(),
        text,
        "still there"
    );

    // projects.json is back: the draft is restored.
    let back = DraftStore::at(shared, &ids(&["p1"]));
    assert_eq!(back.load("p1"), Some(serde_json::json!({"scan": 1})));
}
