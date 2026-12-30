//! The edit routes (design section 5):
//!
//! - `GET /api/projects/:id/edits`: every edit, and the ones that are stale on the latest run.
//! - `POST /api/projects/:id/edits`: one edit of one field of one site.
//! - `POST /api/projects/:id/edits/split`: move sites to a sub-group of their own.
//! - `POST /api/projects/:id/edits/group-severity` and `.../edits/groups/:group_id/discard`: one
//!   severity for the rows of a group, and its undo.
//! - `POST /api/projects/:id/edits/:edit_id/reapply` and `.../discard`: what a stale edit offers.
//! - `GET` and `POST /api/projects/:id/client-texts`: a text that sounds like a certificate, changed or accepted.
//! - `POST /api/projects/:id/added-findings`: a finding the engine missed.
//! - `POST /api/projects/:id/merge`: merge one site into another (a decision with a reason).
//! - `POST /api/projects/:id/decisions/:decision_id/client-ack`: the client accepted an Ignored
//!   finding (design 5.4).
//! - `GET /api/projects/:id/reviewed-report`: the latest inspection with the overlay applied, which
//!   is what the review screen shows.
//!
//! Request and response types are in `camerata_api_types::edits`, shared with the UI. A damaged
//! edit file or decision file answers 503 `store_corrupt` on every route and is never replaced.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use camerata_api_types::decisions::{DecisionState, NewDecisionReq, Scope};
use camerata_api_types::edits::{
    AddFindingReq, ClientAckRecorded, ClientAckReq, DiscardReq, Edit, EditDiscarded, EditError,
    EditField, EditRecorded, EditsResp, FindingAdded, GroupSeverityReq, MergeReq, NewEditReq,
    ReapplyReq, SplitRecorded, SplitReq, StaleEditView,
};
use camerata_api_types::review_view::{ClientTextsRecorded, ClientTextsReq};

use super::{added_finding_from_request, EditCtx, EditDraft, EditStoreError, DEFAULT_EDITOR};
use crate::decisions::restored_keys_of;
use crate::inspections::InspectionEntry;
use crate::onboard::{Finding, ScanReport, SealedReport};
use crate::report_export::overlay::current_value;
use crate::report_export::{apply_overlay_under_rules, re_mark_line, ReviewedReport};
use crate::served_inspection::{served, writable, InspectionQuery};
use crate::AppState;

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn refusal(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(EditError {
            ok: false,
            code: code.to_string(),
            message: message.into(),
        }),
    )
        .into_response()
}

pub(super) fn status_of(e: &EditStoreError) -> StatusCode {
    match e {
        EditStoreError::ReasonRequired(_)
        | EditStoreError::KeyRequired
        | EditStoreError::InvalidValue(_)
        | EditStoreError::NoChange
        | EditStoreError::AddedFindingIncomplete(_) => StatusCode::UNPROCESSABLE_ENTITY,
        EditStoreError::NotFound(_) => StatusCode::NOT_FOUND,
        EditStoreError::AlreadyDiscarded(_) | EditStoreError::EditedMeanwhile => {
            StatusCode::CONFLICT
        }
        EditStoreError::Persist(_) => StatusCode::INTERNAL_SERVER_ERROR,
        EditStoreError::Corrupt => StatusCode::SERVICE_UNAVAILABLE,
    }
}

pub(crate) fn store_refusal(e: &EditStoreError) -> Response {
    refusal(status_of(e), e.code(), e.to_string())
}

/// The 503 every edit route answers for a project whose edit file (or decision file) was damaged.
pub(crate) fn corrupt_response() -> Response {
    refusal(
        StatusCode::SERVICE_UNAVAILABLE,
        "store_corrupt",
        "The edit file for this project is damaged and was moved aside (it is kept with a \
         .corrupt ending). Edits are not loaded and nothing will be written over it. Restore the \
         file, then restart.",
    )
}

fn no_inspection() -> Response {
    refusal(
        StatusCode::CONFLICT,
        "no_inspection",
        "This project has no completed inspection to edit. Run an audit first.",
    )
}

/// The checks every route starts with: the project exists and neither store is damaged.
#[allow(clippy::result_large_err)]
fn guard(state: &AppState, id: &str) -> Result<(), Response> {
    if state.projects.get(id).is_none() {
        return Err(refusal(
            StatusCode::NOT_FOUND,
            "no_project",
            "no such project",
        ));
    }
    if state.edits.is_corrupt(id) {
        return Err(corrupt_response());
    }
    if state.decisions.is_corrupt(id) {
        return Err(crate::decisions::routes::corrupt_response());
    }
    if state.checks.is_corrupt(id) {
        return Err(crate::checks::routes::corrupt_response());
    }
    Ok(())
}

/// The latest inspection sealed with the project's restores, and the overlay over it, worked out
/// from the stores now. A route a screen waits for reads the kept one
/// ([`crate::kept_review::review`]), which is built from the same two steps.
pub(crate) fn review_of(
    state: &AppState,
    id: &str,
    latest: &InspectionEntry,
) -> (SealedReport, ReviewedReport) {
    let restored = restored_keys_of(&state.decisions.active(id));
    let rules = crate::export_rules::rules_for_review(state, id, latest.report.run_id.as_deref());
    let settings = state.projects.get(id).map(|p| p.review);
    let sealed = sealed_with_line(
        latest.report.clone(),
        &restored,
        settings.as_ref(),
        rules.as_ref(),
    );
    let reviewed = overlay_of(state, id, &latest.id, &sealed, rules.as_ref());
    (sealed, reviewed)
}

/// `report` sealed with the reviewer's restores, the line the project's settings give now (the
/// same one the exports ship) marked on it. The part of a review a decision does not change.
pub(crate) fn sealed_with_line(
    report: ScanReport,
    restored: &crate::engine_discard::RestoredKeys,
    settings: Option<&camerata_api_types::project::ReviewSettings>,
    rules: Option<&camerata_rules::RuleSet>,
) -> SealedReport {
    let mut sealed = report.seal_with_restored(restored);
    if let Some(settings) = settings {
        sealed = re_mark_line(&sealed, settings, rules);
    }
    // A report saved before the convention model gets its records from what it has (section 9).
    sealed.overlaid(crate::conventions::upgrade)
}

/// The reviewer's work as the stores hold it now, laid over `sealed`, the inspection `inspection`,
/// which ran with `rules`.
pub(crate) fn overlay_of(
    state: &AppState,
    id: &str,
    inspection: &str,
    sealed: &SealedReport,
    rules: Option<&camerata_rules::RuleSet>,
) -> ReviewedReport {
    let edits = state.edits.list(id);
    overlay_with(state, id, inspection, sealed, rules, &edits)
}

/// [`overlay_of`] with `edits` in the place of the stored ones.
pub(super) fn overlay_with(
    state: &AppState,
    id: &str,
    inspection: &str,
    sealed: &SealedReport,
    rules: Option<&camerata_rules::RuleSet>,
    edits: &[Edit],
) -> ReviewedReport {
    let texts = state.edits.client_texts(id);
    let reviewed = apply_overlay_under_rules(
        sealed,
        &crate::client_wording::with_client_reasons(state.decisions.list(id), &texts),
        edits,
        &state.edits.added(id),
        &crate::conventions::rulings_ever_for_run(&state.decisions.standards(id), inspection),
        rules,
    )
    .with_group_severities(inspection, edits)
    .with_engine_check(
        state
            .engine_check
            .evidence_for(id, inspection, state.edits.active(id)),
    )
    .with_checks(&state.checks.list(id));
    // The holds the export re-check recorded, so the screen shows what the export refuses. They
    // are the latest inspection's: an earlier one is shown without them.
    let latest = state.inspections.named(id, None);
    let reviewed = if latest.is_some_and(|latest| latest.id == inspection) {
        reviewed.with_recheck_holds(&state.recheck_holds().get(id))
    } else {
        reviewed
    };
    reviewed.with_client_texts(&texts)
}

/// The row with `key` in the latest inspection as the engine sealed it (the fingerprint an edit
/// is made against is the sealed row's), and the same row with the overlay applied.
pub(crate) fn rows_of<'a>(
    sealed: &'a SealedReport,
    reviewed: &'a ReviewedReport,
    key: &str,
) -> Option<(&'a Finding, &'a Finding)> {
    let reviewed_row = reviewed
        .report()
        .findings
        .iter()
        .find(|f| f.site_key == key)?;
    // An added finding has no sealed row: it is its own.
    let sealed_row = sealed
        .findings
        .iter()
        .find(|f| f.site_key == key)
        .unwrap_or(reviewed_row);
    Some((sealed_row, reviewed_row))
}

pub(crate) fn draft_for(
    sealed_row: &Finding,
    reviewed_row: &Finding,
    field: EditField,
    new: &str,
    reason: &str,
    by: &str,
    run_id: &str,
) -> EditDraft {
    EditDraft {
        key: sealed_row.site_key.clone(),
        field,
        old: current_value(reviewed_row, field),
        new: new.trim().to_string(),
        reason: reason.to_string(),
        by: by.to_string(),
        run_id: run_id.to_string(),
        fingerprint: camerata_api_types::fingerprint::fingerprint(
            &sealed_row.rule_id,
            &sealed_row.snippet,
        ),
    }
}

/// The text of a tree node that `field` edits: its summary, or one of its two client reasons.
fn node_text(node: &crate::review_tree::TreeNode, field: EditField) -> String {
    match field {
        EditField::WhyBusiness => node.why_business.clone(),
        EditField::WhyTechnical => node.why_technical.clone(),
        _ => node.summary.clone(),
    }
    .unwrap_or_default()
}

/// The edit of a tree node's text (spec U4): the old value is the text the reviewed tree shows
/// now, and the fingerprint is the hash of the node field's base text in that tree before any
/// node text edit: the model's text for a sealed node, the split's own text for a node a split
/// made. A rerun that writes a different model text shows the edit as stale. `None` when that
/// tree has no such node.
fn node_draft_for(reviewed: &ReviewedReport, req: &NewEditReq) -> Option<EditDraft> {
    let key = req.key.trim();
    let shown = reviewed.report().tree.as_ref()?.node(key)?;
    let old = node_text(shown, req.field);
    let base = reviewed.node_base_text(key, req.field)?;
    Some(EditDraft {
        key: key.to_string(),
        field: req.field,
        old,
        new: req.new.trim().to_string(),
        reason: req.reason.clone(),
        by: req.by.clone(),
        run_id: req.run_id.clone(),
        fingerprint: crate::report_export::summary_fingerprint(base),
    })
}

/// The key `edit`'s site has in the latest run, when the engine found it moved.
fn moved_key(state: &AppState, id: &str, latest: &InspectionEntry, edit: &Edit) -> String {
    let Some(prev) = state
        .inspections
        .list(id)
        .into_iter()
        .find(|e| e.id == edit.run_id && e.id != latest.id)
    else {
        return String::new();
    };
    crate::review_tree::match_runs(&prev.report.findings, &latest.report.findings)
        .moved
        .into_iter()
        .find(|l| l.old_key == edit.key)
        .map(|l| l.new_key)
        .unwrap_or_default()
}

/// `GET /api/projects/:id/edits`.
pub(crate) async fn get_edits(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    let edits = state.edits.list(&id);
    // Which edits are stale against the inspection served (the latest without an id).
    let shown = match served(&state, &id, q.id()) {
        Ok(shown) => shown,
        Err(r) => return r,
    };
    let Some(shown) = shown else {
        return Json(EditsResp {
            edits,
            stale: Vec::new(),
            latest_run_id: String::new(),
        })
        .into_response();
    };
    let latest_run_id = state
        .inspections
        .latest(&id)
        .map(|e| e.id)
        .unwrap_or_default();
    let shown = shown.entry;
    let Some(review) = crate::kept_review::review(&state, &id, &shown.id) else {
        return no_inspection();
    };
    let reviewed = review.reviewed();
    let stale = reviewed
        .stale_edits()
        .iter()
        .map(|s| StaleEditView {
            current_key: moved_key(&state, &id, &shown, &s.edit),
            current_value: s.current_value.clone(),
            edit: s.edit.clone(),
        })
        .collect();
    Json(EditsResp {
        edits,
        stale,
        latest_run_id,
    })
    .into_response()
}

/// `POST /api/projects/:id/edits`.
pub(crate) async fn post_edit(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<NewEditReq>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    let Some(latest) = state.inspections.latest(&id) else {
        return no_inspection();
    };
    let Some(review) = crate::kept_review::review(&state, &id, &latest.id) else {
        return no_inspection();
    };
    let (sealed, reviewed) = (review.sealed(), review.reviewed());
    let draft = if req.field.is_node_scope() {
        // A summary is edited at its node: the key is a node id (spec U4).
        let Some(draft) = node_draft_for(reviewed, &req) else {
            return refusal(
                StatusCode::NOT_FOUND,
                "unknown_node",
                "This node is not in the latest inspection's tree.",
            );
        };
        draft
    } else {
        let Some((sealed_row, reviewed_row)) = rows_of(sealed, reviewed, req.key.trim()) else {
            return refusal(
                StatusCode::NOT_FOUND,
                "unknown_site",
                "This site is not in the latest inspection.",
            );
        };
        draft_for(
            sealed_row,
            reviewed_row,
            req.field,
            &req.new,
            &req.reason,
            &req.by,
            &req.run_id,
        )
    };
    let when = now();
    match state.edits.record_edit(
        &id,
        draft,
        EditCtx {
            run_id: &latest.id,
            now: &when,
        },
    ) {
        Ok(edit) => (StatusCode::OK, Json(EditRecorded { edit })).into_response(),
        Err(e) => store_refusal(&e),
    }
}

/// `GET /api/projects/:id/client-texts`: the texts of the inspection shown that would make a
/// client's file sound like a certificate and that the reviewer has not accepted.
pub(crate) async fn get_client_texts(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    let shown = match served(&state, &id, q.id()) {
        Ok(Some(shown)) => shown,
        Ok(None) => return no_inspection(),
        Err(r) => return r,
    };
    waiting_texts(&state, &id, &shown.entry.id)
}

fn waiting_texts(state: &AppState, id: &str, inspection: &str) -> Response {
    let Some(review) = crate::kept_review::review(state, id, inspection) else {
        return no_inspection();
    };
    Json(ClientTextsRecorded {
        words_to_change: crate::client_wording::words_to_change(review.reviewed()),
    })
    .into_response()
}

/// `POST /api/projects/:id/client-texts`: texts that would make a client's file sound like a
/// certificate, each changed or accepted by the reviewer ([`crate::client_wording`]). Answers the
/// texts still waiting.
pub(crate) async fn post_client_texts(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<ClientTextsReq>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    let Some(latest) = state.inspections.latest(&id) else {
        return no_inspection();
    };
    let when = now();
    let ctx = EditCtx {
        run_id: &latest.id,
        now: &when,
    };
    if let Err(e) = state
        .edits
        .record_client_texts(&id, &req.texts, &req.by, ctx)
    {
        return store_refusal(&e);
    }
    waiting_texts(&state, &id, &latest.id)
}

/// `POST /api/projects/:id/edits/split`.
pub(crate) async fn post_split(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<SplitReq>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    let Some(latest) = state.inspections.latest(&id) else {
        return no_inspection();
    };
    if req.keys.is_empty() {
        return refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "key_required",
            "A split names the sites to move.",
        );
    }
    let Some(review) = crate::kept_review::review(&state, &id, &latest.id) else {
        return no_inspection();
    };
    let (sealed, reviewed) = (review.sealed(), review.reviewed());
    let mut drafts = Vec::with_capacity(req.keys.len());
    for key in &req.keys {
        let Some((sealed_row, reviewed_row)) = rows_of(sealed, reviewed, key.trim()) else {
            return refusal(
                StatusCode::NOT_FOUND,
                "unknown_site",
                format!(
                    "The site {} is not in the latest inspection.",
                    key.replace('\u{0}', " ")
                ),
            );
        };
        drafts.push(draft_for(
            sealed_row,
            reviewed_row,
            EditField::Subgroup,
            &req.subgroup,
            &req.reason,
            &req.by,
            "",
        ));
    }
    let when = now();
    match state.edits.record_split(
        &id,
        drafts,
        EditCtx {
            run_id: &latest.id,
            now: &when,
        },
    ) {
        Ok(edits) => (StatusCode::OK, Json(SplitRecorded { edits })).into_response(),
        Err(e) => store_refusal(&e),
    }
}

/// Whether `edit` is a split whose sub-group carries a live node decision, so discarding it would
/// leave that decision under a node the tree no longer has.
fn split_carries_live_node_decision(state: &AppState, id: &str, edit: &Edit) -> bool {
    if edit.field != EditField::Subgroup || !edit.is_active() {
        return false;
    }
    let Some(latest) = state.inspections.latest(id) else {
        return false;
    };
    let (_, reviewed) = review_of(state, id, &latest);
    let Some(tree) = reviewed.report().tree.as_ref() else {
        return false;
    };
    use crate::report_export::overlay::splits::split_group_of;
    let Some(node_id) = split_group_of(tree, &edit.key, &edit.new) else {
        return false;
    };
    state
        .decisions
        .active(id)
        .iter()
        .any(|d| matches!(&d.scope, Scope::Node(node) if node == &node_id))
}

/// `POST /api/projects/:id/edits/group-severity`: [`super::group_severity::set`].
pub(crate) async fn post_group_severity(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<GroupSeverityReq>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    match super::group_severity::set(&state, &id, &req, &now()).await {
        Ok(done) => Json(done).into_response(),
        Err(e) => {
            let (status, code, message) = e.parts();
            refusal(status, code, message)
        }
    }
}

/// `POST /api/projects/:id/edits/groups/:group_id/discard`: the undo of the above.
pub(crate) async fn discard_group_severity(
    State(state): State<AppState>,
    Path((id, group)): Path<(String, String)>,
    Query(q): Query<InspectionQuery>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    match super::group_severity::take_back(&state, &id, &group, &now()) {
        Ok(done) => Json(done).into_response(),
        Err(why) => {
            let (status, code, mut words) = why.parts();
            if code == "already_discarded" {
                // A second press, or another window was first: nothing went wrong.
                words = "This severity was taken back already.".to_string();
            }
            refusal(status, code, words)
        }
    }
}

/// `POST /api/projects/:id/edits/:edit_id/discard`.
pub(crate) async fn discard_edit(
    State(state): State<AppState>,
    Path((id, edit_id)): Path<(String, String)>,
    Query(q): Query<InspectionQuery>,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    if !body.is_empty() {
        if let Err(e) = serde_json::from_slice::<DiscardReq>(&body) {
            return refusal(StatusCode::UNPROCESSABLE_ENTITY, "bad_body", e.to_string());
        }
    }
    if state
        .edits
        .list(&id)
        .into_iter()
        .find(|e| e.id == edit_id)
        .is_some_and(|edit| split_carries_live_node_decision(&state, &id, &edit))
    {
        return refusal(
            StatusCode::CONFLICT,
            "split_has_decision",
            "Undo the decision on this group first.",
        );
    }
    let now = now();
    let decided = super::group_severity::decided_since(&state, &id, |e| e.id == edit_id, &now);
    if !decided.is_empty() {
        let (status, code, words) = super::group_severity::Refused::DecidedSince(decided).parts();
        return refusal(status, code, words);
    }
    match state.edits.discard(&id, &edit_id, &now) {
        Ok(edit) => Json(EditDiscarded { edit }).into_response(),
        Err(e) => store_refusal(&e),
    }
}

/// `POST /api/projects/:id/edits/:edit_id/reapply`.
pub(crate) async fn reapply_edit(
    State(state): State<AppState>,
    Path((id, edit_id)): Path<(String, String)>,
    Query(q): Query<InspectionQuery>,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    let req: ReapplyReq = if body.is_empty() {
        ReapplyReq::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(r) => r,
            Err(e) => return refusal(StatusCode::UNPROCESSABLE_ENTITY, "bad_body", e.to_string()),
        }
    };
    let Some(latest) = state.inspections.latest(&id) else {
        return no_inspection();
    };
    let Some(old) = state.edits.list(&id).into_iter().find(|e| e.id == edit_id) else {
        return store_refusal(&EditStoreError::NotFound(edit_id));
    };
    if old.discarded_at.is_some() {
        return store_refusal(&EditStoreError::AlreadyDiscarded(edit_id));
    }
    let Some(review) = crate::kept_review::review(&state, &id, &latest.id) else {
        return no_inspection();
    };
    let (sealed, reviewed) = (review.sealed(), review.reviewed());
    if !reviewed.stale_edits().iter().any(|s| s.edit.id == old.id) {
        return refusal(
            StatusCode::CONFLICT,
            "not_stale",
            "This edit is not stale: it applies to its site as it is.",
        );
    }
    let target_key = if req.key.trim().is_empty() {
        moved_key(&state, &id, &latest, &old)
    } else {
        req.key.trim().to_string()
    };
    if target_key.is_empty() {
        return refusal(
            StatusCode::CONFLICT,
            "no_current_site",
            "The engine did not find where this site went. Name the site to reapply it to.",
        );
    }
    let Some((sealed_row, reviewed_row)) = rows_of(sealed, reviewed, &target_key) else {
        return refusal(
            StatusCode::NOT_FOUND,
            "unknown_site",
            "That site is not in the latest inspection.",
        );
    };
    let by = if req.by.trim().is_empty() {
        old.by.clone()
    } else {
        req.by
    };
    let draft = draft_for(
        sealed_row,
        reviewed_row,
        old.field,
        &old.new,
        &old.reason,
        &by,
        "",
    );
    let when = now();
    match state.edits.reapply(
        &id,
        &edit_id,
        draft,
        EditCtx {
            run_id: &latest.id,
            now: &when,
        },
    ) {
        Ok(edit) => (StatusCode::OK, Json(EditRecorded { edit })).into_response(),
        Err(e) => store_refusal(&e),
    }
}

/// The scanned text of `path` in `repo`, redacted the way the model saw it, for the evidence
/// check of a finding the reviewer adds. `None` when the source cannot be read (deleted, never
/// linked, or the file is not there): the check then holds the row.
pub(crate) async fn source_of(
    state: &AppState,
    project: &str,
    repo: &str,
    path: &str,
) -> Vec<(String, String)> {
    source_at(state, project, repo, path, None).await
}

/// [`source_of`] at the commit `sha` instead of the latest inspection's.
pub(crate) async fn source_at(
    state: &AppState,
    project: &str,
    repo: &str,
    path: &str,
    sha: Option<&str>,
) -> Vec<(String, String)> {
    use crate::client_source::read::{source_for_read, SourceRead};
    use crate::onboard::source_file::{read_bytes, Origin};
    let Ok(read) = source_for_read(state, Some(project), repo, sha).await else {
        return Vec::new();
    };
    // A file the project's exclusion list names is not read, not even to check a finding.
    if crate::onboard::scope::scope_for_read(state, Some(project)).excludes(repo, path) {
        return Vec::new();
    }
    let cap = 8 * 1024 * 1024;
    let bytes = match &read {
        SourceRead::Git { dir, sha, .. } => read_bytes(Origin::Git { dir, sha }, path, cap).await,
        SourceRead::WorkingTree { dir } => read_bytes(Origin::WorkingTree(dir), path, cap).await,
        SourceRead::Deleted { .. } | SourceRead::Unresolved { .. } => return Vec::new(),
    };
    let Ok(bytes) = bytes else {
        return Vec::new();
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return Vec::new();
    };
    crate::onboard::redact::files_for_model(&[(path.to_string(), text)])
}

/// `POST /api/projects/:id/added-findings`.
pub(crate) async fn post_added_finding(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<AddFindingReq>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    let Some(latest) = state.inspections.latest(&id) else {
        return no_inspection();
    };
    let files = source_of(&state, &id, req.repo.trim(), req.path.trim()).await;
    let when = now();
    let Some(review) = crate::kept_review::review(&state, &id, &latest.id) else {
        return no_inspection();
    };
    let reviewed = review.reviewed();
    let ctx = EditCtx {
        run_id: &latest.id,
        now: &when,
    };
    let (added, evidence) =
        match added_finding_from_request(&req, &reviewed.report().findings, &files, None, ctx) {
            Ok(done) => done,
            Err(e) => return store_refusal(&e),
        };
    match state.edits.add_finding(&id, added.clone()) {
        Ok(_) => (
            StatusCode::OK,
            Json(FindingAdded {
                key: added.finding.site_key,
                evidence_verified: evidence.verified,
                evidence_note: evidence.note,
            }),
        )
            .into_response(),
        Err(e) => store_refusal(&e),
    }
}

/// `POST /api/projects/:id/merge`.
pub(crate) async fn post_merge(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<MergeReq>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    let Some(latest) = state.inspections.latest(&id) else {
        return no_inspection();
    };
    let Some(review) = crate::kept_review::review(&state, &id, &latest.id) else {
        return no_inspection();
    };
    let (sealed, reviewed) = (review.sealed(), review.reviewed());
    for (what, key) in [
        ("merged away", req.key.trim()),
        ("merged into", req.target.trim()),
    ] {
        if rows_of(sealed, reviewed, key).is_none() {
            return refusal(
                StatusCode::NOT_FOUND,
                "unknown_site",
                format!("The site {what} is not in the latest inspection."),
            );
        }
    }
    // A merge is a decision on the row that is merged away, so it is written as every other one
    // is: over what its sender saw there, naming the stale decision it replaces (#798, #1713).
    let decision = NewDecisionReq {
        seen_severity: None,
        seen_decision: req.seen_decision.clone(),
        seen_members: None,
        replaces: req.replaces.clone(),
        ruling_scope: None,
        scope: Scope::Site,
        key: req.key.clone(),
        state: DecisionState::MergedInto(req.target.trim().to_string()),
        reason: req.reason.clone(),
        decided_by: if req.by.trim().is_empty() {
            DEFAULT_EDITOR.to_string()
        } else {
            req.by.clone()
        },
        needed_me: None,
        sample_verdict: None,
        except: Vec::new(),
        run_id: String::new(),
        decided_at: req.decided_at.clone(),
    };
    match crate::decisions::routes::write_site(&state, &id, &latest.id, &decision) {
        Ok(done) => (StatusCode::OK, Json(done.decision)).into_response(),
        Err(refused) => refused,
    }
}

/// `POST /api/projects/:id/decisions/:decision_id/client-ack`.
pub(crate) async fn client_ack(
    State(state): State<AppState>,
    Path((id, decision_id)): Path<(String, String)>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<ClientAckReq>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    // After delivery only: until a package has been handed over there is nothing for a client to
    // have accepted.
    if !state
        .inspections
        .list(&id)
        .iter()
        .any(|e| e.package.is_some())
    {
        return refusal(
            StatusCode::CONFLICT,
            "not_delivered",
            "No package has been delivered for this project yet, so there is nothing for the \
             client to acknowledge.",
        );
    }
    let ack = camerata_api_types::decisions::ClientAck {
        by: req.by,
        at: now(),
        note: req.note,
    };
    match state.decisions.ack_client(&id, &decision_id, ack) {
        Ok((decision, also_acknowledged)) => Json(ClientAckRecorded {
            decision,
            also_acknowledged,
        })
        .into_response(),
        Err(e) => crate::decisions::routes::refusal_of(&state, &id, &e),
    }
}

/// What the review screen shows of the latest inspection: the rows and the tree with the overlay
/// applied, and what the overlay did.
#[derive(Debug, serde::Serialize)]
pub struct ReviewedReportResp {
    pub run_id: String,
    pub findings: Vec<Finding>,
    pub tree: Option<crate::review_tree::ReviewTree>,
    /// Rows waiting for a ruling of their own: the rows the release gate refuses, from the one
    /// hold function ([`crate::release_gate::holds::hold_set`]), sorted.
    pub held: Vec<String>,
    pub applied_edit_ids: Vec<String>,
    pub stale: Vec<StaleEditView>,
    /// Findings the reviewer added whose key an engine row has since taken. Kept whole so the
    /// screen can offer to reapply them as edits or discard them.
    pub superseded: Vec<SupersededView>,
    pub merges: Vec<ReviewedMerge>,
}

/// One reviewer-added finding an engine row took the key of.
#[derive(Debug, serde::Serialize)]
pub struct SupersededView {
    pub added: super::AddedFinding,
    pub engine_key: String,
}

/// One merge, as the screen shows it.
#[derive(Debug, serde::Serialize)]
pub struct ReviewedMerge {
    pub key: String,
    pub target: String,
    pub reason: String,
}

/// `GET /api/projects/:id/reviewed-report`: the UI's inspection fetch. Every read of an
/// inspection for review goes through the overlay.
pub(crate) async fn get_reviewed_report(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
) -> Response {
    if let Err(r) = guard(&state, &id) {
        return r;
    }
    // The inspection served: the latest without an id (#790).
    let latest = match served(&state, &id, q.id()) {
        Ok(Some(shown)) => shown.entry,
        Ok(None) => return no_inspection(),
        Err(r) => return r,
    };
    let Some(review) = crate::kept_review::review(&state, &id, &latest.id) else {
        return no_inspection();
    };
    let reviewed = review.reviewed();
    let report = reviewed.report();
    let held: Vec<String> = crate::release_gate::holds::hold_set_with(reviewed, review.corpus())
        .awaiting_a_ruling
        .into_iter()
        .collect();
    Json(ReviewedReportResp {
        run_id: latest.id.clone(),
        findings: report.findings.clone(),
        tree: report.tree.clone(),
        held,
        applied_edit_ids: reviewed
            .applied_edits()
            .iter()
            .map(|a| a.id.clone())
            .collect(),
        stale: reviewed
            .stale_edits()
            .iter()
            .map(|s| StaleEditView {
                current_key: moved_key(&state, &id, &latest, &s.edit),
                current_value: s.current_value.clone(),
                edit: s.edit.clone(),
            })
            .collect(),
        superseded: reviewed
            .superseded()
            .iter()
            .map(|s| SupersededView {
                added: s.added.clone(),
                engine_key: s.engine_key.clone(),
            })
            .collect(),
        merges: reviewed
            .merges()
            .iter()
            .map(|m| ReviewedMerge {
                key: m.key.clone(),
                target: m.target.clone(),
                reason: m.reason.clone(),
            })
            .collect(),
    })
    .into_response()
}
