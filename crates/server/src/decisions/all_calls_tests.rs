//! A decision about a row that stands for all calls of a kind (#1776): it is kept for the same
//! calls, wherever the first one stands, and it never covers a new one.

use axum::http::StatusCode;
use camerata_api_types::site_key::{AllCalls, OneCall};

use super::tests::{app_with_project, call, entry_of, row, site_req, to_json};
use super::*;
use crate::inspections::InspectionEntry;
use crate::onboard::Finding;
use crate::AppState;

const RULE: &str = "SEC-1";
const A: (&str, usize) = ("src/a.ts", 10);
const B: (&str, usize) = ("src/b.ts", 20);
const C: (&str, usize) = ("src/c.ts", 30);
const D: (&str, usize) = ("src/d.ts", 40);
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
        ..row(RULE, path, line, &format!("get('/things') // {path}"))
    }
}

type Calls<'a> = &'a [(&'a str, usize)];

/// A project whose inspections and decisions are made one after the other.
struct Project {
    state: AppState,
    app: axum::Router,
    id: String,
    days: usize,
}

impl Project {
    fn new() -> Self {
        let (state, app, id) = app_with_project();
        let days = 1;
        Project {
            state,
            app,
            id,
            days,
        }
    }

    fn uri(&self) -> String {
        format!("/api/projects/{}/decisions", self.id)
    }

    /// An inspection with the row about `calls` and a row of another rule.
    fn inspect(&mut self, calls: Calls<'_>) -> InspectionEntry {
        self.days += 1;
        let other = row("SEC-2", "src/other.ts", 3, "run(input)");
        let at = format!("2026-11-{:02}T10:00:00Z", self.days);
        let entry = entry_of(&self.id, vec![about(calls), other], &at);
        let entry = crate::export_rules::test_support::with_bundled_rules(&self.state, entry);
        self.state.inspections.append(entry).unwrap()
    }

    async fn rule(&self, run: &InspectionEntry, rule: &str, reason: &str) {
        let ruled = site_req(key_of(run, rule), DecisionState::FalsePositive, reason);
        let ruled = to_json(&PostDecisionsReq::Decide(Box::new(ruled)));
        let (status, body) = call(&self.app, "POST", &self.uri(), Some(ruled)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    /// What the decisions say about the row of `run`, and the new calls that the screen names.
    async fn standing(&self, run: &InspectionEntry) -> (SiteStanding, Option<Vec<String>>) {
        let key = key_of(run, RULE);
        let (_, body) = call(&self.app, "GET", &self.uri(), None).await;
        let got: DecisionsResp = serde_json::from_value(body).unwrap();
        let standing = got.standings.into_iter().find(|s| s.key == key).unwrap();
        let shown = crate::kept_review::review(&self.state, &self.id, &run.id).unwrap();
        let page = shown.compose(|c| c.sites_page(&format!("rule:{RULE}"), None, 9).unwrap());
        let moved = page.rows[0].moved_from.clone();
        (standing, moved.and_then(|m| m.calls).map(|c| c.new))
    }
}

fn key_of<'e>(run: &'e InspectionEntry, rule: &str) -> &'e str {
    let mut rows = run.report.findings.iter();
    &rows.find(|f| f.rule_id == rule).unwrap().site_key
}

/// The words for a new call.
fn words(path: &str, line: usize) -> String {
    format!("`GET /things` in `{path}`: `due_on` and `dueOn`, line {line}")
}

/// The row of a later inspection, after the reviewer called the first one a false positive.
async fn after_the_decision(later: Calls<'_>) -> (SiteStanding, Option<Vec<String>>) {
    let mut project = Project::new();
    let first = project.inspect(&[A, B]);
    project.rule(&first, RULE, REASON).await;
    let second = project.inspect(later);
    project.standing(&second).await
}

/// The calls that nobody ruled on since the newest decision are the new ones.
#[tokio::test]
async fn the_newest_decision_is_shown_with_the_calls_that_it_did_not_cover() {
    let mut project = Project::new();
    let first = project.inspect(&[A, B]);
    project.rule(&first, RULE, "the first ruling").await;
    let second = project.inspect(&[A, B, C]);
    project.rule(&second, RULE, "the second ruling").await;
    let third = project.inspect(&[A, B, C, D]);
    let (standing, new) = project.standing(&third).await;
    assert_eq!(standing.stale.unwrap().reason, "the second ruling");
    assert_eq!(new, Some(vec![words(D.0, D.1)]));
}

/// An earlier inspection had the row and nobody ruled on it there, so its calls count for nothing.
#[tokio::test]
async fn the_calls_are_compared_with_the_ones_that_were_ruled() {
    for is_first_ruled in [true, false] {
        let mut project = Project::new();
        let first = project.inspect(&[A, B]);
        if is_first_ruled {
            project.rule(&first, "SEC-2", "another row").await;
        }
        let second = project.inspect(&[A]);
        project.rule(&second, RULE, REASON).await;
        let between = project.inspect(&[A, B, D]);
        project.rule(&between, "SEC-2", "another row").await;
        let last = project.inspect(&[A, B, C]);
        let (standing, new) = project.standing(&last).await;
        assert_eq!(standing.stale.unwrap().reason, REASON);
        let expected = [B, C].map(|(path, line)| words(path, line));
        assert_eq!(new, Some(expected.to_vec()), "{is_first_ruled}");
    }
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
    let there = [A, B];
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
        assert_eq!(said, Some(vec![words(path, line)]), "{new:?}");
    }
}

#[tokio::test]
async fn a_call_that_is_gone_opens_the_row_too() {
    let (standing, new) = after_the_decision(&[("src/b.ts", 20)]).await;
    assert!(standing.decision.is_none() && standing.stale.is_some());
    assert_eq!(new, Some(Vec::new()));
}
