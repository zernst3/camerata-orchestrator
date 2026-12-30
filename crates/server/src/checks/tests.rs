//! The checks findings depend on: the store, where a check stands, the routes and what a rescan, an
//! older version and a write that was cut short leave of it.

use std::path::Path;
use std::sync::Arc;

use axum::http::StatusCode;
use camerata_api_types::checks::record::{CheckRecord, CheckStanding, CutShort};
use camerata_api_types::checks::wire::{
    AnswerCheckReq, ChecksDone, ChecksReq, NewCheckReq, RowCheckView, UseCheckAgainReq,
};
use camerata_api_types::checks::{CheckAnswer, CheckQuestion, CheckResult};
use camerata_api_types::decisions::{DecisionState, NewDecisionReq, Scope};
use camerata_api_types::edits::{GroupSeverityReq, SeveritySeen};
use camerata_api_types::review_view::{Marker, SiteRow};
use camerata_worktracker::InMemoryStoryStore;
use serde_json::{json, Value};

use super::{orphans, CheckStore};
use crate::decisions::tests::{as_shown, call_unfilled};
use crate::decisions::DecisionStore;
use crate::edits::EditStore;
use crate::inspections::{InspectionEntry, InspectionKind};
use crate::onboard::{Finding, ScanReport};
use crate::{router, AppState};

fn answer(text: &str, result: CheckResult) -> CheckAnswer {
    CheckAnswer {
        text: text.to_string(),
        result,
    }
}

/// The first of the two cases the design starts from.
pub(crate) fn payload_question() -> CheckQuestion {
    CheckQuestion {
        what: "Can the payload hold a working link?".to_string(),
        how: "Look at every place that queues this job.".to_string(),
        answers: vec![
            answer("Yes", CheckResult::High),
            answer("No", CheckResult::Medium),
        ],
    }
}

/// The second one: one answer rules the finding out.
pub(crate) fn intended_question() -> CheckQuestion {
    CheckQuestion {
        what: "Is this endpoint meant to be open to everybody?".to_string(),
        how: "Ask the owner of the product.".to_string(),
        answers: vec![
            answer("Yes, it is meant to be open", CheckResult::NoProblem),
            answer("No. It needs a login.", CheckResult::High),
        ],
    }
}

/// An open check on `key`, as the store is handed one.
pub(crate) fn a_check(key: &str, at: &str) -> CheckRecord {
    CheckRecord {
        id: String::new(),
        key: key.to_string(),
        question: payload_question(),
        group: None,
        until: None,
        by: "reviewer".to_string(),
        at: at.to_string(),
        run_id: String::new(),
        parts: None,
        answers_given: Vec::new(),
        from_check: None,
        undo_begun_at: None,
        taken_back_at: None,
    }
}

fn row(rule: &str, path: &str, line: usize, severity: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("logger.info(payload_{line});"),
        detail: format!("The job writes the whole payload to the log in {path}."),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

/// A project on disk with one inspection.
pub(crate) struct Fixture {
    pub state: AppState,
    app: axum::Router,
    pub pid: String,
    dir: tempfile::TempDir,
}

impl Fixture {
    /// Three rows of one rule and one of another.
    pub(crate) fn new() -> Self {
        Self::with(vec![
            row("SEC-1", "src/a.rs", 10, "medium"),
            row("SEC-1", "src/b.rs", 20, "high"),
            row("SEC-1", "src/c.rs", 30, "medium"),
            row("SEC-2", "src/d.rs", 40, "low"),
        ])
    }

    pub(crate) fn with(rows: Vec<Finding>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut state = AppState::new(Arc::new(InMemoryStoryStore::new()));
        open_stores(&mut state, dir.path());
        let pid = state
            .projects
            .create("Acme", vec!["acme/app".to_string()])
            .unwrap()
            .id;
        let fx = Self {
            app: router(state.clone()),
            state,
            pid,
            dir,
        };
        fx.inspect(rows, "2026-11-02T10:00:00Z");
        fx
    }

    /// Another inspection of the project, started at `started`.
    fn inspect(&self, rows: Vec<Finding>, started: &str) -> InspectionEntry {
        let mut report = ScanReport::gated(&["acme/app".to_string()]);
        report.gated = false;
        report.findings = rows;
        report.provenance.started_at = started.to_string();
        report.provenance.finished_at = started.to_string();
        self.state
            .inspections
            .append(crate::export_rules::test_support::with_bundled_rules(
                &self.state,
                InspectionEntry::from_report(&self.pid, report, InspectionKind::Full),
            ))
            .unwrap()
    }

    /// The app started again over the same files.
    fn restarted(mut self) -> Self {
        open_stores(&mut self.state, self.dir.path());
        self.app = router(self.state.clone());
        self
    }

    fn file(&self, store: &str) -> std::path::PathBuf {
        let stem = crate::inspections::file_stem(&self.pid);
        self.dir.path().join(store).join(format!("{stem}.json"))
    }

    /// Make the next write of `store` fail: the file it writes first cannot be opened.
    fn block(&self, store: &str) {
        std::fs::create_dir_all(self.file(store).with_extension("json.tmp")).unwrap();
    }

    fn unblock(&self, store: &str) {
        std::fs::remove_dir(self.file(store).with_extension("json.tmp")).unwrap();
    }

    pub(crate) fn uri(&self, path: &str) -> String {
        format!("/api/projects/{}/{path}", self.pid)
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        call_unfilled(&self.app, "POST", &self.uri(path), Some(body)).await
    }

    async fn page(&self, thrown: &str) -> Vec<SiteRow> {
        let (status, page) = call_unfilled(
            &self.app,
            "GET",
            &self.uri(&format!("review/sites?node={thrown}")),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{page}");
        serde_json::from_value(page["rows"].clone()).unwrap()
    }

    /// Every row as the review table shows it.
    pub(crate) async fn rows(&self) -> Vec<SiteRow> {
        let mut out = Vec::new();
        for rule in ["SEC-1", "SEC-2"] {
            if let Some(node) = self.rule_node(rule) {
                out.extend(self.page(&node.replace(':', "%3A")).await);
            }
        }
        out
    }

    pub(crate) async fn row(&self, path: &str) -> SiteRow {
        let rows = self.rows().await;
        rows.iter()
            .find(|r| r.path == path)
            .unwrap_or_else(|| panic!("no row in {path}"))
            .clone()
    }

    fn rule_node(&self, rule: &str) -> Option<String> {
        let entry = self.state.inspections.latest(&self.pid).unwrap();
        let tree = entry.report.tree.as_ref().unwrap();
        tree.nodes
            .iter()
            .find(|n| {
                n.level == crate::review_tree::NodeLevel::Rule
                    && n.rule_ids.iter().any(|r| r == rule)
            })
            .map(|n| n.id.clone())
    }

    fn sub_node(&self, rule: &str) -> String {
        let entry = self.state.inspections.latest(&self.pid).unwrap();
        let row = entry
            .report
            .findings
            .iter()
            .find(|f| f.rule_id == rule)
            .unwrap();
        row.group_path[2].clone()
    }

    fn key(&self, path: &str) -> String {
        let entry = self.state.inspections.latest(&self.pid).unwrap();
        let row = entry.report.findings.iter().find(|f| f.path == path);
        row.unwrap_or_else(|| panic!("no row in {path}"))
            .site_key
            .clone()
    }

    /// The request of the form on one row.
    async fn on_row(
        &self,
        path: &str,
        question: CheckQuestion,
        until: Option<CheckResult>,
    ) -> Value {
        let decision = self.shown(confirmed(Scope::Site, &self.key(path))).await;
        json!(NewCheckReq {
            question,
            until,
            decision,
        })
    }

    /// The request of the form on a group.
    async fn on_group(
        &self,
        node: String,
        question: CheckQuestion,
        until: Option<CheckResult>,
        except: &[&str],
    ) -> Value {
        let decision = NewDecisionReq {
            except: except.iter().map(|p| self.key(p)).collect(),
            ..confirmed(Scope::Node(node), "")
        };
        json!(NewCheckReq {
            question,
            until,
            decision: self.shown(decision).await,
        })
    }

    /// `decision` with what an up to date screen shows filled in.
    async fn shown(&self, decision: NewDecisionReq) -> NewDecisionReq {
        let uri = self.uri("decisions");
        let body = as_shown(&self.app, "POST", &uri, Some(json!(decision))).await;
        serde_json::from_value(body.unwrap()).unwrap()
    }

    /// Save a check on one row, as the form does.
    pub(crate) async fn check(
        &self,
        path: &str,
        question: CheckQuestion,
        until: Option<CheckResult>,
    ) -> String {
        let body = self.on_row(path, question, until).await;
        let (status, done) = self.post("checks", body).await;
        assert_eq!(status, StatusCode::OK, "{done}");
        done["checks"][0].as_str().unwrap().to_string()
    }

    /// Save a check on the three rows of the first rule.
    async fn check_group(
        &self,
        question: CheckQuestion,
        until: Option<CheckResult>,
    ) -> Vec<String> {
        let node = self.sub_node("SEC-1");
        let body = self.on_group(node, question, until, &[]).await;
        let (status, done) = self.post("checks", body).await;
        assert_eq!(status, StatusCode::OK, "{done}");
        serde_json::from_value(done["checks"].clone()).unwrap()
    }

    pub(crate) async fn answer(&self, checks: &[String], answer: usize) -> (StatusCode, Value) {
        let req = AnswerCheckReq {
            checks: checks.to_vec(),
            answer,
            said_by: "the team that owns the queue".to_string(),
            note: "By chat, today.".to_string(),
            by: "reviewer".to_string(),
        };
        self.post("checks/answer", json!(req)).await
    }

    async fn undo(&self, checks: &[String], answer: bool) -> (StatusCode, Value) {
        let req = ChecksReq {
            checks: checks.to_vec(),
            answer,
        };
        self.post("checks/undo", json!(req)).await
    }

    async fn finish(&self, checks: &[String]) -> (StatusCode, Value) {
        let req = ChecksReq {
            checks: checks.to_vec(),
            answer: false,
        };
        self.post("checks/finish", json!(req)).await
    }

    /// An ordinary decision on one row, as the buttons of the table make it.
    async fn decide(&self, path: &str, state: DecisionState) {
        let mut req = confirmed(Scope::Site, &self.key(path));
        req.state = state;
        req.reason = "Decided another way.".to_string();
        let req = self.shown(req).await;
        let (status, done) = self.post("decisions", json!(req)).await;
        assert_eq!(status, StatusCode::OK, "{done}");
    }
}

fn open_stores(state: &mut AppState, data: &Path) {
    state.decisions = DecisionStore::at(data.join("decisions"));
    state.edits = EditStore::at(data.join("edits"));
    state.checks = CheckStore::at(data.join("checks"));
}

fn confirmed(scope: Scope, key: &str) -> NewDecisionReq {
    NewDecisionReq {
        seen_severity: None,
        seen_decision: None,
        seen_members: None,
        replaces: None,
        ruling_scope: None,
        scope,
        key: key.to_string(),
        state: DecisionState::Confirmed,
        reason: String::new(),
        decided_by: "reviewer".to_string(),
        needed_me: None,
        sample_verdict: None,
        except: Vec::new(),
        run_id: String::new(),
        decided_at: String::new(),
    }
}

fn check_of(row: &SiteRow) -> &RowCheckView {
    row.check
        .as_ref()
        .unwrap_or_else(|| panic!("{} has no check", row.path))
}

fn state_of(row: &SiteRow) -> Option<DecisionState> {
    row.decision.as_ref().map(|d| d.state.clone())
}

// ── Saving on one row ─────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_check_is_saved_with_its_severity_and_its_confirmed_as_one_step() {
    let fx = Fixture::new();
    let id = fx
        .check("src/a.rs", payload_question(), Some(CheckResult::High))
        .await;
    let row = fx.row("src/a.rs").await;
    let check = check_of(&row);
    assert_eq!(check.id, id);
    assert_eq!(check.standing, CheckStanding::Open);
    assert_eq!(check.question, payload_question());
    assert!(
        row.markers.contains(&Marker::CheckOpen),
        "{:?}",
        row.markers
    );
    assert_eq!(row.severity, "high");
    assert_eq!(state_of(&row), Some(DecisionState::Confirmed));
    // The severity says why it is what it is, in the approved words.
    let edits = fx.state.edits.list(&fx.pid);
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].reason, "The severity depends on a check.");
    // The finding's own text is the engine's.
    assert!(row.detail.starts_with("The job writes"), "{}", row.detail);
    // The other rows are as they were.
    let other = fx.row("src/b.rs").await;
    assert!(other.check.is_none() && other.decision.is_none());

    // One undo takes all of it back.
    let (status, done) = fx.undo(&[id], false).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let row = fx.row("src/a.rs").await;
    assert!(row.check.is_none() && row.decision.is_none(), "{row:?}");
    assert_eq!(row.severity, "medium");
}

#[tokio::test]
async fn a_severity_the_row_has_already_is_not_written_again() {
    let fx = Fixture::new();
    fx.check("src/b.rs", payload_question(), Some(CheckResult::High))
        .await;
    assert!(fx.state.edits.list(&fx.pid).is_empty());
    assert_eq!(fx.row("src/b.rs").await.severity, "high");
}

#[tokio::test]
async fn a_check_that_says_too_little_is_refused_and_nothing_is_written() {
    let fx = Fixture::new();
    let mut no_way = payload_question();
    no_way.how = "  ".to_string();
    let mut one_answer = payload_question();
    one_answer.answers.truncate(1);
    let mut all_alike = payload_question();
    all_alike.answers[1].result = CheckResult::High;
    for question in [no_way, one_answer, all_alike] {
        let body = fx.on_row("src/a.rs", question, None).await;
        let (status, refused) = fx.post("checks", body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        assert_eq!(refused["code"], "check_incomplete");
    }
    let mut other_state = fx.on_row("src/a.rs", payload_question(), None).await;
    other_state["decision"]["state"] = json!(DecisionState::Ignored);
    let (status, refused) = fx.post("checks", other_state).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["code"], "check_needs_confirmed");
    assert!(fx.state.checks.list(&fx.pid).is_empty());
    assert!(fx.state.decisions.list(&fx.pid).is_empty());
}

#[tokio::test]
async fn a_convention_and_a_package_advisory_have_no_place_for_a_check() {
    let mut convention = row("SEC-1", "src/a.rs", 10, "medium");
    convention.kind = Some(camerata_api_types::audit::FindingKind::NoConvention(
        camerata_api_types::audit::NoConventionKind {
            observed_options: Vec::new(),
            left_to_client: false,
        },
    ));
    let mut advisory = row(crate::dep_audit::DEP_AUDIT_RULE_ID, "Cargo.lock", 3, "high");
    advisory.kind = Some(camerata_api_types::audit::FindingKind::Defect);
    let fx = Fixture::with(vec![convention, advisory]);
    for path in ["src/a.rs", "Cargo.lock"] {
        let body = json!(NewCheckReq {
            question: payload_question(),
            until: None,
            decision: confirmed(Scope::Site, &fx.key(path)),
        });
        let (status, refused) = fx.post("checks", body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        assert_eq!(refused["code"], "check_needs_a_problem", "{path}");
    }
    assert!(fx.state.checks.list(&fx.pid).is_empty());
}

// ── Any later decision closes it ──────────────────────────────────────────────────────────

#[tokio::test]
async fn a_later_decision_closes_the_check_and_undoing_it_opens_it_again() {
    let fx = Fixture::new();
    fx.check("src/a.rs", payload_question(), Some(CheckResult::High))
        .await;
    // The way an older version of the app decides: it knows nothing of checks.
    fx.decide("src/a.rs", DecisionState::Ignored).await;
    let row = fx.row("src/a.rs").await;
    assert!(row.check.is_none(), "{:?}", row.check);
    assert!(!row.markers.contains(&Marker::CheckOpen));

    let ignored = row.decision.unwrap().id;
    fx.state
        .decisions
        .revoke(&fx.pid, &ignored, "2026-11-05T09:00:00Z")
        .unwrap();
    let row = fx.row("src/a.rs").await;
    assert_eq!(check_of(&row).standing, CheckStanding::Open);
}

/// The severity note a client reads: it names a check only while there is one to make.
#[tokio::test]
async fn a_severity_stops_depending_on_a_check_a_later_decision_closed() {
    let fx = Fixture::new();
    fx.check("src/a.rs", payload_question(), Some(CheckResult::High))
        .await;
    let depends = camerata_api_types::checks::SEVERITY_DEPENDS;
    let reason = || {
        let key = fx.key("src/a.rs");
        let review = {
            let entry = fx.state.inspections.latest(&fx.pid).unwrap();
            crate::kept_review::review(&fx.state, &fx.pid, &entry.id).expect("a review")
        };
        let report = review.reviewed().report();
        let row = report.findings.iter().find(|f| f.site_key == key);
        row.expect("the row")
            .captures
            .get(crate::report_export::overlay::REVIEWER_SEVERITY_REASON_CAPTURE)
            .cloned()
    };
    assert_eq!(reason().as_deref(), Some(depends));
    fx.decide("src/a.rs", DecisionState::Confirmed).await;
    assert_ne!(reason().as_deref(), Some(depends));
    // An answer that says "no problem" ends it too.
    let id = fx
        .check("src/a.rs", intended_question(), Some(CheckResult::Critical))
        .await;
    assert_eq!(reason().as_deref(), Some(depends));
    let (status, done) = fx.answer(&[id], 0).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_ne!(reason().as_deref(), Some(depends));
}

// ── The answer ────────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn an_answer_sets_its_severity_and_says_so_and_can_be_taken_back() {
    let fx = Fixture::new();
    let id = fx
        .check("src/a.rs", payload_question(), Some(CheckResult::High))
        .await;
    let (status, done) = fx.answer(std::slice::from_ref(&id), 1).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let row = fx.row("src/a.rs").await;
    assert_eq!(row.severity, "medium");
    assert_eq!(state_of(&row), Some(DecisionState::Confirmed));
    assert!(!row.markers.contains(&Marker::CheckOpen));
    let check = check_of(&row);
    assert_eq!(check.standing, CheckStanding::Answered);
    let given = check.answered.as_ref().unwrap();
    assert_eq!(given.answer, "No");
    assert_eq!(given.said_by, "the team that owns the queue");
    assert_eq!(given.earlier_inspection, None);
    let edits = fx.state.edits.active(&fx.pid);
    assert_eq!(edits.last().unwrap().reason, "Checked: No");

    // Answered: it cannot be answered twice, and the check itself waits for the answer's undo.
    let (status, refused) = fx.answer(std::slice::from_ref(&id), 0).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    let (status, refused) = fx.undo(std::slice::from_ref(&id), false).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "check_answered");

    let (status, done) = fx.undo(&[id], true).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let row = fx.row("src/a.rs").await;
    assert_eq!(check_of(&row).standing, CheckStanding::Open);
    assert_eq!(row.severity, "high");
}

#[tokio::test]
async fn an_answer_that_says_no_problem_rules_the_finding_out_for_its_rule() {
    let fx = Fixture::new();
    let id = fx.check("src/b.rs", intended_question(), None).await;
    let (status, done) = fx.answer(std::slice::from_ref(&id), 0).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["result"], "no_problem");
    let row = fx.row("src/b.rs").await;
    assert_eq!(state_of(&row), Some(DecisionState::FalsePositive));
    assert_eq!(check_of(&row).standing, CheckStanding::Answered);
    let decisions = fx.state.decisions.active(&fx.pid);
    let ruling = decisions.last().unwrap();
    assert_eq!(
        ruling.reason,
        "Is this endpoint meant to be open to everybody? Yes, it is meant to be open"
    );
    assert_eq!(
        ruling.ruling_scope,
        Some(camerata_api_types::decisions::RulingScope::ThisRule)
    );

    // Its own undo and the undo of the decision itself both bring the open check back.
    let (status, _) = fx.undo(&[id], true).await;
    assert_eq!(status, StatusCode::OK);
    let row = fx.row("src/b.rs").await;
    assert_eq!(state_of(&row), Some(DecisionState::Confirmed));
    assert_eq!(check_of(&row).standing, CheckStanding::Open);
}

#[tokio::test]
async fn an_answer_needs_somebody_who_said_it() {
    let fx = Fixture::new();
    let id = fx.check("src/a.rs", payload_question(), None).await;
    let (status, refused) = fx
        .post(
            "checks/answer",
            json!({"checks": [id], "answer": 0, "said_by": " "}),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["code"], "said_by_required");
    let (status, refused) = fx.answer(&[id], 7).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
}

// ── Groups ────────────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_group_gets_one_question_and_each_row_its_own_check() {
    let fx = Fixture::new();
    let checks = fx
        .check_group(payload_question(), Some(CheckResult::High))
        .await;
    assert_eq!(checks.len(), 3);
    for path in ["src/a.rs", "src/b.rs", "src/c.rs"] {
        let row = fx.row(path).await;
        assert_eq!(check_of(&row).group, checks, "{path}");
        assert_eq!(row.severity, "high", "{path}");
        assert_eq!(state_of(&row), Some(DecisionState::Confirmed));
    }
    assert!(fx.row("src/d.rs").await.check.is_none());
    // The question is the reason of the group's decision.
    let decisions = fx.state.decisions.active(&fx.pid);
    let group = decisions.iter().find(|d| d.is_node_record()).unwrap();
    assert_eq!(group.reason, payload_question().what);

    let (status, done) = fx.undo(&checks, false).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert!(fx.state.decisions.active(&fx.pid).is_empty());
    assert_eq!(fx.row("src/a.rs").await.severity, "medium");
}

#[tokio::test]
async fn a_group_can_keep_each_rows_own_severity() {
    let fx = Fixture::new();
    fx.check_group(payload_question(), None).await;
    assert!(fx.state.edits.list(&fx.pid).is_empty());
    assert_eq!(fx.row("src/a.rs").await.severity, "medium");
    assert_eq!(fx.row("src/b.rs").await.severity, "high");
}

#[tokio::test]
async fn an_answer_reaches_only_the_open_rows_of_its_group() {
    let fx = Fixture::new();
    let checks = fx.check_group(intended_question(), None).await;
    // One row was decided by itself since: its check is closed.
    fx.decide("src/c.rs", DecisionState::Ignored).await;
    let open = check_of(&fx.row("src/a.rs").await).group.clone();
    assert_eq!(open.len(), 2);
    // A screen that still names all three is told to look again, and nothing is written.
    let (status, refused) = fx.answer(&checks, 0).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(
        state_of(&fx.row("src/a.rs").await),
        Some(DecisionState::Confirmed)
    );

    let (status, done) = fx.answer(&open, 0).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    for path in ["src/a.rs", "src/b.rs"] {
        let row = fx.row(path).await;
        assert_eq!(state_of(&row), Some(DecisionState::FalsePositive), "{path}");
    }
    assert_eq!(
        state_of(&fx.row("src/c.rs").await),
        Some(DecisionState::Ignored)
    );
    assert!(fx.row("src/d.rs").await.decision.is_none());

    let (status, done) = fx.undo(&open, true).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(check_of(&fx.row("src/a.rs").await).group, open);
}

/// The number beside the export button: open checks and no others.
#[tokio::test]
async fn the_export_panel_gets_the_number_of_open_checks() {
    let fx = Fixture::new();
    let open = || async {
        let uri = fx.uri("review/export-gate");
        let (status, gate) = call_unfilled(&fx.app, "GET", &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{gate}");
        gate.get("open_checks").and_then(Value::as_u64)
    };
    assert_eq!(open().await, None);
    let checks = fx
        .check_group(payload_question(), Some(CheckResult::High))
        .await;
    assert_eq!(open().await, Some(3));
    fx.answer(&checks[..1], 0).await;
    assert_eq!(open().await, Some(2));
}

#[tokio::test]
async fn one_row_of_a_group_can_be_answered_by_itself() {
    let fx = Fixture::new();
    fx.check_group(intended_question(), None).await;
    let one = check_of(&fx.row("src/a.rs").await).id.clone();
    let (status, done) = fx.answer(&[one], 0).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let row = fx.row("src/b.rs").await;
    assert_eq!(check_of(&row).group.len(), 2);
    assert_eq!(state_of(&row), Some(DecisionState::Confirmed));
}

#[tokio::test]
async fn a_check_covers_a_fix_or_a_rule_group_and_no_wider_group() {
    let fx = Fixture::new();
    let entry = fx.state.inspections.latest(&fx.pid).unwrap();
    let category = entry.report.findings[0].group_path[0].clone();
    let body = fx.on_group(category, payload_question(), None, &[]).await;
    let (status, refused) = fx.post("checks", body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["code"], "check_needs_a_fix");
}

// ── A write that was cut short ────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_part_that_cannot_be_saved_takes_the_whole_check_back() {
    for store in ["edits", "decisions"] {
        let fx = Fixture::new();
        fx.block(store);
        let body = fx
            .on_row("src/a.rs", payload_question(), Some(CheckResult::High))
            .await;
        let (status, refused) = fx.post("checks", body.clone()).await;
        assert!(!status.is_success(), "{store}: {refused}");
        fx.unblock(store);
        let row = fx.row("src/a.rs").await;
        assert!(row.check.is_none(), "{store}: {:?}", row.check);
        assert!(row.decision.is_none(), "{store}");
        assert_eq!(row.severity, "medium", "{store}");
        let (status, done) = fx.post("checks", body).await;
        assert_eq!(status, StatusCode::OK, "{store}: {done}");
    }
}

/// The file of a check whose write stopped before its last step, as a power cut leaves it.
fn cut_short(fx: &Fixture) {
    let file = fx.file("checks");
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for check in saved["checks"].as_array_mut().unwrap() {
        check.as_object_mut().unwrap().remove("parts");
    }
    std::fs::write(&file, saved.to_string()).unwrap();
}

#[tokio::test]
async fn a_check_cut_short_says_so_and_can_be_finished_or_undone() {
    for undo in [true, false] {
        let fx = Fixture::new();
        let id = fx
            .check("src/a.rs", payload_question(), Some(CheckResult::High))
            .await;
        cut_short(&fx);
        let fx = fx.restarted();
        let row = fx.row("src/a.rs").await;
        let check = check_of(&row);
        assert_eq!(check.standing, CheckStanding::Unfinished);
        assert!(check.problem.contains("cut short"), "{}", check.problem);
        assert_eq!(
            row.held,
            Some(camerata_api_types::review_view::HoldReason::CheckUnfinished)
        );
        if undo {
            let (status, done) = fx.undo(&[id], false).await;
            assert_eq!(status, StatusCode::OK, "{done}");
            let row = fx.row("src/a.rs").await;
            assert!(row.check.is_none() && row.decision.is_none());
            assert_eq!(row.severity, "medium");
        } else {
            let (status, done) = fx.finish(&[id]).await;
            assert_eq!(status, StatusCode::OK, "{done}");
            let row = fx.row("src/a.rs").await;
            assert_eq!(check_of(&row).standing, CheckStanding::Open);
            assert_eq!(row.severity, "high");
            assert_eq!(row.held, None);
        }
    }
}

#[tokio::test]
async fn finishing_writes_a_missing_decision_too() {
    let fx = Fixture::new();
    let id = fx
        .check("src/a.rs", payload_question(), Some(CheckResult::High))
        .await;
    cut_short(&fx);
    std::fs::remove_file(fx.file("decisions")).unwrap();
    let fx = fx.restarted();
    let row = fx.row("src/a.rs").await;
    assert_eq!(check_of(&row).standing, CheckStanding::Unfinished);
    let (status, done) = fx.finish(&[id]).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let done: ChecksDone = serde_json::from_value(done).unwrap();
    assert_eq!(done.checks.len(), 1);
    let row = fx.row("src/a.rs").await;
    assert_eq!(check_of(&row).standing, CheckStanding::Open);
    assert_eq!(state_of(&row), Some(DecisionState::Confirmed));
    assert_eq!(row.severity, "high");
}

/// The form says how severe it shows the row. The severity the check sets itself is no surprise to
/// the reviewer, one that somebody else set meanwhile is.
#[tokio::test]
async fn a_check_may_raise_its_row_and_is_refused_on_one_that_was_raised_meanwhile() {
    let fx = Fixture::new();
    let mut body = fx
        .on_row("src/a.rs", payload_question(), Some(CheckResult::High))
        .await;
    body["decision"]["seen_severity"] = json!("medium");
    let (status, done) = fx.post("checks", body).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let row = fx.row("src/a.rs").await;
    assert_eq!(row.severity, "high");
    assert_eq!(state_of(&row), Some(DecisionState::Confirmed));

    let mut body = fx.on_row("src/c.rs", payload_question(), None).await;
    body["decision"]["seen_severity"] = json!("medium");
    let raise = GroupSeverityReq {
        node: fx.sub_node("SEC-1"),
        severity: "critical".to_string(),
        reason: "Everybody can reach it.".to_string(),
        by: "somebody else".to_string(),
        run_id: String::new(),
        rows: vec![SeveritySeen {
            key: fx.key("src/c.rs"),
            severity: "medium".to_string(),
            edit: String::new(),
        }],
    };
    let (status, done) = fx.post("edits/group-severity", json!(raise)).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let (status, refused) = fx.post("checks", body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    let row = fx.row("src/c.rs").await;
    assert!(row.check.is_none() && row.decision.is_none());
    assert_eq!(row.severity, "critical");
}

/// The answer raises the rows of its group. It decides them again, so the group's decision is not
/// one that stopped counting.
#[tokio::test]
async fn an_answer_that_raises_a_group_leaves_no_row_to_decide_again() {
    let fx = Fixture::new();
    let checks = fx.check_group(payload_question(), None).await;
    let (status, done) = fx.answer(&checks, 0).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    for path in ["src/a.rs", "src/b.rs", "src/c.rs"] {
        let row = fx.row(path).await;
        assert_eq!(row.severity, "high", "{path}");
        assert_eq!(state_of(&row), Some(DecisionState::Confirmed), "{path}");
        assert!(row.stopped_decision.is_none(), "{path}");
        assert_eq!(row.held, None, "{path}");
    }
}

/// One severity was set on the group before its check. Those rows belong to the check, also when it
/// is finished after it was cut short, and they keep the severity.
#[tokio::test]
async fn a_group_check_covers_the_rows_whose_severity_was_set_on_that_group() {
    let fx = Fixture::new();
    let req = GroupSeverityReq {
        node: fx.sub_node("SEC-1"),
        severity: "low".to_string(),
        reason: "Only staff can reach these.".to_string(),
        by: "reviewer".to_string(),
        run_id: String::new(),
        rows: ["src/a.rs", "src/c.rs"]
            .map(|path| SeveritySeen {
                key: fx.key(path),
                severity: "medium".to_string(),
                edit: String::new(),
            })
            .to_vec(),
    };
    let (status, done) = fx.post("edits/group-severity", json!(req)).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    // The screen says how severe it shows each row.
    let node = fx.sub_node("SEC-1");
    let mut body = fx.on_group(node, payload_question(), None, &[]).await;
    let shown = fx.rows().await;
    for seen in body["decision"]["seen_members"].as_array_mut().unwrap() {
        let row = shown.iter().find(|r| seen["key"] == json!(r.site_key));
        seen["severity"] = json!(row.unwrap().severity);
    }
    let (status, done) = fx.post("checks", body).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let checks: Vec<String> = serde_json::from_value(done["checks"].clone()).unwrap();
    assert_eq!(checks.len(), 3);
    assert_eq!(fx.row("src/a.rs").await.severity, "low");

    cut_short(&fx);
    std::fs::remove_file(fx.file("decisions")).unwrap();
    let fx = fx.restarted();
    let (status, done) = fx.finish(&checks).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    for (path, severity) in [
        ("src/a.rs", "low"),
        ("src/b.rs", "high"),
        ("src/c.rs", "low"),
    ] {
        let row = fx.row(path).await;
        assert_eq!(check_of(&row).standing, CheckStanding::Open, "{path}");
        assert_eq!(state_of(&row), Some(DecisionState::Confirmed), "{path}");
        assert_eq!(row.severity, severity, "{path}");
    }
}

#[tokio::test]
async fn an_answer_cut_short_is_finished_as_it_was_given() {
    let fx = Fixture::new();
    let id = fx
        .check("src/a.rs", payload_question(), Some(CheckResult::High))
        .await;
    fx.answer(std::slice::from_ref(&id), 1).await;
    let file = fx.file("checks");
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    saved["checks"][0]["answers_given"][0]
        .as_object_mut()
        .unwrap()
        .remove("parts");
    std::fs::write(&file, saved.to_string()).unwrap();
    std::fs::write(
        fx.file("edits"),
        std::fs::read_to_string(fx.file("edits")).unwrap(),
    )
    .unwrap();
    let fx = fx.restarted();
    assert_eq!(
        check_of(&fx.row("src/a.rs").await).standing,
        CheckStanding::Unfinished
    );
    let (status, done) = fx.finish(&[id]).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let row = fx.row("src/a.rs").await;
    let check = check_of(&row);
    assert_eq!(check.standing, CheckStanding::Answered);
    assert_eq!(check.answered.as_ref().unwrap().answer, "No");
    assert_eq!(row.severity, "medium");
}

/// What an undo was stopped at: the write of the decision, of the severity or of the check itself.
/// The last one leaves the file as it was when the undo had begun.
const STOPPED_AT: [&str; 3] = ["decisions", "edits", "checks"];
/// As the last one, for an answer that changed no severity.
const CHECKS_AFTER_DECISIONS: &str = "checks after decisions";

/// Undo `check` and let the write of `store` fail, or the last one of the check, and start again.
async fn undone_in_part(fx: Fixture, check: &str, answer: bool, store: &str) -> Fixture {
    let ids = [check.to_string()];
    let blocked = match store {
        "checks" => "edits",
        CHECKS_AFTER_DECISIONS => "decisions",
        store => store,
    };
    fx.block(blocked);
    let (status, refused) = fx.undo(&ids, answer).await;
    assert_eq!(
        refused["code"], "half_undone",
        "{store}: {status} {refused}"
    );
    assert!(refused["message"]
        .as_str()
        .unwrap()
        .contains("undo the rest"));
    fx.unblock(blocked);
    if ["checks", CHECKS_AFTER_DECISIONS].contains(&store) {
        let begun = std::fs::read(fx.file("checks")).unwrap();
        let (status, done) = fx.undo(&ids, answer).await;
        assert_eq!(status, StatusCode::OK, "{done}");
        std::fs::write(fx.file("checks"), begun).unwrap();
    }
    fx.restarted()
}

/// The row says that an undo was cut short, holds the export and offers the rest.
async fn holds_with(fx: &Fixture, cut: CutShort, at: &str) {
    let row = fx.row("src/a.rs").await;
    let check = check_of(&row);
    assert_eq!(check.cut_short, Some(cut), "{at}");
    assert!(
        check.problem.contains("Undo the rest"),
        "{at}: {}",
        check.problem
    );
    let held = camerata_api_types::review_view::HoldReason::CheckUnfinished;
    assert_eq!(row.held, Some(held), "{at}");
}

#[tokio::test]
async fn an_undo_of_a_check_that_stops_half_way_holds_the_export_until_the_rest_is_undone() {
    for (store, finish) in STOPPED_AT.iter().flat_map(|s| [(*s, true), (*s, false)]) {
        let fx = Fixture::new();
        let id = fx
            .check("src/a.rs", payload_question(), Some(CheckResult::Low))
            .await;
        let fx = undone_in_part(fx, &id, false, store).await;
        holds_with(&fx, CutShort::UndoOfCheck, store).await;
        // A decision made in between does not hide the severity that is still there.
        fx.decide("src/a.rs", DecisionState::Confirmed).await;
        holds_with(&fx, CutShort::UndoOfCheck, store).await;
        let ids = [id];
        let (status, done) = match finish {
            true => fx.finish(&ids).await,
            false => fx.undo(&ids, false).await,
        };
        assert_eq!(status, StatusCode::OK, "{store}: {done}");
        let row = fx.row("src/a.rs").await;
        assert!(row.check.is_none(), "{store}: {:?}", row.check);
        assert_eq!(row.severity, "medium", "{store}");
        assert_eq!(row.held, None, "{store}");
        assert_eq!(state_of(&row), Some(DecisionState::Confirmed), "{store}");
    }
}

#[tokio::test]
async fn an_undo_of_an_answer_that_stops_half_way_holds_the_export_until_the_rest_is_undone() {
    // The first question sets another severity; the second one rules the finding out as well.
    for (question, answer) in [(payload_question(), 1), (intended_question(), 0)] {
        for store in STOPPED_AT {
            let no_problem = question.answers[answer].result == CheckResult::NoProblem;
            let writes_it = match store {
                "decisions" => no_problem,
                _ => !no_problem,
            };
            if !writes_it {
                continue;
            }
            let fx = Fixture::new();
            let id = fx
                .check("src/a.rs", question.clone(), Some(CheckResult::High))
                .await;
            let (status, done) = fx.answer(std::slice::from_ref(&id), answer).await;
            assert_eq!(status, StatusCode::OK, "{done}");
            let fx = undone_in_part(fx, &id, true, store).await;
            holds_with(&fx, CutShort::UndoOfAnswer, store).await;
            // The row's button sends the same request for a check and for an answer.
            let (status, done) = fx.undo(&[id], false).await;
            assert_eq!(status, StatusCode::OK, "{store}: {done}");
            let row = fx.row("src/a.rs").await;
            assert_eq!(check_of(&row).standing, CheckStanding::Open, "{store}");
            assert_eq!(row.severity, "high", "{store}");
            assert_eq!(row.held, None, "{store}");
            assert_eq!(state_of(&row), Some(DecisionState::Confirmed), "{store}");
        }
    }
}

/// The severities of a group go in one write, so a refused one leaves all of them as they were.
#[tokio::test]
async fn the_undo_of_a_group_takes_the_severities_back_in_one_write() {
    let fx = Fixture::new();
    let ids = fx
        .check_group(payload_question(), Some(CheckResult::Low))
        .await;
    let discarded = |fx: &Fixture| {
        let edits = fx.state.edits.list(&fx.pid);
        edits.iter().filter(|e| e.discarded_at.is_some()).count()
    };
    fx.block("edits");
    let (_, refused) = fx.undo(&ids, false).await;
    assert_eq!(refused["code"], "half_undone", "{refused}");
    assert_eq!(discarded(&fx), 0);
    fx.unblock("edits");
    let row = fx.row("src/a.rs").await;
    let check = check_of(&row);
    assert_eq!(
        check.group.len(),
        3,
        "one press undoes the rest of all rows"
    );
    let (status, done) = fx.undo(&check.group, false).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(discarded(&fx), 3);
    for row in fx.rows().await {
        assert!(
            row.check.is_none() && row.decision.is_none(),
            "{}",
            row.path
        );
    }
}

#[tokio::test]
async fn an_answer_cut_short_can_be_undone_too() {
    let fx = Fixture::new();
    let id = fx
        .check("src/a.rs", payload_question(), Some(CheckResult::High))
        .await;
    fx.answer(std::slice::from_ref(&id), 1).await;
    let file = fx.file("checks");
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let given = saved["checks"][0]["answers_given"][0].as_object_mut();
    given.unwrap().remove("parts");
    std::fs::write(&file, saved.to_string()).unwrap();
    let fx = fx.restarted();
    let row = fx.row("src/a.rs").await;
    assert_eq!(check_of(&row).cut_short, Some(CutShort::Answer));
    let (status, done) = fx.undo(&[id], false).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let row = fx.row("src/a.rs").await;
    assert_eq!(check_of(&row).standing, CheckStanding::Open);
    assert_eq!(row.severity, "high");
}

// ── Saved files, older and newer ──────────────────────────────────────────────────────────

/// What a version from before checks reads and writes of a decision and an edit, field by field. A
/// field it does not know would be lost when it writes the file again.
const DECISION_FIELDS: &[&str] = &[
    "id",
    "key",
    "state",
    "reason",
    "scope",
    "applies_to",
    "except",
    "inherited_from",
    "decided_by",
    "decided_at",
    "run_id",
    "engine_version",
    "needed_me",
    "sample_verdict",
    "confirmed_by_client",
    "revoked_at",
    "ruling_scope",
    "kept_own",
    "replaces",
];
const EDIT_FIELDS: &[&str] = &[
    "id",
    "key",
    "field",
    "old",
    "new",
    "reason",
    "by",
    "at",
    "run_id",
    "fingerprint_at_edit",
    "stale",
    "discarded_at",
    "reapplied_from",
];

#[tokio::test]
async fn an_older_version_reads_every_file_a_check_writes() {
    let fx = Fixture::new();
    let checks = fx
        .check_group(intended_question(), Some(CheckResult::High))
        .await;
    fx.answer(&checks, 0).await;
    for (store, list, known) in [
        ("decisions", "decisions", DECISION_FIELDS),
        ("edits", "edits", EDIT_FIELDS),
    ] {
        let saved: Value = serde_json::from_slice(&std::fs::read(fx.file(store)).unwrap()).unwrap();
        let records = saved[list].as_array().unwrap();
        assert!(!records.is_empty(), "{store}");
        for record in records {
            for field in record.as_object().unwrap().keys() {
                assert!(known.contains(&field.as_str()), "{store} has {field}");
            }
        }
        for state in records.iter().filter_map(|r| r["state"].as_str()) {
            assert!(
                ["confirmed", "false_positive"].contains(&state.to_lowercase().as_str())
                    || ["Confirmed", "FalsePositive"].contains(&state),
                "{state}"
            );
        }
    }
    // Without the folder, as an older version sees it, the rows are decided as the reviewer said.
    std::fs::remove_dir_all(fx.dir.path().join("checks")).unwrap();
    let fx = fx.restarted();
    let row = fx.row("src/a.rs").await;
    assert!(row.check.is_none());
    assert_eq!(state_of(&row), Some(DecisionState::FalsePositive));
}

#[tokio::test]
async fn files_from_before_checks_open_as_they_did() {
    let fx = Fixture::new();
    fx.decide("src/a.rs", DecisionState::Confirmed).await;
    let before = std::fs::read(fx.file("decisions")).unwrap();
    assert!(!fx.dir.path().join("checks").exists());
    let fx = fx.restarted();
    let row = fx.row("src/a.rs").await;
    assert_eq!(state_of(&row), Some(DecisionState::Confirmed));
    assert!(row.check.is_none() && row.stale_check.is_none());
    assert!(!fx.dir.path().join("checks").exists());
    assert_eq!(std::fs::read(fx.file("decisions")).unwrap(), before);
    // A row says nothing about checks when it has none.
    let sent = serde_json::to_value(&row).unwrap();
    assert!(sent.get("check").is_none() && sent.get("stale_check").is_none());
}

/// A file as this version writes it: a later one has to go on reading it.
const SAVED: &str = r#"{"project_id":"PID","version":1,"checks":[{"id":"chk-000004","key":"KEY",
"what":"Can the payload hold a working link?","how":"Look at every place that queues this job.",
"answers":[{"text":"Yes","result":"high"},{"text":"No","result":"no_problem"}],
"by":"reviewer","at":"2026-11-03T09:00:00.000Z","run_id":"insp-x-20261102100000-0000",
"parts":{"decision":"DECISION"},"written_by_a_later_version":true}]}"#;

#[tokio::test]
async fn a_saved_check_file_is_read_and_its_numbers_go_on() {
    let fx = Fixture::new();
    fx.decide("src/a.rs", DecisionState::Confirmed).await;
    let decision = fx.state.decisions.active(&fx.pid)[0].id.clone();
    let text = SAVED
        .replace("PID", &fx.pid)
        .replace("\"KEY\"", &json!(fx.key("src/a.rs")).to_string())
        .replace("DECISION", &decision);
    std::fs::create_dir_all(fx.dir.path().join("checks")).unwrap();
    std::fs::write(fx.file("checks"), text).unwrap();
    let fx = fx.restarted();
    let row = fx.row("src/a.rs").await;
    assert_eq!(check_of(&row).id, "chk-000004");
    assert_eq!(check_of(&row).standing, CheckStanding::Open);
    let next = fx.check("src/b.rs", payload_question(), None).await;
    assert_eq!(next, "chk-000005");
}

#[tokio::test]
async fn a_damaged_check_file_is_kept_aside_and_stops_the_review() {
    let fx = Fixture::new();
    fx.check("src/a.rs", payload_question(), None).await;
    std::fs::write(fx.file("checks"), "{ this is not json").unwrap();
    let fx = fx.restarted();
    let aside = fx.file("checks").with_extension("json.corrupt");
    assert_eq!(
        std::fs::read_to_string(aside).unwrap(),
        "{ this is not json"
    );
    for (method, path) in [
        ("GET", "review"),
        ("GET", "reviewed-report"),
        ("POST", "product-export"),
    ] {
        let body = (method == "POST").then(|| json!({}));
        let (status, refused) = call_unfilled(&fx.app, method, &fx.uri(path), body).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path}: {refused}");
        assert_eq!(refused["code"], "store_corrupt", "{path}: {refused}");
    }
}

// ── A new inspection ──────────────────────────────────────────────────────────────────────

fn moved() -> Vec<Finding> {
    let mut a = row("SEC-1", "src/a.rs", 11, "medium");
    a.snippet = "logger.info(mask(payload_10));".to_string();
    vec![
        a,
        row("SEC-1", "src/b.rs", 20, "high"),
        row("SEC-1", "src/c.rs", 30, "medium"),
    ]
}

#[tokio::test]
async fn an_unchanged_finding_keeps_its_check_and_an_answer_says_it_is_an_earlier_one() {
    let fx = Fixture::new();
    fx.check("src/b.rs", payload_question(), None).await;
    let answered = fx.check("src/c.rs", payload_question(), None).await;
    fx.answer(&[answered], 1).await;
    fx.inspect(moved(), "2026-11-09T10:00:00Z");
    let open = fx.row("src/b.rs").await;
    assert_eq!(check_of(&open).standing, CheckStanding::Open);
    let row = fx.row("src/c.rs").await;
    let given = check_of(&row).answered.as_ref().unwrap();
    assert_eq!(
        given.earlier_inspection.as_deref(),
        Some("2026-11-02T10:00:00Z")
    );
}

#[tokio::test]
async fn a_changed_finding_shows_its_check_waiting_and_use_it_again_brings_all_of_it() {
    for answer in [false, true] {
        let fx = Fixture::new();
        let id = fx
            .check("src/a.rs", payload_question(), Some(CheckResult::High))
            .await;
        if answer {
            fx.answer(std::slice::from_ref(&id), 0).await;
        }
        fx.inspect(moved(), "2026-11-09T10:00:00Z");
        let row = fx.row("src/a.rs").await;
        assert!(row.check.is_none() && row.decision.is_none());
        let waits = row.stale_check.as_ref().expect("a check that waits");
        assert_eq!(waits.id, id);
        assert_eq!(waits.what, payload_question().what);

        let decision = fx.shown(confirmed(Scope::Site, &row.site_key)).await;
        assert!(decision.replaces.is_some());
        let req = UseCheckAgainReq {
            check: id.clone(),
            decision,
        };
        let (status, done) = fx.post("checks/use-again", json!(req)).await;
        assert_eq!(status, StatusCode::OK, "{done}");
        let row = fx.row("src/a.rs").await;
        assert_eq!(row.severity, "high");
        assert!(row.stale_check.is_none());
        let check = check_of(&row).clone();
        assert_eq!(check.question, payload_question());
        if answer {
            assert_eq!(check.standing, CheckStanding::Answered);
            let given = check.answered.as_ref().unwrap();
            assert_eq!(
                given.earlier_inspection.as_deref(),
                Some("2026-11-02T10:00:00Z")
            );
        } else {
            assert_eq!(check.standing, CheckStanding::Open);
        }
        // It was one step, so one undo leaves the old one waiting again.
        let (status, done) = fx.undo(&[check.id], answer).await;
        assert_eq!(status, StatusCode::OK, "{done}");
        let row = fx.row("src/a.rs").await;
        assert!(row.check.is_none() && row.decision.is_none(), "{answer}");
        assert_eq!(row.stale_check.as_ref().map(|c| &c.id), Some(&id));
    }
}

/// An answer somebody was taking back is not offered as one: its undo comes to its end and the check
/// comes over open, whichever of its two decisions was still there.
#[tokio::test]
async fn a_half_undone_answer_does_not_come_over_to_a_changed_finding() {
    for (question, answer, store) in [
        (payload_question(), 1, "edits"),
        (payload_question(), 1, "checks"),
        (intended_question(), 0, "decisions"),
        (intended_question(), 0, CHECKS_AFTER_DECISIONS),
    ] {
        let fx = Fixture::new();
        let id = fx
            .check("src/a.rs", question.clone(), Some(CheckResult::High))
            .await;
        let ids = [id.clone()];
        fx.answer(&ids, answer).await;
        let fx = undone_in_part(fx, &id, true, store).await;
        fx.inspect(moved(), "2026-11-09T10:00:00Z");
        let row = fx.row("src/a.rs").await;
        let waits = row.stale_check.as_ref().expect("a check that waits");
        assert!(waits.answer_goes && waits.id == id, "{store}: {waits:?}");
        let stale = row.stale_decision.as_ref().expect("a stale decision");
        let decision = NewDecisionReq {
            state: stale.state.clone(),
            reason: stale.reason.clone(),
            ..fx.shown(confirmed(Scope::Site, &row.site_key)).await
        };
        let req = UseCheckAgainReq {
            check: id.clone(),
            decision,
        };
        let (status, done) = fx.post("checks/use-again", json!(req)).await;
        assert_eq!(status, StatusCode::OK, "{store}: {done}");
        let row = fx.row("src/a.rs").await;
        let check = check_of(&row).clone();
        assert_eq!(check.standing, CheckStanding::Open, "{store}");
        assert_eq!(
            (check.question, check.answered),
            (question, None),
            "{store}"
        );
        assert_eq!(state_of(&row), Some(DecisionState::Confirmed), "{store}");
        assert_eq!(row.severity, "high", "{store}");
        // One undo, and the old check waits again, without its answer.
        let (status, done) = fx.undo(&[check.id], false).await;
        assert_eq!(status, StatusCode::OK, "{store}: {done}");
        let row = fx.row("src/a.rs").await;
        let waits = row.stale_check.as_ref().expect("it waits again");
        assert!(waits.id == id && !waits.answer_goes, "{store}: {waits:?}");
    }
}

// ── The project goes ──────────────────────────────────────────────────────────────────────

#[test]
fn checks_of_a_project_an_older_version_deleted_are_removed_and_no_others() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let write = |path: &str, text: &str| {
        let file = data.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    for file in ["there", "gone", "has-data"] {
        write(&format!("checks/{file}.json"), "{}");
    }
    write("checks/gone.json.corrupt", "{");
    write("decisions/has-data.json", "{}");
    // Nobody can say which projects are gone.
    assert!(orphans::remove(data).is_empty());
    write("projects.json", "damaged");
    assert!(orphans::remove(data).is_empty());
    assert!(data.join("checks/gone.json").exists());

    write("projects.json", r#"{"projects":[{"id":"there"}]}"#);
    let removed = orphans::remove(data);
    assert_eq!(removed.len(), 2, "{removed:?}");
    assert!(!data.join("checks/gone.json").exists());
    assert!(!data.join("checks/gone.json.corrupt").exists());
    assert!(data.join("checks/there.json").exists());
    assert!(data.join("checks/has-data.json").exists());
}
