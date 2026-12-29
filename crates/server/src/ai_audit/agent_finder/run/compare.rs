//! One more agent call over the code of every repository: the second look at the differences between
//! an app and its server or its database (#1776), and the tracing of the open questions
//! ([`crate::trace_questions`]). What it is asked and what its answers are worth is settled by the
//! step that asks ([`crate::two_ends`]); this file only holds the conversation, its cost and its
//! place in the run's checkpoint.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use sha2::{Digest, Sha256};

use super::super::reply::{self, Problem};
use super::super::room::Room;
use super::super::{AgentRun, AgentStop, FollowUp, Piece, PieceLimits};
use super::piece::{meter_turns, response_of, stop_class, Shared, StoredPiece, SECOND_ATTEMPT};
use super::second_attempt::{self, Discarded, Next};
use crate::ai_audit::{AttemptRecord, FailedPass, FailureClass, UsageMeter};
use crate::cost_cap::RunControls;
use crate::onboard::Finding;
use crate::stage_telemetry::Stage;
use crate::two_ends::sheet::SHEET_PATH;
use crate::two_ends::Step;

/// What the key of a line in the checkpoint of a second look begins with. The cost of a resume reads
/// it.
pub(crate) const KEY_START: &str = "compare:";

/// What a stage of a run needs to reach the run's agent.
pub(crate) struct OfRun<'a> {
    pub llm: &'a dyn crate::llm::LlmPort,
    pub controls: &'a RunControls,
    pub backend: &'a crate::llm::BackendResolution,
    pub meter: &'a Arc<UsageMeter>,
}

/// The names of a step whose calls these are, in the run: in its checkpoint, its costs, its notes and
/// its failed parts.
#[derive(Debug, Clone)]
pub(crate) struct Call {
    pub brief: &'static str,
    /// Where the questions stand in the room.
    pub sheet_path: &'static str,
    /// The checkpoint a resume finds the stored answers under.
    pub checkpoint: &'static str,
    /// What the key of a stored answer begins with. The cost of a resume reads it.
    pub key_start: &'static str,
    /// As in "the app compared with its server".
    pub what: String,
    /// The same in "before the app was compared with its server".
    pub before: String,
    /// The call by one word, as in "the comparison".
    pub noun: &'static str,
    /// What one call holds several of, as in "differences".
    pub items: &'static str,
    /// What becomes of those that nobody answered.
    pub unanswered: &'static str,
    /// How many files a question is expected to lead to. The turn limit is built from it.
    pub files_per_question: usize,
}

impl Call {
    /// The second look of a comparison.
    pub(crate) fn of_comparison(step: &Step) -> Self {
        Self {
            brief: step.brief,
            sheet_path: SHEET_PATH,
            checkpoint: step.checkpoint,
            key_start: KEY_START,
            what: format!("the app compared with {}", step.with),
            before: format!("the app was compared with {}", step.with),
            noun: "the comparison",
            items: "differences",
            unanswered: "Those without an answer are not confirmed.",
            files_per_question: 5,
        }
    }

    /// `what` at the start of a sentence.
    fn capital(&self) -> String {
        let mut letters = self.what.chars();
        letters.next().map_or_else(String::new, |first| {
            first.to_uppercase().collect::<String>() + letters.as_str()
        })
    }
}

/// One call of the reviewer.
pub(crate) struct Look<'a> {
    /// The step it is for.
    pub call: &'a Call,
    /// The repositories, for the operator.
    pub repo: &'a str,
    /// The code of all of them, each in its own folder.
    pub files: &'a [(String, String)],
    /// The room of `files`, when a step with several calls has built it already.
    pub room: Option<&'a Room>,
    /// The questions.
    pub sheet: &'a str,
    pub questions: usize,
    /// What the answers so far lack, in words for the reviewer.
    pub lacking: &'a (dyn Fn(&Room, &[AgentRun]) -> Vec<String> + Sync),
}

/// What a call gave.
pub(crate) enum Looked {
    /// The room it read and its runs that came to an end. `failed` says why the turn that asked
    /// again did not: what was answered before it still counts.
    Done {
        room: Room,
        runs: Vec<AgentRun>,
        failed: Option<FailedPass>,
    },
    /// Why it gave nothing. A resume asks again.
    Failed(FailedPass),
    /// It failed on a resume as it had failed before. Nothing is left to try, so the differences stay
    /// open and the inspection is complete without them.
    GivenUp { refused: bool },
}

/// What the key of a call that failed ends with: a resume that fails too gives up.
pub(crate) const FAILED_BEFORE: &str = "#failed";

/// What the reason of a refused call begins with.
fn refused_by_model(call: &Call) -> String {
    format!("the model refused {}", call.noun)
}

/// Ask the reviewer, or read the answer an earlier attempt of the run paid for.
///
/// A call that fails makes the inspection incomplete once. When it fails again on a resume it is
/// given up: the same question would get the same answer, and the findings of the parts must not be
/// held for it. A stop at the spend limit, an outage, a rate limit and a refused key never count,
/// because a resume finishes the call once they are over.
pub(crate) async fn second_look(run: &OfRun<'_>, look: &Look<'_>) -> Looked {
    let digest = Sha256::digest(format!("{}\n{}", look.call.brief, look.sheet));
    let digest: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
    let key = format!("{}{digest}", look.call.key_start);
    let checkpoint = crate::checkpoint::stage_checkpoint(look.call.checkpoint);
    let looked = ask(run, look, &key, checkpoint.as_ref()).await;
    let (Looked::Failed(failed)
    | Looked::Done {
        failed: Some(failed),
        ..
    }) = &looked
    else {
        return looked;
    };
    let repeats = matches!(failed.class, FailureClass::Content | FailureClass::Io);
    let Some(cp) = checkpoint.filter(|_| repeats) else {
        return looked;
    };
    let marker = format!("{key}{FAILED_BEFORE}");
    if !cp.absorbed().iter().any(|line| line.key == marker) {
        let options = super::options_for(
            run.controls,
            &HashMap::new(),
            super::backend_of(run.backend),
        );
        let line = super::checkpoint_line(&options, marker, &[], String::new());
        if let Err(e) = cp.record_absorbed(&line) {
            run.meter.record_note(format!(
                "That {} failed could not be written ({e}).",
                look.call.what
            ));
        }
        return looked;
    }
    let refused = failed.reason.starts_with(&refused_by_model(look.call));
    run.meter.record_note(format!(
        "{}: the check of {} {} failed again on this resume and is given up. {} {}",
        look.call.capital(),
        look.questions,
        look.call.items,
        look.call.unanswered,
        failed.reason
    ));
    match looked {
        Looked::Done { room, runs, .. } => Looked::Done {
            room,
            runs,
            failed: None,
        },
        _ => Looked::GivenUp { refused },
    }
}

/// The room of a call: every file, none of them owed.
pub(crate) fn room_of(repo: &str, files: &[(String, String)]) -> Room {
    let piece = Piece {
        key: "compare".to_string(),
        unit: repo.to_string(),
        files: files.iter().map(|(p, _)| p.clone()).collect(),
    };
    Room::build(&piece, files, "No checklist applies to this call.\n").room
}

/// One try of [`second_look`], whose answer is stored under `key`.
async fn ask(
    run: &OfRun<'_>,
    look: &Look<'_>,
    key: &str,
    checkpoint: Option<&crate::checkpoint::StageCheckpoint>,
) -> Looked {
    let backend = super::backend_of(run.backend);
    let options = super::options_for(run.controls, &HashMap::new(), backend);
    let failed_pass = |reason: String, class, attempts| FailedPass {
        repo: look.repo.to_string(),
        pass: format!(
            "{}, {}",
            camerata_api_types::failed_part::AGENT_FINDER,
            look.call.what
        ),
        reason,
        files_not_reviewed: 0,
        class,
        files: Vec::new(),
        attempts,
        scope_note: false,
    };
    let failed = |reason, class, attempts| Looked::Failed(failed_pass(reason, class, attempts));
    let done = |room, runs| Looked::Done {
        room,
        runs,
        failed: None,
    };
    let built = match look.room {
        Some(room) => room.fresh(),
        None => room_of(look.repo, look.files),
    };
    let sheet = (look.call.sheet_path.to_string(), look.sheet.to_string());
    let room = match built.with_extra_files(&[sheet]) {
        Ok(room) => room,
        Err(e) => {
            return failed(
                format!("the room of {} could not be built: {e}", look.call.noun),
                FailureClass::Content,
                Vec::new(),
            )
        }
    };

    let stored = checkpoint.and_then(|cp| {
        let line = cp.absorbed().into_iter().find(|l| l.key == key)?;
        serde_json::from_str::<StoredPiece>(&line.text).ok()
    });
    if let Some(stored) = stored {
        for usage in stored.runs.iter().flat_map(|r| &r.usage) {
            run.meter
                .record_resumed(Stage::Finder, &response_of(&options, usage));
        }
        if let Some(note) = stored.discarded {
            run.meter.record_note(note);
        }
        return done(room, stored.runs);
    }

    let Ok(permit) = run.meter.admit().await else {
        let why = if run.meter.outage_stopped() {
            format!("the run stopped because {}", run.meter.stop_phrase())
        } else {
            run.meter.stop_cause().to_string()
        };
        let class = if run.meter.outage_stopped() {
            FailureClass::OutageStop
        } else {
            FailureClass::SpendLimit
        };
        return failed(
            format!(
                "NOT RUN: {why} before {}. This inspection is incomplete.",
                look.call.before
            ),
            class,
            Vec::new(),
        );
    };
    let attempt = |message: &str| {
        let mut record = AttemptRecord::new(&options.backend, &options.model);
        record.error_type = Some("compare".to_string());
        record.message = camerata_llm::failure::scrub_message(
            message,
            camerata_llm::failure::MAX_RECORD_MESSAGE_CHARS,
        );
        vec![record]
    };
    // Every attempt the transport made, as for any other part.
    let attempts_of = |e: &anyhow::Error| match camerata_llm::failure::attempts_of(e) {
        none if none.is_empty() => attempt(&e.to_string()),
        all => all,
    };
    let agent = super::agent_for_run(
        run.llm,
        run.controls,
        backend,
        Some(run.meter),
        &super::real_agent,
    );
    let agent = match agent {
        Ok(agent) => agent,
        Err(e) => {
            run.meter.record_failed(Stage::Finder, &e);
            let class = crate::ai_audit::classify_pass_error(&e);
            return failed(e.to_string(), class, attempts_of(&e));
        }
    };
    let corpus = camerata_rules::RuleSet::default();
    let shared = Shared {
        agent: &*agent,
        repo: look.repo,
        files: look.files,
        links: None,
        selected: &[],
        corpus: &corpus,
        options: &options,
        meter: Some(run.meter),
        n_pieces: 1,
        halves: HashSet::new(),
        activity: super::FINDER_ACTIVITY.try_with(Clone::clone).ok(),
        scope: None,
    };
    let mut permit = Some(permit);
    let mut room = room;
    let mut discarded: Option<Discarded> = None;
    let mut runs = converse(&shared, &room, look, false).await;
    let first = runs.as_deref().unwrap_or_default();
    match second_attempt::next(&shared, first, &mut permit, false, |_| None).await {
        Next::Keep => {}
        Next::Again(first) => {
            room = room.fresh();
            runs = converse(&shared, &room, look, true).await;
            discarded = Some(first);
        }
        Next::Stopped(first, refused) => {
            let mut pass = failed_pass(refused.reason(), refused.class, Vec::new());
            first.add_to(std::slice::from_mut(&mut pass));
            return Looked::Failed(pass);
        }
    }
    let failed_pass = |reason, class, attempts| {
        let mut pass = failed_pass(reason, class, attempts);
        if let Some(d) = &discarded {
            d.add_to(std::slice::from_mut(&mut pass));
        }
        pass
    };
    let failed = |reason, class, attempts| Looked::Failed(failed_pass(reason, class, attempts));
    let runs = match runs {
        Ok(runs) => runs,
        Err(e) => {
            run.meter.record_failed(Stage::Finder, &e);
            let class = crate::ai_audit::classify_pass_error(&e);
            return failed(e.to_string(), class, attempts_of(&e));
        }
    };
    let note = discarded.as_ref().map(|d| d.note(&look.call.what));
    if let Some(note) = &note {
        run.meter.record_note(note.clone());
    }
    let usage: Vec<super::super::TurnUsage> =
        runs.iter().flat_map(|r| r.usage.iter().cloned()).collect();
    if let Some(at) = runs.iter().position(|r| !r.stop.is_finished()) {
        let (good, rest) = runs.split_at(at);
        let stopped = &rest[0];
        // What the first turn settled is kept, so only the rest was paid for nothing.
        for usage in rest.iter().flat_map(|r| &r.usage) {
            run.meter
                .record_wasted(Stage::Finder, &response_of(&options, usage));
        }
        let noun = look.call.noun;
        let why = match &stopped.stop {
            AgentStop::TurnLimit(why) => format!("{noun} stopped at its turn limit: {why}"),
            AgentStop::SpendLimit(why) => format!("{noun} stopped at its spend limit: {why}"),
            AgentStop::Refused(why) => format!("{}: {why}", refused_by_model(look.call)),
            AgentStop::Failed(why) => format!("{noun} failed: {why}"),
            AgentStop::Finished => String::new(),
        };
        let class = stop_class(&stopped.stop);
        if good.is_empty() {
            return failed(why.clone(), class, attempt(&why));
        }
        let why = format!("{why}, in the turn that asked again; the answers before it count");
        // Not stored: a resume asks the whole again.
        return Looked::Done {
            room,
            runs: good.to_vec(),
            failed: Some(failed_pass(why.clone(), class, attempt(&why))),
        };
    }
    let stored = StoredPiece {
        runs,
        problems: None,
        discarded: note,
        unused: None,
    };
    if let (Some(cp), Ok(text)) = (checkpoint, serde_json::to_string(&stored)) {
        if let Err(e) = cp.record_absorbed(&super::checkpoint_line(
            &options,
            key.to_string(),
            &usage,
            text,
        )) {
            run.meter.record_note(format!(
                "The checkpoint of {} could not be written ({e}); a resume will ask again.",
                look.call.what
            ));
        }
    }
    done(room, stored.runs)
}

/// The call, and one more turn for the answers that do not rest on the code.
async fn converse(
    shared: &Shared<'_>,
    room: &Room,
    look: &Look<'_>,
    second: bool,
) -> anyhow::Result<Vec<AgentRun>> {
    let limits = PieceLimits::for_piece(look.call.files_per_question * look.questions, 1.0);
    let stage = format!(
        "Finder, {}{}",
        look.call.what,
        if second { SECOND_ATTEMPT } else { "" }
    );
    let (brief, sheet) = (look.call.brief, look.call.sheet_path);
    let brief = format!("{brief}\n\nThe questions are in {sheet}.");
    let first = shared.run_shown(&stage, room, &brief, &limits).await?;
    meter_turns(shared, &first);
    let mut runs = vec![first];
    let lacking = (look.lacking)(room, &runs);
    if runs[0].stop.is_finished() && !lacking.is_empty() {
        let turn = FollowUp::text(again(&lacking));
        let stage = format!("{stage}, repair turn");
        let more = shared
            .follow_up_shown(&stage, room, &runs[0], &turn, &limits)
            .await;
        match more {
            Ok(run) => {
                meter_turns(shared, &run);
                runs.push(run);
            }
            Err(e) => {
                if let Some(m) = shared.meter {
                    m.record_failed(Stage::Finder, &e);
                }
                runs.push(AgentRun::empty(AgentStop::Failed(e.to_string())));
            }
        }
    }
    if let Some(last) = runs.last() {
        shared.agent.release(&last.conversation);
    }
    Ok(runs)
}

fn again(lacking: &[String]) -> String {
    let mut text = String::from(
        "Some answers cannot be used yet. Do what each line says, then write these questions again \
         to `_camerata/out/answers-2.json`, each with every key.\n",
    );
    for line in lacking {
        text.push_str(&format!("- {line}\n"));
    }
    text
}

/// The part of the inspection that the rows of a comparison name.
pub(crate) const PIECE: &str = "compare";

/// The rows of problems the comparison wrote, built like the ones an agent wrote.
pub(crate) fn rows_of(repo: &str, problems: &[Problem], adopted: &HashSet<String>) -> Vec<Finding> {
    let none = std::collections::BTreeMap::new();
    let (rows, _) = reply::to_findings(repo, PIECE, problems, &none, adopted);
    super::rating::apply_agent_rating(rows, problems)
}
