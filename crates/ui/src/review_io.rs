//! Where the review screens read from and write to (review UI spec section 1, rule 1).
//!
//! [`crate::review_source::ReviewSource`] is the read side. This file adds:
//!
//! - [`HttpReviewSource`]: the real source, reqwest against the BFF base URL, serving every read
//!   and every write the tree lane makes;
//! - [`ReviewWrites`]: the write side (a decision, a revoke, an edit), a trait so a host can be
//!   driven by a fake in a test and the gallery;
//! - [`RecordingWrites`]: that fake. It records what a host posted and answers with a made-up
//!   record, so a test can assert on the request;
//! - [`ReviewApi`]: the pair a host holds;
//! - the two reads a host makes of a whole node: [`read_all_sites`] (for a batch plan) and
//!   [`fetch_page`] (one page, for opening a node).
//!
//! A view never calls any of this; hosts do (the Rust port of "a view never fetches").

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::app_folder::AppFolder;
use camerata_api_types::checks::wire::{
    AnswerCheckReq, AnswerRecorded, CheckRecorded, ChecksDone, ChecksReq, NewCheckReq,
    UseCheckAgainReq,
};
use camerata_api_types::decisions::{
    Decision, DecisionError, DecisionRecorded, DecisionState, KeptRow, NeededMeReq, NewDecisionReq,
    RevokeResp,
};
use camerata_api_types::edits::{
    AddFindingReq, ClientAckRecorded, ClientAckReq, Edit, EditDiscarded, EditError, EditField,
    EditGroupDiscarded, EditRecorded, FindingAdded, GroupSeverityRecorded, GroupSeverityReq,
    NewEditReq,
};
use camerata_api_types::review_view::{
    ClientTextsRecorded, ClientTextsReq, EngineCheckLane, EngineCheckVerdict,
    EngineCheckVerdictReq, EscalationBudgetOutcome, EscalationBudgetReq, ExportGateView, QueueView,
    ReviewSettingsView, ReviewShellView, ReviewViewError, SampleSizeReq, SampleSizeResp, SiteRow,
    SitesPage, TreeView, SITES_PAGE_SIZE,
};
use camerata_ui_core::tree::state::SitesRequest;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::review_source::{ReviewSource, ReviewSourceError, SourceFuture, SourceWindow};

mod waiting;
pub use waiting::{now, WaitingDecisions};

// ── The write side ────────────────────────────────────────────────────────────────────────

/// Everything the review lanes write: the tree lane's decisions and edits, and the settings
/// lane's four writes (none of which calls a model).
pub trait ReviewWrites {
    /// `POST /api/projects/:id/decisions`: a site decision or a node batch.
    fn post_decision(&self, req: NewDecisionReq) -> SourceFuture<'_, DecisionRecorded>;
    /// `POST /api/projects/:id/decisions/:id/revoke`: the undo bar's button.
    fn revoke_decision<'a>(&'a self, decision_id: &'a str) -> SourceFuture<'a, RevokeResp>;
    /// The same for everything on the row of the decision, in one write: the row is Unresolved
    /// after it. Refused when the decision is not the one in force there any more.
    fn revoke_row<'a>(&'a self, decision_id: &'a str) -> SourceFuture<'a, RevokeResp> {
        self.revoke_decision(decision_id)
    }
    /// `POST /api/projects/:id/edits`: a field of a site, or a node's summary.
    fn post_edit(&self, req: NewEditReq) -> SourceFuture<'_, EditRecorded>;

    // ── The site detail's writes (spec section 8). A merge is `post_decision` with a
    // `MergedInto` state and a split is `post_edit` on the sub-group field, so neither needs a
    // method of its own. The defaults refuse, so a write side that predates them still compiles.

    /// `POST /api/projects/:id/edits/:id/discard`: the undo bar's "Undo edit", and a stale edit's
    /// Discard.
    fn discard_edit<'a>(&'a self, _edit_id: &'a str) -> SourceFuture<'a, EditDiscarded> {
        unsupported("discarding an edit")
    }
    /// `POST /api/projects/:id/edits/group-severity`: one severity for rows of a group, all
    /// written or none.
    fn set_group_severity(
        &self,
        _req: GroupSeverityReq,
    ) -> SourceFuture<'_, GroupSeverityRecorded> {
        unsupported("changing the severity of a group")
    }
    /// `POST /api/projects/:id/edits/groups/:id/discard`: its undo.
    fn discard_edit_group<'a>(&'a self, _group: &'a str) -> SourceFuture<'a, EditGroupDiscarded> {
        unsupported("taking a group's severity back")
    }
    /// `POST /api/projects/:id/edits/:id/reapply`: a stale edit's Reapply, as a new edit with the
    /// site's current fingerprint.
    fn reapply_edit<'a>(&'a self, _edit_id: &'a str) -> SourceFuture<'a, EditRecorded> {
        unsupported("reapplying an edit")
    }
    /// `POST /api/projects/:id/client-texts`: texts that sound like a certificate, each changed or
    /// accepted. Answers the ones still waiting.
    fn post_client_texts(&self, _req: ClientTextsReq) -> SourceFuture<'_, ClientTextsRecorded> {
        unsupported("changing a text for the client")
    }
    /// `POST /api/projects/:id/added-findings`: a finding the engine missed. The server runs the
    /// evidence check and answers with its verdict.
    fn add_finding(&self, _req: AddFindingReq) -> SourceFuture<'_, FindingAdded> {
        unsupported("adding a finding")
    }
    /// `POST /api/projects/:id/decisions/:id/apply-to-kept`: apply a group decision to the rows
    /// that kept their own decision. The explicit action; nothing else changes such a row. `seen`
    /// is what the reviewer saw on each of them. Answers how many rows it changed.
    fn apply_to_kept<'a>(
        &'a self,
        _decision_id: &'a str,
        _seen: Vec<KeptRow>,
    ) -> SourceFuture<'a, usize> {
        unsupported("applying a group decision to rows with their own decision")
    }
    /// `POST /api/projects/:id/decisions/:id/client-ack`: the client accepted an Ignored row.
    fn client_ack<'a>(
        &'a self,
        _decision_id: &'a str,
        _req: ClientAckReq,
    ) -> SourceFuture<'a, ClientAckRecorded> {
        unsupported("recording the client's acknowledgement")
    }

    // ── The checks findings depend on. Each is one step of the reviewer in one request. ──

    /// `POST checks`: a check with its severity and its Confirmed.
    fn post_check(&self, _req: NewCheckReq) -> SourceFuture<'_, CheckRecorded> {
        unsupported("saving a check")
    }
    /// `POST checks/answer`: what somebody found out.
    fn answer_check(&self, _req: AnswerCheckReq) -> SourceFuture<'_, AnswerRecorded> {
        unsupported("recording the answer of a check")
    }
    /// `POST checks/undo`: the last step of each check, taken back.
    fn undo_checks(&self, _req: ChecksReq) -> SourceFuture<'_, ChecksDone> {
        unsupported("taking a check back")
    }
    /// `POST checks/finish`: what is missing of a check that was cut short.
    fn finish_checks(&self, _req: ChecksReq) -> SourceFuture<'_, ChecksDone> {
        unsupported("finishing a check")
    }
    /// `POST checks/use-again`: a stale decision with the check that waits with it.
    fn use_check_again(&self, _req: UseCheckAgainReq) -> SourceFuture<'_, CheckRecorded> {
        unsupported("using a check again")
    }

    // ── The settings lane's writes (spec section 9). ──

    /// `POST escalation-budget/preview`: the line a proposed rate and floor would give. Writes
    /// nothing.
    fn preview_budget(&self, req: EscalationBudgetReq)
        -> SourceFuture<'_, EscalationBudgetOutcome>;
    /// `POST escalation-budget`: save the rate, floor and over-budget reasons. The server marks
    /// the line again from the stored candidates (design A4).
    fn apply_budget(&self, req: EscalationBudgetReq) -> SourceFuture<'_, EscalationBudgetOutcome>;
    /// `POST sample-size`.
    fn set_sample_size(&self, sample_size_per_run: usize) -> SourceFuture<'_, SampleSizeResp>;
    /// `POST step-models { step, model }` for a stage (`audit`, `calibration`, `group_review`,
    /// `fix`).
    fn set_stage_model<'a>(&'a self, step: &'a str, model: &'a str) -> SourceFuture<'a, ()>;

    // ── The queue's and the Engine Check lane's writes (spec sections 6 and 7). ──

    /// `POST review/engine-check/:key`: one Yes or No on one sampled row. A No with no
    /// `correction` holds the row from the client export until it is corrected.
    fn post_engine_verdict<'a>(
        &'a self,
        key: &'a str,
        req: EngineCheckVerdictReq,
    ) -> SourceFuture<'a, EngineCheckVerdict>;
    /// `POST decisions/:id/needed-me`: whether the reviewer needed to see an escalated site, set
    /// on the decision itself. Answers the updated decision.
    fn set_needed_me<'a>(
        &'a self,
        decision_id: &'a str,
        needed_me: bool,
    ) -> SourceFuture<'a, Decision>;
}

/// A write this side does not make.
fn unsupported<'a, T: 'a>(what: &str) -> SourceFuture<'a, T> {
    let message = format!("This version of the app cannot do {what} here.");
    Box::pin(std::future::ready(Err(ReviewSourceError::refused(message))))
}

/// The project the review screens are about, provided beside [`ReviewApi`] by the shell host. The
/// code viewer reads files through the project's own checkout, so the tree's `O` names it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReviewProject(pub String);

/// The reads and writes a host holds. Cloning shares the same source.
#[derive(Clone)]
pub struct ReviewApi {
    pub reads: Rc<dyn ReviewSource>,
    pub writes: Rc<dyn ReviewWrites>,
}

impl ReviewApi {
    /// The real thing: one [`HttpReviewSource`] for both sides.
    pub fn http(base: &str, project_id: String) -> Self {
        Self::http_for(base, project_id, None, AppFolder::default())
    }

    /// The same, opened on the inspection `inspection` (#790); `None` is the latest. Every read
    /// and every write carries the id, so the server serves that inspection and refuses a write
    /// to an earlier one. Every read and every write names `folder`, the data folder of the window.
    pub fn http_for(
        base: &str,
        project_id: String,
        inspection: Option<&str>,
        folder: AppFolder,
    ) -> Self {
        Self::http_keeping(base, project_id, inspection, folder, None)
    }

    /// [`Self::http_for`], handing the decisions the server does not answer to `waiting`.
    pub fn http_keeping(
        base: &str,
        project_id: String,
        inspection: Option<&str>,
        folder: AppFolder,
        waiting: Option<Rc<dyn WaitingDecisions>>,
    ) -> Self {
        let mut http = HttpReviewSource::new(base, project_id)
            .for_inspection(inspection)
            .keeping(waiting);
        http.folder = folder;
        let http = Rc::new(http);
        Self {
            reads: http.clone(),
            writes: http,
        }
    }
}

impl PartialEq for ReviewApi {
    /// Two handles are equal when they share the same source, so a context value does not
    /// re-render its readers on every parent render.
    fn eq(&self, other: &Self) -> bool {
        std::ptr::addr_eq(Rc::as_ptr(&self.reads), Rc::as_ptr(&other.reads))
    }
}

// ── The HTTP source ───────────────────────────────────────────────────────────────────────

/// The review routes of one project, over HTTP.
pub struct HttpReviewSource {
    base: String,
    project_id: String,
    /// The inspection the screens are about; blank means the latest.
    run_id: String,
    /// The inspection opened by its id (#790); `None` is the latest.
    inspection: Option<String>,
    folder: AppFolder,
    client: reqwest::Client,
    /// Where a decision goes that got no answer. `None` where nothing keeps one: the error stands.
    waiting: Option<Rc<dyn WaitingDecisions>>,
}

impl HttpReviewSource {
    /// `base` is the BFF base URL (`crate::bff_base()`); the host passes it in, so this file has
    /// no hidden global.
    pub fn new(base: &str, project_id: String) -> Self {
        Self {
            base: base.trim_end_matches('/').to_string(),
            project_id,
            run_id: String::new(),
            inspection: None,
            folder: AppFolder::default(),
            client: reqwest::Client::new(),
            waiting: None,
        }
    }

    /// The same source, handing decisions without an answer to `waiting`. An earlier inspection is
    /// read only, so nothing is ever kept for one.
    #[must_use]
    pub fn keeping(mut self, waiting: Option<Rc<dyn WaitingDecisions>>) -> Self {
        self.waiting = waiting.filter(|_| self.inspection.is_none());
        self
    }

    /// The same source opened on the inspection `inspection` (#790); `None` is the latest.
    #[must_use]
    pub fn for_inspection(mut self, inspection: Option<&str>) -> Self {
        self.inspection = inspection.map(str::to_string);
        self
    }

    /// The same source pinned to one inspection.
    #[must_use]
    pub fn for_run(mut self, run_id: &str) -> Self {
        self.run_id = run_id.to_string();
        self
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/projects/{}/{path}", self.base, self.project_id)
    }

    fn run_query(&self) -> Vec<(&'static str, String)> {
        let mut query = self.inspection_query();
        if !self.run_id.is_empty() {
            query.push(("run_id", self.run_id.clone()));
        }
        query
    }

    /// `inspection=<id>` when an earlier inspection is open, on every read and every write, so
    /// the server serves that one and refuses a write to it (#790). Nothing for the latest.
    fn inspection_query(&self) -> Vec<(&'static str, String)> {
        self.inspection
            .iter()
            .map(|id| ("inspection", id.clone()))
            .collect()
    }

    async fn get_json<T: DeserializeOwned>(
        &self,
        path: &str,
        query: Vec<(&'static str, String)>,
    ) -> Result<T, ReviewSourceError> {
        self.ask(self.client.get(self.url(path)).query(&query))
            .await
    }

    async fn post_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ReviewSourceError> {
        let request = self
            .client
            .post(self.url(path))
            .timeout(waiting::ANSWER_LIMIT)
            .query(&self.inspection_query())
            .json(body);
        self.ask(request).await
    }

    /// Send `request` for the window's data folder: what is read here is decided on and edited, so a
    /// read of another folder's rows is as wrong as a write to them.
    async fn ask<T: DeserializeOwned>(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<T, ReviewSourceError> {
        let answer = async {
            self.folder.learn(&self.base).await?;
            self.folder.named(request).send().await
        };
        let resp = answer
            .await
            .map_err(|e| unreachable_error(&self.base, &e))?;
        read_json(resp).await
    }
}

fn unreachable_error(base: &str, e: &reqwest::Error) -> ReviewSourceError {
    ReviewSourceError::unanswered(format!(
        "The review service did not answer at {base}. Check that it is running. ({e})"
    ))
}

/// Read a reply: the body as `T` on success; on a refusal the server's own reason (the review,
/// decision and edit routes all answer `{ ok: false, code, message }`).
async fn read_json<T: DeserializeOwned>(resp: reqwest::Response) -> Result<T, ReviewSourceError> {
    let status = resp.status();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| ReviewSourceError::unanswered(format!("The reply could not be read: {e}")))?;
    if status.is_success() {
        return serde_json::from_slice(&bytes).map_err(|e| {
            ReviewSourceError::unanswered(format!(
                "The reply was not what this version of the app expects: {e}"
            ))
        });
    }
    // A server that failed, or one on another data folder, has not decided anything about what
    // was asked: this window's own server has yet to answer.
    let other_folder = code_of(&bytes).as_deref() == Some(camerata_api_types::OTHER_DATA_FOLDER);
    let reason = said_reason(&bytes);
    Err(ReviewSourceError {
        reason_given: reason.is_some(),
        message: refusal_message(status.as_u16(), &bytes),
        unanswered: status.is_server_error() || other_folder,
    })
}

/// The reason in a refusal's body, in the server's words.
fn said_reason(body: &[u8]) -> Option<String> {
    let value = serde_json::from_slice::<serde_json::Value>(body).ok()?;
    let said = value.get("message")?.as_str()?.trim();
    (!said.is_empty()).then(|| said.to_string())
}

/// The `code` of a refusal's body.
fn code_of(body: &[u8]) -> Option<String> {
    let value = serde_json::from_slice::<serde_json::Value>(body).ok()?;
    Some(value.get("code")?.as_str()?.to_string())
}

/// What the review says when a decision names a Fix that was split per repository.
pub const FIX_WAS_SPLIT_MESSAGE: &str =
    "This Fix was split per repository. Reload to decide each repository's Fix.";

/// The words for a refused request.
pub fn refusal_message(status: u16, body: &[u8]) -> String {
    // A stale tab decided a Fix that has since been split per repository (#612). Every route's
    // error body has the same `code`, so this is read before the shapes below.
    let code = code_of(body);
    if code.as_deref() == Some("fix_was_split") {
        return FIX_WAS_SPLIT_MESSAGE.to_string();
    }
    // The row's stale decision changed since it was read (#798): the server's words when they name
    // the rows and the lanes know them, since they read the rows again on them.
    if code.as_deref() == Some(camerata_api_types::decisions::REPLACES_CHANGED_CODE) {
        let known = |m: &String| camerata_ui_core::edits::replaces::read_again_after(m);
        let shared = camerata_api_types::decisions::REPLACES_CHANGED_MESSAGE;
        return said_reason(body)
            .filter(known)
            .unwrap_or_else(|| shared.to_string());
    }
    if let Ok(e) = serde_json::from_slice::<ReviewViewError>(body) {
        return e.message;
    }
    if let Ok(e) = serde_json::from_slice::<DecisionError>(body) {
        return e.message;
    }
    if let Ok(e) = serde_json::from_slice::<EditError>(body) {
        return e.message;
    }
    said_reason(body).unwrap_or_else(|| format!("The request failed with status {status}."))
}

impl HttpReviewSource {
    /// `GET /api/onboard/finding-context`: the source around `line`, as inspected. Not a
    /// project-scoped route, so the project rides along as a query parameter.
    async fn finding_context(
        &self,
        repo: &str,
        path: &str,
        line: usize,
    ) -> Result<SourceWindow, ReviewSourceError> {
        let resp = self
            .client
            .get(format!("{}/api/onboard/finding-context", self.base))
            .query(&[
                ("repo", repo.to_string()),
                ("path", path.to_string()),
                ("line", line.to_string()),
                ("project", self.project_id.clone()),
            ])
            .send()
            .await
            .map_err(|e| unreachable_error(&self.base, &e))?;
        let status = resp.status();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ReviewSourceError::refused(format!("The reply could not be read: {e}")))?;
        let value: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| ReviewSourceError::refused(refusal_message(status.as_u16(), &bytes)))?;
        window_of(&value)
    }
}

/// The window a `finding-context` reply holds, or its own one-line reason.
fn window_of(reply: &serde_json::Value) -> Result<SourceWindow, ReviewSourceError> {
    if reply.get("status").and_then(serde_json::Value::as_str) == Some("ok") {
        let start_line = reply
            .get("start_line")
            .and_then(serde_json::Value::as_u64)
            .and_then(|n| usize::try_from(n).ok());
        let lines: Option<Vec<String>> = reply
            .get("lines")
            .and_then(serde_json::Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|l| l.as_str().unwrap_or_default().to_string())
                    .collect()
            });
        if let (Some(start_line), Some(lines)) = (start_line, lines) {
            return Ok(SourceWindow { start_line, lines });
        }
    }
    let message = reply
        .get("reason")
        .or_else(|| reply.get("message"))
        .and_then(serde_json::Value::as_str)
        .filter(|m| !m.is_empty())
        .unwrap_or("The code at that line could not be read.");
    Err(ReviewSourceError::refused(message.to_string()))
}

impl ReviewSource for HttpReviewSource {
    fn source_window<'a>(
        &'a self,
        repo: &'a str,
        path: &'a str,
        line: usize,
    ) -> SourceFuture<'a, SourceWindow> {
        Box::pin(self.finding_context(repo, path, line))
    }

    fn shell(&self) -> SourceFuture<'_, ReviewShellView> {
        Box::pin(self.get_json("review", self.run_query()))
    }

    fn tree(&self) -> SourceFuture<'_, TreeView> {
        Box::pin(self.get_json("review/tree", self.run_query()))
    }

    fn sites_page<'a>(
        &'a self,
        node: &'a str,
        cursor: Option<&'a str>,
        limit: usize,
    ) -> SourceFuture<'a, SitesPage> {
        let mut query = self.run_query();
        query.push(("node", node.to_string()));
        if let Some(c) = cursor {
            query.push(("cursor", c.to_string()));
        }
        query.push(("limit", limit.to_string()));
        Box::pin(async move {
            let mut page: SitesPage = self.get_json("review/sites", query).await?;
            self.with_waiting(page.rows.iter_mut());
            Ok(page)
        })
    }

    fn queue(
        &self,
        show_below: bool,
        below_offset: usize,
        below_limit: usize,
    ) -> SourceFuture<'_, QueueView> {
        let mut query = self.run_query();
        query.push(("show_below", show_below.to_string()));
        query.push(("below_offset", below_offset.to_string()));
        query.push(("below_limit", below_limit.to_string()));
        Box::pin(async move {
            let view = self.get_json("review/queue", query).await?;
            Ok(self.queue_with_waiting(view))
        })
    }

    fn engine_check(&self) -> SourceFuture<'_, EngineCheckLane> {
        Box::pin(self.get_json("review/engine-check", self.run_query()))
    }

    fn export_gate(&self) -> SourceFuture<'_, ExportGateView> {
        Box::pin(self.get_json("review/export-gate", self.run_query()))
    }

    fn words_to_change(&self) -> SourceFuture<'_, ClientTextsRecorded> {
        Box::pin(self.get_json("client-texts", self.inspection_query()))
    }

    fn settings(&self) -> SourceFuture<'_, ReviewSettingsView> {
        Box::pin(self.get_json("review/settings", self.inspection_query()))
    }
}

impl ReviewWrites for HttpReviewSource {
    fn post_decision(&self, req: NewDecisionReq) -> SourceFuture<'_, DecisionRecorded> {
        Box::pin(self.decide(req))
    }

    fn revoke_decision<'a>(&'a self, decision_id: &'a str) -> SourceFuture<'a, RevokeResp> {
        Box::pin(self.take_back(decision_id, false))
    }

    fn revoke_row<'a>(&'a self, decision_id: &'a str) -> SourceFuture<'a, RevokeResp> {
        Box::pin(self.take_back(decision_id, true))
    }

    fn post_edit(&self, req: NewEditReq) -> SourceFuture<'_, EditRecorded> {
        Box::pin(async move { self.post_json("edits", &req).await })
    }

    fn post_client_texts(&self, req: ClientTextsReq) -> SourceFuture<'_, ClientTextsRecorded> {
        Box::pin(async move { self.post_json("client-texts", &req).await })
    }

    fn apply_to_kept<'a>(
        &'a self,
        decision_id: &'a str,
        seen: Vec<KeptRow>,
    ) -> SourceFuture<'a, usize> {
        Box::pin(self.apply(decision_id, seen))
    }

    fn discard_edit<'a>(&'a self, edit_id: &'a str) -> SourceFuture<'a, EditDiscarded> {
        Box::pin(async move {
            let body = camerata_api_types::edits::DiscardReq::default();
            self.post_json(&format!("edits/{edit_id}/discard"), &body)
                .await
        })
    }

    fn set_group_severity(&self, req: GroupSeverityReq) -> SourceFuture<'_, GroupSeverityRecorded> {
        Box::pin(async move { self.post_json("edits/group-severity", &req).await })
    }

    fn discard_edit_group<'a>(&'a self, group: &'a str) -> SourceFuture<'a, EditGroupDiscarded> {
        Box::pin(async move {
            let body = camerata_api_types::edits::DiscardReq::default();
            self.post_json(&format!("edits/groups/{group}/discard"), &body)
                .await
        })
    }

    fn reapply_edit<'a>(&'a self, edit_id: &'a str) -> SourceFuture<'a, EditRecorded> {
        Box::pin(async move {
            let body = camerata_api_types::edits::ReapplyReq::default();
            self.post_json(&format!("edits/{edit_id}/reapply"), &body)
                .await
        })
    }

    fn add_finding(&self, req: AddFindingReq) -> SourceFuture<'_, FindingAdded> {
        Box::pin(async move { self.post_json("added-findings", &req).await })
    }

    fn post_check(&self, req: NewCheckReq) -> SourceFuture<'_, CheckRecorded> {
        Box::pin(async move { self.post_json("checks", &req).await })
    }

    fn answer_check(&self, req: AnswerCheckReq) -> SourceFuture<'_, AnswerRecorded> {
        Box::pin(async move { self.post_json("checks/answer", &req).await })
    }

    fn undo_checks(&self, req: ChecksReq) -> SourceFuture<'_, ChecksDone> {
        Box::pin(async move { self.post_json("checks/undo", &req).await })
    }

    fn finish_checks(&self, req: ChecksReq) -> SourceFuture<'_, ChecksDone> {
        Box::pin(async move { self.post_json("checks/finish", &req).await })
    }

    fn use_check_again(&self, req: UseCheckAgainReq) -> SourceFuture<'_, CheckRecorded> {
        Box::pin(async move { self.post_json("checks/use-again", &req).await })
    }

    fn client_ack<'a>(
        &'a self,
        decision_id: &'a str,
        req: ClientAckReq,
    ) -> SourceFuture<'a, ClientAckRecorded> {
        Box::pin(async move {
            self.post_json(&format!("decisions/{decision_id}/client-ack"), &req)
                .await
        })
    }

    fn preview_budget(
        &self,
        req: EscalationBudgetReq,
    ) -> SourceFuture<'_, EscalationBudgetOutcome> {
        Box::pin(async move { self.post_json("escalation-budget/preview", &req).await })
    }

    fn apply_budget(&self, req: EscalationBudgetReq) -> SourceFuture<'_, EscalationBudgetOutcome> {
        Box::pin(async move { self.post_json("escalation-budget", &req).await })
    }

    fn set_sample_size(&self, sample_size_per_run: usize) -> SourceFuture<'_, SampleSizeResp> {
        Box::pin(async move {
            self.post_json(
                "sample-size",
                &SampleSizeReq {
                    sample_size_per_run,
                },
            )
            .await
        })
    }

    fn set_stage_model<'a>(&'a self, step: &'a str, model: &'a str) -> SourceFuture<'a, ()> {
        Box::pin(async move {
            // The step-models route answers 200 with `{ ok: false, message }` for a refusal
            // (an unknown step, a blank model), so the body decides, not the status.
            let reply: serde_json::Value = self
                .post_json(
                    "step-models",
                    &serde_json::json!({ "step": step, "model": model }),
                )
                .await?;
            step_models_outcome(&reply)
        })
    }

    fn post_engine_verdict<'a>(
        &'a self,
        key: &'a str,
        req: EngineCheckVerdictReq,
    ) -> SourceFuture<'a, EngineCheckVerdict> {
        Box::pin(async move {
            // A site key holds NUL bytes and slashes: one percent-encoded path segment.
            let segment = camerata_ui_core::engine_check::path_segment(key);
            self.post_json(&format!("review/engine-check/{segment}"), &req)
                .await
        })
    }

    fn set_needed_me<'a>(
        &'a self,
        decision_id: &'a str,
        needed_me: bool,
    ) -> SourceFuture<'a, Decision> {
        Box::pin(async move {
            self.post_json(
                &format!("decisions/{decision_id}/needed-me"),
                &NeededMeReq { needed_me },
            )
            .await
        })
    }
}

/// The step-models route's reply as a result: `Ok` when `ok` is true, else its own message.
pub(crate) fn step_models_outcome(reply: &serde_json::Value) -> Result<(), ReviewSourceError> {
    if reply.get("ok").and_then(serde_json::Value::as_bool) == Some(true) {
        return Ok(());
    }
    Err(ReviewSourceError::refused(
        reply
            .get("message")
            .and_then(serde_json::Value::as_str)
            .filter(|m| !m.is_empty())
            .unwrap_or("The model was not saved.")
            .to_string(),
    ))
}

// ── The fake write side ───────────────────────────────────────────────────────────────────

/// What a [`RecordingWrites`] was asked to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Written {
    Decision(NewDecisionReq),
    Revoke(String),
    /// Everything on the row of the decision, taken back in one write.
    RevokeRow(String),
    Edit(NewEditReq),
    /// A budget preview (writes nothing on the server).
    PreviewBudget(EscalationBudgetReq),
    ApplyBudget(EscalationBudgetReq),
    SampleSize(usize),
    /// A stage's model, as (step key, model id).
    StageModel(String, String),
    /// The edit with this id was discarded.
    DiscardEdit(String),
    /// One severity for rows of a group.
    GroupSeverity(GroupSeverityReq),
    /// The edits of that write were discarded, by its id.
    DiscardEditGroup(String),
    /// The stale edit with this id was reapplied.
    ReapplyEdit(String),
    /// A finding was added.
    AddFinding(AddFindingReq),
    /// The decision with this id was acknowledged by the client.
    ClientAck(String, ClientAckReq),
    /// An Engine Check verdict, as (site key, request).
    EngineVerdict(String, EngineCheckVerdictReq),
    /// The Needed me flag, as (decision id, value).
    NeededMe(String, bool),
    /// The group decision with this id was applied to the rows that kept their own decision.
    ApplyToKept(String, Vec<KeptRow>),
    /// A check with its severity and its Confirmed.
    Check(Box<NewCheckReq>),
    CheckAnswer(AnswerCheckReq),
    UndoChecks(ChecksReq),
    FinishChecks(ChecksReq),
    UseCheckAgain(Box<UseCheckAgainReq>),
}

/// A write side that records what it is given and answers with a made-up record. For tests and
/// the gallery; it never reaches a server.
#[derive(Default)]
pub struct RecordingWrites {
    pub log: RefCell<Vec<Written>>,
    /// When set, every write is refused with this message.
    pub refuse: RefCell<Option<String>>,
    /// When set, every write after this many have been logged is refused (a later write of one
    /// commit fails after an earlier one went through).
    pub refuse_after: RefCell<Option<usize>>,
    /// The words of the `refuse_after` refusal; "The place was refused." when unset.
    pub refuse_after_message: RefCell<Option<String>>,
    /// The one write that comes after this many have been logged is refused, and those after it go
    /// through again (what a commit does about its earlier writes).
    pub refuse_one_after: Cell<Option<usize>>,
    /// The rows a group decision it records says kept their own decision.
    pub kept_own: RefCell<Vec<String>>,
    /// How many rows a group decision it records says replaced a stale decision (#798). A site
    /// decision answers with the link its request named, as the server does.
    pub replaced: RefCell<usize>,
    /// The answers to a decision, an undo, an edit and an Engine Check answer wait for as long as
    /// this is set.
    pub held_back: Cell<bool>,
    /// No write is answered.
    pub away: Cell<bool>,
    /// The write that `refuse_after` stops gets no answer, instead of a refusal.
    pub away_after: Cell<bool>,
}

impl RecordingWrites {
    /// `answer`, once the answers are not held back any more.
    fn in_time<T>(&self, answer: Result<T, ReviewSourceError>) -> SourceFuture<'_, T>
    where
        T: 'static,
    {
        Box::pin(async move {
            while self.held_back.get() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            answer
        })
    }

    fn refused(&self) -> Option<ReviewSourceError> {
        if self.away.get() {
            return Some(ReviewSourceError::unanswered("The server is away."));
        }
        if let Some(m) = self.refuse.borrow().as_ref() {
            return Some(ReviewSourceError::refused(m.clone()));
        }
        if self.refuse_one_after.get() == Some(self.log.borrow().len()) {
            self.refuse_one_after.set(None);
            return Some(ReviewSourceError::refused("This write was refused."));
        }
        self.refuse_after
            .borrow()
            .filter(|n| self.log.borrow().len() >= *n)
            .map(|_| {
                if self.away_after.get() {
                    return ReviewSourceError::unanswered("The server is away.");
                }
                ReviewSourceError::refused(
                    self.refuse_after_message
                        .borrow()
                        .clone()
                        .unwrap_or_else(|| "The place was refused.".to_string()),
                )
            })
    }

    fn taken_back(
        &self,
        decision_id: &str,
        as_written: fn(String) -> Written,
    ) -> SourceFuture<'_, RevokeResp> {
        let id = decision_id.to_string();
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                self.log.borrow_mut().push(as_written(id.clone()));
                Ok(RevokeResp {
                    revoked: vec![id],
                    revoked_at: "2026-11-04T09:00:05Z".to_string(),
                    decided_since: Vec::new(),
                })
            }
        };
        self.in_time(result)
    }

    /// Log `written` and answer `done`, unless this write is refused.
    fn recorded<T: 'static>(&self, written: Written, done: T) -> SourceFuture<'_, T> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                self.log.borrow_mut().push(written);
                Ok(done)
            }
        };
        self.in_time(result)
    }

    /// The answer to a check: one check for a row, two for a group.
    fn check_recorded(
        &self,
        written: Written,
        req: &NewDecisionReq,
    ) -> SourceFuture<'_, CheckRecorded> {
        let decision = Decision {
            id: self.next_id(),
            key: req.key.clone(),
            state: req.state.clone(),
            reason: req.reason.clone(),
            scope: req.scope.clone(),
            applies_to: Vec::new(),
            except: req.except.clone(),
            inherited_from: None,
            decided_by: "reviewer".to_string(),
            decided_at: "2026-11-04T09:00:00Z".to_string(),
            run_id: req.run_id.clone(),
            engine_version: "0.0.0-test".to_string(),
            needed_me: None,
            sample_verdict: None,
            confirmed_by_client: None,
            revoked_at: None,
            ruling_scope: None,
            kept_own: self.kept_own.borrow().clone(),
            replaces: req.replaces.clone(),
        };
        let checks = match req.scope {
            camerata_api_types::decisions::Scope::Site => vec!["chk-000001".to_string()],
            camerata_api_types::decisions::Scope::Node(_) => {
                vec![
                    "chk-000001.00000".to_string(),
                    "chk-000001.00001".to_string(),
                ]
            }
        };
        let recorded = DecisionRecorded {
            decision,
            inherited_count: 0,
            replaced: 0,
            kept: Vec::new(),
        };
        self.recorded(written, CheckRecorded { checks, recorded })
    }

    fn next_id(&self) -> String {
        format!("dec-{:06}", self.log.borrow().len() + 1)
    }
}

impl ReviewWrites for RecordingWrites {
    fn post_decision(&self, req: NewDecisionReq) -> SourceFuture<'_, DecisionRecorded> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                let id = self.next_id();
                let decision = Decision {
                    ruling_scope: None,
                    id,
                    key: req.key.clone(),
                    state: req.state.clone(),
                    reason: req.reason.clone(),
                    scope: req.scope.clone(),
                    applies_to: Vec::new(),
                    except: req.except.clone(),
                    inherited_from: None,
                    decided_by: "reviewer".to_string(),
                    decided_at: "2026-11-04T09:00:00Z".to_string(),
                    run_id: req.run_id.clone(),
                    engine_version: "0.0.0-test".to_string(),
                    needed_me: req.needed_me,
                    sample_verdict: None,
                    confirmed_by_client: None,
                    kept_own: self.kept_own.borrow().clone(),
                    replaces: req.replaces.clone(),
                    revoked_at: None,
                };
                let replaced = match req.scope {
                    camerata_api_types::decisions::Scope::Site => {
                        usize::from(req.replaces.is_some())
                    }
                    camerata_api_types::decisions::Scope::Node(_) => *self.replaced.borrow(),
                };
                self.log.borrow_mut().push(Written::Decision(req));
                Ok(DecisionRecorded {
                    replaced,
                    decision,
                    inherited_count: 0,
                    kept: Vec::new(),
                })
            }
        };
        self.in_time(result)
    }

    fn post_check(&self, req: NewCheckReq) -> SourceFuture<'_, CheckRecorded> {
        let decision = req.decision.clone();
        self.check_recorded(Written::Check(Box::new(req)), &decision)
    }

    fn use_check_again(&self, req: UseCheckAgainReq) -> SourceFuture<'_, CheckRecorded> {
        let decision = req.decision.clone();
        self.check_recorded(Written::UseCheckAgain(Box::new(req)), &decision)
    }

    fn answer_check(&self, req: AnswerCheckReq) -> SourceFuture<'_, AnswerRecorded> {
        let done = AnswerRecorded {
            checks: req.checks.clone(),
            result: camerata_api_types::checks::CheckResult::Medium,
        };
        self.recorded(Written::CheckAnswer(req), done)
    }

    fn undo_checks(&self, req: ChecksReq) -> SourceFuture<'_, ChecksDone> {
        let checks = req.checks.clone();
        self.recorded(Written::UndoChecks(req), ChecksDone { checks })
    }

    fn finish_checks(&self, req: ChecksReq) -> SourceFuture<'_, ChecksDone> {
        let checks = req.checks.clone();
        self.recorded(Written::FinishChecks(req), ChecksDone { checks })
    }

    fn apply_to_kept<'a>(
        &'a self,
        decision_id: &'a str,
        seen: Vec<KeptRow>,
    ) -> SourceFuture<'a, usize> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                let applied = std::mem::take(&mut *self.kept_own.borrow_mut());
                self.log
                    .borrow_mut()
                    .push(Written::ApplyToKept(decision_id.to_string(), seen));
                Ok(applied.len())
            }
        };
        self.in_time(result)
    }

    fn revoke_decision<'a>(&'a self, decision_id: &'a str) -> SourceFuture<'a, RevokeResp> {
        self.taken_back(decision_id, Written::Revoke)
    }

    fn revoke_row<'a>(&'a self, decision_id: &'a str) -> SourceFuture<'a, RevokeResp> {
        self.taken_back(decision_id, Written::RevokeRow)
    }

    fn post_edit(&self, req: NewEditReq) -> SourceFuture<'_, EditRecorded> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                let edit = Edit {
                    id: format!("edit-{:06}", self.log.borrow().len() + 1),
                    key: req.key.clone(),
                    field: req.field,
                    old: String::new(),
                    new: req.new.clone(),
                    reason: req.reason.clone(),
                    by: "reviewer".to_string(),
                    at: "2026-11-04T09:00:00Z".to_string(),
                    run_id: req.run_id.clone(),
                    fingerprint_at_edit: String::new(),
                    stale: false,
                    discarded_at: None,
                    reapplied_from: None,
                    group: None,
                    group_node: None,
                };
                self.log.borrow_mut().push(Written::Edit(req));
                Ok(EditRecorded { edit })
            }
        };
        self.in_time(result)
    }

    fn discard_edit<'a>(&'a self, edit_id: &'a str) -> SourceFuture<'a, EditDiscarded> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                self.log
                    .borrow_mut()
                    .push(Written::DiscardEdit(edit_id.to_string()));
                Ok(EditDiscarded {
                    edit: Edit {
                        discarded_at: Some("2026-11-04T09:00:05Z".to_string()),
                        ..a_made_up_edit(edit_id)
                    },
                })
            }
        };
        Box::pin(std::future::ready(result))
    }

    fn set_group_severity(&self, req: GroupSeverityReq) -> SourceFuture<'_, GroupSeverityRecorded> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                let edits = req.rows.iter().map(|row| Edit {
                    key: row.key.clone(),
                    field: EditField::Severity,
                    old: row.severity.clone(),
                    new: req.severity.clone(),
                    reason: req.reason.clone(),
                    ..a_made_up_edit(&format!("edit-of-{}", row.key))
                });
                let done = GroupSeverityRecorded {
                    group: format!("group-{:06}", self.log.borrow().len() + 1),
                    edits: edits.collect(),
                };
                self.log.borrow_mut().push(Written::GroupSeverity(req));
                Ok(done)
            }
        };
        self.in_time(result)
    }

    fn discard_edit_group<'a>(&'a self, group: &'a str) -> SourceFuture<'a, EditGroupDiscarded> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                let undone = Written::DiscardEditGroup(group.to_string());
                self.log.borrow_mut().push(undone);
                Ok(EditGroupDiscarded {
                    edits: Vec::new(),
                    edited_since: Vec::new(),
                })
            }
        };
        self.in_time(result)
    }

    fn reapply_edit<'a>(&'a self, edit_id: &'a str) -> SourceFuture<'a, EditRecorded> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                let new_id = format!("edit-{:06}", self.log.borrow().len() + 1);
                self.log
                    .borrow_mut()
                    .push(Written::ReapplyEdit(edit_id.to_string()));
                Ok(EditRecorded {
                    edit: Edit {
                        reapplied_from: Some(edit_id.to_string()),
                        group: None,
                        group_node: None,
                        ..a_made_up_edit(&new_id)
                    },
                })
            }
        };
        Box::pin(std::future::ready(result))
    }

    fn add_finding(&self, req: AddFindingReq) -> SourceFuture<'_, FindingAdded> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                let key = format!("added-{:06}", self.log.borrow().len() + 1);
                self.log.borrow_mut().push(Written::AddFinding(req));
                Ok(FindingAdded {
                    key,
                    evidence_verified: true,
                    evidence_note: String::new(),
                })
            }
        };
        Box::pin(std::future::ready(result))
    }

    fn client_ack<'a>(
        &'a self,
        decision_id: &'a str,
        req: ClientAckReq,
    ) -> SourceFuture<'a, ClientAckRecorded> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                let decision = Decision {
                    ruling_scope: None,
                    id: decision_id.to_string(),
                    key: "k".to_string(),
                    state: DecisionState::Ignored,
                    reason: String::new(),
                    scope: camerata_api_types::decisions::Scope::Site,
                    applies_to: Vec::new(),
                    except: Vec::new(),
                    inherited_from: None,
                    decided_by: "reviewer".to_string(),
                    decided_at: "2026-11-04T09:00:00Z".to_string(),
                    run_id: String::new(),
                    engine_version: "0.0.0-test".to_string(),
                    needed_me: None,
                    sample_verdict: None,
                    confirmed_by_client: Some(camerata_api_types::decisions::ClientAck {
                        by: req.by.clone(),
                        at: "2026-11-05T10:00:00Z".to_string(),
                        note: req.note.clone(),
                    }),
                    revoked_at: None,
                    kept_own: Vec::new(),
                    replaces: None,
                };
                self.log
                    .borrow_mut()
                    .push(Written::ClientAck(decision_id.to_string(), req));
                Ok(ClientAckRecorded {
                    decision,
                    also_acknowledged: 0,
                })
            }
        };
        Box::pin(std::future::ready(result))
    }

    fn preview_budget(
        &self,
        req: EscalationBudgetReq,
    ) -> SourceFuture<'_, EscalationBudgetOutcome> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                self.log.borrow_mut().push(Written::PreviewBudget(req));
                Ok(unchanged_outcome(false))
            }
        };
        Box::pin(std::future::ready(result))
    }

    fn apply_budget(&self, req: EscalationBudgetReq) -> SourceFuture<'_, EscalationBudgetOutcome> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                self.log.borrow_mut().push(Written::ApplyBudget(req));
                Ok(unchanged_outcome(true))
            }
        };
        Box::pin(std::future::ready(result))
    }

    fn set_sample_size(&self, sample_size_per_run: usize) -> SourceFuture<'_, SampleSizeResp> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                self.log
                    .borrow_mut()
                    .push(Written::SampleSize(sample_size_per_run));
                Ok(SampleSizeResp {
                    sample_size_per_run,
                    lane_off: sample_size_per_run == 0,
                })
            }
        };
        Box::pin(std::future::ready(result))
    }

    fn set_stage_model<'a>(&'a self, step: &'a str, model: &'a str) -> SourceFuture<'a, ()> {
        let result = match self.refused() {
            Some(e) => Err(e),
            None => {
                self.log
                    .borrow_mut()
                    .push(Written::StageModel(step.to_string(), model.to_string()));
                Ok(())
            }
        };
        Box::pin(std::future::ready(result))
    }

    fn post_engine_verdict<'a>(
        &'a self,
        key: &'a str,
        req: EngineCheckVerdictReq,
    ) -> SourceFuture<'a, EngineCheckVerdict> {
        self.in_time(self.engine_verdict(key, req))
    }

    fn set_needed_me<'a>(
        &'a self,
        decision_id: &'a str,
        needed_me: bool,
    ) -> SourceFuture<'a, Decision> {
        Box::pin(std::future::ready(self.needed_me(decision_id, needed_me)))
    }
}

impl RecordingWrites {
    fn engine_verdict(
        &self,
        key: &str,
        req: EngineCheckVerdictReq,
    ) -> Result<EngineCheckVerdict, ReviewSourceError> {
        if let Some(e) = self.refused() {
            return Err(e);
        }
        let verdict = EngineCheckVerdict {
            key: key.to_string(),
            run_id: "insp-1".to_string(),
            right: req.right,
            wrong: req.wrong,
            correction: req.correction.clone(),
            by: "reviewer".to_string(),
            at: "2026-11-04T09:00:00Z".to_string(),
            carried_from: None,
        };
        self.log
            .borrow_mut()
            .push(Written::EngineVerdict(key.to_string(), req));
        Ok(verdict)
    }

    fn needed_me(&self, decision_id: &str, needed_me: bool) -> Result<Decision, ReviewSourceError> {
        if let Some(e) = self.refused() {
            return Err(e);
        }
        self.log
            .borrow_mut()
            .push(Written::NeededMe(decision_id.to_string(), needed_me));
        Ok(Decision {
            ruling_scope: None,
            id: decision_id.to_string(),
            key: String::new(),
            state: DecisionState::Confirmed,
            reason: String::new(),
            scope: camerata_api_types::decisions::Scope::Site,
            applies_to: Vec::new(),
            except: Vec::new(),
            inherited_from: None,
            decided_by: "reviewer".to_string(),
            decided_at: "2026-11-04T09:00:00Z".to_string(),
            run_id: "insp-1".to_string(),
            engine_version: "0.0.0-test".to_string(),
            needed_me: Some(needed_me),
            sample_verdict: None,
            confirmed_by_client: None,
            kept_own: Vec::new(),
            replaces: None,
            revoked_at: None,
        })
    }
}

/// An edit the recording side answers with: nothing about it is real but its id.
fn a_made_up_edit(id: &str) -> Edit {
    Edit {
        id: id.to_string(),
        key: "k".to_string(),
        field: camerata_api_types::edits::EditField::Headline,
        old: String::new(),
        new: String::new(),
        reason: String::new(),
        by: "reviewer".to_string(),
        at: "2026-11-04T09:00:00Z".to_string(),
        run_id: String::new(),
        fingerprint_at_edit: String::new(),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

/// A recorded budget write's answer: the line did not move.
fn unchanged_outcome(applied: bool) -> EscalationBudgetOutcome {
    let line = camerata_api_types::review::EscalationBudget::default();
    EscalationBudgetOutcome {
        applied,
        before: line,
        after: line,
        moved_above: 0,
        moved_below: 0,
    }
}

// ── Reads of a node ───────────────────────────────────────────────────────────────────────

/// One page of one node, as a [`SitesRequest`] asks for it.
pub async fn fetch_page(
    source: &dyn ReviewSource,
    req: &SitesRequest,
) -> Result<SitesPage, ReviewSourceError> {
    source
        .sites_page(&req.node, req.cursor.as_deref(), req.limit)
        .await
}

/// Every site of `node`, read a page at a time ([`SITES_PAGE_SIZE`] each), for a batch plan. The
/// rows are used to work out the plan and dropped; the tree does not keep them. `on_page` is told
/// how many sites have been read, so the prompt can say so.
pub async fn read_all_sites(
    source: &dyn ReviewSource,
    node: &str,
    mut on_page: impl FnMut(usize, usize),
) -> Result<Vec<SiteRow>, ReviewSourceError> {
    let mut rows: Vec<SiteRow> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = source
            .sites_page(node, cursor.as_deref(), SITES_PAGE_SIZE)
            .await?;
        rows.extend(page.rows);
        on_page(rows.len(), page.total);
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => return Ok(rows),
        }
    }
}

/// The decision state a record carries, as a label for a toast.
pub fn recorded_label(recorded: &DecisionRecorded) -> &'static str {
    match recorded.decision.state {
        DecisionState::Confirmed => "confirmed",
        DecisionState::Ignored => "ignored",
        DecisionState::FalsePositive => "marked false positive",
        DecisionState::TechDebtNow | DecisionState::TechDebtLater => "saved as tech debt",
        DecisionState::MergedInto(_) => "merged",
        DecisionState::EngineRestored => "put back",
    }
}

#[cfg(test)]
mod tests;
