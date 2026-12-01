//! A run folder an older build wrote (#583 review round 2). Before this build the stage sent a
//! canceled or expired batch row again in the same process, as a batch of its own stored under its
//! own hash. Such a folder holds the canceled row AND the later reply. The journal now resends a
//! canceled or expired row on a resume, so it must find that reply first: a resume never pays for
//! the row twice, and a store-only rerun (or a recheck) is answered from the folder.

use super::*;

fn s(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|i| i.to_string()).collect()
}

/// Attempt one, as an older build ran it: the three items go out, `i2`'s row comes back canceled
/// (nothing billed), and the stage sends `i2` again at once as a batch of its own, which is
/// answered. The store is reopened (a new attempt) and returned with the fake.
async fn after_an_older_builds_resend() -> (Arc<RunStore>, Arc<Ledger>, tempfile::TempDir) {
    let repo = git_repo();
    let store = new_run(&repo);
    let fake = Arc::new(Ledger::failing(&[]));
    *fake.canceled_once.lock().unwrap() = s(&["i2"]);
    let api = journal::JournalBatchApi::new(fake.clone(), store.clone());
    let id = api.submit(three()).await.unwrap();
    let rows = api.fetch(&id, CacheTtl::FiveMinutes).await.unwrap();
    assert_eq!(
        rows.iter()
            .find(|r| r.custom_id == "i2")
            .and_then(|r| r.error.clone())
            .as_deref(),
        Some("canceled")
    );
    // The older build's in-process resend of the canceled row.
    let resend = api.submit(vec![named("i2")]).await.unwrap();
    let rows = api.fetch(&resend, CacheTtl::FiveMinutes).await.unwrap();
    assert!(rows[0].response.is_some(), "the resend was answered");
    drop(api);
    assert_eq!(fake.sent(), vec![s(&["i1", "i2", "i3"]), s(&["i2"])]);
    assert!((journal::stored_spend(store.dir()) - 1.5).abs() < 1e-9);
    (reopen(store), fake, repo)
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_of_an_older_run_with_a_canceled_row_and_its_later_reply_never_pays_twice() {
    seeded(async {
        let (_s, _g) = state_dir();
        let (store, fake, _repo) = after_an_older_builds_resend().await;
        let api = journal::JournalBatchApi::new(fake.clone(), store.clone());
        let id = api.submit(three()).await.unwrap();
        assert_eq!(
            fake.sent(),
            vec![s(&["i1", "i2", "i3"]), s(&["i2"])],
            "the resume sent the canceled row again though the run folder holds its later reply"
        );
        assert_eq!(api.poll(&id).await.unwrap().processing_status, "ended");
        let rows = api.fetch(&id, CacheTtl::FiveMinutes).await.unwrap();
        assert_eq!(ids_of(&rows), ["i1", "i2", "i3"]);
        assert!(
            rows.iter().all(|r| r.response.is_some()),
            "every row is answered from the run folder: {rows:?}"
        );
        assert!(
            rows.iter()
                .all(|r| r.response.as_ref().unwrap().cost_usd == Some(0.0)),
            "a stored reply is replayed, never billed again"
        );
        assert!((journal::stored_spend(store.dir()) - 1.5).abs() < 1e-9);
        drop(api);

        // A later resume reads the same: nothing is sent again.
        let store = reopen(store);
        let api = journal::JournalBatchApi::new(fake.clone(), store.clone());
        let id = api.submit(three()).await.unwrap();
        let rows = api.fetch(&id, CacheTtl::FiveMinutes).await.unwrap();
        assert!(rows.iter().all(|r| r.response.is_some()));
        assert_eq!(fake.sent().len(), 2, "nothing is sent on a later resume");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_store_only_rerun_of_an_older_run_finds_the_reply_to_a_canceled_row() {
    seeded(async {
        let (_s, _g) = state_dir();
        let (store, _fake, _repo) = after_an_older_builds_resend().await;
        let misses = store_only::StoreOnlyMisses::new();
        let offline = Arc::new(store_only::StoreOnlyLlm::new(misses.clone(), true));
        let api = journal::JournalBatchApi::new(offline, store.clone());
        let submitted = api.submit(three()).await;
        assert!(
            submitted.is_ok(),
            "a store-only rerun missed a reply the run folder holds: {:?}",
            submitted.err().map(|e| format!("{e:#}"))
        );
        let id = submitted.unwrap();
        let rows = api.fetch(&id, CacheTtl::FiveMinutes).await.unwrap();
        assert_eq!(ids_of(&rows), ["i1", "i2", "i3"]);
        assert!(rows.iter().all(|r| r.response.is_some()), "{rows:?}");
        assert_eq!(
            misses.list(),
            Vec::<String>::new(),
            "a store-only rerun missed a reply the run folder holds"
        );
    })
    .await;
}

/// The guard adopts a stored reply only for the very same request: a batch of `i2` with other
/// content (another prompt under the same custom id) answers nothing, and the canceled row is
/// sent again once.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_stored_reply_to_a_different_request_under_the_same_id_is_never_adopted() {
    seeded(async {
        let (_s, _g) = state_dir();
        let repo = git_repo();
        let store = new_run(&repo);
        let fake = Arc::new(Ledger::failing(&[]));
        *fake.canceled_once.lock().unwrap() = s(&["i2"]);
        let api = journal::JournalBatchApi::new(fake.clone(), store.clone());
        let id = api.submit(three()).await.unwrap();
        api.fetch(&id, CacheTtl::FiveMinutes).await.unwrap();
        let mut other = named("i2");
        other.params.messages[0].content = serde_json::json!("ask something else");
        let resend = api.submit(vec![other]).await.unwrap();
        api.fetch(&resend, CacheTtl::FiveMinutes).await.unwrap();
        drop(api);

        let store = reopen(store);
        let api = journal::JournalBatchApi::new(fake.clone(), store.clone());
        let id = api.submit(three()).await.unwrap();
        assert_eq!(
            fake.sent(),
            vec![s(&["i1", "i2", "i3"]), s(&["i2"]), s(&["i2"])],
            "the canceled row is sent once more: the stored reply was to another request"
        );
        let rows = api.fetch(&id, CacheTtl::FiveMinutes).await.unwrap();
        assert!(rows.iter().all(|r| r.response.is_some()));
    })
    .await;
}
