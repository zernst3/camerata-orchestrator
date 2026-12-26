//! Asking the judge: the calls of one round, and what each reply decided.
//!
//! The first round asks about up to [`super::IDS_PER_CALL`] ids a call. Every item of a reply that
//! can be read is judged by itself: its answer is taken, or the item goes to the second round with
//! the reason. A reply that cannot be read at all is asked again once, whole.
//!
//! The second round asks about each such item alone, once, naming the reason and the rules it may
//! name. One call an item, and not one for all of them, so that a stored reply is either an answer
//! or nothing: a resume then reads back every answer paid for and asks only about what is left.

use std::collections::BTreeMap;

use super::reply::{self, Answer};
use super::{clip, MAX_REASON_CHARS};
use crate::ai_audit::stage_batch::{
    run_stage, ItemReject, StageCtx, StageFeedback, StageItems, StageMode, StageSettings,
};
use crate::ai_audit::{AttemptRecord, FailureClass, UsageMeter};
use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::rule_fit::{FitBy, FitOutcome, JudgeItem, RuleFitDecision};
use crate::stage_telemetry::Stage;

/// The longest refused rule name a reason repeats: a name is a few words, and more of a model's
/// text has no place in the next prompt.
const MAX_NAMED_CHARS: usize = 80;

/// One call: its checkpoint id, the ids it asks about, and the request.
pub(super) type Call = (String, Vec<JudgeItem>, LlmRequest);

/// Which of the two rounds a set of calls is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Round {
    /// Every id, several to a call.
    First,
    /// One id a call: the ones whose first answer could not be used.
    Again,
}

/// What stands for every call of the stage.
pub(super) struct Asker<'a> {
    pub llm: &'a dyn LlmPort,
    pub meter: &'a UsageMeter,
    pub repo: String,
    pub model: String,
    pub effort: String,
    pub batch: bool,
    pub cli_backend: bool,
    pub job: Option<(&'a crate::jobs::JobStore, &'a str)>,
    pub feedback: Option<(&'a crate::transcript::TranscriptStore, &'a str)>,
}

/// An id a round decided nothing about.
pub(super) struct Left {
    pub item: JudgeItem,
    pub why: Why,
}

/// Why nothing was decided about an id.
pub(super) enum Why {
    /// The reply could be read and this item's answer could not be used.
    Slip(String),
    /// The call failed, was stopped or had no usable reply.
    Failed {
        class: FailureClass,
        reason: String,
        attempts: Vec<AttemptRecord>,
    },
    /// The run was cancelled, or ended, before the call did.
    NotFinished(&'static str),
    /// A rerun never asks a model, and the saved run holds no reply for the call.
    NotStored,
}

/// What a round came to: a decision or a reason for every id it was given.
#[derive(Default)]
pub(super) struct RoundEnd {
    pub decided: Vec<RuleFitDecision>,
    pub left: Vec<Left>,
    /// Calls answered from the saved run's stored replies.
    pub replayed: u64,
}

impl Asker<'_> {
    /// Send `calls` as one round, under the checkpoint named `checkpoint`.
    pub(super) async fn ask(&self, round: Round, calls: Vec<Call>, checkpoint: &str) -> RoundEnd {
        let mut end = RoundEnd::default();
        let mut items = FitItems {
            asker: self,
            round,
            order: Vec::new(),
            requests: BTreeMap::new(),
            asked: BTreeMap::new(),
            refused: BTreeMap::new(),
            read: BTreeMap::new(),
        };
        // A rerun never asks a model: a call its saved run holds no reply for is not sent.
        let rerun = crate::checkpoint::in_rerun_scope();
        for (id, asked, request) in calls {
            let stored = self.llm.replays(&request);
            if stored {
                end.replayed += 1;
            } else if rerun {
                end.left.extend(asked.into_iter().map(|item| Left {
                    item,
                    why: Why::NotStored,
                }));
                continue;
            }
            items.order.push(id.clone());
            items.requests.insert(id.clone(), request);
            items.asked.insert(id, asked);
        }
        if items.order.is_empty() {
            return end;
        }
        let (chosen, batch_api) = crate::ai_audit::stage_batch::mode_and_api(
            self.llm,
            self.batch && !self.cli_backend,
            1,
        );
        let mode = if matches!(chosen, StageMode::Batch) {
            StageMode::Batch
        } else {
            StageMode::parallel_default(self.cli_backend)
        };
        let checkpoint = crate::checkpoint::stage_checkpoint(checkpoint);
        let ctx = StageCtx {
            repo: &self.repo,
            model: &self.model,
            realtime: self.llm,
            batch: batch_api,
            meter: Some(self.meter),
            job: self.job,
            checkpoint: checkpoint.as_ref(),
            settings: StageSettings::default(),
            feedback: self.feedback.map(|(store, key)| StageFeedback {
                store,
                key,
                name: "Rule fit",
            }),
        };
        let ran = run_stage(Stage::RuleFit, &mut items, mode, &ctx).await;
        let not_sent = ran.cancelled.map(|c| c.not_sent).unwrap_or_default();
        for id in &items.order {
            if let Some(read) = items.read.remove(id) {
                end.decided.extend(read.decided);
                end.left
                    .extend(read.slips.into_iter().map(|(item, why)| Left {
                        item,
                        why: Why::Slip(why),
                    }));
                continue;
            }
            let failed = ran.failed.iter().find(|f| f.id == *id);
            for item in items.asked.remove(id).unwrap_or_default() {
                let why = match failed {
                    Some(f) => Why::Failed {
                        class: f.class,
                        reason: f.reason.clone(),
                        attempts: f.attempts.clone(),
                    },
                    None if not_sent.contains(id) => {
                        Why::NotFinished("the run was cancelled before the judge was asked")
                    }
                    None => {
                        Why::NotFinished("the judge's call did not finish, so nothing was decided")
                    }
                };
                end.left.push(Left { item, why });
            }
        }
        end
    }
}

/// The calls of one round, in the shape the shared runner takes.
struct FitItems<'a> {
    asker: &'a Asker<'a>,
    round: Round,
    order: Vec<String>,
    requests: BTreeMap<String, LlmRequest>,
    asked: BTreeMap<String, Vec<JudgeItem>>,
    /// Calls whose first reply was turned down whole, with the reason.
    refused: BTreeMap<String, ItemReject>,
    /// What each reply that could be read decided, and the items whose answer could not be used.
    read: BTreeMap<String, ReadReply>,
}

/// One reply that could be read.
#[derive(Default)]
struct ReadReply {
    decided: Vec<RuleFitDecision>,
    /// The items whose answer could not be used, each with the reason.
    slips: Vec<(JudgeItem, String)>,
}

impl FitItems<'_> {
    /// Turn the last reply to the call `id` down whole, and say so on the stored replies. The
    /// last word on a call is set aside, so that a resume asks again. A first reply that is asked
    /// again whole is only given its reason: a rerun reads it back to reach the second one, and it
    /// is set aside with that one when neither could be used.
    fn turn_down(&mut self, id: &String, reason: String) -> ItemReject {
        let reject = ItemReject::new(reason);
        let sent = self.requests[id].clone();
        if let Some(first) = self.refused.get(id) {
            self.note(&sent, &first.reason, true);
            if let Some(again) = self.retry(id, first) {
                self.note(&again, &reject.reason, true);
            }
        } else {
            self.note(&sent, &reject.reason, self.retry(id, &reject).is_none());
        }
        self.refused.insert(id.clone(), reject.clone());
        reject
    }

    fn note(&self, sent: &LlmRequest, reason: &str, whole: bool) {
        let key = crate::run_store::journal::request_key(sent);
        self.asker.llm.note_rejected_reply(&key, reason, whole);
    }

    fn decide(&self, item: &JudgeItem, answers: &[&Answer]) -> Result<RuleFitDecision, String> {
        let (rule, reason) = usable_answer(item, answers)?;
        Ok(RuleFitDecision {
            invented_id: item.id.id.clone(),
            outcome: if rule.is_empty() {
                FitOutcome::NoFit
            } else {
                FitOutcome::Fit
            },
            rule_id: rule,
            reason: clip(&crate::client_text::plain(&reason), MAX_REASON_CHARS),
            by: FitBy::Model,
            model: self.asker.model.clone(),
            effort: self.asker.effort.clone(),
        })
    }
}

/// The one answer to `item`, as `(the rule as the item lists it, or empty for no fit, the
/// reason)`. `Err` says, of "it", why there is none to use: nothing is ever guessed.
fn usable_answer(item: &JudgeItem, answers: &[&Answer]) -> Result<(String, String), String> {
    let mut usable: Option<(String, String)> = None;
    for answer in answers {
        let Some(said) = &answer.said else {
            return Err("its answer was not in the form asked for".to_string());
        };
        let rule = match &said.rule {
            None => String::new(),
            Some(named) => item
                .rules
                .iter()
                .map(|(rule_id, _, _)| rule_id)
                .find(|rule_id| rule_id.eq_ignore_ascii_case(named))
                .cloned()
                .ok_or_else(|| {
                    let named = clip(&named.replace('`', ""), MAX_NAMED_CHARS);
                    let why = format!(
                        "it named the rule `{named}`, which is not one of the rules listed under it"
                    );
                    crate::failure::scrub_message(&why, crate::failure::MAX_RECORD_MESSAGE_CHARS)
                })?,
        };
        match &usable {
            Some((earlier, _)) if *earlier != rule => {
                return Err("it was answered twice, and the two answers differ".to_string());
            }
            Some(_) => {}
            None => usable = Some((rule, said.reason.clone())),
        }
    }
    usable.ok_or_else(|| "it has no answer".to_string())
}

impl StageItems for FitItems<'_> {
    type Id = String;

    fn items(&self) -> Vec<(String, LlmRequest)> {
        self.order
            .iter()
            .map(|id| (id.clone(), self.requests[id].clone()))
            .collect()
    }

    /// Takes the reply when it can be read, with the slips of single items set apart for the
    /// second round. In that round the reply is about one item, so its slip is the reply's.
    fn absorb(&mut self, id: &String, resp: LlmResponse) -> Result<(), ItemReject> {
        let answers = match reply::read(&resp.text) {
            Ok(answers) => answers,
            Err(why) => return Err(self.turn_down(id, why)),
        };
        let mut read = ReadReply::default();
        for (i, item) in self.asked[id].iter().enumerate() {
            let its: Vec<&Answer> = answers.iter().filter(|a| a.n == i + 1).collect();
            match self.decide(item, &its) {
                Ok(decision) => read.decided.push(decision),
                Err(why) => read.slips.push((item.clone(), why)),
            }
        }
        if let Some((_, why)) = read.slips.first() {
            if self.round == Round::Again {
                let why = why.clone();
                return Err(self.turn_down(id, why));
            }
            let why = format!(
                "{} of {} item(s) not usable and asked again alone: {}",
                read.slips.len(),
                self.asked[id].len(),
                read.slips
                    .iter()
                    .map(|(item, why)| format!("{} ({why})", item.id.id))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
            self.note(&self.requests[id], &why, false);
            // The answers not used are tokens spent for nothing, by their share of the reply.
            self.asker.meter.record_wasted_share(
                Stage::RuleFit,
                &resp,
                read.slips.len() as f64 / self.asked[id].len() as f64,
            );
        }
        self.read.insert(id.clone(), read);
        Ok(())
    }

    /// A first reply that could not be read is asked again once, whole. The second round is
    /// itself the repeat.
    fn retry(&self, id: &String, reject: &ItemReject) -> Option<LlmRequest> {
        if self.round == Round::Again {
            return None;
        }
        let mut again = self.requests.get(id)?.clone();
        again.prompt.push_str(&format!(
            "\n\nYour previous reply was refused: {}. Answer again with one JSON object, an \
             answer for every numbered item.\n",
            reject.reason
        ));
        crate::ai_audit::request_budget::ensure_request_fits(&again).ok()?;
        Some(again)
    }
}
