//! The decision routes (design 3.5 and 3.6):
//!
//! - `GET /api/projects/:id/decisions`: every record, and what they say about the latest
//!   inspection's sites.
//! - `POST /api/projects/:id/decisions`: one new decision (site or node scope), or the one-time
//!   migration of the UI draft's dispositions (`migrated_from_draft: true`).
//! - `POST /api/projects/:id/decisions/:decision_id/revoke`.
//! - `POST /api/projects/:id/decisions/:decision_id/needed-me`: the "Needed me" flag on an
//!   escalated site's decision (review UI spec section 6).
//!
//! Request and response types are in `camerata_api_types::decisions`, shared with the UI.

use std::collections::BTreeMap;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use super::{
    decision_changed_words, disposition_state, rows_now_words, translate_draft, ApplyKeptReq,
    Decision, DecisionCtx, DecisionError, DecisionRecorded, DecisionState, DecisionStoreError,
    DecisionsResp, DraftDisposition, MigrateDraftReq, MigrationOutcome, Moves, NewDecisionReq,
    PostDecisionsReq, RevokeReq, RevokeResp, RowNow, Scope, ALREADY_TAKEN_BACK_START,
    MEMBERS_CHANGED_FRAGMENT, MIGRATED_BY, MIGRATED_DATED_BY,
};
use crate::served_inspection::{served_name, writable, InspectionQuery};
use crate::AppState;

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn refusal(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(DecisionError {
            ok: false,
            code: code.to_string(),
            message: message.into(),
            rows: Vec::new(),
        }),
    )
        .into_response()
}

/// Give each row its place in the latest inspection, as the screens show it (a row the reviewer
/// added has one too).
fn placed(state: &AppState, id: &str, rows: &[RowNow]) -> Vec<RowNow> {
    let review = state
        .inspections
        .named(id, None)
        .and_then(|latest| crate::kept_review::review(state, id, &latest.id));
    let findings = review
        .iter()
        .flat_map(|r| &r.reviewed().report().findings)
        .filter(|f| rows.iter().any(|row| row.key == f.site_key))
        .map(|f| (f.site_key.as_str(), format!("{}:{}", f.path, f.line)))
        .collect::<BTreeMap<&str, String>>();
    rows.iter()
        .map(|row| RowNow {
            place: findings.get(row.key.as_str()).cloned().unwrap_or_default(),
            ..row.clone()
        })
        .collect()
}

/// The refusal for a write the store did not take, with the rows named where it was one row's
/// own state that refused it.
pub(crate) fn refusal_of(state: &AppState, id: &str, e: &DecisionStoreError) -> Response {
    let with_rows = |rows: Vec<RowNow>, message: String| {
        (
            StatusCode::CONFLICT,
            Json(DecisionError {
                ok: false,
                code: e.code().to_string(),
                message,
                rows,
            }),
        )
            .into_response()
    };
    match e {
        DecisionStoreError::DecisionChanged(rows) => {
            let rows = placed(state, id, rows);
            let message = decision_changed_words(&rows);
            with_rows(rows, message)
        }
        DecisionStoreError::StaleChanged(rows) => with_rows(placed(state, id, rows), e.to_string()),
        DecisionStoreError::AlreadyTakenBack(row) => {
            let rows = placed(state, id, std::slice::from_ref(row));
            let message = format!("{ALREADY_TAKEN_BACK_START}{}.", rows_now_words(&rows));
            with_rows(rows, message)
        }
        _ => store_refusal(e),
    }
}

/// The same for a group decision: the words say of the group what they say of a row, and hold
/// the words the app closes its prompt and reads the group again on.
fn group_refusal(state: &AppState, id: &str, what: &str, e: &DecisionStoreError) -> Response {
    let (rows, about) = match e {
        DecisionStoreError::DecisionChanged(rows) => {
            let rows = placed(state, id, rows);
            let about = decision_changed_words(&rows);
            (rows, about)
        }
        DecisionStoreError::StaleChanged(rows) => {
            let rows = placed(state, id, rows);
            let places: Vec<&str> = rows.iter().map(|r| r.place.as_str()).take(5).collect();
            let about = format!(
                "An earlier decision that you did not see waits on {} of its rows: {}. Look \
                 again and decide.",
                rows.len(),
                places.join(", ")
            );
            (rows, about)
        }
        _ => return store_refusal(e),
    };
    (
        StatusCode::CONFLICT,
        Json(DecisionError {
            ok: false,
            code: e.code().to_string(),
            message: format!("This {what} {MEMBERS_CHANGED_FRAGMENT}. {about}"),
            rows,
        }),
    )
        .into_response()
}

fn store_refusal(e: &DecisionStoreError) -> Response {
    let status = match e {
        DecisionStoreError::ReasonRequired(_)
        | DecisionStoreError::KeyRequired
        | DecisionStoreError::MergeTargetInvalid
        | DecisionStoreError::NodeMerge
        | DecisionStoreError::AckNeedsWho
        | DecisionStoreError::NeededMeNeedsSite(_) => StatusCode::UNPROCESSABLE_ENTITY,
        DecisionStoreError::UnknownNode(_) | DecisionStoreError::NotFound(_) => {
            StatusCode::NOT_FOUND
        }
        DecisionStoreError::EmptyNode(_)
        | DecisionStoreError::DecidedMeanwhile
        | DecisionStoreError::AlreadyRevoked(_)
        | DecisionStoreError::DecisionChanged(_)
        | DecisionStoreError::StaleChanged(_)
        | DecisionStoreError::RulingChanged
        | DecisionStoreError::TakenBackBefore
        | DecisionStoreError::AlreadyTakenBack(_)
        | DecisionStoreError::AckNeedsIgnored(_)
        | DecisionStoreError::AlreadyAcknowledged(_) => StatusCode::CONFLICT,
        DecisionStoreError::Persist(_) => StatusCode::INTERNAL_SERVER_ERROR,
        DecisionStoreError::Corrupt => StatusCode::SERVICE_UNAVAILABLE,
    };
    refusal(status, e.code(), e.to_string())
}

fn no_project() -> Response {
    refusal(StatusCode::NOT_FOUND, "no_project", "no such project")
}

/// The 503 every decision route answers for a project whose file was damaged. The UI reads a
/// 5xx as "decisions not loaded" and never draws them as Unresolved.
pub(crate) fn corrupt_response() -> Response {
    refusal(
        StatusCode::SERVICE_UNAVAILABLE,
        "store_corrupt",
        "The decision file for this project is damaged and was moved aside (it is kept with a \
         .corrupt ending). Decisions are not loaded and nothing will be written over it. Restore \
         the file, then restart.",
    )
}

fn no_inspection() -> Response {
    refusal(
        StatusCode::CONFLICT,
        "no_inspection",
        "This project has no completed inspection to decide against. Run an audit first.",
    )
}

/// `GET /api/projects/:id/decisions`.
pub(crate) async fn get_decisions(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
) -> Response {
    if state.projects.get(&id).is_none() {
        return no_project();
    }
    if state.decisions.is_corrupt(&id) {
        return corrupt_response();
    }
    // What the decisions say about the sites of the inspection served (the latest without an id).
    let shown = match served_name(&state, &id, q.id()) {
        Ok(shown) => shown,
        Err(r) => return r,
    };
    let decisions = state.decisions.list(&id);
    // The stale standing the review screens show (#1012): one source for every reader.
    let standings = shown
        .and_then(|shown| crate::kept_review::review(&state, &id, &shown.id))
        .map(|review| review.standings().sites)
        .unwrap_or_default();
    Json(DecisionsResp {
        decisions,
        standings,
        migrated_from_draft: state.decisions.migrated_from_draft_at(&id).is_some(),
        latest_run_id: state
            .inspections
            .named(&id, None)
            .map(|e| e.id)
            .unwrap_or_default(),
    })
    .into_response()
}

/// `POST /api/projects/:id/decisions`.
pub(crate) async fn post_decisions(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<PostDecisionsReq>,
) -> Response {
    if state.projects.get(&id).is_none() {
        return no_project();
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    if state.decisions.is_corrupt(&id) {
        return corrupt_response();
    }
    match req {
        PostDecisionsReq::Migrate(m) => migrate(&state, &id, &m),
        PostDecisionsReq::Decide(d) => decide(&state, &id, &d).await,
    }
}

/// Write one decision on one site of the latest inspection (`latest` by entry id): the one way a
/// route does it, for a decision and a merge alike.
///
/// The request says what its screen showed on the row, and is refused when something else is there
/// now (#1713): another decision, a stale decision it did not name (#798), or, for a decision made
/// on an earlier inspection whose row moved, a decision on the row it became. The store asks all of
/// it in the write itself. Here only the rows are linked, which no decision changes.
#[allow(clippy::result_large_err)]
pub(crate) fn write_site(
    state: &AppState,
    id: &str,
    latest: &str,
    req: &NewDecisionReq,
) -> Result<DecisionRecorded, Response> {
    let key = req.key.trim();
    // Sent again after its first answer was lost, or taken back since: the store says so itself.
    if !state.decisions.has_seen_request(id, key, req) {
        if let Some(refused) = row_raised_since_shown(state, id, latest, key, req) {
            // Decided by someone else as well: that is said, and the decision gives way to it.
            return Err(match state.decisions.unseen_row(id, key, req) {
                Some(now) => refusal_of(state, id, &DecisionStoreError::DecisionChanged(vec![now])),
                None => refused,
            });
        }
    }
    let when = now();
    let run = req.run_id.trim();
    let to = (!run.is_empty() && run != latest)
        .then(|| became(state, id, latest, run, key))
        .flatten();
    let ctx = DecisionCtx {
        run_id: latest,
        engine_version: env!("CARGO_PKG_VERSION"),
        now: &when,
    };
    let moved_onto = || Moves {
        to: to.clone(),
        ..crate::kept_review::moved_onto(state, id, latest, Some(key))
    };
    let written = linked_as_written(moved_onto, |moves| {
        state.decisions.record_site_moved(id, req, Some(moves), ctx)
    });
    written
        .map(|decision| DecisionRecorded {
            replaced: usize::from(decision.replaces.is_some()),
            decision,
            inherited_count: 0,
            kept: Vec::new(),
        })
        .map_err(|e| refusal_of(state, id, &e))
}

/// `write` with the rows linked as they are when it is made: linked again when a decision landed
/// meanwhile on an inspection that was not. Each turn needs another such decision, so a few do.
fn linked_as_written<T>(
    link: impl Fn() -> Moves,
    write: impl Fn(&Moves) -> Result<T, DecisionStoreError>,
) -> Result<T, DecisionStoreError> {
    for _ in 0..8 {
        match write(&link()) {
            Err(DecisionStoreError::DecidedMeanwhile) => {}
            done => return done,
        }
    }
    Err(DecisionStoreError::DecidedMeanwhile)
}

/// The row that the site `key` of the inspection `run` became in `latest`; `None` when it is there
/// still, or gone.
fn became(state: &AppState, id: &str, latest: &str, run: &str, key: &str) -> Option<String> {
    let there = state.inspections.get(id, latest)?;
    if there.report.findings.iter().any(|f| f.site_key == key) {
        return None;
    }
    let (links, _) = super::stale::moved_between(state, id, latest, &[run.to_string()]);
    let link = links.into_iter().find(|l| l.old_key == key)?;
    Some(link.new_key)
}

async fn decide(state: &AppState, id: &str, req: &NewDecisionReq) -> Response {
    let Some(latest) = state.inspections.named(id, None) else {
        return no_inspection();
    };
    // Putting back a finding is only for a finding the engine threw out: there must be a row
    // under that key in the inspection's thrown-out list (A12 item 2).
    if req.state == DecisionState::EngineRestored {
        let thrown_out = matches!(req.scope, Scope::Site)
            && state.inspections.latest_threw_out(id, req.key.trim());
        if !thrown_out {
            return refusal(
                StatusCode::CONFLICT,
                "not_thrown_out",
                "Only a finding the engine threw out can be put back, and this one is not in the \
                 inspection's thrown-out list.",
            );
        }
    }
    // A row the engine threw out, and the reviewer has not put back, is in no package. Only two
    // decisions settle it: put it back, or call it a false positive (the throw-out was right).
    // Any other ruling would clear the Engine Check's hold on it while the row stayed out, a real
    // problem nobody reported and nothing left to say so. Refused, the hold stands (fail closed).
    if matches!(req.scope, Scope::Site)
        && !matches!(
            req.state,
            DecisionState::EngineRestored | DecisionState::FalsePositive
        )
    {
        let key = req.key.trim();
        if state.inspections.latest_threw_out(id, key)
            && !camerata_api_types::decisions::restored_keys(&state.decisions.active(id))
                .contains(key)
        {
            return refusal(
                StatusCode::CONFLICT,
                "thrown_out_decision",
                "The engine threw this finding out, so it is in no package. Put it back into \
                 review to rule on it, or mark it a false positive to confirm the throw-out was \
                 right. Any other ruling would clear the Engine Check's hold on it and leave a \
                 real problem unreported.",
            );
        }
    }
    // A ruling on the whole place is made on a place (#333): said of a site, a rule, an area or a
    // Fix it means nothing, so it is refused rather than stored.
    if req.ruling_scope == Some(camerata_api_types::decisions::RulingScope::WholePlace)
        && !matches!(&req.scope, Scope::Node(n) if n.starts_with(crate::review_tree::PLACE_PREFIX))
    {
        return refusal(
            StatusCode::CONFLICT,
            "whole_place_needs_a_place",
            "A ruling on the whole place is made on the place itself, from the row that heads \
             it. Rule this one out by name instead.",
        );
    }
    let when = now();
    let ctx = DecisionCtx {
        run_id: &latest.id,
        engine_version: env!("CARGO_PKG_VERSION"),
        now: &when,
    };
    let done = match &req.scope {
        Scope::Site => match write_site(state, id, &latest.id, req) {
            Ok(done) => done,
            Err(refused) => return refused,
        },
        Scope::Node(node_id) => {
            // Sent again because the first answer was lost: the store has it, and what it did to
            // the rows is no reason to refuse it.
            if let Some(there) = state.decisions.node_written_before(id, node_id, req) {
                return Json(recorded(state, id, there)).into_response();
            }
            if state.decisions.was_taken_back(id, req) {
                return store_refusal(&DecisionStoreError::TakenBackBefore);
            }
            // The reviewed report the screens show: the group's rows, its holds and the stale
            // decisions its rows replace are all read from it.
            let Some(review) = crate::kept_review::review(state, id, &latest.id) else {
                return no_inspection();
            };
            let reviewed = review.reviewed();
            // The tree the screens show: the reviewed report's, which holds the rows the reviewer
            // added and the splits made. The sealed tree lacks both, so a place with an added
            // finding had no member to write (#1215).
            let Some(tree) = reviewed.report().tree.as_ref() else {
                return store_refusal(&DecisionStoreError::UnknownNode(node_id.clone()));
            };
            if !tree.is_decidable(node_id) {
                return store_refusal(&DecisionStoreError::UnknownNode(node_id.clone()));
            }
            // A Fix that was split by repository is decided one repository at a time: the former
            // id is read for decisions made before the split, never written to.
            if tree.is_split_origin(node_id) {
                return refusal(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "fix_was_split",
                    "This Fix was split into one Fix for each repository. Decide each repository's \
                     Fix on its own.",
                );
            }
            let members = tree.batch_members(node_id);
            // The screen's own list of the members it showed (#1215): the members above are
            // worked out now, from the tree the screens show, and a row added since the screen
            // was drawn must not be covered unseen. A missing list is refused and so is a member the
            // list lacks; the screen then looks again.
            let Some(seen) = req.seen_members.as_ref() else {
                return refusal(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "members_not_sent",
                    "This decision did not say which rows the screen showed, so it was not \
                     written. Look again and decide.",
                );
            };
            let seen: BTreeMap<&str, bool> =
                seen.iter().map(|m| (m.key.as_str(), m.held)).collect();
            let what = if node_id.starts_with(crate::review_tree::PLACE_PREFIX) {
                "place"
            } else if node_id.starts_with(crate::review_tree::FIX_PREFIX) {
                "Fix"
            } else {
                "group"
            };
            let added = members
                .iter()
                .filter(|m| !seen.contains_key(m.as_str()))
                .count();
            if added > 0 {
                return refusal(
                    StatusCode::CONFLICT,
                    "members_changed",
                    format!(
                        "This {what} changed since you opened it: {added} {} added. Look again \
                         and decide.",
                        if added == 1 { "row" } else { "rows" }
                    ),
                );
            }
            // Held rows are never covered by a batch: the gate needs a ruling on them by name,
            // and an inherited record would hide that nobody looked (spec U3). The one hold
            // function reads the reviewed report the gate reads (the junk mark and the engine's own
            // merges only exist there), and a row the reviewer merged stays out too: a merge is
            // never overwritten by a batch.
            let mut with_held = req.clone();
            // The rule corpus the review screens and the gate read, so a row critical only at
            // export is left out of the group decision as the gate would hold it.
            let corpus =
                match crate::routes::load_review_corpus_strict(state, id, latest.run_id.as_deref())
                    .await
                {
                    Ok(corpus) => corpus,
                    Err(message) => {
                        return refusal(
                            StatusCode::SERVICE_UNAVAILABLE,
                            "corpus_unavailable",
                            message,
                        )
                    }
                };
            // The hold each member has now, as the screens show it: the same gate holds with the
            // same corpus. A member whose hold changed since the screen read it (ruled on in
            // another tab, say) was decided against a screen that is out of date.
            let held_now = crate::release_gate::holds::hold_set_with(reviewed, Some(&corpus))
                .awaiting_a_ruling;
            // A held head's own ruling by name is posted before the place record by the same
            // commit (#1200, #1207): a direct site decision with the same state, reason, run and
            // decider on the place's head, which the place request leaves out. The hold it clears
            // is this commit's own doing, not a change another tab made; any other hold change,
            // and a head write by another tab, is still a stale screen and is refused.
            let active = state.decisions.active(id);
            let live = camerata_api_types::decisions::live_by_key(&active);
            let decided_by = super::decider(&req.decided_by);
            let run_id = if req.run_id.trim().is_empty() {
                latest.id.clone()
            } else {
                req.run_id.trim().to_string()
            };
            let reason = req.reason.trim();
            let place = if node_id.starts_with(crate::review_tree::PLACE_PREFIX) {
                tree.place(node_id)
            } else {
                None
            };
            let head_ruled_by_this_commit = |key: &str| -> bool {
                let Some(place) = place else {
                    return false;
                };
                if !req.except.iter().any(|k| k == key) {
                    return false;
                }
                let Some(latest_record) = live.get(key).and_then(|list| list.last()) else {
                    return false;
                };
                let is_this_commit = matches!(&latest_record.scope, Scope::Site)
                    && latest_record.inherited_from.is_none()
                    && latest_record.state == req.state
                    && latest_record.reason == reason
                    && latest_record.run_id == run_id
                    && latest_record.decided_by == decided_by;
                if !is_this_commit {
                    return false;
                }
                // The row was the place's head before that write: once the write closes it, the
                // head moves on to the next open row.
                let closed_before = |member: &str| {
                    let records: &[&Decision] = live.get(member).map(Vec::as_slice).unwrap_or(&[]);
                    let before = if member == key {
                        records.len().checked_sub(2).and_then(|at| records.get(at))
                    } else {
                        records.last()
                    };
                    before.is_some_and(|d| d.state.is_closing())
                };
                place.head(&closed_before) == key
            };
            let hold_changed: Vec<&String> = members
                .iter()
                .filter(|m| {
                    let key = m.as_str();
                    let held = *seen
                        .get(key)
                        .expect("every member is in the seen list after the added check");
                    held != held_now.contains(key) && !(held && head_ruled_by_this_commit(key))
                })
                .collect();
            if !hold_changed.is_empty() {
                // A decision made elsewhere is what usually lets a row go. The person is told which
                // row and what it is now, and not only that a hold changed.
                let named = members
                    .iter()
                    .filter(|m| hold_changed.contains(m) || !req.except.contains(m));
                let decided = super::seen::unseen_members(&active, named, req);
                if !decided.is_empty() {
                    let changed = DecisionStoreError::DecisionChanged(decided);
                    return group_refusal(state, id, what, &changed);
                }
                let hold_changed = hold_changed.len();
                return refusal(
                    StatusCode::CONFLICT,
                    "members_changed",
                    format!(
                        "This {what} changed since you opened it: the held state of \
                         {hold_changed} {} changed. Look again and decide.",
                        if hold_changed == 1 { "row" } else { "rows" }
                    ),
                );
            }
            let keep =
                crate::release_gate::holds::kept_out_for_node(reviewed, node_id, Some(&corpus));
            with_held.except.extend(
                members
                    .iter()
                    .filter(|m| keep.all.contains(m.as_str()))
                    .cloned(),
            );
            // A row whose severity was set on this group is covered only as the sender saw it.
            // One who says nothing about severities (an older screen) leaves it as it is.
            let shown: BTreeMap<&str, &str> = (req.seen_members.iter().flatten())
                .map(|m| (m.key.as_str(), m.severity.trim()))
                .collect();
            let mut changed = Vec::new();
            for (key, now) in &keep.severity_set_here {
                if req.except.contains(key) || !members.contains(key) {
                    continue;
                }
                match shown.get(key.as_str()).copied().unwrap_or_default() {
                    "" => with_held.except.push(key.clone()),
                    was if was.eq_ignore_ascii_case(now) => {}
                    was => changed.push((key.as_str(), was)),
                }
            }
            if !changed.is_empty() {
                let rows = &reviewed.report().findings;
                let was: BTreeMap<&str, &str> = changed.into_iter().collect();
                let lines = rows.iter().filter_map(|f| {
                    let was = was.get(f.site_key.as_str())?;
                    Some(severity_now(f, was))
                });
                return severity_changed(&lines.collect::<Vec<_>>());
            }
            // The rows left alone because the reviewer decided them on the row itself: named on
            // the node record, so the app can say so and offer the explicit apply.
            let kept_own: Vec<String> = members
                .iter()
                .filter(|m| keep.kept_own.contains(m.as_str()))
                .cloned()
                .collect();
            // A closing ruling on a place leaves alone the rules already ruled out there (#333):
            // after the carrier is ruled out by name, the promoted row's own ruling is about its
            // own rule, and the one ruled out before keeps its ruling.
            // The row heading the place now: the first member, best first, with no closing ruling
            // (the promoted row once the carrier is ruled out by name), as the review view picks it.
            let mut head: Option<String> = None;
            // A closing ruling leaves alone the rows already ruled out at the place. A ruling
            // that does not close does so only while the place is headed by a promoted row: the
            // review view then hides the closed rows (`carried_now`), so the prompt never showed
            // them and they must not be rewritten unseen. While the stored carrier heads the
            // place the prompt draws every member and plans to write them, so they are written.
            if node_id.starts_with(crate::review_tree::PLACE_PREFIX) {
                let is_closed = |m: &str| {
                    live.get(m)
                        .and_then(|list| list.last())
                        .is_some_and(|d| d.state.is_closing())
                };
                // The one meaning of the place's head (`PlaceNode::head`): the package records
                // this same row as the ruling's carrier, and the gate checks it.
                let placed = tree.place(node_id).map(|p| {
                    (
                        p.head(&|m: &str| is_closed(m)).to_string(),
                        p.carrier.clone(),
                    )
                });
                let promoted = placed.as_ref().is_some_and(|(h, c)| h != c);
                if req.state.is_closing() {
                    head = placed.map(|(h, _)| h);
                }
                if req.state.is_closing() || promoted {
                    with_held.except.extend(
                        members
                            .iter()
                            .filter(|m| !with_held.except.contains(m))
                            .filter(|m| is_closed(m))
                            .cloned()
                            .collect::<Vec<_>>(),
                    );
                }
            }
            // What the decision writes: the members not left out and not kept as decided alone.
            let written: Vec<&str> = members
                .iter()
                .filter(|m| !with_held.except.contains(m) && !kept_own.contains(m))
                .map(String::as_str)
                .collect();
            if let Some(refused) =
                place_ruling_refusal(reviewed, node_id, head.as_deref(), &written, &with_held)
            {
                return refused;
            }
            // A row can be more severe than it was on the sender's screen: a severity taken back
            // in another window. What the decision would write is compared whatever it was held for.
            if let Some(refused) =
                raised_since_shown(reviewed, &shown, |key| written.contains(&key))
            {
                return refused;
            }
            let moved_onto = || crate::kept_review::moved_onto(state, id, &latest.id, None);
            let written = linked_as_written(moved_onto, |moves| {
                state
                    .decisions
                    .record_node_replacing(id, node_id, &members, &kept_own, moves, &with_held, ctx)
            });
            match written {
                Ok(done) => recorded(state, id, done),
                Err(e) => return group_refusal(state, id, what, &e),
            }
        }
    };
    (StatusCode::OK, Json(done)).into_response()
}

/// The answer to a group decision: what it wrote, and the rows it left alone with the decision
/// each has.
fn recorded(state: &AppState, id: &str, done: super::Written) -> DecisionRecorded {
    DecisionRecorded {
        kept: state.decisions.kept_rows(id, &done.node),
        decision: done.node,
        inherited_count: done.written,
        replaced: done.replaced,
    }
}

/// Whether a row rated `severity` stops a ruling on the whole place (#333):
/// [`camerata_api_types::decisions::whole_place_blocked`], the one home of the ruling the app
/// reads too.
pub(crate) fn whole_place_blocked(severity: &str) -> bool {
    camerata_api_types::decisions::whole_place_blocked(severity)
}

/// The rows among `keys` whose severity, as the reviewer sees it (the reviewed report, edits and
/// bounds applied, the severity the app shows and the gate reads), stops a ruling on the whole
/// place.
pub(crate) fn whole_place_blockers(
    reviewed: &crate::report_export::ReviewedReport,
    keys: &[&str],
) -> Vec<String> {
    reviewed
        .report()
        .findings
        .iter()
        .filter(|f| keys.contains(&f.site_key.as_str()) && whole_place_blocked(&f.severity))
        .map(|f| f.site_key.clone())
        .collect()
}

/// A closing ruling at a place closes exactly the rule it names, unless the reviewer chose, on
/// purpose, to say nothing is wrong at the place for any rule (`whole_place`). Refused here, over
/// what the decision would WRITE (`written`: not left out, not kept as decided alone):
///
/// * a closing place ruling that would write records for more than one rule and is not
///   `whole_place` (the old one-click ruling that carried every ticked rule away);
/// * a `whole_place` ruling at a place whose head (`head`, the carrier or the promoted row) is
///   rated High or Critical, or that would close another rule so rated ([`whole_place_blocked`]).
///
/// Confirm and tech debt are not closing and keep covering every ticked rule.
fn place_ruling_refusal(
    reviewed: &crate::report_export::ReviewedReport,
    node_id: &str,
    head: Option<&str>,
    written: &[&str],
    req: &NewDecisionReq,
) -> Option<Response> {
    use camerata_api_types::decisions::RulingScope;
    if !node_id.starts_with(crate::review_tree::PLACE_PREFIX) || !req.state.is_closing() {
        return None;
    }
    let scope = req.ruling_scope.unwrap_or(RulingScope::ThisRule);
    if scope != RulingScope::WholePlace {
        if written.len() > 1 {
            return Some(refusal(
                StatusCode::CONFLICT,
                "whole_place_required",
                "A false positive or an ignore rules out one rule at a place. To close several \
                 rules at once, say that nothing is wrong at this place for any rule, and give \
                 the reason for that.",
            ));
        }
        return None;
    }
    // The head is checked even when the ruling does not write it (a Critical carrier is held for
    // its own decision): the owner ruling is about the place it heads.
    let mut asked: Vec<&str> = written.to_vec();
    asked.extend(head);
    let blockers = whole_place_blockers(reviewed, &asked);
    (!blockers.is_empty()).then(|| {
        // Owner ruling 2026-11-30: the refusal names the High or Critical rule.
        let named: Vec<String> = asked
            .iter()
            .filter(|k| blockers.iter().any(|b| b == *k))
            .filter_map(|k| reviewed.report().findings.iter().find(|f| f.site_key == *k))
            .map(|f| format!("{} ({})", f.rule_id, severity_word(&f.severity)))
            .collect::<Vec<_>>();
        let mut named_once: Vec<String> = Vec::new();
        for n in named {
            if !named_once.contains(&n) {
                named_once.push(n);
            }
        }
        refusal(
            StatusCode::CONFLICT,
            "whole_place_high_severity",
            format!(
                "A ruling on the whole place is never made over a rule rated High or Critical: \
                 {} at this place. Decide each rule here on its own.",
                named_once.join(", ")
            ),
        )
    })
}

/// A severity as the reviewer reads it in a sentence (`High`).
fn severity_word(severity: &str) -> String {
    let s = severity.trim().to_ascii_lowercase();
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => s,
    }
}

fn migrate(state: &AppState, id: &str, req: &MigrateDraftReq) -> Response {
    if !req.migrated_from_draft {
        return refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "not_a_migration",
            "migrated_from_draft must be true for a migration",
        );
    }
    // Once, ever. A project that was migrated before writes nothing. Its draft is left alone: it
    // now carries the changes the UI has not yet been able to store.
    if state.decisions.migrated_from_draft_at(id).is_some() {
        return Json(MigrationOutcome {
            already_migrated: true,
            migrated: 0,
            unmatched: Vec::new(),
            skipped: 0,
            dispositions: BTreeMap::new(),
        })
        .into_response();
    }
    let mut rows = state
        .get_last_scan(id)
        .map(|r| r.findings)
        .unwrap_or_default();
    // With no rows there is nothing to translate the old keys through: every one would be stored
    // under a key that matches nothing, and the draft would be blanked for nothing. Wait.
    if rows.is_empty() {
        return refusal(
            StatusCode::CONFLICT,
            "no_rows",
            "There are no scan rows yet to translate the saved decisions through. They stay in \
             your saved review and are moved once the project has a scan.",
        );
    }
    if rows.iter().any(|f| f.site_key.is_empty()) {
        crate::inspections::backfill_site_keys(&mut rows);
    }
    let run_id = state
        .inspections
        .latest(id)
        .map(|e| e.id)
        .unwrap_or_default();
    let translation = translate_draft(&rows, &req.dispositions);
    let when = now();
    let record = |key: &str, d: &DraftDisposition| -> Option<Decision> {
        // The time the reviewer decided, when the draft kept it. Otherwise the record is stamped
        // now and carries the undated author: the export re-check never lets it release a hold.
        let kept = chrono::DateTime::parse_from_rfc3339(d.decided_at.trim())
            .ok()
            .map(|t| {
                t.with_timezone(&chrono::Utc)
                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
            });
        Some(Decision {
            ruling_scope: None,
            id: String::new(),
            key: key.to_string(),
            state: disposition_state(d)?,
            reason: d.reason.trim().to_string(),
            scope: Scope::Site,
            applies_to: Vec::new(),
            except: Vec::new(),
            inherited_from: None,
            decided_by: if kept.is_some() {
                MIGRATED_DATED_BY
            } else {
                MIGRATED_BY
            }
            .to_string(),
            decided_at: kept.unwrap_or_else(|| when.clone()),
            run_id: run_id.clone(),
            engine_version: env!("CARGO_PKG_VERSION").to_string(),
            needed_me: None,
            sample_verdict: None,
            confirmed_by_client: None,
            kept_own: Vec::new(),
            replaces: None,
            revoked_at: None,
        })
    };
    let records: Vec<Decision> = translation
        .matched
        .iter()
        .chain(translation.unmatched.iter())
        .filter_map(|(key, d)| record(key, d))
        .collect();
    match state.decisions.record_migration(id, records, &when) {
        // Saved: only now is it safe to blank the draft.
        Ok(Some(written)) => {
            blank_draft_dispositions(state, id);
            Json(MigrationOutcome {
                already_migrated: false,
                migrated: written.len(),
                unmatched: translation
                    .unmatched
                    .iter()
                    .map(|(k, _)| k.clone())
                    .collect(),
                skipped: translation.skipped,
                dispositions: translation
                    .matched
                    .into_iter()
                    .filter(|(key, _)| written.contains(key))
                    .collect(),
            })
            .into_response()
        }
        Ok(None) => Json(MigrationOutcome {
            already_migrated: true,
            migrated: 0,
            unmatched: Vec::new(),
            skipped: 0,
            dispositions: BTreeMap::new(),
        })
        .into_response(),
        Err(e) => store_refusal(&e),
    }
}

/// Blank `dispositions` in the project's saved onboarding draft, leaving the rest of the draft
/// as it is. The draft is the UI's blob; only this one field is touched.
fn blank_draft_dispositions(state: &AppState, project_id: &str) {
    let Some(mut draft) = state.draft.load(project_id) else {
        return;
    };
    let Some(fields) = draft.as_object_mut() else {
        return;
    };
    if fields.contains_key("dispositions") {
        fields.insert("dispositions".to_string(), serde_json::json!({}));
        state.draft.save(project_id, draft);
    }
}

/// `POST /api/projects/:id/decisions/:decision_id/revoke`.
pub(crate) async fn revoke_decision(
    State(state): State<AppState>,
    Path((id, decision_id)): Path<(String, String)>,
    Query(q): Query<InspectionQuery>,
    body: axum::body::Bytes,
) -> Response {
    if state.projects.get(&id).is_none() {
        return no_project();
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    if state.decisions.is_corrupt(&id) {
        return corrupt_response();
    }
    // The body is optional: `{}` or nothing at all both mean "revoke".
    let req: RevokeReq = if body.is_empty() {
        RevokeReq::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(r) => r,
            Err(e) => return refusal(StatusCode::UNPROCESSABLE_ENTITY, "bad_body", e.to_string()),
        }
    };
    let when = now();
    let done = match req.whole_row {
        true => state.decisions.revoke_row(&id, &decision_id, &when),
        false => state.decisions.revoke(&id, &decision_id, &when),
    };
    match done {
        Ok(revoked) => Json(RevokeResp {
            decided_since: placed(&state, &id, &state.decisions.decided_since(&id, &revoked)),
            revoked,
            revoked_at: when,
        })
        .into_response(),
        Err(e) => refusal_of(&state, &id, &e),
    }
}

/// `POST /api/projects/:id/decisions/:decision_id/apply-to-kept`: the explicit action a group
/// decision offers for the rows that kept their own decision. It applies the group decision to
/// each of them, with a record per row that names the record it replaced. Nothing else ever
/// changes such a row. Answers the updated group record and how many rows it was applied to.
pub(crate) async fn apply_to_kept(
    State(state): State<AppState>,
    Path((id, decision_id)): Path<(String, String)>,
    Query(q): Query<InspectionQuery>,
    body: Option<Json<ApplyKeptReq>>,
) -> Response {
    let req = body.map(|Json(b)| b).unwrap_or_default();
    if state.projects.get(&id).is_none() {
        return no_project();
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    if state.decisions.is_corrupt(&id) {
        return corrupt_response();
    }
    // The rows the offer named and the decision each had then (#1713). Without them nobody can
    // say whether the reviewer saw what the action would replace.
    let Some(seen) = req.seen.as_deref() else {
        return refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "rows_not_sent",
            "This did not say which rows the screen showed with their own decisions, so nothing \
             was changed. Look again and decide.",
        );
    };
    let Some(latest) = state.inspections.latest(&id) else {
        return no_inspection();
    };
    // The same hold check the decision route made: only a row still decided alone, and not held
    // for another reason since (a merge, an Engine Check No), may be changed.
    let active = state.decisions.active(&id);
    let Some(node_id) = active.iter().find_map(|d| match &d.scope {
        Scope::Node(n) if d.id == decision_id => Some(n.clone()),
        _ => None,
    }) else {
        return store_refusal(&DecisionStoreError::NotFound(decision_id));
    };
    // A closing ruling on a place is about the rules it names (#333): applied to a rule decided on
    // its own it would close that rule under another rule's ruling, or close a High or Critical
    // rule under a ruling on the whole place. `kept_own_applicable` offers none of them; a request
    // for one is refused here, before anything is read or written.
    if active
        .iter()
        .any(|d| d.id == decision_id && d.is_closing_place_ruling())
    {
        return refusal(
            StatusCode::CONFLICT,
            "closing_place_ruling",
            "A false positive or an ignore at a place is about the rules it names, so it is never \
             applied to a rule decided on its own. Decide that rule by name.",
        );
    }
    let Some(review) = crate::kept_review::review(&state, &id, &latest.id) else {
        return no_inspection();
    };
    let reviewed = review.reviewed();
    let corpus = match crate::routes::load_review_corpus_strict(
        &state,
        &id,
        latest.report.run_id.as_deref(),
    )
    .await
    {
        Ok(corpus) => corpus,
        Err(message) => {
            return refusal(
                StatusCode::SERVICE_UNAVAILABLE,
                "corpus_unavailable",
                message,
            )
        }
    };
    let mut allowed =
        crate::release_gate::holds::kept_out_for_node(reviewed, &node_id, Some(&corpus)).kept_own;
    // A decision made on a Fix before it was split by repository covers every repository. The
    // explicit action acts on what the reviewer sees, so it names the per-repository Fix and
    // changes only that repository's rows (#611).
    // The tree the screens show, as `decide` reads it: a tree stored before the split by
    // repository is split on load, so both routes answer "was this Fix split" the same way.
    if let Some(tree) = reviewed.report().tree.as_ref() {
        if tree.is_split_origin(&node_id) {
            let fix = req.fix.clone().unwrap_or_default();
            let bare = fix
                .strip_prefix(crate::review_tree::FIX_PREFIX)
                .unwrap_or(&fix);
            let named = tree.fix(bare).filter(|fx| {
                fx.is_split()
                    && format!("{}{}", crate::review_tree::FIX_PREFIX, fx.split_from) == node_id
            });
            let Some(named) = named else {
                return refusal(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "fix_was_split",
                    "This Fix was split into one Fix for each repository. Name the repository's \
                     Fix to apply the decision to its rows.",
                );
            };
            let own: std::collections::HashSet<&str> =
                named.site_keys.iter().map(String::as_str).collect();
            allowed.retain(|k| own.contains(k.as_str()));
        }
    }
    let shown = seen.iter().map(|s| (s.key.as_str(), s.severity.trim()));
    if let Some(refused) = raised_since_shown(reviewed, &shown.collect(), |k| allowed.contains(k)) {
        return refused;
    }
    // One that waited was decided when the reviewer asked for it, not when it arrived.
    let when = super::stamp_time(&req.decided_at, &now());
    let ctx = DecisionCtx {
        run_id: &latest.id,
        engine_version: env!("CARGO_PKG_VERSION"),
        now: &when,
    };
    match state
        .decisions
        .apply_to_kept(&id, &decision_id, &allowed, seen, ctx)
    {
        Ok((decision, inherited_count)) => Json(DecisionRecorded {
            kept: state.decisions.kept_rows(&id, &decision),
            decision,
            inherited_count,
            // Each row the apply wrote replaces the row's own record.
            replaced: inherited_count,
        })
        .into_response(),
        Err(e) => refusal_of(&state, &id, &e),
    }
}

/// The refusal of a decision over a row that is critical or high now and was less severe on the
/// screen it was made on. `shown` is the severity each row had there (blank when the sender said
/// none), `writes` says which rows the decision would change.
fn raised_since_shown(
    reviewed: &crate::report_export::ReviewedReport,
    shown: &BTreeMap<&str, &str>,
    writes: impl Fn(&str) -> bool,
) -> Option<Response> {
    use crate::severity_bounds::settle::{is_major, rank_of};
    let raised: Vec<String> = reviewed
        .report()
        .findings
        .iter()
        .filter_map(|f| {
            let key = f.site_key.as_str();
            let was = *shown.get(key).filter(|was| !was.is_empty())?;
            let now = f.severity.as_str();
            if !writes(key) {
                return None;
            }
            (is_major(now) && rank_of(now) < rank_of(was)).then(|| severity_now(f, was))
        })
        .collect();
    (!raised.is_empty()).then(|| severity_changed(&raised))
}

/// The same for a decision on the one row `key`, which says how severe its screen showed the row.
fn row_raised_since_shown(
    state: &AppState,
    id: &str,
    latest: &str,
    key: &str,
    req: &NewDecisionReq,
) -> Option<Response> {
    let was = req.seen_severity.as_deref().map(str::trim)?;
    let review = crate::kept_review::review(state, id, latest)?;
    raised_since_shown(review.reviewed(), &BTreeMap::from([(key, was)]), |_| true)
}

fn severity_now(f: &crate::onboard::Finding, was: &str) -> String {
    format!("{}:{} is {} now and was {was}", f.path, f.line, f.severity)
}

/// The refusal of a decision over rows that are not as severe as the screen showed them.
fn severity_changed(raised: &[String]) -> Response {
    const NAMED: usize = 5;
    let more = match raised.len().saturating_sub(NAMED) {
        0 => String::new(),
        n => format!(", and {n} more"),
    };
    let named = raised[..raised.len().min(NAMED)].join(", ");
    refusal(
        StatusCode::CONFLICT,
        "members_changed",
        format!(
            "How severe a row is {MEMBERS_CHANGED_FRAGMENT}: {named}{more}. Nothing was changed. \
             Look again and decide."
        ),
    )
}

/// `POST /api/projects/:id/decisions/:decision_id/needed-me`: set the "Needed me" flag on one
/// site's decision, in place. Answers the updated record.
pub(crate) async fn set_needed_me(
    State(state): State<AppState>,
    Path((id, decision_id)): Path<(String, String)>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<camerata_api_types::decisions::NeededMeReq>,
) -> Response {
    if state.projects.get(&id).is_none() {
        return no_project();
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    if state.decisions.is_corrupt(&id) {
        return corrupt_response();
    }
    match state
        .decisions
        .set_needed_me(&id, &decision_id, req.needed_me)
    {
        Ok(decision) => Json(decision).into_response(),
        Err(e) => store_refusal(&e),
    }
}

/// `POST /api/projects/:id/standards`: the reviewer's ruling on the standard of one rule with
/// options, for the latest inspection (convention model design, section 5). Refuses an option
/// that is not on the rule or that describes the rule's own defect. Answers the stored ruling;
/// the screen reads the refreshed report afterwards.
pub(crate) async fn post_standard(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<camerata_api_types::decisions::PostStandardReq>,
) -> Response {
    use camerata_api_types::decisions::StandardChoice;
    if state.projects.get(&id).is_none() {
        return no_project();
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    if state.decisions.is_corrupt(&id) {
        return corrupt_response();
    }
    let Some(latest) = state.inspections.latest(&id) else {
        return no_inspection();
    };
    let mut report = latest.report.clone();
    crate::conventions::upgrade(&mut report);
    let Some(record) = report
        .conventions
        .iter()
        .find(|c| c.repo == req.repo && c.rule_id.eq_ignore_ascii_case(&req.rule_id))
    else {
        return refusal(
            StatusCode::NOT_FOUND,
            "unknown_rule",
            "This inspection has no rule with options by that name for that repository.",
        );
    };
    if let StandardChoice::Accept { option_id } = &req.choice {
        match record.options.iter().find(|o| &o.option_id == option_id) {
            None => {
                return refusal(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "unknown_option",
                    "That option is not one of the rule's options.",
                )
            }
            Some(o) if o.violates => {
                return refusal(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "option_is_the_defect",
                    "That option describes the rule's own defect, so it cannot be the convention.",
                )
            }
            Some(_) => {}
        }
    }
    let when = now();
    let ctx = DecisionCtx {
        run_id: &latest.id,
        engine_version: env!("CARGO_PKG_VERSION"),
        now: &when,
    };
    match state
        .decisions
        .record_standard(&id, &req, crate::decisions::DEFAULT_DECIDER, ctx)
    {
        Ok(ruling) => (StatusCode::OK, Json(ruling)).into_response(),
        Err(e) => store_refusal(&e),
    }
}

/// `GET /api/projects/:id/standards`: the active rulings on the standards of the latest
/// inspection. The screen reads them on load and after every ruling, so the convention controls
/// show what the server holds (a reload never loses a ruling).
pub(crate) async fn get_standards(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
) -> Response {
    if state.projects.get(&id).is_none() {
        return no_project();
    }
    if state.decisions.is_corrupt(&id) {
        return corrupt_response();
    }
    let shown = match served_name(&state, &id, q.id()) {
        Ok(Some(shown)) => shown,
        Ok(None) => return no_inspection(),
        Err(r) => return r,
    };
    Json(crate::conventions::rulings_for_run(
        &state.decisions.standards(&id),
        &shown.id,
    ))
    .into_response()
}

/// `POST /api/projects/:id/standards/:ruling_id/revoke`: withdraw a ruling.
pub(crate) async fn revoke_standard(
    State(state): State<AppState>,
    Path((id, ruling_id)): Path<(String, String)>,
    Query(q): Query<InspectionQuery>,
) -> Response {
    if state.projects.get(&id).is_none() {
        return no_project();
    }
    if let Err(r) = writable(&state, &id, q.id()) {
        return r;
    }
    if state.decisions.is_corrupt(&id) {
        return corrupt_response();
    }
    match state.decisions.revoke_standard(&id, &ruling_id, &now()) {
        Ok(ruling) => Json(ruling).into_response(),
        Err(e) => store_refusal(&e),
    }
}
