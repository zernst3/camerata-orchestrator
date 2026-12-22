//! #1713: two windows on one store. A row decided in the other window after this one read it keeps
//! that decision, whatever this window asked for.

use super::*;
use crate::decisions::take_rows;
use crate::triage::UndoEntry;

/// One window: what it shows, and its write-through.
struct Window {
    screen: RefCell<HashMap<String, Disposition>>,
    bridge: RefCell<DecisionBridge>,
}

impl Window {
    fn open(store: &FakeStore) -> Self {
        let loaded = block_on(load_decisions(store, &DraftQueue::default()));
        Self {
            screen: RefCell::new(loaded.shown),
            bridge: RefCell::new(loaded.bridge),
        }
    }

    /// The reviewer decides `keys` in one action, and the window stores it.
    fn decide(&self, store: &FakeStore, keys: &[&str], d: &Disposition) -> SyncOutcome {
        for key in keys {
            self.screen
                .borrow_mut()
                .insert((*key).to_string(), d.clone());
        }
        self.sync(store)
    }

    fn sync(&self, store: &FakeStore) -> SyncOutcome {
        block_on(sync_decisions(
            &self.bridge,
            store,
            || self.screen.borrow().clone(),
            |rows| take_rows(&mut self.screen.borrow_mut(), rows),
            site,
        ))
    }

    fn shows(&self, key: &str) -> Option<Disposition> {
        self.screen.borrow().get(key).cloned()
    }
}

fn stored(store: &FakeStore, key: &str) -> Decision {
    let all = store.decisions.borrow();
    effective_by_key(&all)[key].clone()
}

#[test]
fn a_group_action_keeps_the_row_the_other_window_decided_and_says_how_many() {
    let store = FakeStore::new(Vec::new());
    let (a, b) = (Window::open(&store), Window::open(&store));
    let by_name = disp(TriageState::FalsePositive, "called by reflection");
    a.decide(&store, &["k1"], &by_name);

    let debt = disp(TriageState::TechDebt, "");
    let out = b.decide(&store, &["k1", "k2", "k3"], &debt);

    assert_eq!(stored(&store, "k1").state, DecisionState::FalsePositive);
    assert_eq!(stored(&store, "k1").reason, "called by reflection");
    assert_eq!(stored(&store, "k2").state, DecisionState::TechDebtLater);
    assert_eq!(out.kept_count(), 1);
    assert!(
        out.refused.is_empty(),
        "said once, not as a refusal: {out:?}"
    );
    // The window read again: it shows the decision that is there, and has nothing left to send.
    assert_eq!(b.shows("k1"), Some(by_name));
    assert_eq!(b.shows("k2"), Some(debt));
    assert_eq!(b.sync(&store), SyncOutcome::default());
}

#[test]
fn a_reviewer_who_has_seen_the_other_decision_can_change_it() {
    let store = FakeStore::new(Vec::new());
    let (a, b) = (Window::open(&store), Window::open(&store));
    a.decide(&store, &["k1"], &disp(TriageState::FalsePositive, "why"));
    b.decide(&store, &["k1"], &disp(TriageState::TechDebt, ""));
    // The second press is made on a screen that shows the false positive.
    let out = b.decide(&store, &["k1"], &disp(TriageState::TechDebt, ""));
    assert_eq!(out.kept_count(), 0);
    assert_eq!(stored(&store, "k1").state, DecisionState::TechDebtLater);
}

#[test]
fn a_merge_made_in_the_other_window_is_not_written_over() {
    let store = FakeStore::new(Vec::new());
    let b = Window::open(&store);
    let merged = DecisionState::MergedInto("k9".into());
    store.elsewhere("m1", "k1", merged.clone(), "same cause");
    let out = b.decide(&store, &["k1"], &disp(TriageState::Confirmed, ""));
    assert_eq!(out.kept_count(), 1);
    assert_eq!(stored(&store, "k1").state, merged);
    assert_eq!(b.shows("k1"), None, "the table shows no merge");
    // Seen now, so a decision on it is a decision.
    b.decide(&store, &["k1"], &disp(TriageState::Confirmed, ""));
    assert_eq!(stored(&store, "k1").state, DecisionState::Confirmed);
}

#[test]
fn a_decision_taken_back_in_the_other_window_leaves_the_row_free() {
    let store = FakeStore::new(vec![record("d1", "k1", DecisionState::Confirmed, "")]);
    let b = Window::open(&store);
    block_on(store.revoke("d1")).unwrap();
    let out = b.decide(&store, &["k1"], &disp(TriageState::Ignored, "fixture"));
    assert_eq!(out.kept_count(), 0);
    assert_eq!(stored(&store, "k1").state, DecisionState::Ignored);
}

/// The other rows the reviewer has not touched follow the store when it is read again.
#[test]
fn reading_again_brings_the_other_windows_other_decisions() {
    let store = FakeStore::new(Vec::new());
    let (a, b) = (Window::open(&store), Window::open(&store));
    let why = disp(TriageState::FalsePositive, "why");
    a.decide(&store, &["k1", "k7"], &why);
    let out = b.decide(&store, &["k1"], &disp(TriageState::TechDebt, ""));
    assert_eq!(b.shows("k7"), Some(why));
    assert_eq!(out.kept_count(), 1, "k7 was not asked for here");
}

/// Undo after such an action must not take the other window's decision away with it.
#[test]
fn an_undo_leaves_the_kept_row_out() {
    use crate::triage::{FindingView, TriageModel};
    let rows: Vec<FindingView> = ["k1", "k2"]
        .iter()
        .map(|k| {
            serde_json::from_value(serde_json::json!({
                "repo": "acme/api", "path": format!("src/{k}.rs"), "line": 1,
                "rule_id": "LOW-1", "severity": "low", "snippet": "", "detail": "d",
                "status": "active", "site_key": k,
            }))
            .expect("a finding")
        })
        .collect();
    let mut model = TriageModel::default();
    let mut entry: UndoEntry = model
        .dispose_with_undo(&rows, TriageState::TechDebt, "", 10)
        .expect("decided");
    let armed = entry.clone();
    assert!(entry.forget(&["k1"].into_iter().collect()));
    assert_eq!(entry.row_keys().collect::<Vec<_>>(), ["k2"]);
    assert_eq!(entry.message(), "Marked 1 finding as Tech debt.");
    assert!(entry.same_action(&armed), "the countdown goes on");
    assert!(!entry.forget(&["k2"].into_iter().collect()), "none left");
}

/// The store was away when this window's group action was made, and the other window decided one
/// of the rows meanwhile: the queued changes go in, that row keeps its decision, and a queued
/// undo does not take it away either.
#[test]
fn a_change_queued_while_the_store_was_away_does_not_write_over_a_newer_decision() {
    let store = FakeStore::new(vec![
        record(
            "d1",
            "k1",
            DecisionState::FalsePositive,
            "called by reflection",
        ),
        record("d2", "k3", DecisionState::Confirmed, ""),
        record("d3", "k4", DecisionState::Confirmed, ""),
    ]);
    let debt = disp(TriageState::TechDebt, "");
    let queue = DraftQueue {
        pending: map(&[
            ("k1", debt.clone()),
            ("k2", debt.clone()),
            ("k3", Disposition::default()),
            ("k4", debt.clone()),
        ]),
        last_known: Some(map(&[
            ("k3", disp(TriageState::Ignored, "x")),
            ("k4", disp(TriageState::Confirmed, "")),
        ])),
        stamps: HashMap::new(),
    };
    let loaded = block_on(load_decisions(&store, &queue));
    assert_eq!(loaded.kept, ["k1", "k3"]);
    assert_eq!(loaded.shown["k1"].state, TriageState::FalsePositive);
    assert_eq!(loaded.shown["k3"].state, TriageState::Confirmed);
    assert_eq!(loaded.shown["k2"], debt);
    assert_eq!(loaded.shown["k4"], debt, "the store holds what was shown");
    let bridge = RefCell::new(loaded.bridge);
    sync(&bridge, &store, &loaded.shown);
    assert!(store.revoked.borrow().is_empty());
    assert_eq!(stored(&store, "k1").id, "d1");
    assert_eq!(stored(&store, "k4").state, DecisionState::TechDebtLater);
}

/// The store cannot be read again after the refusal: nothing is written over, the refusal stands
/// on the screen, and the next sync that reads it settles the row.
#[test]
fn a_store_that_cannot_be_read_again_leaves_the_refusal_standing() {
    let mut store = FakeStore::new(Vec::new());
    let b = Window::open(&store);
    store.elsewhere("d1", "k1", DecisionState::FalsePositive, "why");
    store.unreadable = true;
    let out = b.decide(&store, &["k1"], &disp(TriageState::TechDebt, ""));
    assert_eq!(out.refused.len(), 1, "{out:?}");
    assert_eq!(stored(&store, "k1").id, "d1");
    store.unreadable = false;
    let out = b.sync(&store);
    assert_eq!(out.kept_count(), 1);
    assert!(out.refused.is_empty());
}

/// #1716: a lane of Review decides while the Queue is away; the Queue reads the store when it is
/// back, and sends nothing.
#[test]
fn a_queue_that_comes_back_shows_what_review_decided_and_keeps_its_own_waiting_change() {
    let store = FakeStore::new(vec![record("d1", "k1", DecisionState::Confirmed, "")]);
    let queue = Window::open(&store);
    store.elsewhere("d2", "k2", DecisionState::Ignored, "fixture");
    block_on(store.revoke("d1")).unwrap();
    let waiting = disp(TriageState::TechDebt, "");
    queue
        .screen
        .borrow_mut()
        .insert("k3".to_string(), waiting.clone());
    let records = store.decisions.borrow().len();
    let read = block_on(follow_store(
        &queue.bridge,
        &store,
        || queue.screen.borrow().clone(),
        |rows| take_rows(&mut queue.screen.borrow_mut(), rows),
    ));
    assert!(read);
    assert_eq!(queue.shows("k1"), None);
    assert_eq!(
        queue.shows("k2"),
        Some(disp(TriageState::Ignored, "fixture"))
    );
    assert_eq!(queue.shows("k3"), Some(waiting));
    assert_eq!(store.decisions.borrow().len(), records, "nothing was sent");
    // The waiting change is stored by the next sync, and nothing else is.
    let out = queue.sync(&store);
    assert_eq!(out.posted.len(), 1);
    assert!(out.taken.is_empty(), "{out:?}");
}

#[test]
fn nothing_is_read_while_a_sync_runs() {
    let store = FakeStore::new(Vec::new());
    let queue = Window::open(&store);
    assert!(queue.bridge.borrow_mut().begin());
    let read = block_on(follow_store(&queue.bridge, &store, HashMap::new, |_| {
        panic!("nothing was read")
    }));
    assert!(!read);
}
