//! The key-value check reading a saved inspection's commit from git history (#1005): the record
//! is the one the folder at that commit gives, any saved inspection can be checked (an earlier
//! one too), a refused send goes through once each listed inspection is checked, and whatever
//! history cannot give refuses in its own sentence. Every value is made up at runtime.

use axum::http::StatusCode;
use camerata_secrets::fixtures::{recovery_phrase, wallet_hex_key};

use super::tests::{
    assert_refused_and_nothing_written, body_of, files_with_a_key, git, origins, state_of, write,
    Saved, REPO,
};
use super::{DELETE_WAY_OUT, FETCH_OR_DELETE};
use crate::key_values::{unchecked_inspections, FoundKeyValues, KeyValueRecord};

/// Commit everything in the checkout, returning the commit.
fn commit(saved: &Saved, what: &str) -> String {
    git(&saved.checkout, &["add", "-A"]);
    git(
        &saved.checkout,
        &["commit", "-q", "--allow-empty", "-m", what],
    );
    git(&saved.checkout, &["rev-parse", "HEAD"])
}

/// Commit the checkout as it is and save one more inspection, of that commit.
fn inspect_now(saved: &mut Saved, what: &str) {
    saved.sha = commit(saved, what);
    saved.save_inspection(Vec::new());
}

/// Move the checkout past the inspected commit.
fn move_on(saved: &Saved) {
    write(&saved.checkout, "src/later.ts", "export const later = 1;\n");
    commit(saved, "Later work");
}

fn entry_ids(saved: &Saved) -> Vec<String> {
    let mut ids: Vec<String> = saved
        .state
        .inspections
        .list(&saved.project_id)
        .into_iter()
        .map(|e| e.id)
        .collect();
    ids.reverse();
    ids
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_record_read_from_history_is_the_record_read_from_the_folder() {
    let (plain, ignored, vendored) = (wallet_hex_key(61), wallet_hex_key(62), wallet_hex_key(63));
    let phrase = recovery_phrase(12, 64);
    let mut files = files_with_a_key(&plain);
    files.push((".gitignore", "local.ts\n".to_string()));
    files.push((
        "vendor/wallet/keys.js",
        format!("const privateKey = \"{vendored}\";\n"),
    ));
    files.push((
        "scripts/deep/er/seed.ts",
        format!("const mnemonic = \"{phrase}\";\n"),
    ));
    let mut saved = Saved::new(&files);
    // A file the ignore rules skip that is committed all the same.
    write(
        &saved.checkout,
        "local.ts",
        format!("const privateKey = \"{ignored}\";\n"),
    );
    git(&saved.checkout, &["add", "-f", "local.ts"]);
    inspect_now(&mut saved, "The inspected code");

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "from the folder: {body}");
    let from_folder = saved.record_on_disk();

    git(
        &saved.checkout,
        &["rm", "-q", "-r", "local.ts", "vendor", "scripts", "src"],
    );
    move_on(&saved);
    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "from history: {body}");
    let from_history = saved.record_on_disk();

    assert_eq!(origins(&from_history), origins(&from_folder));
    let KeyValueRecord::Recorded { set, .. } = from_history else {
        panic!("not recorded");
    };
    for (what, value) in [
        ("a source file", &plain),
        ("an ignored file", &ignored),
        ("vendored code", &vendored),
        ("a folder below", &phrase),
    ] {
        assert!(
            !set.find_in(value).is_empty(),
            "nothing recorded from {what}"
        );
    }
    let mirrors = crate::scan_mirror::mirrors_root();
    let left = crate::scan_mirror::mirror_runs_of(
        &mirrors,
        &[saved.checkout.canonicalize().expect("checkout")],
        mirrors.parent().expect("the state folder"),
    );
    assert!(
        left.is_empty(),
        "a copy of the client's code was left: {left:?}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_earlier_inspection_is_checked_by_its_id() {
    let (old, new) = (wallet_hex_key(65), wallet_hex_key(66));
    let mut saved = Saved::new(&files_with_a_key(&old));
    write(
        &saved.checkout,
        "src/payout/signer.ts",
        format!("const signer = new Wallet(\"{new}\");\n"),
    );
    inspect_now(&mut saved, "A new key");
    let ids = entry_ids(&saved);

    let (status, body) = saved.check_of(&ids[0]).await;

    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    let record_of = |id: &str| {
        saved
            .state
            .inspections
            .get(&saved.project_id, id)
            .expect("the entry")
            .report
            .ledger
            .key_values()
            .clone()
    };
    let KeyValueRecord::Recorded { set, .. } = record_of(&ids[0]) else {
        panic!("the earlier inspection is not recorded");
    };
    assert!(!set.find_in(&old).is_empty());
    assert!(set.find_in(&new).is_empty(), "the latest code was read");
    assert_eq!(state_of(&record_of(&ids[1])), "saved before recording");

    let (status, body) = saved.check_of("insp-nothing").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(body.contains("has no inspection insp-nothing"), "{body}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refused_send_goes_through_once_every_listed_inspection_is_checked() {
    let (old, new) = (wallet_hex_key(67), wallet_hex_key(68));
    let mut saved = Saved::new(&files_with_a_key(&old));
    write(
        &saved.checkout,
        "src/payout/signer.ts",
        format!("const signer = new Wallet(\"{new}\");\n"),
    );
    inspect_now(&mut saved, "A new key");
    // The most recent scan in memory, which names no project, holds the latest inspection too.
    let latest = saved
        .state
        .get_last_scan(&saved.project_id)
        .expect("an inspection");
    *saved.state.recent_scan.lock().expect("recent") = Some(latest);

    let keys = FoundKeyValues::of(&saved.state);
    let refused = keys
        .refuse_send("The comment", "Looks good")
        .expect_err("refused while an inspection has no key list")
        .to_string();
    assert!(
        refused.contains("needs the key-value check first"),
        "{refused}"
    );

    let listed = unchecked_inspections(&saved.state);
    assert_eq!(listed.len(), 2, "{listed:?}");
    for item in &listed {
        let (_, id) = item
            .route
            .split_once("?inspection=")
            .expect("a route that names its inspection");
        let (status, body) = saved.check_of(id).await;
        assert_eq!(status, StatusCode::OK, "{}: {body}", item.name);
    }

    assert_eq!(unchecked_inspections(&saved.state), Vec::new());
    keys.refuse_send("The comment", "Looks good")
        .expect("the send goes through");
    for key in [&old, &new] {
        keys.refuse_send("The comment", key)
            .expect_err("a value found by an inspection is still refused");
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_commit_gone_from_the_history_refuses_and_names_the_delete() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(69)));
    // The history was rewritten: the inspected commit is no longer there.
    std::fs::remove_dir_all(saved.checkout.join(".git")).expect("removed");
    git(&saved.checkout, &["init", "-q", "-b", "main"]);
    write(&saved.checkout, "src/later.ts", "export const later = 1;\n");
    commit(&saved, "A new history");

    let message = assert_refused_and_nothing_written(&saved, "no longer in the git history").await;

    assert!(message.ends_with(FETCH_OR_DELETE), "{message}");
    assert!(message.contains("a shallow clone"), "{message}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_shallow_clone_without_the_commit_refuses_in_the_same_sentence() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(70)));
    move_on(&saved);
    let full = saved.checkout.with_file_name("full");
    std::fs::rename(&saved.checkout, &full).expect("moved");
    let clone = format!("file://{}", full.display());
    git(
        full.parent().expect("a parent"),
        &[
            "clone",
            "-q",
            "--depth",
            "1",
            &clone,
            saved.checkout.to_str().expect("a path"),
        ],
    );

    assert_refused_and_nothing_written(&saved, "no longer in the git history").await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_shallow_clone_names_the_fetch_first_and_the_check_passes_once_deepened() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(72)));
    move_on(&saved);
    let full = saved.checkout.with_file_name("full");
    std::fs::rename(&saved.checkout, &full).expect("moved");
    let clone = format!("file://{}", full.display());
    git(
        full.parent().expect("a parent"),
        &[
            "clone",
            "-q",
            "--depth",
            "1",
            &clone,
            saved.checkout.to_str().expect("a path"),
        ],
    );

    let message = assert_refused_and_nothing_written(&saved, "no longer in the git history").await;
    let fetch = message.find("git fetch --unshallow").expect("the fetch");
    let delete = message.find("delete the inspection").expect("the delete");
    assert!(fetch < delete, "the delete is named first: {message}");
    assert!(
        message.contains("Only when the commit can no longer be fetched"),
        "{message}"
    );

    git(&saved.checkout, &["fetch", "-q", "--unshallow"]);
    let (status, body) = saved.check().await;

    assert_eq!(status, StatusCode::OK, "{body}");
}

/// One byte more than any reader of a run opens in one file (24 MB).
const OVER_ANY_READ: usize = 24 * 1024 * 1024 + 1;

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_file_no_reader_opens_is_copied_as_its_size_without_its_content() {
    let mut saved = Saved::new(&files_with_a_key(&wallet_hex_key(73)));
    write(&saved.checkout, "data/big.sql", "x".repeat(OVER_ANY_READ));
    inspect_now(&mut saved, "A large file");

    let copy =
        crate::key_values::history::copy_commit(&saved.checkout, &saved.sha, REPO).expect("copied");
    let big = std::fs::read(copy.root().join("data/big.sql")).expect("there");

    assert_eq!(big.len(), OVER_ANY_READ);
    assert!(big.iter().all(|b| *b == 0), "its content was copied");
    drop(copy);

    // The record from history is still made: the file is checked by its name, as in the folder.
    move_on(&saved);
    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_attributes_file_too_large_to_read_for_filters_refuses() {
    let mut saved = Saved::new(&files_with_a_key(&wallet_hex_key(74)));
    write(&saved.checkout, ".gitattributes", "#".repeat(OVER_ANY_READ));
    inspect_now(&mut saved, "A large attributes file");

    let refused = crate::key_values::history::copy_commit(&saved.checkout, &saved.sha, REPO)
        .expect_err("refused");

    assert!(
        matches!(refused, crate::key_values::history::Unread::NotHeld(_)),
        "{refused:?}"
    );
}

/// The history read's work at 13 repositories: one file written for each file of the inspected
/// commit, none for a file only an earlier or a later commit holds.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn thirteen_repositories_write_one_file_for_each_file_of_the_inspected_commit() {
    const REPOS: usize = 13;
    const FILES: usize = 40;
    // Its stores and the folder the copies are made in.
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(75)));
    let mut written = 0;
    for n in 0..REPOS {
        let repo = saved.checkout.with_file_name(format!("service-{n:02}"));
        std::fs::create_dir_all(&repo).expect("a folder");
        git(&repo, &["init", "-q", "-b", "main"]);
        let commit_all = |what: &str| {
            git(&repo, &["add", "-A"]);
            git(&repo, &["commit", "-q", "-m", what]);
            git(&repo, &["rev-parse", "HEAD"])
        };
        write(&repo, "src/only_before.ts", "export const before = 1;\n");
        commit_all("Earlier work");
        std::fs::remove_file(repo.join("src/only_before.ts")).expect("removed");
        for i in 0..FILES {
            write(
                &repo,
                &format!("src/area{}/file{i}.ts", i % 5),
                "export {};\n",
            );
        }
        let inspected = commit_all("The inspected code");
        write(&repo, "src/only_after.ts", "export const after = 1;\n");
        commit_all("Later work");

        let copy =
            crate::key_values::history::copy_commit(&repo, &inspected, "acme/api").expect("copied");
        written += files_under(copy.root());
    }

    assert_eq!(written, REPOS * FILES);
}

fn files_under(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .expect("a folder")
        .map(|entry| entry.expect("an entry").path())
        .map(|path| if path.is_dir() { files_under(&path) } else { 1 })
        .sum()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_earlier_inspection_no_check_can_record_names_the_delete() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(71)));
    super::guard_tests::resave(&saved, |report| {
        report.provenance.audited_refs[0].dirty = true;
    });
    let id = entry_ids(&saved).pop().expect("an entry");

    let (status, body) = saved.check_of(&id).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let answer: serde_json::Value = serde_json::from_str(&body).expect("json");
    let message = answer["message"].as_str().expect("a message");
    assert!(message.contains("with uncommitted changes"), "{message}");
    assert!(message.ends_with(DELETE_WAY_OUT), "{message}");
}

/// A repository whose inspected commit holds what history cannot give back, checked after the
/// folder moved on: it refuses, and reading the folder at the commit is the way out.
async fn refuses_from_history_and_passes_from_the_folder(mut saved: Saved, problem: &str) {
    inspect_now(&mut saved, "The inspected code");
    move_on(&saved);

    let message = assert_refused_and_nothing_written(&saved, problem).await;

    assert!(message.contains("bring its folder to commit"), "{message}");
    git(&saved.checkout, &["checkout", "-q", &saved.sha]);
    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "from the folder: {body}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_submodule_is_not_read_from_history() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(72)));
    let link = format!("160000,{},libs/dep", saved.sha);
    git(
        &saved.checkout,
        &["update-index", "--add", "--cacheinfo", &link],
    );
    std::fs::create_dir_all(saved.checkout.join("libs/dep")).expect("the submodule's folder");
    refuses_from_history_and_passes_from_the_folder(saved, "a git submodule").await;
}

const LFS_POINTER: &str = "version https://git-lfs.github.com/spec/v1\n\
     oid sha256:0000000000000000000000000000000000000000000000000000000000000000\nsize 12\n";

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_text_file_stored_with_git_lfs_is_not_read_from_history() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(73)));
    write(&saved.checkout, "src/table.json", LFS_POINTER);
    refuses_from_history_and_passes_from_the_folder(saved, "stored with Git LFS").await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_file_a_git_filter_rewrites_is_not_read_from_history() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(74)));
    write(
        &saved.checkout,
        ".gitattributes",
        "src/secrets.ts filter=git-crypt diff=git-crypt\n",
    );
    refuses_from_history_and_passes_from_the_folder(saved, "a git filter").await;
}

/// An image stored with Git LFS is a file the check never reads, so its pointer costs nothing.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_image_stored_with_git_lfs_does_not_refuse_the_history_read() {
    let mut saved = Saved::new(&files_with_a_key(&wallet_hex_key(75)));
    write(&saved.checkout, "art/logo.png", LFS_POINTER);
    write(
        &saved.checkout,
        ".gitattributes",
        "*.png filter=lfs diff=lfs merge=lfs -text\n",
    );
    inspect_now(&mut saved, "The inspected code");
    move_on(&saved);

    let (status, body) = saved.check().await;

    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_list_of_inspections_to_check_answers_with_their_routes() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(76)));
    let id = entry_ids(&saved).pop().expect("an entry");

    let resp =
        super::super::check_route::list_unchecked(axum::extract::State(saved.state.clone())).await;
    let (status, body) = body_of(resp).await;

    assert_eq!(status, StatusCode::OK);
    let answer: serde_json::Value = serde_json::from_str(&body).expect("json");
    assert_eq!(
        answer["inspections"],
        serde_json::json!([{
            "name": "the inspection of Acme started 2026-11-02T10:05:00Z",
            "route": super::super::check_route::route_for_inspection(&saved.project_id, &id),
        }]),
        "{REPO}: {body}"
    );
}
