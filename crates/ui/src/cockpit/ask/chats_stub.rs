//! The conversations about rows as the server keeps them, for the page tests: a list in memory
//! behind the routes under `/api/projects/:id/chats`.

use std::sync::{Arc, Mutex};

use camerata_api_types::row_chat::{
    AnswerRowChat, AskRowChat, AskedRowChat, ChatId, ChatRow, ExchangeId, OpenedRowChat, RowChat,
    RowChatLine, RowChatList, RowExchange, RowPlace,
};
use wiremock::matchers::path_regex;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// What the stub holds. A test reads it, and changes it for what happens outside the page.
#[derive(Default)]
pub(crate) struct Chats {
    pub kept: Vec<RowChat>,
    /// The latest inspection.
    pub inspection: String,
    /// Rows the latest inspection has no more.
    pub gone: Vec<String>,
    /// Rows that have another key in it: old and new.
    pub moved: Vec<(String, String)>,
    /// The line a conversation was asked about, when the number of equal lines changed since.
    pub other_place_than: Option<usize>,
    /// Nothing can be written.
    pub full: bool,
    /// No answer can be written that comes with its summary.
    pub no_summaries: bool,
    /// How long keeping a question takes, and reading the list, in milliseconds.
    pub ask_takes: u64,
    pub list_takes: u64,
    next: usize,
}

impl Chats {
    fn row_now(&self, row: &ChatRow) -> Option<ChatRow> {
        if self.gone.contains(&row.key) {
            return None;
        }
        let moved = self.moved.iter().find(|(old, _)| *old == row.key);
        let key = moved.map_or(&row.key, |(_, new)| new).clone();
        Some(ChatRow { key, ..row.clone() })
    }

    fn place(&self, chat: &RowChat) -> RowPlace {
        let before = |e: &RowExchange| e.inspection != self.inspection;
        RowPlace {
            row: self.row_now(&chat.row),
            node_id: String::new(),
            inspection: self.inspection.clone(),
            earlier: chat
                .exchanges
                .iter()
                .any(before)
                .then(|| "2026-11-02T10:00:00Z".to_string()),
            other_place_than: self.other_place_than,
        }
    }

    fn find(&mut self, id: &str) -> Option<&mut RowChat> {
        self.kept.iter_mut().find(|c| c.id.0 == id)
    }

    /// The questions and answers of the row with this path.
    pub(crate) fn of_path(&self, path: &str) -> Vec<(String, Option<String>)> {
        let chats = self.kept.iter().filter(|c| c.row.path == path);
        let said = |e: &RowExchange| {
            let answer = e.answer.as_ref().map(|a| a.text.clone());
            (e.question.clone(), answer)
        };
        chats.flat_map(|c| c.exchanges.iter().map(said)).collect()
    }
}

#[derive(Clone, Default)]
pub(crate) struct ChatsStub(pub Arc<Mutex<Chats>>);

const NOT_SAVED: &str = "The conversation could not be saved (the disk is full).";

fn after(ms: u64) -> std::time::Duration {
    std::time::Duration::from_millis(ms)
}

fn refused(status: u16, code: &str, message: &str) -> ResponseTemplate {
    let body = serde_json::json!({ "ok": false, "code": code, "message": message });
    ResponseTemplate::new(status).set_body_json(body)
}

impl ChatsStub {
    pub(crate) async fn mount(server: &MockServer) -> Self {
        let stub = Self::default();
        stub.0.lock().unwrap().inspection = "insp-1".to_string();
        Mock::given(path_regex(r"^/api/projects/[^/]+/chats(/.*)?$"))
            .respond_with(stub.clone())
            .mount(server)
            .await;
        stub
    }
}

impl Respond for ChatsStub {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut held = self.0.lock().unwrap();
        let path = request.url.path();
        let rest = path.split_once("/chats").expect("the route").1;
        let asked = |name: &str| {
            let mut query = request.url.query_pairs();
            query.find(|(k, _)| k == name).map(|(_, v)| v.into_owned())
        };
        let ok = |body: serde_json::Value| ResponseTemplate::new(200).set_body_json(body);
        if request.method.as_str() == "POST" && held.full {
            return refused(500, "chat_not_saved", NOT_SAVED);
        }
        match rest.trim_start_matches('/').split('/').collect::<Vec<_>>()[..] {
            [""] => {
                let line = |c: &RowChat| RowChatLine {
                    id: c.id.clone(),
                    row: c.row.clone(),
                    questions: c.exchanges.len(),
                    last_at: c
                        .exchanges
                        .last()
                        .map_or(String::new(), |e| e.asked_at.clone()),
                    place: held.place(c),
                };
                let mut chats: Vec<_> = held.kept.iter().map(line).collect();
                chats.sort_by(|a, b| b.last_at.cmp(&a.last_at));
                let list = RowChatList {
                    chats,
                    set_aside: false,
                };
                ok(serde_json::to_value(list).unwrap()).set_delay(after(held.list_takes))
            }
            ["open"] => {
                let (id, key) = (asked("chat"), asked("key"));
                let is_it = |c: &&RowChat| match &id {
                    Some(id) => c.id.0 == *id,
                    None => held.row_now(&c.row).map(|r| r.key) == key,
                };
                let chat = held.kept.iter().rev().find(is_it).cloned();
                let place = match &chat {
                    Some(c) => held.place(c),
                    None => RowPlace {
                        inspection: held.inspection.clone(),
                        ..RowPlace::default()
                    },
                };
                ok(serde_json::to_value(OpenedRowChat { chat, place }).unwrap())
            }
            ["ask"] => {
                let ask: AskRowChat = serde_json::from_slice(&request.body).expect("a question");
                held.next += 1;
                let n = held.next;
                let exchange = RowExchange {
                    id: ExchangeId(format!("question-{n}")),
                    question: ask.question,
                    asked_at: format!("2026-12-01T10:{n:02}:00Z"),
                    inspection: held.inspection.clone(),
                    line_before: None,
                    answer: None,
                };
                let parts: Vec<&str> = ask.key.split('\u{0}').collect();
                let row = ChatRow {
                    key: ask.key.clone(),
                    rule_id: "ACME-1".to_string(),
                    path: parts.get(1).copied().unwrap_or_default().to_string(),
                    ..ChatRow::default()
                };
                let id = ask.chat.unwrap_or_else(|| ChatId(format!("chat-{n}")));
                if held.find(&id.0).is_none() {
                    held.kept.push(RowChat {
                        id: id.clone(),
                        row,
                        exchanges: Vec::new(),
                    });
                }
                let row = held.find(&id.0).expect("there").row.clone();
                let Some(row) = held.row_now(&row) else {
                    return refused(409, "no_such_row", "There is no such row any more.");
                };
                let chat = held.find(&id.0).expect("there");
                chat.row = row.clone();
                chat.exchanges.retain(|e| Some(&e.id) != ask.again.as_ref());
                chat.exchanges.push(exchange.clone());
                let answer = AskedRowChat {
                    chat: id,
                    exchange: exchange.id,
                    row,
                    inspection: exchange.inspection,
                    line_before: None,
                };
                ok(serde_json::to_value(answer).unwrap()).set_delay(after(held.ask_takes))
            }
            [id, "answer"] => {
                let to: AnswerRowChat = serde_json::from_slice(&request.body).expect("an answer");
                if held.no_summaries && to.answer.summary.is_some() {
                    return refused(500, "chat_not_saved", NOT_SAVED);
                }
                let chat = held.find(id);
                let of = chat.and_then(|c| c.exchanges.iter_mut().find(|e| e.id == to.exchange));
                match of {
                    Some(e) => e.answer = Some(to.answer),
                    None => return refused(404, "no_such_question", "It is not there any more."),
                }
                ok(serde_json::json!({ "ok": true }))
            }
            [id, "delete"] => {
                held.kept.retain(|c| c.id.0 != id);
                ok(serde_json::json!({ "ok": true }))
            }
            _ => ResponseTemplate::new(404),
        }
    }
}
