//! Asking a question: in the general chat, and on a row, where the question is kept on disk
//! before it is sent and its answer when it comes.

use camerata_api_types::row_chat::{AnswerRowChat, AskRowChat, AskedRowChat, RowAnswer};
use camerata_ui::app_folder::AppFolder;
use dioxus::prelude::*;

use super::super::{
    chat_reply_text, fetch_focused_finding, run_turn, store_summary, turns_to_history,
    ChatHistoryTurn, FindingContext, Question, SentPieces, Turn, TurnRun,
};
use super::marks::RowChatMarks;
use super::{wire, AskNo, Desk, TalkId};
use crate::toast::{push_toast, Toast, ToastKind};

async fn run(
    folder: AppFolder,
    question: Question,
    of_project: Option<&str>,
    history: Vec<ChatHistoryTurn>,
) -> Result<TurnRun, String> {
    // The Bombe is reserved for AI work: it runs while the assistant is thinking.
    let _guard = crate::loading::LoadingGuard::new();
    run_turn(folder, question, of_project, history).await
}

/// The general chat's transcript. `generation` counts how often it was cleared: a reply to a
/// question from before that is dropped.
#[derive(Clone, Copy)]
pub(in crate::chat) struct GeneralChat {
    pub turns: Signal<Vec<Turn>>,
    pub sending: Signal<bool>,
    pub generation: Signal<u32>,
}

impl GeneralChat {
    pub(in crate::chat) fn clear(mut self) {
        self.turns.write().clear();
        self.sending.set(false);
        *self.generation.write() += 1;
    }

    pub(in crate::chat) async fn send(mut self, folder: AppFolder, question: Question) {
        let turn = |role, text: String| Turn {
            role,
            text,
            summary: None,
            project: None,
            sent: SentPieces::default(),
            looked_at: None,
        };
        let asked = question.text.clone();
        // The turns before this question: the server renders them and the question separately.
        let history = turns_to_history(&self.turns.peek());
        self.turns.write().push(turn("you", asked.clone()));
        self.sending.set(true);
        let sent_in = *self.generation.peek();
        let run = run(folder, question, None, history).await;
        if *self.generation.peek() != sent_in {
            return;
        }
        self.sending.set(false);
        let run = match run {
            Ok(run) => run,
            Err(why) => return self.turns.write().push(turn("ai", why)),
        };
        let reply = chat_reply_text(run.reply.clone());
        let at = self.turns.peek().len();
        self.turns.write().push(Turn {
            project: run.project(),
            sent: run.sent(),
            looked_at: run.looked_at(),
            ..turn("ai", reply.clone())
        });
        // The finished turn is summarized once and the summary is stored with it (#1136).
        let summary = run.summary(&asked, &reply).await;
        if *self.generation.peek() == sent_in {
            store_summary(&mut self.turns.write(), at, summary);
        }
    }
}

/// A question on a row, addressed so that its answer finds it wherever the person is by then.
#[derive(Clone, Copy)]
pub(in crate::chat) struct RowQuestion {
    pub desk: Signal<Desk>,
    pub marks: RowChatMarks,
    pub talk: TalkId,
    /// The unanswered question this one asks again.
    pub again: Option<AskNo>,
    pub toasts: Signal<Vec<Toast>>,
}

impl RowQuestion {
    /// Keep the question, ask it and keep the answer. `read_on` is the inspection the finding in
    /// `question` was read from: after another one the finding is read again first, so the model
    /// never gets the old one.
    pub(in crate::chat) async fn send(
        mut self,
        folder: AppFolder,
        question: Question,
        read_on: String,
    ) {
        let (project, body) = {
            let desk = self.desk.peek();
            let Some(talk) = desk.talk(self.talk) else {
                return;
            };
            let again = talk.asked.iter().find(|a| Some(a.no) == self.again);
            let body = AskRowChat {
                chat: talk.id.clone(),
                again: again.and_then(|a| a.kept.clone()),
                key: talk.row.key.clone(),
                question: question.text.clone(),
            };
            (talk.project.clone(), body)
        };
        let asking = self
            .desk
            .write()
            .asking(self.talk, &question.text, self.again);
        let Some(ask) = asking else {
            return;
        };
        let kept = match wire::ask(&folder, &project, &body).await {
            Ok(kept) => {
                self.desk.write().is_kept(self.talk, ask, &kept);
                Some(kept)
            }
            Err(e) if e.is_not_kept() => {
                self.desk.write().is_not_kept(self.talk, ask);
                let why = format!(
                    "{} So this question and its answer are gone when the app closes.",
                    e.message
                );
                self.say(ask, why);
                None
            }
            Err(e) => {
                self.stop(ask, format!("This question was not asked: {}", e.message));
                if e.code == "no_such_row" {
                    if let Some(talk) = self.desk.write().talk_mut(self.talk) {
                        talk.place.row = None;
                    }
                }
                return;
            }
        };
        if self.desk.peek().talk(self.talk).is_none() {
            // Deleted while the question was being saved, when it had no name to be deleted by.
            if let Some(kept) = kept {
                self.undo(&folder, &project, &kept).await;
            }
            return;
        }
        let list = async {
            if kept.is_some() {
                self.marks.read_again(&project).await;
            }
        };
        let answer = self.ask(folder, &project, ask, kept.as_ref(), question, &read_on);
        tokio::join!(list, answer);
    }

    /// Ask the question that stands under `ask` and keep its answer.
    async fn ask(
        mut self,
        folder: AppFolder,
        project: &str,
        ask: AskNo,
        kept: Option<&AskedRowChat>,
        mut question: Question,
        read_on: &str,
    ) {
        if let Some(why) = refocus(project, &mut question, read_on, kept).await {
            let why = format!("The finding could not be read ({why}), so nothing was asked.");
            self.stop(ask, why);
            return;
        }
        // Read only now: which answers are about an earlier inspection is known once the question
        // is kept.
        let history = self.desk.peek().talk(self.talk).map(|t| t.history());
        let Some(history) = history else {
            return;
        };
        let text = question.text.clone();
        let run = match run(folder.clone(), question, Some(project), history).await {
            Ok(run) => run,
            Err(why) => return self.stop(ask, why),
        };
        if run.reply.is_err() || run.reply.as_ref().is_ok_and(|r| r.text.trim().is_empty()) {
            self.stop(ask, chat_reply_text(run.reply));
            return;
        }
        let mut answer = RowAnswer {
            text: chat_reply_text(run.reply.clone()),
            summary: None,
            sent: run.sent().into_ids(),
            looked_at: run.looked_at(),
        };
        if let Err(why) = self.keep(&folder, project, ask, kept, &answer).await {
            self.say(ask, why);
        }
        // Written once, and again with its summary. What the first write said stands until the
        // second one is done: when the summary alone cannot be saved, the answer is still on disk.
        answer.summary = Some(run.summary(&text, &answer.text).await);
        let _ = self.keep(&folder, project, ask, kept, &answer).await;
    }

    /// Delete a conversation the person has deleted before the server had named it.
    async fn undo(self, folder: &AppFolder, project: &str, kept: &AskedRowChat) {
        match wire::delete(folder, project, &kept.chat).await {
            Err(e) if !e.is_gone() => {
                let why = format!("The conversation was not deleted. {}", e.message);
                push_toast(self.toasts, ToastKind::Error, why);
            }
            _ => {}
        }
        self.marks.read_again(project).await;
    }

    /// Say `problem` under the question.
    fn say(&mut self, ask: AskNo, problem: String) {
        if let Some(a) = self.desk.write().asked_mut(self.talk, ask) {
            a.problem = Some(problem);
        }
    }

    /// The question has no answer, and why.
    fn stop(&mut self, ask: AskNo, problem: String) {
        if let Some(a) = self.desk.write().asked_mut(self.talk, ask) {
            a.waiting = false;
            a.problem = Some(problem);
        }
    }

    /// Put the answer on the desk and on disk. `Err` is what the person is told when it could not
    /// be saved.
    async fn keep(
        &mut self,
        folder: &AppFolder,
        project: &str,
        ask: AskNo,
        kept: Option<&AskedRowChat>,
        answer: &RowAnswer,
    ) -> Result<(), String> {
        if let Some(a) = self.desk.write().asked_mut(self.talk, ask) {
            a.answer = Some(answer.clone());
            a.waiting = false;
        }
        let Some(kept) = kept else {
            return Ok(());
        };
        let body = AnswerRowChat {
            exchange: kept.exchange.clone(),
            answer: answer.clone(),
        };
        match wire::answer(folder, project, &kept.chat, &body).await {
            Ok(()) => {
                if let Some(a) = self.desk.write().asked_mut(self.talk, ask) {
                    a.problem = None;
                }
                Ok(())
            }
            // Deleted while the answer was on its way: there is nothing to keep it for.
            Err(e) if e.is_gone() => Ok(()),
            Err(e) => {
                let why = match e.is_not_kept() {
                    true => e.message,
                    false => format!("The answer could not be saved: {}", e.message),
                };
                Err(format!("{why} The answer is gone when the app closes."))
            }
        }
    }
}

/// Read the finding again when the question was kept for another inspection than the one it was
/// read from, or for a row that has another key now. The answer is why it could not be read.
async fn refocus(
    project: &str,
    question: &mut Question,
    read_on: &str,
    kept: Option<&AskedRowChat>,
) -> Option<String> {
    let (Some(kept), Some(finding)) = (kept, question.finding.as_mut()) else {
        return None;
    };
    if kept.inspection == read_on && kept.row.key == finding.site_key {
        return None;
    }
    match fetch_focused_finding(project, &kept.row.key).await {
        Ok(read) => {
            *finding = FindingContext {
                focused: read.text,
                code: read.code,
                inspection: read.inspection,
                serial: finding.serial,
                ..FindingContext::of_row(project, &kept.row)
            };
            None
        }
        Err(why) => Some(why),
    }
}
