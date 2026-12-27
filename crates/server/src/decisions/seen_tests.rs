//! The store's own rule (#1713): a write over a decision its sender has not seen is refused, by the
//! record that is there when it is written and not when it was asked for.

use super::tests::{ctx, node_req, site_req};
use super::*;

fn seen(key: &str, decision: &str) -> SeenMember {
    SeenMember {
        decision: decision.to_string(),
        ..SeenMember::undecided(key, false)
    }
}

fn keys() -> Vec<String> {
    ["a", "b", "c"].map(str::to_string).to_vec()
}

fn over(members: Vec<SeenMember>, reason: &str) -> NewDecisionReq {
    NewDecisionReq {
        seen_members: Some(members),
        ..node_req("sub:X", DecisionState::Confirmed, reason)
    }
}

fn changed(refused: Result<impl std::fmt::Debug, DecisionStoreError>) -> Vec<RowNow> {
    match refused {
        Err(DecisionStoreError::DecisionChanged(rows)) => rows,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_group_decision_over_one_unseen_row_writes_nothing_and_names_it() {
    let store = DecisionStore::new();
    let ruled = store
        .record_site(
            "p",
            &site_req("b", DecisionState::Ignored, "accepted"),
            ctx("r"),
        )
        .unwrap();
    let record =
        |members| store.record_node("p", "sub:X", &keys(), &over(members, "all"), ctx("r"));
    let blind = keys().iter().map(|k| seen(k, "")).collect();
    let rows = changed(record(blind));
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].key.as_str(), &rows[0].decision), ("b", &ruled.id));
    assert_eq!(rows[0].state, Some(DecisionState::Ignored));
    assert_eq!(store.list("p").len(), 1, "nothing was written");

    // A decision that is gone is as unseen as one that is new.
    let gone = vec![seen("a", "dec-000099"), seen("b", &ruled.id)];
    assert_eq!(changed(record(gone))[0].key, "a");

    record(vec![seen("b", &ruled.id)]).expect("every row as it was seen");
}

/// A row that the group decision leaves out keeps what it has, whatever the screen showed.
#[test]
fn a_row_that_is_left_out_is_not_asked() {
    let store = DecisionStore::new();
    store
        .record_site(
            "p",
            &site_req("b", DecisionState::Ignored, "accepted"),
            ctx("r"),
        )
        .unwrap();
    let mut req = over(Vec::new(), "all");
    req.except = vec!["b".to_string()];
    let (node, written) = store
        .record_node("p", "sub:X", &keys(), &req, ctx("r"))
        .unwrap();
    assert_eq!(
        (node.applies_to, written),
        (vec!["a".into(), "c".into()], 2)
    );
    let live = store.active("p");
    let held = latest_on_row(&live, "b").unwrap();
    assert_eq!(held.state, DecisionState::Ignored);
}

/// The same group decision a second time is the record that is there, until it is taken back.
#[test]
fn a_group_decision_is_known_again_by_its_moment() {
    let store = DecisionStore::new();
    let mut req = over(Vec::new(), "all");
    req.decided_at = "2026-12-22T09:00:00Z".to_string();
    let record = |req: &NewDecisionReq| store.record_node("p", "sub:X", &keys(), req, ctx("r"));
    let first = record(&req).unwrap();
    assert_eq!(record(&req).unwrap(), first);
    assert_eq!(store.list("p").len(), 4);
    req.decided_at = "2026-12-22T09:05:00Z".to_string();
    assert_eq!(
        changed(record(&req)).len(),
        3,
        "another press is another decision"
    );
}

#[test]
fn back_to_unresolved_takes_the_whole_row_and_stops_at_a_restore() {
    let store = DecisionStore::new();
    let decide = |state, seen: &str| {
        let req = NewDecisionReq {
            seen_decision: Some(seen.to_string()),
            ..site_req("a", state, "why")
        };
        store.record_site("p", &req, ctx("r")).unwrap().id
    };
    let put_back = decide(DecisionState::EngineRestored, "");
    let first = decide(DecisionState::Confirmed, "");
    let second = decide(DecisionState::Ignored, &first);
    let old = changed(store.revoke_row("p", &first, "now"));
    assert_eq!(
        old[0].decision, second,
        "not from a screen that is out of date"
    );
    let mut gone = store.revoke_row("p", &second, "now").unwrap();
    gone.sort();
    assert_eq!(gone, [first, second.clone()]);
    let live = store.active("p");
    assert_eq!(latest_on_row(&live, "a").unwrap().id, put_back);
    assert_eq!(changed(store.revoke_row("p", &second, "now"))[0].key, "a");
}

#[test]
fn an_undo_names_the_rows_that_were_decided_since() {
    let store = DecisionStore::new();
    let (node, _) = store
        .record_node("p", "sub:X", &keys(), &over(Vec::new(), "all"), ctx("r"))
        .unwrap();
    let records = store.active("p");
    let on_b = latest_on_row(&records, "b").unwrap().id.clone();
    let req = NewDecisionReq {
        seen_decision: Some(on_b),
        ..site_req("b", DecisionState::Ignored, "accepted")
    };
    store.record_site("p", &req, ctx("r")).unwrap();
    let gone = store.revoke("p", &node.id, "now").unwrap();
    let since = store.decided_since("p", &gone);
    assert_eq!(since.len(), 1);
    assert_eq!(since[0].state, Some(DecisionState::Ignored));
    assert!(matches!(
        store.revoke("p", &node.id, "now"),
        Err(DecisionStoreError::AlreadyTakenBack(_))
    ));
}
