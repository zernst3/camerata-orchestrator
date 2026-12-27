//! The judge's calls: what is asked, what is asked again and what a resume picks up.
//!
//! A reply is read item by item ([`super::reply`]). What it answered is kept. The items it gave no
//! usable answer for are asked about once more, in a call of their own that holds only them; what
//! that second call leaves open too stays not judged. An item with two answers is not asked again
//! in the same run: the judge did answer, twice.
//!
//! A reply that costs nothing (kept by the stage's checkpoint, or stored in the run's journal) was
//! an earlier attempt's, so what it left open may be asked about once more in this one, an item
//! with two answers included. That is how a resume goes on where the run stopped: it reads every
//! stored reply, and pays only for the items none of them answered.
//!
//! The second call is an ordinary call of the stage: it is metered, held by the spend limit, a
//! cost checkpoint, an outage and Stop, kept by the checkpoint, and the same on the CLI, the API
//! and in a batch, because the shared runner sends it.

use std::collections::{BTreeMap, BTreeSet};

use super::judge::{call_key, judge_request, planned_max_tokens, IDS_PER_CALL};
use super::reply::{read_reply, ItemAnswer, ReadReply};
use super::JudgeItem;
use crate::ai_audit::stage_batch::{
    run_stage, ItemReject, StageCtx, StageItems, StageMode, StageOutcome,
};
use crate::ai_audit::{AttemptRecord, FailureClass};
use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::prompt_frame::FrameNonce;
use crate::stage_telemetry::Stage;

/// Why an id has no decision.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Left {
    pub why: String,
    /// `None` for an id that was never asked about (a rerun without a stored reply), which is not
    /// a failure.
    pub failed: Option<(FailureClass, Vec<AttemptRecord>)>,
}

/// What the judge's calls came to, by finder-named id.
#[derive(Debug, Default)]
pub(super) struct Judged {
    /// The rule (or none) and the reason, for every id with one usable answer.
    pub answers: BTreeMap<String, (Option<String>, String)>,
    /// Every other id.
    pub left: BTreeMap<String, Left>,
    /// The numbers replies answered that nobody asked about.
    pub unasked: Vec<u64>,
    /// How many of the metered calls were read back and not sent.
    pub replayed: u64,
}

/// One call: the items it asks about, numbered from 1 in this order, and how it asks.
#[derive(Debug, Clone)]
struct Call {
    asked: Vec<JudgeItem>,
    request: LlmRequest,
    max_tokens: u32,
    /// How many times these very items were asked about before. It is part of the prompt, so that
    /// asking again is a request of its own: a batch of an unchanged request is answered from the
    /// run's store with the reply that was no use.
    ask: u32,
    /// Whether what the reply leaves open may be asked about once more.
    may_ask_again: bool,
}

/// What stays the same for every call of a run.
pub(super) struct Asker<'a> {
    pub model: &'a str,
    pub nonce: &'a FrameNonce,
    pub llm: &'a dyn LlmPort,
}

impl Asker<'_> {
    fn call(&self, asked: Vec<JudgeItem>, max_tokens: u32, ask: u32, may_ask_again: bool) -> Call {
        Call {
            request: judge_request(self.model, &asked, self.nonce, max_tokens, ask),
            asked,
            max_tokens,
            ask,
            may_ask_again,
        }
    }

    fn key(&self, asked: &[JudgeItem]) -> String {
        call_key(self.model, asked)
    }

    /// The calls about what `read` left open of `call`, each with its key. `free` says the reply
    /// was an earlier attempt's. `asked_before` counts the times an item list was asked about
    /// without a reply being kept.
    fn again(
        &self,
        call: &Call,
        read: &ReadReply,
        free: bool,
        asked_before: &BTreeMap<String, u32>,
    ) -> Vec<(String, Call)> {
        if !free && !call.may_ask_again {
            return Vec::new();
        }
        let pick = |wanted: fn(&ItemAnswer) -> bool| -> Vec<JudgeItem> {
            call.asked
                .iter()
                .zip(&read.answers)
                .filter(|(_, a)| wanted(a))
                .map(|(item, _)| item.clone())
                .collect()
        };
        let mut lists = vec![pick(|a| matches!(a, ItemAnswer::Open(_)))];
        if free {
            lists.push(pick(|a| matches!(a, ItemAnswer::Twice)));
        }
        lists
            .into_iter()
            .filter(|asked| !asked.is_empty())
            .map(|asked| {
                let key = self.key(&asked);
                let ask = if asked.len() == call.asked.len() {
                    call.ask + 1
                } else {
                    1 + asked_before.get(&key).copied().unwrap_or(0)
                };
                // The room for the reply stays the first call's: a reply cut off at the output
                // limit is not asked again under a tighter one.
                (key, self.call(asked, call.max_tokens, ask, free))
            })
            .collect()
    }
}

/// The calls of one round, in the shape the shared runner takes.
struct Round {
    calls: BTreeMap<String, Call>,
    read: BTreeMap<String, ReadReply>,
}

impl StageItems for Round {
    type Id = String;

    fn items(&self) -> Vec<(String, LlmRequest)> {
        self.calls
            .iter()
            .map(|(key, call)| (key.clone(), call.request.clone()))
            .collect()
    }

    /// A reply is kept (and so read back by a resume) when it settles something. One that
    /// settles nothing is turned down, so that a resume asks the same question again.
    fn absorb(&mut self, key: &String, resp: LlmResponse) -> Result<(), ItemReject> {
        let read = read_reply(&resp.text, &self.calls[key].asked);
        let refused = read.settles_nothing();
        self.read.insert(key.clone(), read);
        refused.map_or(Ok(()), |why| Err(ItemReject::new(why)))
    }

    /// The runner's own second try is not used: what is open is asked in a round of its own,
    /// without the items that were answered.
    fn retry(&self, _key: &String, _reject: &ItemReject) -> Option<LlmRequest> {
        None
    }
}

/// Ask the judge about `items`.
pub(super) async fn ask(
    asker: &Asker<'_>,
    items: &[JudgeItem],
    mode: StageMode,
    ctx: &StageCtx<'_>,
) -> Judged {
    // A rerun never asks a model: a call its saved run holds no reply for is not sent.
    let rerun = crate::checkpoint::in_rerun_scope();
    let mut out = Judged::default();
    let stored: BTreeMap<String, String> = ctx
        .checkpoint
        .map(|c| c.absorbed().into_iter().map(|l| (l.key, l.text)).collect())
        .unwrap_or_default();
    let asked_before = asked_without_an_answer(ctx, mode, &stored);

    // The calls of a new run, and on a resume also every call whose question a stored reply
    // raised. They go in the FIRST round: the runner settles a batch that was still running when
    // the run stopped by the calls of the round that finds it.
    let mut round: BTreeMap<String, Call> = BTreeMap::new();
    let mut known: BTreeSet<String> = BTreeSet::new();
    let mut open: Vec<(String, Call)> = items
        .chunks(IDS_PER_CALL)
        .map(|chunk| {
            let key = asker.key(chunk);
            let ask = asked_before.get(&key).copied().unwrap_or(0);
            let max_tokens = planned_max_tokens(chunk.len());
            (key, asker.call(chunk.to_vec(), max_tokens, ask, true))
        })
        .collect();
    while let Some((key, call)) = open.pop() {
        if !known.insert(key.clone()) {
            continue;
        }
        if let Some(text) = stored.get(&key) {
            let read = read_reply(text, &call.asked);
            open.extend(asker.again(&call, &read, true, &asked_before));
        }
        round.insert(key, call);
    }

    loop {
        // A stored reply is read back at no cost. A rerun has nothing else to read.
        let mut replays: BTreeSet<String> = BTreeSet::new();
        round.retain(|key, call| {
            let held = asker.llm.replays(&call.request);
            if held {
                replays.insert(key.clone());
            } else if rerun {
                for item in &call.asked {
                    out.left.entry(item.id.id.clone()).or_insert_with(|| Left {
                        why: "the saved run holds no judge reply for it, and a rerun never asks \
                              a model"
                            .to_string(),
                        failed: None,
                    });
                }
            }
            held || !rerun
        });
        if round.is_empty() {
            return out;
        }
        let mut stage = Round {
            calls: std::mem::take(&mut round),
            read: BTreeMap::new(),
        };
        let ran = run_stage(Stage::RuleFit, &mut stage, mode, ctx).await;
        let resumed: BTreeSet<&String> = ran.resumed.iter().collect();
        // A call holds part of the items of the call it follows, so the longer list is the
        // earlier question, and a later answer is taken after it.
        let mut calls: Vec<(&String, &Call)> = stage.calls.iter().collect();
        calls.sort_by_key(|(_, call)| std::cmp::Reverse(call.asked.len()));
        for (key, call) in calls {
            let Some(read) = stage.read.get(key) else {
                let left = no_reply(key, call, &ran);
                for item in &call.asked {
                    out.left.insert(item.id.id.clone(), left.clone());
                }
                continue;
            };
            let free = resumed.contains(key) || replays.contains(key);
            out.replayed += u64::from(free);
            out.take(call, read);
            note_what_was_no_use(asker.llm, call, read);
            for (key, next) in asker.again(call, read, free, &asked_before) {
                // On a resume the first round already asked what the stored replies left open.
                if known.insert(key.clone()) || next.asked.len() == call.asked.len() {
                    round.insert(key, next);
                }
            }
        }
        // Nothing follows a Stop. Nor does anything while a batch of this stage may still be
        // running at the provider: the next round would settle it without its calls, so its
        // replies would be paid for and lost. A resume reads it and goes on from there.
        let batch_still_runs = ran.failed.iter().any(|f| f.live_batch.is_some());
        if round.is_empty() || ran.cancelled.is_some() || batch_still_runs {
            return out;
        }
    }
}

impl Judged {
    /// Take what `read` says about the items of `call`. A later answer settles an id an earlier
    /// reply left open.
    fn take(&mut self, call: &Call, read: &ReadReply) {
        self.unasked.extend(&read.unasked);
        for (item, answer) in call.asked.iter().zip(&read.answers) {
            let id = item.id.id.clone();
            let why = match answer {
                ItemAnswer::Judged { rule, reason } => {
                    self.left.remove(&id);
                    self.answers.insert(id, (rule.clone(), reason.clone()));
                    continue;
                }
                ItemAnswer::Open(why) => format!("the judge gave no usable answer: {why}"),
                ItemAnswer::Twice => {
                    "the judge gave two answers for it, so neither was taken".to_string()
                }
            };
            self.left.insert(
                id,
                Left {
                    why,
                    failed: Some((FailureClass::Content, Vec::new())),
                },
            );
        }
    }
}

/// Why the items of a call that got no reply have no answer: the call failed, was refused or was
/// never sent.
fn no_reply(key: &String, call: &Call, ran: &StageOutcome<String>) -> Left {
    if let Some(failed) = ran.failed.iter().find(|f| f.id == *key) {
        return Left {
            why: format!("the judge's call had no usable answer: {}", failed.reason),
            failed: Some((failed.class, failed.attempts.clone())),
        };
    }
    let stopped = ran
        .cancelled
        .as_ref()
        .is_some_and(|c| c.not_sent.contains(key));
    let why = match (stopped, call.ask) {
        (true, 0) => "the run was cancelled before the judge was asked",
        (true, _) => "the run was cancelled before the judge was asked again",
        _ => "the judge's call did not finish, so nothing was decided",
    };
    Left {
        why: why.to_string(),
        failed: Some((FailureClass::default(), Vec::new())),
    }
}

/// Say on the stored reply what was no use in it. One that settled nothing is set aside, so a
/// resume without the stage's checkpoint (a recheck) asks again; any other stays good, and what
/// it answered is never paid for twice.
fn note_what_was_no_use(llm: &dyn LlmPort, call: &Call, read: &ReadReply) {
    let why: Vec<String> = call
        .asked
        .iter()
        .zip(&read.answers)
        .filter_map(|(item, answer)| match answer {
            ItemAnswer::Judged { .. } => None,
            ItemAnswer::Open(why) => Some(format!("{}: {why}", item.id.id)),
            ItemAnswer::Twice => Some(format!("{}: two answers", item.id.id)),
        })
        .collect();
    if why.is_empty() {
        return;
    }
    llm.note_rejected_reply(
        &crate::run_store::journal::request_key(&call.request),
        &why.join("; "),
        read.settles_nothing().is_some(),
    );
}

/// For a batched stage, how many finished batches asked about each item list whose reply was not
/// kept. (A call in real time is never answered from the store with a reply that was no use.)
fn asked_without_an_answer(
    ctx: &StageCtx<'_>,
    mode: StageMode,
    stored: &BTreeMap<String, String>,
) -> BTreeMap<String, u32> {
    let mut times = BTreeMap::new();
    let Some(checkpoint) = ctx.checkpoint.filter(|_| mode == StageMode::Batch) else {
        return times;
    };
    for batch in checkpoint.batches().iter().filter(|b| b.settled) {
        for key in batch.items.values().filter(|k| !stored.contains_key(*k)) {
            *times.entry(key.clone()).or_insert(0) += 1;
        }
    }
    times
}
