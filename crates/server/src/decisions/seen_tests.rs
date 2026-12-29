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

/// A request that arrives after its decision was taken back does not put it back: a group's, a
/// row's, a merge. The same decided again later has a moment of its own and stands.
#[test]
fn a_decision_that_was_taken_back_is_not_put_back_by_its_own_request() {
    let group = over(Vec::new(), "all");
    let merge = site_req("a", DecisionState::MergedInto("b".into()), "same cause");
    let row = site_req("a", DecisionState::Confirmed, "");
    for mut req in [group, merge, row] {
        let store = DecisionStore::new();
        let record = |req: &NewDecisionReq| match req.scope {
            Scope::Node(_) => store
                .record_node("p", "sub:X", &keys(), req, ctx("r"))
                .map(|(node, _)| node.id),
            Scope::Site => store.record_site("p", req, ctx("r")).map(|d| d.id),
        };
        req.decided_at = "2026-12-22T09:00:00Z".to_string();
        let first = record(&req).unwrap();
        store.revoke("p", &first, "now").unwrap();
        let there = store.list("p");
        assert!(store.was_taken_back("p", &req));
        let late = record(&req).unwrap_err();
        assert_eq!(late.code(), ALREADY_TAKEN_BACK_CODE);
        assert_eq!(store.list("p"), there, "nothing was written");

        req.decided_at = "2026-12-22T09:00:01Z".to_string();
        assert!(!store.was_taken_back("p", &req));
        let again = record(&req).unwrap();
        assert!(store.active("p").iter().any(|d| d.id == again));
    }
}

/// A decision on a row sent a second time, when its sender's screen still shows what was there
/// before the first, is answered with the record that is there.
#[test]
fn a_row_decision_sent_again_is_the_record_that_is_there() {
    let store = DecisionStore::new();
    let mut req = site_req("a", DecisionState::Ignored, "accepted");
    req.decided_at = "2026-12-22T09:00:00Z".to_string();
    let first = store.record_site("p", &req, ctx("r")).unwrap();
    // On a moved row nothing waits any more, and the request still names what waited then.
    req.replaces = Some("dec-000000".to_string());
    let moves = Moves::default();
    let again = store.record_site_moved("p", &req, Some(&moves), ctx("r"));
    assert_eq!(again.unwrap(), first);
    assert_eq!(store.list("p").len(), 1);
}

fn moved(from: &str, to: Option<&str>, linked: &[&str]) -> Moves {
    Moves {
        from: [("new".to_string(), vec![from.to_string()])].into(),
        to: to.map(str::to_string),
        linked: Some(linked.iter().map(|run| (*run).to_string()).collect()),
        ..Moves::default()
    }
}

/// The rows were linked, and before the write a decision landed on the row's earlier self. It is
/// asked in the write, so neither a row nor a group is decided over it unseen.
#[test]
fn an_earlier_decision_that_lands_before_the_write_is_seen_by_it() {
    let store = DecisionStore::new();
    let moves = moved("old", None, &["r", "r-old"]);
    let late = store
        .record_site(
            "p",
            &site_req("old", DecisionState::Confirmed, ""),
            ctx("r-old"),
        )
        .unwrap();
    let mut row = site_req("new", DecisionState::Ignored, "accepted");
    let refused = store.record_site_moved("p", &row, Some(&moves), ctx("r"));
    assert_eq!(refused.unwrap_err().code(), REPLACES_CHANGED_CODE);
    let group = over(vec![seen("new", "")], "all");
    let decide = |req: &NewDecisionReq| {
        let members = ["new".to_string()];
        store.record_node_replacing("p", "sub:X", &members, &[], &moves, req, ctx("r"))
    };
    assert_eq!(decide(&group).unwrap_err().code(), REPLACES_CHANGED_CODE);
    assert_eq!(store.list("p").len(), 1);

    // Seen, it is replaced and named.
    row.replaces = Some(late.id.clone());
    let done = store.record_site_moved("p", &row, Some(&moves), ctx("r"));
    assert_eq!(done.unwrap().replaces, Some(late.id));
}

/// The other order: the row this one became is decided first. The late decision would lie where no
/// screen shows it.
#[test]
fn a_late_decision_sees_the_row_it_moved_to_in_the_write() {
    let store = DecisionStore::new();
    let to = moved("older", Some("now here"), &["r"]);
    let late = site_req("old", DecisionState::Confirmed, "");
    let there = store
        .record_site(
            "p",
            &site_req("now here", DecisionState::Ignored, "x"),
            ctx("r"),
        )
        .unwrap();
    let rows = changed(store.record_site_moved("p", &late, Some(&to), ctx("r")));
    assert_eq!(
        (rows[0].key.as_str(), &rows[0].decision),
        ("now here", &there.id)
    );
}

/// A decision landed on an inspection whose rows were not linked: the write does not guess.
#[test]
fn a_write_whose_links_are_out_of_date_is_not_made() {
    let store = DecisionStore::new();
    let old = site_req("old", DecisionState::Confirmed, "");
    store.record_site("p", &old, ctx("r-old")).unwrap();
    let moves = Moves {
        linked: Some(["r".to_string()].into()),
        ..Moves::default()
    };
    let row = site_req("new", DecisionState::Ignored, "accepted");
    let refused = store.record_site_moved("p", &row, Some(&moves), ctx("r"));
    assert_eq!(refused.unwrap_err().code(), "decided_meanwhile");
    let members = ["new".to_string()];
    let group = over(vec![seen("new", "")], "all");
    let refused =
        store.record_node_replacing("p", "sub:X", &members, &[], &moves, &group, ctx("r"));
    assert_eq!(refused.unwrap_err().code(), "decided_meanwhile");
    assert_eq!(store.list("p").len(), 1);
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
