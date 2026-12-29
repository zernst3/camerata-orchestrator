//! The routes under `/api/projects/:id/chats`. They read and write the project's conversations
//! about rows ([`super`]) and never call a model.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use camerata_api_types::row_chat::{
    AnswerRowChat, AskRowChat, AskedRowChat, ChatId, OpenedRowChat, RowChat, RowChatLine,
    RowChatList, RowPlace,
};
use serde::Deserialize;

use super::places::{chat_row, finding_of, other_place_than, place, place_of, Latest};
use super::{NewQuestion, RowChatError};
use crate::AppState;

const GONE_ROW: &str = "This row could not be found again in the latest inspection, so no \
                        further question can be asked about it.";

fn refusal(status: StatusCode, code: &str, message: &str) -> Response {
    let body = serde_json::json!({ "ok": false, "code": code, "message": message });
    (status, Json(body)).into_response()
}

impl IntoResponse for RowChatError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            Self::Unreadable(_) => (StatusCode::INTERNAL_SERVER_ERROR, "chats_not_read"),
            Self::NotSaved(_) => (StatusCode::INTERNAL_SERVER_ERROR, "chat_not_saved"),
            Self::Closed => (StatusCode::CONFLICT, "being_deleted"),
            Self::NoSuchChat => (StatusCode::NOT_FOUND, "no_such_chat"),
            Self::NoSuchQuestion => (StatusCode::NOT_FOUND, "no_such_question"),
        };
        refusal(status, code, &self.to_string())
    }
}

#[allow(clippy::result_large_err)]
fn known(state: &AppState, project: &str) -> Result<(), Response> {
    match state.projects.get(project) {
        Some(_) => Ok(()),
        None => Err(refusal(
            StatusCode::NOT_FOUND,
            "no_such_project",
            "There is no such project.",
        )),
    }
}

fn last_at(chat: &RowChat) -> &str {
    chat.exchanges.last().map_or("", |e| e.asked_at.as_str())
}

/// Older before newer.
fn by_age(a: &RowChat, b: &RowChat) -> std::cmp::Ordering {
    last_at(a).cmp(last_at(b)).then_with(|| a.id.cmp(&b.id))
}

/// `GET /api/projects/:id/chats`: the project's conversations, newest first.
pub(crate) async fn list_route(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if let Err(r) = known(&state, &id) {
        return r;
    }
    let (mut chats, set_aside) = match state.row_chats.list(&id) {
        Ok(found) => found,
        Err(e) => return e.into_response(),
    };
    chats.sort_by(|a, b| by_age(b, a));
    let latest = match chats.is_empty() {
        true => None,
        false => Latest::of(&state, &id),
    };
    let line = |chat: RowChat| RowChatLine {
        questions: chat.exchanges.len(),
        last_at: last_at(&chat).to_string(),
        place: place(&state, &id, latest.as_ref(), &chat),
        id: chat.id,
        row: chat.row,
    };
    Json(RowChatList {
        chats: chats.into_iter().map(line).collect(),
        set_aside,
    })
    .into_response()
}

#[derive(Debug, Deserialize)]
pub(crate) struct OpenQuery {
    /// The conversation to open.
    #[serde(default)]
    chat: Option<ChatId>,
    /// Without one: the key of the row whose newest conversation is opened.
    #[serde(default)]
    key: Option<String>,
}

/// `GET /api/projects/:id/chats/open?chat=<id>` or `?key=<site key>`.
pub(crate) async fn open_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<OpenQuery>,
) -> Response {
    if let Err(r) = known(&state, &id) {
        return r;
    }
    let chats = match state.row_chats.list(&id) {
        Ok((chats, _)) => chats,
        Err(e) => return e.into_response(),
    };
    let latest = Latest::of(&state, &id);
    let is_on = |c: &RowChat, key: &str| {
        let now = latest
            .as_ref()
            .and_then(|l| finding_of(&state, &id, l, c))
            .map(|f| f.site_key.as_str());
        now.unwrap_or(&c.row.key) == key
    };
    let chat = match (&q.chat, &q.key) {
        (Some(chat), _) => match chats.into_iter().find(|c| c.id == *chat) {
            None => return RowChatError::NoSuchChat.into_response(),
            found => found,
        },
        (None, Some(key)) => chats.into_iter().filter(|c| is_on(c, key)).max_by(by_age),
        (None, None) => return refusal(StatusCode::BAD_REQUEST, "no_row", "No row was named."),
    };
    let mut place = match (&chat, &latest) {
        (Some(chat), latest) => place(&state, &id, latest.as_ref(), chat),
        (None, Some(l)) => place_of(l, q.key.as_deref().and_then(|key| l.row(key))),
        (None, None) => RowPlace::default(),
    };
    if let Some(row) = &mut place.row {
        // For a question that cannot be saved: the chat compares its row itself.
        let inspections = &state.inspections;
        row.places = inspections.places_of(&id, &place.inspection, &row.key);
    }
    Json(OpenedRowChat { chat, place }).into_response()
}

/// `POST /api/projects/:id/chats/ask`: keep a question before it is sent. Its row is the one the
/// latest inspection has, under the key it has there.
pub(crate) async fn ask_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<AskRowChat>,
) -> Response {
    if let Err(r) = known(&state, &id) {
        return r;
    }
    if req.question.trim().is_empty() {
        return refusal(
            StatusCode::BAD_REQUEST,
            "no_question",
            "There is no question.",
        );
    }
    let Some(latest) = Latest::of(&state, &id) else {
        return refusal(StatusCode::CONFLICT, "no_such_row", GONE_ROW);
    };
    let mut line_before = None;
    let on = match &req.chat {
        None => latest.row(&req.key),
        Some(chat) => match state.row_chats.list(&id) {
            Err(e) => return e.into_response(),
            Ok((chats, _)) => match chats.iter().find(|c| c.id == *chat) {
                None => return RowChatError::NoSuchChat.into_response(),
                Some(c) => {
                    let found = finding_of(&state, &id, &latest, c);
                    line_before = found.and_then(|f| other_place_than(&state, &id, &latest, c, f));
                    found
                }
            },
        },
    };
    let Some(mut row) = on.map(chat_row) else {
        return refusal(StatusCode::CONFLICT, "no_such_row", GONE_ROW);
    };
    row.places = state.inspections.places_of(&id, &latest.id, &row.key);
    let kept = state.row_chats.ask(
        &id,
        NewQuestion {
            chat: req.chat.as_ref(),
            again: req.again.as_ref(),
            row: row.clone(),
            question: &req.question,
            inspection: &latest.id,
            line_before,
            now: &chrono::Utc::now().to_rfc3339(),
        },
    );
    match kept {
        Err(e) => e.into_response(),
        Ok((chat, exchange)) => Json(AskedRowChat {
            chat,
            exchange,
            row,
            inspection: latest.id,
            line_before,
        })
        .into_response(),
    }
}

/// `POST /api/projects/:id/chats/:chat_id/answer`: the answer to a kept question.
pub(crate) async fn answer_route(
    State(state): State<AppState>,
    Path((id, chat)): Path<(String, ChatId)>,
    Json(req): Json<AnswerRowChat>,
) -> Response {
    if let Err(r) = known(&state, &id) {
        return r;
    }
    done(
        state
            .row_chats
            .answer(&id, &chat, &req.exchange, req.answer),
    )
}

/// `POST /api/projects/:id/chats/:chat_id/delete`.
pub(crate) async fn delete_route(
    State(state): State<AppState>,
    Path((id, chat)): Path<(String, ChatId)>,
) -> Response {
    if let Err(r) = known(&state, &id) {
        return r;
    }
    done(state.row_chats.delete(&id, &chat))
}

fn done(result: Result<(), RowChatError>) -> Response {
    match result {
        Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => e.into_response(),
    }
}
