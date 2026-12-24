//! A decision about a row that stands for all calls of a kind (#1776): it is kept for the same
//! calls, wherever the first one stands, and it never covers a new one.

use axum::http::StatusCode;
use camerata_api_types::site_key::{AllCalls, OneCall};

use super::tests::{app_with_project, call, entry_of, row, site_req, to_json};
use super::*;
use crate::onboard::Finding;

const REASON: &str = "a helper changes the names";

/// The row about calls in these files, each on its line. It stands at the first one.
fn about(calls: &[(&str, usize)]) -> Finding {
    let (path, line) = calls[0];
    let calls = calls.iter().map(|(path, line)| OneCall {
        what: format!("`GET /things` in `{path}`: `due_on` and `dueOn`"),
        line: *line,
    });
    let between = "acme/api: the names of what the app reads from the answers";
    Finding {
        all_calls: Some(AllCalls::new(between.to_string(), calls.collect())),
        needs_review: true,
        ..row("SEC-1", path, line, &format!("get('/things') // {path}"))
    }
}

/// The row of a later inspection, after the reviewer called the first one a false positive.
async fn after_the_decision(later: &[(&str, usize)]) -> (SiteStanding, Option<Vec<String>>) {
    let (state, app, pid) = app_with_project();
    let add = |row: Finding, at: &str| {
        let entry = entry_of(&pid, vec![row], at);
        let entry = crate::export_rules::test_support::with_bundled_rules(&state, entry);
        state.inspections.append(entry).unwrap()
    };
    let first = add(
        about(&[("src/a.ts", 10), ("src/b.ts", 20)]),
        "2026-11-02T10:00:00Z",
    );
    let uri = format!("/api/projects/{pid}/decisions");
    let key = &first.report.findings[0].site_key;
    let ruled = site_req(key, DecisionState::FalsePositive, REASON);
    let ruled = to_json(&PostDecisionsReq::Decide(Box::new(ruled)));
    let (status, body) = call(&app, "POST", &uri, Some(ruled)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let second = add(about(later), "2026-11-03T10:00:00Z");
    let key = &second.report.findings[0].site_key;
    let (_, body) = call(&app, "GET", &uri, None).await;
    let got: DecisionsResp = serde_json::from_value(body).unwrap();
    let standing = got.standings.into_iter().find(|s| s.key == *key).unwrap();
    let (_, moved) = stale::moved_between(&state, &pid, &second.id, &[first.id]);
    let calls = moved.get(key).and_then(|m| m.calls.clone());
    (standing, calls.map(|c| c.new))
}

#[tokio::test]
async fn the_same_calls_keep_the_decision_when_another_one_comes_first() {
    let (standing, new) = after_the_decision(&[("src/b.ts", 24), ("src/a.ts", 90)]).await;
    let kept = standing.decision.unwrap();
    assert_eq!(kept.state, DecisionState::FalsePositive);
    assert!(standing.stale.is_none());
    assert_eq!(new, None);
}

#[tokio::test]
async fn a_new_call_opens_the_row_again_and_shows_the_earlier_decision() {
    // The new one stands far from the others, or first, or is the same call once more.
    let there = [("src/a.ts", 10), ("src/b.ts", 20)];
    for (at, new) in [
        (2, ("src/z.ts", 400)),
        (0, ("src/0.ts", 1)),
        (1, ("src/a.ts", 11)),
    ] {
        let mut calls = there.to_vec();
        calls.insert(at, new);
        let (standing, said) = after_the_decision(&calls).await;
        assert!(
            standing.decision.is_none(),
            "{new:?}: it covers no new call"
        );
        let earlier = standing.stale.unwrap();
        assert_eq!(earlier.state, DecisionState::FalsePositive);
        assert_eq!(earlier.reason, REASON);
        let (path, line) = new;
        let words = format!("`GET /things` in `{path}`: `due_on` and `dueOn`, line {line}");
        assert_eq!(said, Some(vec![words]), "{new:?}");
    }
}

#[tokio::test]
async fn a_call_that_is_gone_opens_the_row_too() {
    let (standing, new) = after_the_decision(&[("src/b.ts", 20)]).await;
    assert!(standing.decision.is_none() && standing.stale.is_some());
    assert_eq!(new, Some(Vec::new()));
}
