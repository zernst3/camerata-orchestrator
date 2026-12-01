use super::*;

// ── Provider-neutral identity (gap 5) ─────────────────────────────────────

/// A `uow.json` written before units carried `repo`, `external_ref` and `native_number`
/// (a GitHub-keyed unit and a published draft) still loads, and each unit reads its
/// repository and issue number from its own fields afterwards.
#[test]
fn legacy_github_keyed_records_load_with_repo_and_issue_link() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uow.json");
    let legacy = r#"{
            "acme/api#42": {
                "story_id": "acme/api#42",
                "branch": "camerata/acme/api#42",
                "stage": "development",
                "updated": "2026-07-01T00:00:00Z"
            },
            "draft-abc": {
                "story_id": "draft-abc",
                "work_item": "acme/web#7",
                "updated": "2026-07-01T00:00:00Z"
            },
            "story-9": { "story_id": "story-9" }
        }"#;
    std::fs::write(&path, legacy).unwrap();

    let store = UowStore::at(path.clone());
    let issue = store.get("acme/api#42").expect("legacy unit loads");
    assert_eq!(issue.repo(), Some("acme/api"));
    assert_eq!(issue.provider(), Provider::GitHub);
    assert_eq!(issue.reference_number(), Some(42));
    assert_eq!(
        issue.external_ref.as_ref().map(|r| r.url.as_str()),
        Some("https://github.com/acme/api/issues/42")
    );
    assert_eq!(issue.branch.as_deref(), Some("camerata/acme/api#42"));
    assert_eq!(issue.stage, UowStage::Development);

    let draft = store.get("draft-abc").expect("legacy draft loads");
    assert_eq!(
        draft.repo(),
        Some("acme/web"),
        "a published draft takes its issue's repo"
    );
    assert_eq!(draft.reference_number(), Some(7));

    let demo = store.get("story-9").expect("a non-GitHub legacy key loads");
    assert_eq!(demo.repo(), None);
    assert_eq!(demo.provider(), Provider::Native);
    assert_eq!(
        demo.commit_reference(),
        "9",
        "legacy demo ids keep their trailing digits"
    );

    assert_eq!(store.list_for_repos(&["acme/api".to_string()]).len(), 1);

    // The adopted fields are written on the next mutation and read back as fields.
    store.append_history("acme/api#42", "note", "touch");
    let raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(raw["units"]["acme/api#42"]["repo"], "acme/api");
    assert_eq!(
        raw["units"]["acme/api#42"]["external_ref"]["provider"],
        "github"
    );
    assert_eq!(
        raw["units"]["acme/api#42"]["external_ref"]["external_id"],
        "42"
    );
}

/// A unit created implicitly for a GitHub issue key (the from-work-item path) carries the
/// issue as fields from the start.
#[test]
fn a_unit_created_for_a_github_key_carries_its_issue_link() {
    let store = UowStore::new();
    let uow = store.get_or_create("o/r#20");
    assert_eq!(uow.repo(), Some("o/r"));
    assert_eq!(uow.reference_number(), Some(20));
    assert_eq!(store.repo_for("o/r#20").as_deref(), Some("o/r"));
    assert_eq!(store.commit_reference_for("o/r#20"), "20");
}

/// A native unit has its own key, number and repository, and no tracker link.
#[test]
fn create_native_assigns_key_number_and_repo_with_no_tracker() {
    let store = UowStore::new();
    let a = store
        .create_native(Some("acme/api".to_string()), Some("p1".to_string()))
        .unwrap();
    let b = store.create_native(None, Some("p1".to_string())).unwrap();
    assert!(a.story_id.starts_with("uow-"), "native key: {}", a.story_id);
    assert_ne!(a.story_id, b.story_id);
    assert_eq!(a.provider(), Provider::Native);
    assert!(a.external_ref.is_none());
    assert_eq!(a.native_number, Some(1));
    assert_eq!(b.native_number, Some(2));
    assert_eq!(a.repo(), Some("acme/api"));
    assert_eq!(a.commit_reference(), "1");
    assert_eq!(
        b.repo(),
        None,
        "a native unit may pick its repository at Intake"
    );
    // Loading or re-keying never invents a GitHub link for a native unit.
    let mut reloaded = store.get(&a.story_id).unwrap();
    reloaded.adopt_legacy_github_key();
    assert!(reloaded.external_ref.is_none());
    // Visible to its own project and to a project that lists its repository.
    assert_eq!(store.list_for_project("p1", &[]).len(), 2);
    assert_eq!(store.list_for_repos(&["acme/api".to_string()]).len(), 1);
}

/// The repository accessor prefers the unit's own field, then the tracker's container,
/// then a sole Intake repository.
#[test]
fn repo_accessor_reads_fields_in_order_never_the_key() {
    let mut uow = UnitOfWork {
        story_id: "other/repo#1".to_string(),
        ..Default::default()
    };
    assert_eq!(
        uow.repo(),
        None,
        "the key alone is never parsed by the accessor"
    );
    uow.intake.repos = vec![RepoScope {
        repo: "scoped/one".to_string(),
        branch: BranchMode::default(),
    }];
    assert_eq!(uow.repo(), Some("scoped/one"));
    uow.external_ref = Some(crate::workitems::github_issue_ref("tracked/repo", 5));
    assert_eq!(uow.repo(), Some("tracked/repo"));
    uow.repo = Some("own/repo".to_string());
    assert_eq!(uow.repo(), Some("own/repo"));
}

// ── Review fixes: references, repositories, counter, loading ───────────────

/// A reference is never fabricated from a key: only a legacy demo key `story-<digits>`
/// yields its digits. A `uow-` key without a number (a phantom), a draft key and other
/// look-alikes yield nothing, so the commit gate reports the missing reference instead of
/// the unit quoting some other piece of work's number.
#[test]
fn commit_reference_is_never_fabricated_from_a_key() {
    assert_eq!(UnitOfWork::keyed("story-9").commit_reference(), "9");
    for key in [
        "uow-3",
        "uow-1a2b3c-7",
        "uow-ghost",
        "draft-12",
        "CAM-99",
        "S-1",
        "story-",
        "story-9x",
        "xstory-9",
        "acme/api#",
    ] {
        assert_eq!(
            UnitOfWork::keyed(key).commit_reference(),
            "",
            "key {key:?} must not yield a reference"
        );
    }
    // A phantom native-shaped unit (created by a stray write) is not native and has none.
    let store = UowStore::new();
    let phantom = store.get_or_create("uow-ghost-7");
    assert!(!phantom.is_native());
    assert_eq!(phantom.commit_reference(), "");
    // A real native unit and a GitHub unit keep theirs.
    let native = store.create_native(None, None).unwrap();
    assert!(native.is_native());
    assert_eq!(native.commit_reference(), "1");
    assert_eq!(UnitOfWork::keyed("o/r#20").commit_reference(), "20");
}

/// Deleting a native unit never frees its number: the next unit gets a higher one.
#[test]
fn native_numbers_are_not_reused_after_a_delete() {
    let store = UowStore::new();
    let one = store.create_native(None, None).unwrap();
    let two = store.create_native(None, None).unwrap();
    assert_eq!((one.native_number, two.native_number), (Some(1), Some(2)));
    assert!(store.delete(&two.story_id));
    let three = store.create_native(None, None).unwrap();
    assert_eq!(
        three.native_number,
        Some(3),
        "the number of the deleted unit is not handed out again"
    );
    assert!(store.delete(&one.story_id));
    assert!(store.delete(&three.story_id));
    assert_eq!(
        store.create_native(None, None).unwrap().native_number,
        Some(4),
        "even with the store empty the counter keeps going"
    );
}

/// The counter is saved in the store file, so it survives a restart even when the unit
/// that held the highest number was deleted before it.
#[test]
fn the_native_counter_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uow.json");
    let store = UowStore::at(path.clone());
    let a = store.create_native(None, None).unwrap();
    let b = store.create_native(None, None).unwrap();
    assert_eq!((a.native_number, b.native_number), (Some(1), Some(2)));
    assert!(store.delete(&b.story_id));

    let reloaded = UowStore::at(path.clone());
    assert_eq!(reloaded.list().len(), 1);
    let c = reloaded.create_native(None, None).unwrap();
    assert_eq!(c.native_number, Some(3), "2 was used before the restart");

    // And the file holds the counter next to the units.
    let raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(raw["next_native_number"], 4);
    assert!(raw["units"].as_object().unwrap().contains_key(&a.story_id));
}

/// A store file written before the counter existed (the bare unit map) still loads, and
/// its counter starts above the highest native number in it.
#[test]
fn a_legacy_unit_map_file_loads_and_keeps_numbering_above_its_native_units() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uow.json");
    std::fs::write(
        &path,
        r#"{ "uow-a": { "story_id": "uow-a", "native_number": 5 },
                 "story-1": { "story_id": "story-1" } }"#,
    )
    .unwrap();
    let store = UowStore::at(path);
    assert_eq!(store.list().len(), 2);
    assert_eq!(
        store.create_native(None, None).unwrap().native_number,
        Some(6)
    );
}

/// A record that does not parse stops the load with an error naming it, and the file is
/// left as it was. Before, the whole store loaded empty and the next write erased it.
#[test]
fn a_malformed_record_refuses_to_load_instead_of_emptying_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uow.json");
    let text = r#"{
            "good/one#1": { "story_id": "good/one#1" },
            "bad/two#2": { "story_id": "bad/two#2", "stage": "no-such-stage" },
            "worse/three#3": 17
        }"#;
    std::fs::write(&path, text).unwrap();
    let Err(err) = UowStore::try_at(path.clone()) else {
        panic!("a malformed record must refuse the load");
    };
    assert!(err.contains("bad/two#2"), "{err}");
    assert!(err.contains("worse/three#3"), "{err}");
    assert!(!err.contains("good/one#1"), "only the bad records: {err}");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        text,
        "the file is not touched"
    );
    // The server entry point refuses to start the same way.
    let panicked = std::panic::catch_unwind(|| UowStore::at(path)).is_err();
    assert!(panicked, "UowStore::at must refuse to start");

    // Not JSON at all is refused too; a missing file is simply an empty store.
    let junk = dir.path().join("junk.json");
    std::fs::write(&junk, "{ not json").unwrap();
    assert!(UowStore::try_at(junk).is_err());
    assert!(UowStore::try_at(dir.path().join("absent.json"))
        .unwrap()
        .list()
        .is_empty());
}

/// The repository fallback only ever yields an `OWNER/REPO` coordinate.
#[test]
fn the_repo_accessor_refuses_an_unsafe_repository() {
    for bad in ["../../other", "..", "a/b/c", "acme/a pi", "/etc", "x"] {
        let mut uow = UnitOfWork {
            story_id: "uow-1".to_string(),
            repo: Some(bad.to_string()),
            native_number: Some(1),
            ..Default::default()
        };
        assert_eq!(uow.repo(), None, "own repo {bad:?}");
        uow.repo = None;
        uow.intake.repos = vec![RepoScope {
            repo: bad.to_string(),
            branch: BranchMode::default(),
        }];
        assert_eq!(uow.repo(), None, "sole scoped repo {bad:?}");
        uow.intake.repos.clear();
        uow.external_ref = Some(crate::workitems::github_issue_ref(bad, 5));
        assert_eq!(uow.repo(), None, "tracker container {bad:?}");
    }
}

/// Creation and the Intake scope refuse an unsafe repository and record nothing.
#[test]
fn creation_and_the_scope_refuse_unsafe_repositories() {
    let store = UowStore::new();
    for bad in ["../../other", "a/b/c", "acme/a pi", "acme/..", "no-slash"] {
        assert!(
            store.create_native(Some(bad.to_string()), None).is_err(),
            "create_native must refuse {bad:?}"
        );
    }
    assert!(store.list().is_empty(), "a refused creation leaves nothing");

    let unit = store.get_or_create("acme/api#7");
    let scope = |repo: &str| RepoScope {
        repo: repo.to_string(),
        branch: BranchMode::default(),
    };
    assert!(store
        .set_intake_repos(
            &unit.story_id,
            vec![scope("acme/api"), scope("../../other")]
        )
        .is_err());
    assert!(
        store.get("acme/api#7").unwrap().intake.repos.is_empty(),
        "a refused scope records nothing, not even the valid entry"
    );
    assert!(store
        .set_intake_repos(&unit.story_id, vec![scope("acme/api")])
        .is_ok());
}

#[test]
fn round_trip_get_or_create_set_status_list() {
    let store = UowStore::new();

    // get_or_create returns a default UoW for a new story id.
    let uow = store.get_or_create("CAM-1");
    assert_eq!(uow.story_id, "CAM-1");
    assert_eq!(uow.dev_status, DevStatus::New);
    assert!(uow.branch.is_none());
    assert!(uow.history.is_empty());

    // set_status mutates the stored UoW.
    store.set_status("CAM-1", DevStatus::InProgress);
    let uow2 = store.get_or_create("CAM-1");
    assert_eq!(uow2.dev_status, DevStatus::InProgress);

    // list returns all created UoWs.
    store.get_or_create("CAM-2");
    let all = store.list();
    assert_eq!(all.len(), 2);
    let cam1 = all
        .iter()
        .find(|u| u.story_id == "CAM-1")
        .expect("CAM-1 in list");
    assert_eq!(cam1.dev_status, DevStatus::InProgress);

    // set_status to Done.
    store.set_status("CAM-1", DevStatus::Done);
    assert_eq!(store.get_or_create("CAM-1").dev_status, DevStatus::Done);
}

/// ROUTES-8: `get` is a pure read — an unknown id returns None and does NOT persist a
/// junk UoW (so it never leaks into `list`).
#[test]
fn get_does_not_create_a_uow_for_an_unknown_id() {
    let store = UowStore::new();
    assert!(
        store.get("typo/repo#999").is_none(),
        "unknown id yields None"
    );
    assert!(
        store.list().is_empty(),
        "a read must not have created a record"
    );

    // A real create is still found by get.
    store.get_or_create("me/api#1");
    assert!(store.get("me/api#1").is_some());
    assert_eq!(
        store.list().len(),
        1,
        "only the explicitly-created UoW exists"
    );
}

/// ROUTES-8: `get_or_default` returns a transient (story_id-stamped) UoW for an unknown
/// id but does NOT persist it — the read handlers use this to always return a UoW-shaped
/// body without writing junk.
#[test]
fn get_or_default_returns_transient_without_persisting() {
    let store = UowStore::new();
    let uow = store.get_or_default("ghost/repo#7");
    assert_eq!(
        uow.story_id, "ghost/repo#7",
        "story_id is stamped on the default"
    );
    assert_eq!(uow.dev_status, DevStatus::New);
    assert!(uow.attachments.is_empty());
    assert!(uow.diagram.is_none());
    // Crucially: nothing was persisted.
    assert!(
        store.get("ghost/repo#7").is_none(),
        "the default must not be stored"
    );
    assert!(
        store.list().is_empty(),
        "list stays empty after a get_or_default read"
    );
}

/// ROUTES-8: `decisions_for` (a read, called by the decisions-review GET) must not
/// materialize a UoW for an unknown id.
#[test]
fn decisions_for_does_not_create_a_uow() {
    let store = UowStore::new();
    assert!(store.decisions_for("unknown/repo#3").is_empty());
    assert!(
        store.list().is_empty(),
        "reading decisions for an unknown id must not create a record"
    );
}

#[test]
fn list_for_repos_scopes_by_repo_and_excludes_unresolvable() {
    let store = UowStore::new();

    // Two repos belonging to two different projects, plus a draft id with no repo.
    store.get_or_create("acme/alpha#1");
    store.get_or_create("acme/alpha#2");
    store.get_or_create("other/beta#7");
    store.get_or_create("CAM-DRAFT"); // no `#`, no resolvable repo

    // Scoping to acme/alpha returns only its two UoWs.
    let alpha = store.list_for_repos(&["acme/alpha".to_string()]);
    assert_eq!(alpha.len(), 2);
    assert!(alpha.iter().all(|u| u.story_id.starts_with("acme/alpha#")));

    // Scoping to other/beta returns only its one UoW.
    let beta = store.list_for_repos(&["other/beta".to_string()]);
    assert_eq!(beta.len(), 1);
    assert_eq!(beta[0].story_id, "other/beta#7");

    // A project with both repos sees both repos' UoWs but never the draft.
    let both = store.list_for_repos(&["acme/alpha".to_string(), "other/beta".to_string()]);
    assert_eq!(both.len(), 3);
    assert!(both.iter().all(|u| u.story_id != "CAM-DRAFT"));

    // Empty repo list → nothing.
    assert!(store.list_for_repos(&[]).is_empty());
}

#[test]
fn list_for_project_scopes_drafts_by_creating_project_and_repos_by_repo() {
    let store = UowStore::new();

    // A blank draft created while project A is active (no work item, no resolvable
    // repo). It carries project_id = Some("projA").
    let draft_a = store.create_blank_with_parent(None, Some("projA".to_string()));
    // A blank draft created while project B is active.
    let draft_b = store.create_blank_with_parent(None, Some("projB".to_string()));
    // A repo-resident UoW (its repo resolves from the story id).
    store.get_or_create("acme/alpha#1");

    // Project A (repos: acme/alpha) sees ITS OWN draft and the repo-resident UoW,
    // but NOT project B's draft.
    let a_view = store.list_for_project("projA", &["acme/alpha".to_string()]);
    assert!(
        a_view.iter().any(|u| u.story_id == draft_a.story_id),
        "projA must see its own draft"
    );
    assert!(
        a_view.iter().any(|u| u.story_id == "acme/alpha#1"),
        "projA must see its repo-resident UoW"
    );
    assert!(
        !a_view.iter().any(|u| u.story_id == draft_b.story_id),
        "projA must NOT see projB's draft (cross-project isolation)"
    );

    // The draft scopes ONLY to its creating project even with an empty repo list:
    // projA's draft appears in projA's view, NOT in projB's.
    let a_only = store.list_for_project("projA", &[]);
    assert!(a_only.iter().any(|u| u.story_id == draft_a.story_id));
    assert!(!a_only.iter().any(|u| u.story_id == draft_b.story_id));

    let b_only = store.list_for_project("projB", &[]);
    assert!(b_only.iter().any(|u| u.story_id == draft_b.story_id));
    assert!(
        !b_only.iter().any(|u| u.story_id == draft_a.story_id),
        "projB must NOT see projA's draft"
    );

    // Repo-resident UoWs still scope by repo: projB (repos: other/beta) does not see
    // acme/alpha#1, and projA (repos: acme/alpha) does.
    let b_with_repo = store.list_for_project("projB", &["other/beta".to_string()]);
    assert!(!b_with_repo.iter().any(|u| u.story_id == "acme/alpha#1"));
}

#[test]
fn set_branch_and_append_history() {
    let store = UowStore::new();

    store.set_branch("S-99", Some("feature/my-work".to_string()));
    assert_eq!(
        store.get_or_create("S-99").branch.as_deref(),
        Some("feature/my-work")
    );

    store.append_history("S-99", "run", "Governed run completed — 3 allow, 0 deny");
    let uow = store.get_or_create("S-99");
    assert_eq!(uow.history.len(), 1);
    assert_eq!(uow.history[0].kind, "run");
    assert!(uow.history[0].text.contains("Governed run"));

    // Clearing the branch.
    store.set_branch("S-99", None);
    assert!(store.get_or_create("S-99").branch.is_none());
}

#[test]
fn set_pr_defaults_none_then_persists_and_flushes_across_reload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uow.json");

    // Default UoW has no PR.
    {
        let store = UowStore::at(path.clone());
        let uow = store.get_or_create("o/r#7");
        assert_eq!(uow.pr_number, None);
        assert_eq!(uow.pr_url, None);
        // Set the PR; flush-on-set writes it to disk.
        store.set_pr(
            "o/r#7",
            Some(42),
            Some("https://github.com/o/r/pull/42".to_string()),
        );
        let after = store.get_or_create("o/r#7");
        assert_eq!(after.pr_number, Some(42));
        assert_eq!(
            after.pr_url.as_deref(),
            Some("https://github.com/o/r/pull/42")
        );
    }

    // A fresh store reading the same file rehydrates the PR fields (persisted).
    {
        let reloaded = UowStore::at(path.clone());
        let uow = reloaded.get_or_create("o/r#7");
        assert_eq!(uow.pr_number, Some(42), "pr_number must survive a reload");
        assert_eq!(
            uow.pr_url.as_deref(),
            Some("https://github.com/o/r/pull/42"),
            "pr_url must survive a reload"
        );
        // Clearing both fields persists too.
        reloaded.set_pr("o/r#7", None, None);
        assert_eq!(reloaded.get_or_create("o/r#7").pr_number, None);
    }
    {
        let reloaded2 = UowStore::at(path);
        assert_eq!(reloaded2.get_or_create("o/r#7").pr_number, None);
    }
}

#[test]
fn sign_off_records_and_appends_history() {
    let store = UowStore::new();
    // No sign-off until the explicit action.
    assert!(store.get_or_create("CAM-21").sign_off.is_none());

    let uow = store.sign_off("CAM-21", "zach", "run-3", Some("LGTM, gate held"));
    let so = uow.sign_off.as_ref().expect("signed off");
    assert_eq!(so.by, "zach");
    assert_eq!(so.run_id, "run-3");
    assert_eq!(so.note.as_deref(), Some("LGTM, gate held"));

    // The sign-off is also recorded in the history timeline.
    assert!(uow
        .history
        .iter()
        .any(|h| h.kind == "sign_off" && h.text.contains("run-3")));

    // Persisted: a fresh get reflects it.
    let again = store.get_or_create("CAM-21");
    assert!(again.sign_off.is_some());
}

// ── lifecycle (Pillar 2) ────────────────────────────────────────────────────

use camerata_worktracker::investigation::DecisionRecord;
use chrono::Utc;

fn approved_decision(story: &str, slug: &str) -> DecisionRecord {
    DecisionRecord::ai_proposed(
        story,
        format!("{story}/decision/{slug}"),
        "Decision",
        "Question?",
        "Rationale",
        vec![],
        Utc::now(),
    )
    .approve(Utc::now())
}

fn pending_decision(story: &str, slug: &str) -> DecisionRecord {
    DecisionRecord::ai_proposed(
        story,
        format!("{story}/decision/{slug}"),
        "Decision",
        "Question?",
        "Rationale",
        vec![],
        Utc::now(),
    )
}

#[test]
fn new_uow_starts_at_intake_stage() {
    let store = UowStore::new();
    assert_eq!(store.get_or_create("S-1").stage, UowStage::Intake);
}

#[test]
fn begin_investigation_advances_and_records_history() {
    let store = UowStore::new();
    let uow = store.begin_investigation("S-1").expect("ok from intake");
    assert_eq!(uow.stage, UowStage::Investigating);
    assert!(uow.history.iter().any(|h| h.kind == "stage"));

    // Repeating from the wrong stage errors and leaves the stage unchanged.
    let err = store.begin_investigation("S-1").unwrap_err();
    assert!(matches!(err, TransitionError::WrongStage { .. }));
    assert_eq!(store.get_or_create("S-1").stage, UowStage::Investigating);
}

#[test]
fn approve_decisions_blocks_until_all_decisions_approved() {
    let store = UowStore::new();
    store.begin_investigation("S-2").unwrap();

    // No decisions: blocked.
    let err = store.approve_decisions("S-2").unwrap_err();
    assert!(matches!(
        err,
        TransitionError::DecisionsNotApproved { total: 0, .. }
    ));

    // One pending: still blocked.
    store.set_decisions("S-2", vec![pending_decision("S-2", "a")]);
    assert!(store.approve_decisions("S-2").is_err());
    assert_eq!(store.get_or_create("S-2").stage, UowStage::Investigating);

    // All approved: advances.
    store.set_decisions("S-2", vec![approved_decision("S-2", "a")]);
    let uow = store.approve_decisions("S-2").expect("gate satisfied");
    assert_eq!(uow.stage, UowStage::DecisionsApproved);
}

#[test]
fn start_development_gate_rechecks_decisions() {
    let store = UowStore::new();
    store.begin_investigation("S-3").unwrap();
    store.set_decisions("S-3", vec![approved_decision("S-3", "a")]);
    store.approve_decisions("S-3").unwrap();

    // The decisions are re-opened after approval: start_development must re-block.
    store.set_decisions("S-3", vec![pending_decision("S-3", "a")]);
    let err = store.start_development("S-3").unwrap_err();
    assert!(matches!(err, TransitionError::DecisionsNotApproved { .. }));
    assert_eq!(
        store.get_or_create("S-3").stage,
        UowStage::DecisionsApproved
    );

    // Re-approve and the gate opens.
    store.set_decisions("S-3", vec![approved_decision("S-3", "a")]);
    let uow = store.start_development("S-3").expect("gate satisfied");
    assert_eq!(uow.stage, UowStage::Development);
}

#[test]
fn record_gate_provenance_persists_and_does_not_change_stage() {
    let store = UowStore::new();
    store.begin_investigation("S-4").unwrap();
    store.set_decisions("S-4", vec![approved_decision("S-4", "a")]);
    store.approve_decisions("S-4").unwrap();
    store.start_development("S-4").unwrap();

    let prov = GateProvenance {
        run_id: "run-9".to_string(),
        mode: "scripted".to_string(),
        allow_count: 1,
        deny_count: 2,
        total_bounces: 2,
        rules_fired: vec!["SEC-NO-PATH-ESCAPE-1".to_string()],
        recorded: String::new(),
    };
    let uow = store.record_gate_provenance("S-4", prov);
    let stamped = uow.gate_provenance.expect("provenance stamped");
    assert_eq!(stamped.run_id, "run-9");
    assert_eq!(stamped.deny_count, 2);
    // Stage is unchanged by recording provenance.
    assert_eq!(store.get_or_create("S-4").stage, UowStage::Development);
    assert!(uow.history.iter().any(|h| h.kind == "provenance"));
}

#[test]
fn full_lifecycle_through_sign_off_advances_stage() {
    let store = UowStore::new();
    store.begin_investigation("S-5").unwrap();
    store.set_decisions("S-5", vec![approved_decision("S-5", "a")]);
    store.approve_decisions("S-5").unwrap();
    store.start_development("S-5").unwrap();
    store.finish_development("S-5").unwrap();
    assert_eq!(store.get_or_create("S-5").stage, UowStage::AwaitingQa);

    // Sign-off advances to SignedOff (the explicit gate from AwaitingQa).
    let uow = store.sign_off("S-5", "zach", "run-1", None);
    assert_eq!(uow.stage, UowStage::SignedOff);
    assert!(uow.sign_off.is_some());
}

#[test]
fn sign_off_from_wrong_stage_records_but_leaves_stage() {
    let store = UowStore::new();
    // UoW at Intake: sign-off is recorded but the stage cannot legally jump.
    let uow = store.sign_off("S-6", "zach", "run-1", None);
    assert!(uow.sign_off.is_some());
    assert_eq!(uow.stage, UowStage::Intake);
}

// ── Evidence (issue #53) ────────────────────────────────────────────────────

fn make_evidence_record(
    story: &str,
    run: &str,
    has_critical: bool,
) -> crate::evidence::UowEvidenceRecord {
    let mut record = crate::evidence::UowEvidenceRecord::new(story, run, "2026-06-20T00:00:00Z");
    record.set_scoped_scan(crate::evidence::ScopedScanSummary {
        files_scanned: 1,
        total_findings: if has_critical { 1 } else { 0 },
        has_critical,
        findings: Vec::new(),
    });
    record.compute_hash();
    record
}

#[test]
fn attach_evidence_stores_record_and_appends_history() {
    let store = UowStore::new();
    let evidence = make_evidence_record("S-ev-1", "run-1", false);
    let uow = store.attach_evidence("S-ev-1", evidence.clone());

    // Evidence is stored on the UoW.
    let stored = uow.evidence.expect("evidence must be stored");
    assert_eq!(stored.run_id, "run-1");
    assert_eq!(stored.story_id, "S-ev-1");

    // Appended to history.
    assert!(
        uow.history.iter().any(|h| h.kind == "evidence"),
        "attach_evidence must append a history entry with kind='evidence'"
    );
}

#[test]
fn is_sign_off_blocked_false_without_evidence() {
    let store = UowStore::new();
    let uow = store.get_or_create("S-ev-2");
    // No evidence attached yet — never blocks.
    assert!(!uow.is_sign_off_blocked());
}

#[test]
fn is_sign_off_blocked_false_with_non_critical_evidence() {
    let store = UowStore::new();
    let evidence = make_evidence_record("S-ev-3", "run-1", false);
    let uow = store.attach_evidence("S-ev-3", evidence);
    assert!(
        !uow.is_sign_off_blocked(),
        "non-critical evidence must not block sign-off"
    );
}

#[test]
fn is_sign_off_blocked_true_with_critical_evidence() {
    let store = UowStore::new();
    let evidence = make_evidence_record("S-ev-4", "run-1", true);
    let uow = store.attach_evidence("S-ev-4", evidence);
    assert!(
        uow.is_sign_off_blocked(),
        "critical evidence must block sign-off"
    );
}

#[test]
fn attach_evidence_history_mentions_critical_when_blocked() {
    let store = UowStore::new();
    let evidence = make_evidence_record("S-ev-5", "run-42", true);
    let uow = store.attach_evidence("S-ev-5", evidence);
    let entry = uow
        .history
        .iter()
        .find(|h| h.kind == "evidence")
        .expect("evidence history entry");
    assert!(
        entry.text.contains("CRITICAL"),
        "history entry must mention CRITICAL when a critical finding is present: {:?}",
        entry.text
    );
}

#[test]
fn attach_evidence_does_not_change_stage() {
    let store = UowStore::new();
    store.begin_investigation("S-ev-6").unwrap();
    store.set_decisions("S-ev-6", vec![approved_decision("S-ev-6", "a")]);
    store.approve_decisions("S-ev-6").unwrap();
    store.start_development("S-ev-6").unwrap();
    assert_eq!(store.get_or_create("S-ev-6").stage, UowStage::Development);

    let evidence = make_evidence_record("S-ev-6", "run-1", false);
    store.attach_evidence("S-ev-6", evidence);

    // Stage must be unchanged by attaching evidence.
    assert_eq!(store.get_or_create("S-ev-6").stage, UowStage::Development);
}

#[test]
fn attach_evidence_persists_across_get_or_create() {
    let store = UowStore::new();
    let evidence = make_evidence_record("S-ev-7", "run-99", false);
    store.attach_evidence("S-ev-7", evidence);

    // A subsequent get must see the same evidence.
    let uow = store.get_or_create("S-ev-7");
    assert!(
        uow.evidence.is_some(),
        "evidence must survive get_or_create round-trip"
    );
    assert_eq!(uow.evidence.unwrap().run_id, "run-99");
}

// ── BUG-9 regression: sign-off persisted into evidence record ───────────────

/// Before BUG-9 fix: `UowStore::sign_off` updated `uow.sign_off` but NOT
/// `uow.evidence.sign_off`, so a QA reviewer reading `uow.evidence` directly saw
/// evidence with `sign_off: None` even after the architect signed off. After the fix
/// the durable evidence record carries the sign-off and has a freshly-recomputed hash.
#[test]
fn bug9_sign_off_is_reflected_in_durable_evidence_record() {
    let store = UowStore::new();

    // Attach evidence (no sign-off yet).
    let evidence = make_evidence_record("S-bug9", "run-1", false);
    store.attach_evidence("S-bug9", evidence);

    // Confirm evidence is present with no sign-off before signing.
    {
        let uow = store.get_or_create("S-bug9");
        let ev = uow.evidence.as_ref().expect("evidence must be attached");
        assert!(
            ev.sign_off.is_none(),
            "evidence must not have sign-off before sign_off() call"
        );
    }

    // Sign off.
    store.sign_off("S-bug9", "zach", "run-1", Some("LGTM"));

    // The durable evidence record must NOW carry the sign-off (BUG-9 fix).
    let uow = store.get_or_create("S-bug9");
    let ev = uow
        .evidence
        .as_ref()
        .expect("evidence must still be present after sign-off");
    assert!(
        ev.sign_off.is_some(),
        "BUG-9: durable evidence record must include sign-off after UowStore::sign_off; \
         got sign_off = None (the pre-fix bug)"
    );
    let so = ev.sign_off.as_ref().unwrap();
    assert_eq!(so.by, "zach", "sign-off actor must match");
    assert_eq!(so.run_id, "run-1", "sign-off run_id must match");

    // The evidence hash must be valid for the signed state (recomputed after set_sign_off).
    assert!(
        ev.verify_hash(),
        "BUG-9: evidence hash must be consistent with the signed-off state (recomputed after set_sign_off)"
    );
}

/// Without evidence attached, sign_off must still succeed (no evidence → no block, no panic).
#[test]
fn bug9_sign_off_without_evidence_still_works() {
    let store = UowStore::new();
    let uow = store.sign_off("S-bug9b", "alice", "run-2", None);
    assert!(
        uow.sign_off.is_some(),
        "sign_off must be set even when no evidence record exists"
    );
    // No evidence → evidence field remains None; no crash.
    assert!(
        uow.evidence.is_none(),
        "evidence must remain None when never attached"
    );
}

// ── BUG-10 regression: GateProvenance invariant ─────────────────────────────
//
// `bug10_gate_provenance_new_enforces_invariant` moved to `camerata_app_core::uow`
// with the `GateProvenance` type it exercises (Phase 2d, #117).

// ── BUG-12 partial mitigation: UowStore::is_sign_off_blocked ───────────────

/// `UowStore::is_sign_off_blocked` must read from the live state (under the mutex)
/// rather than relying on a stale snapshot, and must correctly reflect the current
/// evidence block state.
#[test]
fn bug12_store_is_sign_off_blocked_reads_live_state() {
    let store = UowStore::new();

    // No UoW yet — not blocked.
    assert!(
        !store.is_sign_off_blocked("S-bug12"),
        "absent UoW is never blocked"
    );

    // UoW exists but no evidence — not blocked.
    store.get_or_create("S-bug12");
    assert!(
        !store.is_sign_off_blocked("S-bug12"),
        "UoW without evidence is not blocked"
    );

    // Attach non-critical evidence — still not blocked.
    let non_crit = make_evidence_record("S-bug12", "run-1", false);
    store.attach_evidence("S-bug12", non_crit);
    assert!(
        !store.is_sign_off_blocked("S-bug12"),
        "non-critical evidence must not block"
    );

    // Replace with critical evidence — now blocked.
    let crit = make_evidence_record("S-bug12", "run-2", true);
    store.attach_evidence("S-bug12", crit);
    assert!(
        store.is_sign_off_blocked("S-bug12"),
        "critical evidence must block sign-off via the store method"
    );
}
