//! The judge's calls: what is asked, what is asked again and what a resume picks up.
//!
//! A reply is read item by item ([`super::reply`]). What it answered is kept, and two kinds of call
//! can follow it:
//!
//! * The items it gave no usable answer for (damaged, left out, a rule that was not listed, two
//!   answers that do not agree) are asked about once more, in a call of their own that holds only
//!   them. An item that names the same unlisted rule both times has said that none of the listed
//!   ones fits. One that the second reply answered, but not usably (another unlisted rule, or two
//!   answers that do not agree), is asked about a third and last time, alone in its call: one name
//!   without a decision leaves the whole run incomplete. What is open after that stays not judged,
//!   and so does an item the second reply damaged or left out.
//! * The rules it proposed are checked against their full text, in one call about them all. An id
//!   is filed under a rule only by such a check. A check is read and asked again like any call.
//!
//! A reply that costs nothing (kept by the stage's checkpoint, or stored in the run's journal) was
//! an earlier attempt's, so what it left open may be asked about once more in this one. That is how
//! a resume goes on where the run stopped: which call follows a reply depends on that reply alone,
//! so it reads every stored reply, and pays only for the items none of them answered.
//!
//! Every call is an ordinary call of the stage: it is metered, held by the spend limit, a cost
//! checkpoint, an outage and Stop, kept by the checkpoint, and the same on the CLI, the API and in
//! a batch, because the shared runner sends it.

use std::collections::{BTreeMap, BTreeSet};

use super::judge::{clip, Asked, Proposal, IDS_PER_CALL};
use super::reply::{read_check, read_reply, ItemAnswer, ReadReply};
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
    /// The rule proposed for an id, whether or not it was checked.
    pub proposed: BTreeMap<String, String>,
    /// The unlisted rule an id was given twice, which counts as no fit.
    pub unlisted: BTreeMap<String, String>,
    /// The numbers replies answered that nobody asked about.
    pub unasked: Vec<u64>,
    /// How many of the metered calls were read back and not sent.
    pub replayed: u64,
}

/// The longest name of an unlisted rule that is kept: the text is the model's own.
const MAX_NAMED_RULE_CHARS: usize = 80;

/// One call: what it asks about, numbered from 1 in this order, and how it asks.
#[derive(Debug, Clone)]
struct Call {
    asked: Asked,
    /// The unlisted rule the reply before named, by id. A reply that names it again has answered.
    named: BTreeMap<String, String>,
    request: LlmRequest,
    max_tokens: u32,
    /// How many times these very items were asked about before. It is part of the prompt, so that
    /// asking again is a request of its own: a batch of an unchanged request is answered from the
    /// run's store with the reply that was no use.
    ask: u32,
    /// How many kept replies about these items this one follows, those of an earlier attempt
    /// included. A reply of no use at all is not kept, so it doesn't count: a resume, which knows
    /// only the kept ones, puts the same questions together.
    turn: u32,
    /// The number of this question ([`Asked::key`]), where the items alone don't tell it from the
    /// one before.
    question: Option<u32>,
    /// How many replies in a row before this one this attempt paid for.
    paid: u32,
    /// How many calls this one follows from. An answer is read after the one it follows.
    depth: u32,
}

impl Call {
    fn is_check(&self) -> bool {
        matches!(self.asked, Asked::Checks(_))
    }

    /// What `text` says about the items of this call.
    fn read(&self, text: &str) -> ReadReply {
        let mut read = match &self.asked {
            Asked::Rules(items) => read_reply(text, items),
            Asked::Checks(checks) => read_check(text, checks),
        };
        for (id, answer) in self.asked.ids().into_iter().zip(&mut read.answers) {
            let ItemAnswer::Unlisted(rule) = answer else {
                continue;
            };
            *rule = clip(&crate::client_text::plain(rule), MAX_NAMED_RULE_CHARS);
            if self
                .named
                .get(id)
                .is_some_and(|before| before.eq_ignore_ascii_case(rule))
            {
                read.named_again.insert(id.to_string(), rule.clone());
                *answer = ItemAnswer::Judged {
                    rule: None,
                    reason: format!(
                        "no listed rule fits: asked twice, the judge named {rule}, which is not \
                         one of the rules listed"
                    ),
                };
            }
        }
        read
    }
}

/// What earlier attempts of the run left, by the key of a call.
#[derive(Default)]
struct Earlier {
    /// The text of each kept reply.
    stored: BTreeMap<String, String>,
    /// How many times a call was sent whose reply was not kept.
    unanswered: BTreeMap<String, u32>,
}

impl Earlier {
    fn times_unanswered(&self, key: &str) -> u32 {
        self.unanswered.get(key).copied().unwrap_or(0)
    }
}

/// What stays the same for every call of a run.
pub(super) struct Asker<'a> {
    pub model: &'a str,
    pub nonce: &'a FrameNonce,
    pub llm: &'a dyn LlmPort,
}

impl Asker<'_> {
    /// A first call about `asked`, with its key.
    fn first(&self, asked: Asked, depth: u32, earlier: &Earlier) -> (String, Call) {
        let key = asked.key(self.model, &BTreeMap::new(), None);
        let older = asked.older_key(self.model, &BTreeMap::new());
        let ask = earlier.times_unanswered(&key);
        let max_tokens = asked.planned_max_tokens();
        let call = Call {
            request: asked.request(self.model, self.nonce, max_tokens, ask, None),
            asked,
            named: BTreeMap::new(),
            max_tokens,
            ask,
            turn: 0,
            question: None,
            paid: 0,
            depth,
        };
        // A reply of an older build does not say which rules it was shown. A rule it chose is a
        // rule of today's list or no answer; that none fits may be said of another list.
        let still_says = |text: &String| {
            let none_fits = |a: &ItemAnswer| matches!(a, ItemAnswer::Judged { rule: None, .. });
            !call.read(text).answers.iter().any(none_fits)
        };
        let is_older = !earlier.stored.contains_key(&key)
            && earlier.stored.get(&older).is_some_and(still_says);
        (if is_older { older } else { key }, call)
    }

    /// The calls that follow `call` (filed under `key`) once it was answered with `read`, each
    /// with its key. `free` says the reply was an earlier attempt's.
    fn after(
        &self,
        key: &str,
        call: &Call,
        read: &ReadReply,
        free: bool,
        earlier: &Earlier,
    ) -> Vec<(String, Call)> {
        let mut out = Vec::new();
        if let Asked::Rules(items) = &call.asked {
            let proposals: Vec<Proposal> = items
                .iter()
                .zip(&read.answers)
                .filter_map(|(item, answer)| match answer {
                    ItemAnswer::Judged {
                        rule: Some(rule), ..
                    } => proposal(item, rule),
                    _ => None,
                })
                .collect();
            if !proposals.is_empty() {
                out.push(self.first(Asked::Checks(proposals), call.depth + 1, earlier));
            }
        }
        // The replies in a row that this attempt paid for, this one included.
        let paid = if free { 0 } else { call.paid + 1 };
        // Told that nothing in the reply before was usable, the judge still named an unlisted rule
        // or gave two answers. That is an answer, so one more question can settle it.
        let answered =
            |i: usize| matches!(read.answers[i], ItemAnswer::Unlisted(_) | ItemAnswer::Twice);
        let alone = |i: usize| (call.turn > 0 || paid == 2) && answered(i);
        if paid <= 1 {
            let open = |i: usize| read.answers[i].left().is_some() && !alone(i);
            out.extend(self.again(key, call, read, call.asked.keep(open), paid, earlier));
        }
        if paid <= 2 {
            for item in (0..read.answers.len()).filter(|i| alone(*i)) {
                let asked = call.asked.keep(|i| i == item);
                out.extend(self.again(key, call, read, asked, paid, earlier));
            }
        }
        out
    }

    /// The call that asks once more about `asked`, items of `call` that `read` left open.
    fn again(
        &self,
        key: &str,
        call: &Call,
        read: &ReadReply,
        asked: Asked,
        paid: u32,
        earlier: &Earlier,
    ) -> Option<(String, Call)> {
        let ids = asked.ids();
        if ids.is_empty() {
            return None;
        }
        // After a reply of no use at all the same question is asked again.
        let kept = read.settles_nothing().is_none();
        let (turn, question, named) = if kept {
            let turn = call.turn + 1;
            let same_items = ids == call.asked.ids();
            let named = call.asked.ids().into_iter().zip(&read.answers);
            let named = named.filter(|(id, _)| ids.contains(id));
            (
                turn,
                (turn > 1 || same_items).then_some(turn + 1),
                named
                    .filter_map(|(id, answer)| match answer {
                        ItemAnswer::Unlisted(rule) => Some((id.to_string(), rule.clone())),
                        _ => None,
                    })
                    .collect(),
            )
        } else {
            (call.turn, call.question, call.named.clone())
        };
        // A run saved before the questions had numbers holds its second reply without one. What it
        // decided stays decided.
        let older = asked.older_key(self.model, &named);
        let saved_before = turn == 1 && older != key && earlier.stored.contains_key(&older);
        let question = question.filter(|_| !saved_before);
        let again = match saved_before {
            true => older,
            false => asked.key(self.model, &named, question),
        };
        let ask = if again == key {
            call.ask + 1
        } else {
            1 + earlier.times_unanswered(&again)
        };
        Some((
            again,
            Call {
                // The room for the reply stays the first call's: a reply cut off at the output
                // limit is not asked again under a tighter one.
                request: asked.request(self.model, self.nonce, call.max_tokens, ask, question),
                asked,
                named,
                max_tokens: call.max_tokens,
                ask,
                turn,
                question,
                paid,
                depth: call.depth + 1,
            },
        ))
    }
}

/// The proposal to file `item` under the listed rule `rule`.
fn proposal(item: &JudgeItem, rule: &str) -> Option<Proposal> {
    let rule = item.rules.iter().find(|r| r.id == rule)?.clone();
    Some(Proposal {
        item: item.clone(),
        rule,
    })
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
        let read = self.calls[key].read(&resp.text);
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
    let earlier = Earlier {
        unanswered: asked_without_an_answer(ctx, mode, &stored),
        stored,
    };

    // An id whose proposed rule an earlier run left unchecked goes straight to the check.
    let (to_check, to_propose): (Vec<&JudgeItem>, Vec<&JudgeItem>) =
        items.iter().partition(|i| i.proposed.is_some());
    let to_check: Vec<Proposal> = to_check
        .into_iter()
        .filter_map(|item| proposal(item, item.proposed.as_deref()?))
        .collect();
    let to_propose: Vec<JudgeItem> = to_propose.into_iter().cloned().collect();
    for p in &to_check {
        out.proposed.insert(p.item.id.id.clone(), p.rule.id.clone());
    }

    // The calls of a new run, and on a resume also every call that follows from a stored reply.
    // They go in the FIRST round: the runner settles a batch that was still running when the run
    // stopped by the calls of the round that finds it.
    let mut round: BTreeMap<String, Call> = BTreeMap::new();
    let mut known: BTreeSet<String> = BTreeSet::new();
    let mut open: Vec<(String, Call)> = to_propose
        .chunks(IDS_PER_CALL)
        .map(|chunk| Asked::Rules(chunk.to_vec()))
        .chain(
            to_check
                .chunks(IDS_PER_CALL)
                .map(|chunk| Asked::Checks(chunk.to_vec())),
        )
        .map(|asked| asker.first(asked, 0, &earlier))
        .collect();
    while let Some((key, call)) = open.pop() {
        if !known.insert(key.clone()) {
            continue;
        }
        if let Some(text) = earlier.stored.get(&key) {
            let read = call.read(text);
            open.extend(asker.after(&key, &call, &read, true, &earlier));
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
                for id in call.asked.ids() {
                    out.left.entry(id.to_string()).or_insert_with(|| Left {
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
            return out.done();
        }
        let mut stage = Round {
            calls: std::mem::take(&mut round),
            read: BTreeMap::new(),
        };
        let ran = run_stage(Stage::RuleFit, &mut stage, mode, ctx).await;
        let resumed: BTreeSet<&String> = ran.resumed.iter().collect();
        // A resume holds a call and the ones that follow it in one round: an answer is taken after
        // the one it follows.
        let mut calls: Vec<(&String, &Call)> = stage.calls.iter().collect();
        calls.sort_by_key(|(_, call)| call.depth);
        for (key, call) in calls {
            let Some(read) = stage.read.get(key) else {
                let left = no_reply(key, call, &ran);
                for id in call.asked.ids() {
                    out.left.insert(id.to_string(), left.clone());
                }
                continue;
            };
            let free = resumed.contains(key) || replays.contains(key);
            out.replayed += u64::from(free);
            out.take(call, read);
            note_what_was_no_use(asker.llm, call, read);
            for (next_key, next) in asker.after(key, call, read, free, &earlier) {
                // On a resume the first round already asked what follows from the stored replies.
                if known.insert(next_key.clone()) || next_key == *key {
                    round.insert(next_key, next);
                }
            }
        }
        // Nothing follows a Stop. Nor does anything while a batch of this stage may still be
        // running at the provider: the next round would settle it without its calls, so its
        // replies would be paid for and lost. A resume reads it and goes on from there.
        let batch_still_runs = ran.failed.iter().any(|f| f.live_batch.is_some());
        if round.is_empty() || ran.cancelled.is_some() || batch_still_runs {
            return out.done();
        }
    }
}

impl Judged {
    /// Take what `read` says about the items of `call`. A later answer settles an id an earlier
    /// reply left open. A rule named by a call that proposes rules is not an answer yet.
    fn take(&mut self, call: &Call, read: &ReadReply) {
        self.unasked.extend(&read.unasked);
        self.unlisted.extend(read.named_again.clone());
        for (id, answer) in call.asked.ids().into_iter().zip(&read.answers) {
            let id = id.to_string();
            if let ItemAnswer::Judged { rule, reason } = answer {
                self.left.remove(&id);
                match rule {
                    Some(rule) if !call.is_check() => {
                        self.proposed.insert(id, rule.clone());
                    }
                    _ => {
                        self.answers.insert(id, (rule.clone(), reason.clone()));
                    }
                }
            } else if let Some(why) = answer.left() {
                self.left.insert(
                    id,
                    Left {
                        why: format!("the judge gave no usable answer: {why}"),
                        failed: Some((FailureClass::Content, Vec::new())),
                    },
                );
            }
        }
    }

    /// The end of the calls. An id whose proposed rule was not checked (the run was stopped before
    /// that call was sent) is not judged: a proposal files nothing.
    fn done(mut self) -> Self {
        for (id, rule) in &self.proposed {
            if !self.answers.contains_key(id) {
                self.left.entry(id.clone()).or_insert_with(|| Left {
                    why: format!(
                        "the run stopped before the proposed rule {rule} was checked against its \
                         full text"
                    ),
                    failed: Some((FailureClass::default(), Vec::new())),
                });
            }
        }
        self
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
        (true, 0) if call.is_check() => {
            "the run was cancelled before the proposed rule was checked"
        }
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
        .ids()
        .into_iter()
        .zip(&read.answers)
        .filter_map(|(id, answer)| answer.left().map(|why| format!("{id}: {why}")))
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

#[cfg(test)]
mod tests {
    use super::super::reply::reply_tests::asked;
    use super::*;

    /// A model that is never asked.
    struct Silent;

    #[async_trait::async_trait]
    impl LlmPort for Silent {
        async fn complete(&self, _: LlmRequest) -> anyhow::Result<LlmResponse> {
            panic!("nothing is sent")
        }
        async fn complete_streaming(
            &self,
            _: LlmRequest,
            _: &mut (dyn for<'a> FnMut(&'a str) + Send),
        ) -> anyhow::Result<LlmResponse> {
            panic!("nothing is sent")
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    /// A finished run of an older build asked its second question without a number. A rerun finds
    /// that reply; a new run numbers the question, in its key and in its prompt.
    #[test]
    fn the_second_reply_of_an_older_run_is_still_found() {
        let nonce = FrameNonce::generate_avoiding(&[]);
        let asker = Asker {
            model: "m",
            nonce: &nonce,
            llm: &Silent,
        };
        let new = Earlier::default();
        let (key, call) = asker.first(Asked::Rules(asked(1)), 0, &new);
        let read = call.read(r#"{"items": [{"n": 1, "rule": "ACME-NOT-SHOWN-1", "reason": "x"}]}"#);
        let next = |earlier: &Earlier| asker.after(&key, &call, &read, true, earlier).remove(0);

        let (numbered, asks) = next(&new);
        assert_eq!(asks.question, Some(2));
        assert!(asks.request.prompt.contains("question 2"));

        let named = BTreeMap::from([("AI-ITEM-1".to_string(), "ACME-NOT-SHOWN-1".to_string())]);
        let old_key = call.asked.older_key("m", &named);
        assert_ne!(old_key, numbered);
        let old = Earlier {
            stored: BTreeMap::from([(old_key.clone(), "its reply".to_string())]),
            ..Earlier::default()
        };
        let (found, asks) = next(&old);
        assert_eq!(found, old_key);
        assert!(!asks.request.prompt.contains("question 2"));
    }

    /// "No rule fits" is said of the rules that were shown. With another list the question is asked
    /// again, also where an older build filed the answer without its list.
    #[test]
    fn an_answer_that_no_rule_fits_does_not_outlive_its_list() {
        let nonce = FrameNonce::generate_avoiding(&[]);
        let asker = Asker {
            model: "m",
            nonce: &nonce,
            llm: &Silent,
        };
        let first = |items: Vec<JudgeItem>, earlier: &Earlier| {
            asker.first(Asked::Rules(items), 0, earlier).0
        };
        let new = Earlier::default();
        let key = first(asked(1), &new);
        assert_eq!(first(asked(1), &new), key, "the same list, the same answer");
        let mut other_list = asked(1);
        other_list[0].rules[0].id = "ACME-NEW-RULE-1".to_string();
        assert_ne!(first(other_list, &new), key);

        let older = Asked::Rules(asked(1)).older_key("m", &BTreeMap::new());
        let holds = |reply: String| Earlier {
            stored: BTreeMap::from([(older.clone(), reply)]),
            ..Earlier::default()
        };
        let none = r#"{"items": [{"n": 1, "rule": null, "reason": "none is about it"}]}"#;
        assert_eq!(first(asked(1), &holds(none.to_string())), key);
        let rule = asked(1)[0].rules[0].id.clone();
        let one = format!(r#"{{"items": [{{"n": 1, "rule": "{rule}", "reason": "it is"}}]}}"#);
        assert_eq!(
            first(asked(1), &holds(one)),
            older,
            "that one is still good"
        );
    }
}
