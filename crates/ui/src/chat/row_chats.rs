//! The conversations about rows, as the chat holds them while it is open. Each row has its own;
//! the general chat is apart from them ([`super::ChatBubble`]).
//!
//! The server keeps them on disk (`GET` and `POST /api/projects/:id/chats…`). What is held here
//! is what is on the way: a question is addressed by its conversation and its own number, so an
//! answer lands on the question it belongs to, whichever row is on screen when it comes.

use std::collections::HashMap;

use camerata_api_types::row_chat::{
    take_out, AskedRowChat, ChatId, ChatRow, ExchangeId, OpenedRowChat, RowAnswer, RowChat,
    RowPlace,
};

use super::{ChatHistoryTurn, FindingContext, SentPieces};

pub(super) mod marks;
pub(super) mod send;
pub(super) mod view;
pub(super) mod wire;

/// One conversation of the open chat, for as long as it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct TalkId(u64);

/// What the model is told after the last answer from before the latest inspection. The person sees
/// a line there.
const ABOUT_AN_EARLIER_ONE: &str =
    "\n\n(Note from the app: The answers above were about an earlier inspection.)";

/// What the model is told after the last answer about `line`, when the later questions can be about
/// another place.
fn about_another_line(line: usize) -> String {
    format!(
        "\n\n(Note from the app: The answers above were about line {line} of the file. The same \
         code stood or stands in other places of it, and the questions below can be about another \
         one.)"
    )
}

/// One question of a conversation, for as long as the chat is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct AskNo(u64);

/// A question, its answer once it came, and what went wrong when it did not.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Asked {
    pub no: AskNo,
    /// `None` when the question could not be kept on disk.
    pub kept: Option<ExchangeId>,
    pub question: String,
    /// The inspection the row was read from; blank until the server has said.
    pub inspection: String,
    /// The line the questions before this one were about, when this one can be about another place.
    pub line_before: Option<usize>,
    pub answer: Option<RowAnswer>,
    /// The answer is on its way.
    pub waiting: bool,
    /// What the person is told under it: why it has no answer, or that it could not be saved.
    pub problem: Option<String>,
}

impl Asked {
    /// Its answer never came, so it can be asked again.
    pub(super) fn unanswered(&self) -> bool {
        self.answer.is_none() && !self.waiting
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Talk {
    pub no: TalkId,
    pub project: String,
    /// `None` until its first question is kept.
    pub id: Option<ChatId>,
    pub row: ChatRow,
    pub place: RowPlace,
    pub asked: Vec<Asked>,
    /// What stands in the compose box while another conversation is on screen.
    draft: String,
}

impl Talk {
    pub(super) fn waiting(&self) -> bool {
        self.asked.iter().any(|a| a.waiting)
    }

    /// The latest inspection has no such row: the conversation can be read and not gone on with.
    pub(super) fn row_is_gone(&self) -> bool {
        !self.asked.is_empty() && self.place.row.is_none()
    }

    /// The place after which the questions are about the row as it is now: the number of
    /// questions that were asked on an earlier inspection.
    pub(super) fn held_earlier(&self) -> usize {
        let now = self.place.inspection.as_str();
        let earlier = |a: &Asked| !a.inspection.is_empty() && a.inspection != now;
        let last = self.asked.iter().rposition(earlier);
        last.filter(|_| !now.is_empty()).map_or(0, |i| i + 1)
    }

    /// What goes with the next question: the answered ones.
    pub(super) fn history(&self) -> Vec<ChatHistoryTurn> {
        let turn = |role, content: &str| ChatHistoryTurn {
            role,
            content: content.to_string(),
            summary: None,
            project: Some(self.project.clone()),
            sent: SentPieces::default(),
        };
        let row = FindingContext::of_row(&self.project, &self.row);
        // Under the last answer, for the model.
        let note = |history: &mut Vec<ChatHistoryTurn>, words: &str| {
            if let Some(last) = history.last_mut() {
                // In both, because an older turn goes along as its summary alone.
                last.content.push_str(words);
                if let Some(summary) = &mut last.summary {
                    summary.push_str(words);
                }
            }
        };
        let earlier = self.held_earlier();
        let mut history = Vec::new();
        // An answer has come since a line was named: only that one is about the next line. A
        // question without an answer is not in the history.
        let mut unnamed = false;
        for (i, a) in self.asked.iter().enumerate() {
            if let Some(line) = a.line_before.filter(|_| std::mem::take(&mut unnamed)) {
                note(&mut history, &about_another_line(line));
            }
            if let Some(answer) = &a.answer {
                unnamed = true;
                history.push(turn("user", &a.question));
                history.push(ChatHistoryTurn {
                    summary: answer.summary.clone(),
                    sent: SentPieces::new(Some(&row), answer.sent.clone()),
                    ..turn("assistant", &answer.text)
                });
            }
            if i + 1 == earlier {
                note(&mut history, ABOUT_AN_EARLIER_ONE);
            }
        }
        history
    }

    /// The row stands at `place` in the latest inspection. The server compares it with the last
    /// question it holds; when a later one is only here, it is compared with that one.
    fn stands_at(&mut self, place: RowPlace) {
        self.place = place;
        if self.asked.last().is_some_and(|a| a.kept.is_none()) {
            let now = self.place.row.as_ref();
            self.place.other_place_than = now.and_then(|now| self.row.other_place_than(now));
        }
    }

    /// It is about a row of `repo`; a row that names no repository is taken for one.
    fn is_of(&self, project: &str, repo: &str) -> bool {
        let named = &self.row.repo;
        self.project == project && (named.is_empty() || named.eq_ignore_ascii_case(repo))
    }

    /// Something of it is only here, not on disk or not yet.
    fn only_here(&self) -> bool {
        self.waiting() || self.asked.iter().any(|a| a.problem.is_some())
    }
}

/// Two texts that belong in one compose box, so that neither is lost.
fn joined(first: String, then: String) -> String {
    match (first.is_empty(), then.is_empty()) {
        (true, _) => then,
        (_, true) => first,
        _ => format!("{first}\n{then}"),
    }
}

/// Every conversation held, and the one on screen (`None`: the general chat).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Desk {
    next: u64,
    talks: Vec<Talk>,
    shown: Option<TalkId>,
    general_draft: String,
    /// The text left in the general chat of a project, by project.
    left: HashMap<String, String>,
    /// What was on screen has been put by, and what comes next is not there yet.
    parked: bool,
}

impl Desk {
    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    pub(super) fn shown(&self) -> Option<&Talk> {
        self.shown.and_then(|no| self.talk(no))
    }

    pub(super) fn talk(&self, no: TalkId) -> Option<&Talk> {
        self.talks.iter().find(|t| t.no == no)
    }

    pub(super) fn talk_mut(&mut self, no: TalkId) -> Option<&mut Talk> {
        self.talks.iter_mut().find(|t| t.no == no)
    }

    pub(super) fn asked_mut(&mut self, no: TalkId, ask: AskNo) -> Option<&mut Asked> {
        let talk = self.talk_mut(no)?;
        talk.asked.iter_mut().find(|a| a.no == ask)
    }

    /// Put by what is on screen with `draft`, what stands in its compose box. The answer is what
    /// stands there until the next conversation is shown.
    pub(super) fn park(&mut self, draft: String) -> String {
        if self.parked {
            return draft;
        }
        self.parked = true;
        match self.shown.take().and_then(|no| self.talk_mut(no)) {
            Some(leaving) => leaving.draft = draft,
            None => self.general_draft = draft,
        }
        String::new()
    }

    /// Put `no` on screen (`None`: the general chat). `typed` is what was typed meanwhile; the
    /// answer is what belongs in the compose box now.
    pub(super) fn show(&mut self, no: Option<TalkId>, typed: String) -> String {
        self.parked = false;
        self.shown = no;
        let kept = match no.and_then(|no| self.talk_mut(no)) {
            Some(talk) => std::mem::take(&mut talk.draft),
            None => std::mem::take(&mut self.general_draft),
        };
        joined(kept, typed)
    }

    /// Put the general chat on screen. `draft` stays with the conversation left.
    pub(super) fn show_general(&mut self, draft: String) -> String {
        let typed = self.park(draft);
        self.show(None, typed)
    }

    /// Hold what the server has for the row `key`, on the conversation held for it already when
    /// something of that one is only here: the newest one, also one that has no id yet.
    pub(super) fn take_in(&mut self, project: &str, key: &str, opened: OpenedRowChat) -> TalkId {
        self.take(project, key, opened, |t| t.id.is_none() && t.row.key == key)
    }

    /// Hold the conversation that was asked for by its id, and no other one of its row.
    pub(super) fn take_in_named(
        &mut self,
        project: &str,
        key: &str,
        opened: OpenedRowChat,
    ) -> TalkId {
        self.take(project, key, opened, |_| false)
    }

    /// `or_it` says which conversations without the id of the opened one are meant as well.
    fn take(
        &mut self,
        project: &str,
        key: &str,
        opened: OpenedRowChat,
        or_it: impl Fn(&Talk) -> bool,
    ) -> TalkId {
        let OpenedRowChat { chat, place } = opened;
        let id = chat.as_ref().map(|c| c.id.clone());
        // Ids count from 1 in every project.
        let is_it = |t: &Talk| t.project == project && ((id.is_some() && t.id == id) || or_it(t));
        let mut newest_first = self.talks.iter_mut().rev();
        if let Some(talk) = newest_first.find(|t| t.only_here() && is_it(t)) {
            talk.stands_at(place);
            return talk.no;
        }
        // Nothing was asked here yet, or it is read again: what stands in its compose box stays.
        let mut draft = String::new();
        self.talks.retain_mut(|t| {
            let again = is_it(t);
            if again {
                draft = joined(std::mem::take(&mut draft), std::mem::take(&mut t.draft));
            }
            !again
        });
        let no = TalkId(self.number());
        let row = place.row.clone().or(chat.as_ref().map(|c| c.row.clone()));
        let row = row.unwrap_or_else(|| ChatRow {
            key: key.to_string(),
            ..ChatRow::default()
        });
        let asked = chat.map(|c| self.read(c)).unwrap_or_default();
        self.talks.push(Talk {
            no,
            project: project.to_string(),
            id,
            row,
            place,
            asked,
            draft,
        });
        no
    }

    fn read(&mut self, chat: RowChat) -> Vec<Asked> {
        let mut asked = Vec::with_capacity(chat.exchanges.len());
        for e in chat.exchanges {
            asked.push(Asked {
                no: AskNo(self.number()),
                kept: Some(e.id),
                question: e.question,
                inspection: e.inspection,
                line_before: e.line_before,
                answer: e.answer,
                waiting: false,
                problem: None,
            });
        }
        asked
    }

    /// The same row with nothing asked yet. The one before it stays held while something of it is
    /// only here.
    pub(super) fn afresh(&mut self, no: TalkId) -> Option<TalkId> {
        let mut talk = self.talk(no)?.clone();
        talk.no = TalkId(self.number());
        talk.id = None;
        talk.asked.clear();
        talk.place.earlier = None;
        talk.place.other_place_than = None;
        let fresh = talk.no;
        self.talks.push(talk);
        Some(fresh)
    }

    pub(super) fn drop_talk(&mut self, no: TalkId) {
        self.talks.retain(|t| t.no != no);
    }

    /// A conversation about a row of `repo` is on screen.
    pub(super) fn shows_repo(&self, project: &str, repo: &str) -> bool {
        self.shown().is_some_and(|t| t.is_of(project, repo))
    }

    /// The source of `repo` was deleted: every conversation about its rows goes, a question on its
    /// way included. The one on screen is put by first ([`Self::show_general`]).
    pub(super) fn drop_repo(&mut self, project: &str, repo: &str) {
        self.talks.retain(|t| !t.is_of(project, repo));
    }

    /// A question is on its way. One asked again leaves its place.
    pub(super) fn asking(
        &mut self,
        no: TalkId,
        question: &str,
        again: Option<AskNo>,
    ) -> Option<AskNo> {
        let ask = AskNo(self.number());
        let talk = self.talk_mut(no)?;
        talk.asked.push(Asked {
            no: ask,
            kept: None,
            question: question.to_string(),
            inspection: String::new(),
            line_before: None,
            answer: None,
            waiting: true,
            problem: None,
        });
        let again = |a: &Asked| Some(a.no) == again;
        take_out(&mut talk.asked, again, |a| &mut a.line_before);
        Some(ask)
    }

    /// The question is on disk, about the row as the latest inspection has it.
    pub(super) fn is_kept(&mut self, no: TalkId, ask: AskNo, asked: &AskedRowChat) {
        let Some(talk) = self.talk_mut(no) else {
            return;
        };
        talk.id = Some(asked.chat.clone());
        talk.row = asked.row.clone();
        talk.place.row = Some(asked.row.clone());
        talk.place.inspection.clone_from(&asked.inspection);
        // From here on the conversation is about this row.
        talk.place.other_place_than = None;
        if let Some(a) = talk.asked.iter_mut().find(|a| a.no == ask) {
            a.kept = Some(asked.exchange.clone());
            a.inspection.clone_from(&asked.inspection);
            a.line_before = a.line_before.or(asked.line_before);
        }
    }

    /// The question goes out without being saved, about the row as it was opened. From here on the
    /// conversation is about that row.
    pub(super) fn is_not_kept(&mut self, no: TalkId, ask: AskNo) {
        let Some(talk) = self.talk_mut(no) else {
            return;
        };
        if let Some(row) = &talk.place.row {
            talk.row = row.clone();
        }
        let line = talk.place.other_place_than.take();
        if let Some(a) = talk.asked.iter_mut().find(|a| a.no == ask) {
            a.line_before = a.line_before.or(line);
        }
    }

    /// `project` is left: everything of it leaves the screen, `draft` in the compose box included.
    /// What is only here stays held: a question that still waits for its answer, what could not be
    /// saved and every text that was typed and not sent.
    pub(super) fn leave_project(&mut self, project: &str, draft: String) {
        let general = self.show_general(draft);
        self.talks.retain(|t| t.only_here() || !t.draft.is_empty());
        // Without a project nobody could say later where it belongs.
        if !general.is_empty() && !project.is_empty() {
            self.left.insert(project.to_string(), general);
        }
    }

    /// `project` is open. The answer is what belongs in the compose box, where `draft` stands: the
    /// text left in the general chat of this project comes back.
    pub(super) fn enter_project(&mut self, project: &str, draft: String) -> String {
        let Some(left) = self.left.remove(project) else {
            return draft;
        };
        if self.shown.is_none() && !self.parked {
            return joined(left, draft);
        }
        self.general_draft = joined(left, std::mem::take(&mut self.general_draft));
        draft
    }
}

#[cfg(test)]
mod tests;
