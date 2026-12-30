//! The chat conversations a reviewer holds about single rows of the review: what is kept of them
//! and what the routes under `/api/projects/:id/chats` take and answer.
//!
//! They are the person's own working material: never in a client package, a CSV, a ticket or a
//! log, and removed with the project.

use serde::{Deserialize, Serialize};

use crate::chat_look_up::LookedAt;

/// Names one conversation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChatId(pub String);

/// Names one question of a conversation, with its answer.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ExchangeId(pub String);

/// The row a conversation is about, as it was when the last question was asked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatRow {
    /// The row's stable key.
    pub key: String,
    pub rule_id: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub line: usize,
    /// In how many places of that file the inspection had this same code, this one included. The
    /// key counts them from the top. `None`: not known.
    #[serde(default)]
    pub places: Option<usize>,
}

impl ChatRow {
    /// The line this row stood in when it was asked about, when `now` can be another one: the code
    /// stood or stands in several places of the file, and `now` is not in that line.
    pub fn other_place_than(&self, now: &ChatRow) -> Option<usize> {
        let several = |row: &ChatRow| row.places.is_some_and(|n| n > 1);
        (now.line != self.line && (several(self) || several(now))).then_some(self.line)
    }
}

/// One conversation about one row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowChat {
    pub id: ChatId,
    pub row: ChatRow,
    pub exchanges: Vec<RowExchange>,
}

/// A question, and its answer once it came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowExchange {
    pub id: ExchangeId,
    pub question: String,
    /// RFC 3339, UTC.
    pub asked_at: String,
    /// The inspection the row was read from; blank when the project had none.
    #[serde(default)]
    pub inspection: String,
    /// The line the questions before this one were about, when this one can be about another place
    /// with the same code ([`ChatRow::other_place_than`]).
    #[serde(default)]
    pub line_before: Option<usize>,
    #[serde(default)]
    pub answer: Option<RowAnswer>,
}

/// Take the question `again` out of `asked`. What it said about the ones before it
/// ([`RowExchange::line_before`]) is then said by the one after it. When it said nothing, they were
/// about the same place as it was, and what the one after it says holds for them too.
pub fn take_out<T>(
    asked: &mut Vec<T>,
    again: impl Fn(&T) -> bool,
    line_before: impl Fn(&mut T) -> &mut Option<usize>,
) {
    let Some(at) = asked.iter().position(again) else {
        return;
    };
    let mut gone = asked.remove(at);
    if let Some(next) = asked.get_mut(at) {
        let line = *line_before(&mut gone);
        let next = line_before(next);
        *next = line.or(*next);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowAnswer {
    pub text: String,
    /// The turn's short summary, written once.
    #[serde(default)]
    pub summary: Option<String>,
    /// The pieces the answer was given with the row, which a further question can build on.
    #[serde(default)]
    pub sent: Vec<String>,
    /// What the app says below the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looked_at: Option<LookedAt>,
}

/// Where a conversation's row stands in the project's latest inspection.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowPlace {
    /// The row there, under the key it has there. `None`: that inspection has no such row.
    #[serde(default)]
    pub row: Option<ChatRow>,
    /// The sub-group the row stands in, for the door to it in the table.
    #[serde(default)]
    pub node_id: String,
    /// The project's latest inspection; blank when it has none.
    #[serde(default)]
    pub inspection: String,
    /// When questions were asked on an earlier inspection: when the last of those was started
    /// (RFC 3339), or blank when it is not kept any more.
    #[serde(default)]
    pub earlier: Option<String>,
    /// The line the last question was about, when the row can be another one by now
    /// ([`ChatRow::other_place_than`]).
    #[serde(default)]
    pub other_place_than: Option<usize>,
}

/// One line of the project's list of conversations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowChatLine {
    pub id: ChatId,
    pub row: ChatRow,
    pub questions: usize,
    /// When the last question was asked (RFC 3339, UTC).
    pub last_at: String,
    pub place: RowPlace,
}

/// `GET /api/projects/:id/chats`: newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowChatList {
    pub chats: Vec<RowChatLine>,
    /// The project's saved conversations could not be read, and their file was put aside.
    #[serde(default)]
    pub set_aside: bool,
}

/// `GET /api/projects/:id/chats/open`: one conversation, or `chat: null` for a row with none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenedRowChat {
    pub chat: Option<RowChat>,
    #[serde(default)]
    pub place: RowPlace,
}

/// `POST /api/projects/:id/chats/ask`: keep a question before it is sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskRowChat {
    /// The conversation it belongs to; `None` starts one.
    #[serde(default)]
    pub chat: Option<ChatId>,
    /// The question is this earlier one, asked again: it takes its place at the end.
    #[serde(default)]
    pub again: Option<ExchangeId>,
    /// The row's key.
    pub key: String,
    pub question: String,
}

/// What [`AskRowChat`] is answered with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedRowChat {
    pub chat: ChatId,
    pub exchange: ExchangeId,
    /// The row as the latest inspection has it, and that inspection.
    pub row: ChatRow,
    pub inspection: String,
    /// [`RowExchange::line_before`] of the kept question.
    #[serde(default)]
    pub line_before: Option<usize>,
}

/// `POST /api/projects/:id/chats/:chat_id/answer`: the answer to a kept question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerRowChat {
    pub exchange: ExchangeId,
    pub answer: RowAnswer,
}
