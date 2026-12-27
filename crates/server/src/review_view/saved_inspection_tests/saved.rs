//! A made-up saved inspection at the size an operator triages: 8,500 findings in 13 repositories,
//! in the stores a running app has (#1172, #1103, #683). Every speed measurement and every test of
//! the kept review reads it through the app's own routes, so what is timed is what a screen waits
//! for.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use crate::export_rules::test_support::bundled_rules;
use crate::inspections::{InspectionEntry, InspectionKind};
use crate::onboard::{Finding, ScanReport};
use crate::review_tree::NodeLevel;
use crate::review_view::test_support::row;

/// How many findings the inspection holds.
pub(crate) const FINDINGS: usize = 8_500;
/// How many repositories it covers.
pub(crate) const REPOS: usize = 13;
/// How many findings the biggest rule has: the rule a reviewer confirms in one press.
pub(crate) const BIG_RULE_ROWS: usize = 300;
/// How many findings every other rule has.
const OTHER_RULE_ROWS: usize = 41;

/// A project with a saved inspection, and the app that serves it.
pub(crate) struct Saved {
    pub state: crate::AppState,
    pub app: axum::Router,
    pub project_id: String,
    /// The rule with [`BIG_RULE_ROWS`] findings.
    pub big_rule: String,
    /// Where the stores are written; removed when the test ends.
    dir: tempfile::TempDir,
}

/// The ids of the bundled library's rules: the inspections ran with them.
fn rule_ids() -> Vec<String> {
    let rules = bundled_rules().iter();
    rules.map(|r| r.id_str().to_string()).collect()
}

/// The name of repository `i`.
fn repo(i: usize) -> String {
    format!("acme/service-{i:02}")
}

/// The report: `rules` are the library's rule ids, the first with [`BIG_RULE_ROWS`] findings and
/// each other one with [`OTHER_RULE_ROWS`]. Text is of a realistic length. `shift` moves every
/// tenth finding of a file down, the way a rerun after a change finds them (0 moves nothing).
fn report(rules: &[String], findings: usize, shift: usize) -> ScanReport {
    let repos: Vec<String> = (0..REPOS).map(repo).collect();
    let mut report = ScanReport::gated(&repos);
    report.gated = false;
    report.code_lines = 400_000;
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:05:00Z".to_string();
    report.findings = (0..findings)
        .map(|i| {
            let r = if i < BIG_RULE_ROWS {
                0
            } else {
                1 + (i - BIG_RULE_ROWS) / OTHER_RULE_ROWS
            };
            let rule = &rules[r % rules.len()];
            let severity = ["high", "medium", "medium", "low"][r % 4];
            let mut f = row(
                rule,
                &format!("src/area{}/file{}.rs", i % 23, i % 1_900),
                1 + (i * 7) % 900,
                severity,
            );
            f.repo = repo(i % REPOS);
            f.detail = format!(
                "Request value {i} reaches the call without a check \u{2014} The handler reads the \
                 value from the request and passes it on as it is. Nothing between the two places \
                 narrows it, so a caller outside the team decides what the call does. The same \
                 value is written to the log two lines later, where support staff can read it."
            );
            f.snippet = format!(
                "let value_{i} = request.query(\"value\");\nservice.run_{}(value_{i}).await?;",
                i % 31
            );
            if shift > 0 && i % 10 == 0 {
                f.line += shift;
                f.snippet = f.snippet.replace("request.query", "request.query_value");
            }
            f.group_path = vec![
                format!("cat:cat{:02}", r % 12),
                format!("rule:{rule}"),
                format!("sub:{rule}/{}", i % 3),
            ];
            f
        })
        .collect();
    // Two rows the engine threw out, which a reviewer can put back.
    for i in 0..2 {
        let mut f = row(&rules[1], &format!("src/thrown{i}.rs"), 9, "medium");
        f.repo = repo(i);
        crate::engine_discard::mark(&mut f, "the caller checks the value first");
        report.discarded.push(f);
    }
    report.normalize_loaded();
    if let Some(tree) = report.tree.as_mut() {
        for n in &mut tree.nodes {
            if n.level != NodeLevel::Category {
                n.summary = Some(
                    "Every site in this group passes a request value on without a check; the fix \
                     is the same at each."
                        .to_string(),
                );
            }
        }
    }
    report
}

impl Saved {
    /// The project with one saved inspection of [`FINDINGS`] findings.
    pub(crate) fn new() -> Self {
        Self::of(FINDINGS)
    }

    /// The project with one saved inspection of `findings` findings, for a test that is not
    /// about the size.
    pub(crate) fn of(findings: usize) -> Self {
        let dir = tempfile::tempdir().expect("a folder for the stores");
        let state = crate::AppState::from_data_dir(dir.path());
        Self::on(state, dir, findings)
    }

    /// [`Self::of`] with stores that keep nothing on disk.
    pub(crate) fn in_memory(findings: usize) -> Self {
        let dir = tempfile::tempdir().expect("a folder nothing is written to");
        let stories = std::sync::Arc::new(crate::InMemoryStoryStore::new());
        Self::on(crate::AppState::new(stories), dir, findings)
    }

    fn on(state: crate::AppState, dir: tempfile::TempDir, findings: usize) -> Self {
        let rules = rule_ids();
        let project = state
            .projects
            .create("Acme", (0..REPOS).map(repo).collect())
            .expect("a project");
        let saved = Self {
            app: crate::router(state.clone()),
            state,
            project_id: project.id,
            big_rule: rules[0].clone(),
            dir,
        };
        saved.save(report(&rules, findings, 0));
        saved
    }

    /// Save a later inspection of the same code, one finding in ten moved down.
    pub(crate) fn inspect_again(&self) {
        self.save(report(&rule_ids(), self.rows().len(), 3));
    }

    /// The app opened again on the same folder: it holds nothing from before, so what it answers
    /// is what the stores say.
    pub(crate) fn opened_again(&self) -> axum::Router {
        crate::router(crate::AppState::from_data_dir(self.dir.path()))
    }

    fn save(&self, report: ScanReport) {
        let entry = InspectionEntry::from_report(&self.project_id, report, InspectionKind::Full);
        self.state.inspections.append(entry).expect("saved");
        self.state
            .inspections
            .attach_rule_snapshot(&self.project_id, bundled_rules())
            .expect("kept with its rules");
    }

    /// The rows of the latest inspection.
    pub(crate) fn rows(&self) -> Vec<Finding> {
        self.state
            .inspections
            .latest(&self.project_id)
            .expect("an inspection")
            .report
            .findings
    }

    /// The site keys of the rows the engine threw out.
    pub(crate) fn thrown_out(&self) -> Vec<String> {
        let latest = self.state.inspections.latest(&self.project_id);
        let thrown = latest.expect("an inspection").report.discarded;
        thrown.into_iter().map(|f| f.site_key).collect()
    }

    /// One request to `/api/projects/<id>/<path>`.
    pub(crate) async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, String) {
        self.call_on(&self.app, method, path, body).await
    }

    /// [`Self::call`] on another window's app, or on the one opened again.
    pub(crate) async fn call_on(
        &self,
        app: &axum::Router,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, String) {
        let request = Request::builder()
            .method(method)
            .uri(format!("/api/projects/{}/{path}", self.project_id))
            .header("content-type", "application/json")
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .expect("a request");
        let reply = app.clone().oneshot(request).await.expect("a reply");
        let status = reply.status();
        let bytes = reply
            .into_body()
            .collect()
            .await
            .expect("a body")
            .to_bytes();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Read `path`, which must answer.
    pub(crate) async fn read(&self, path: &str) -> serde_json::Value {
        let (status, body) = self.call("GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        serde_json::from_str(&body).expect("JSON")
    }

    /// Send `body` to `path`, which must accept it. A decision says what an up to date screen shows.
    pub(crate) async fn send(&self, path: &str, body: serde_json::Value) -> serde_json::Value {
        let uri = format!("/api/projects/{}/{path}", self.project_id);
        let body = crate::decisions::tests::as_shown(&self.app, "POST", &uri, Some(body)).await;
        let (status, reply) = self.call("POST", path, body).await;
        assert_eq!(status, StatusCode::OK, "{path}: {reply}");
        serde_json::from_str(&reply).expect("JSON")
    }
}
