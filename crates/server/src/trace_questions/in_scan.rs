//! The step in an inspection: it runs when every repository was reviewed, behind the joints calls
//! and before the report is put together, so the group reviewers read the settled rows.

use super::answers::Answer;
use super::apply::{self, Applied};
use super::judge::{Ended, Judge};
use super::record::{Outcome, Traced};
use super::sheet::{self, Asked, SHEET_PATH};
use super::suppliers::{Suppliers, Unread};
use super::{collect, Question, PER_SHEET};
use crate::ai_audit::agent_finder::brief_text::TRACE_BRIEF;
use crate::ai_audit::agent_finder::run::compare::{room_of, second_look, Call, Look, Looked};
use crate::ai_audit::agent_finder::AgentRun;
use crate::more_ends::Repo;
use crate::onboard::Finding;
use crate::two_ends::answers::Answers;
use crate::two_ends::in_scan::{is_a_stop, InScan};
use crate::two_ends::sheet::Sheet;
use crate::two_ends::{own_words, room_files, RepoCode};

/// What the key of a stored answer begins with. The cost of a resume reads it.
pub(crate) const KEY_START: &str = "trace:";
/// How the lines of this step start in the notes of a run.
pub(crate) const LINES: &str = "Traced open questions";
/// The stage of the ledger that counts the rows this step takes out.
const STAGE: &str = "trace-open-questions";

const CALL_FAILED: &str = "the call for this question failed";

/// The names of the step in the run.
fn call() -> Call {
    Call {
        brief: TRACE_BRIEF,
        sheet_path: SHEET_PATH,
        checkpoint: "finder_trace-questions",
        key_start: KEY_START,
        what: "the open questions traced".to_string(),
        before: "all open questions were traced".to_string(),
        noun: "tracing the open questions",
        items: "questions",
        unanswered: "The findings of those without an answer stay as they are.",
        files_per_question: 8,
    }
}

/// One question and what came of it, for the operator and for a run of this step alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub question: String,
    pub rows: Vec<LineRow>,
    /// What was settled, or why nothing was.
    pub ended: Result<Traced, String>,
}

/// One row of a question.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LineRow {
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub rule: String,
    pub before: String,
    /// The severity now. `None` for a row that is no fault.
    pub now: Option<String>,
    /// Why the answer was not taken over for this row, when it was not.
    pub left: Option<String>,
}

/// Trace the open questions of the rows of a run. Rows that are no fault are moved to `discarded`.
/// `repos` is the code of every repository of the run.
pub(crate) async fn trace(
    repos: Vec<(String, Repo)>,
    discarded: &mut Vec<Finding>,
    in_scan: &mut InScan<'_>,
) -> Vec<Line> {
    let questions = collect(in_scan.findings);
    if questions.is_empty() {
        return Vec::new();
    }
    let mut unread = Vec::new();
    let mut given = Vec::new();
    for (spec, repo) in repos {
        // Reading what is too large for an agent takes a moment.
        let read = tokio::task::spawn_blocking(move || repo.into_code()).await;
        let Ok((files, missing)) = read else {
            // Without the whole code nobody can say that every supplier was found.
            let note = format!("The open questions were not traced: {spec} could not be read.");
            in_scan.run.meter.record_note(note);
            return Vec::new();
        };
        let missing = missing.into_iter().filter(|file| {
            !camerata_checks::extract::paths::is_test_path(&file.path)
                && !camerata_checks::ai_app::patterns::skipped_path(&file.path)
        });
        unread.extend(missing.map(|file| Unread {
            shown: format!("{} in {spec} ({})", file.path, file.why),
            text: file.text,
        }));
        given.push((spec, files));
    }
    let mut code = RepoCode::of_run(given);
    let names: Vec<String> = code.iter().map(|c| c.repo.clone()).collect();
    let names = names.join(", ");
    let files = room_files(&code);
    let room = room_of(&names, &files);
    // Everything after this reads what the agent reads: the code without secret values.
    for repo in &mut code {
        let folder = repo.folder.clone();
        for (path, text) in &mut repo.files {
            if let Some(shown) = room.piece_file_text(&format!("{folder}/{path}")) {
                *text = shown;
            }
        }
    }
    let suppliers = Suppliers::new(&code, unread);
    let judge = Judge {
        code: &code,
        suppliers: &suppliers,
    };
    let call = call();
    let mut ended: Vec<Ended> = questions
        .iter()
        .map(|_| Ended::Open("the call for this question did not run".to_string()))
        .collect();
    let all: Vec<usize> = (0..questions.len()).collect();
    for these in all.chunks(PER_SHEET) {
        let sheet = sheet::sheet(these, &questions, in_scan.findings, &code, &suppliers);
        let looked = {
            let lacking = |_: &_, runs: &[AgentRun]| lacking(&judge, &sheet, runs);
            let look = Look {
                call: &call,
                repo: &names,
                files: &files,
                room: Some(&room),
                sheet: &sheet.text,
                questions: sheet.questions.len(),
                lacking: &lacking,
            };
            second_look(&in_scan.run, &look).await
        };
        match looked {
            Looked::Done { runs, failed, .. } => {
                // The turn that asked again failed. A resume asks the whole again, so nothing of
                // this batch is taken over yet.
                if let Some(failed) = failed {
                    in_scan.note(failed);
                    for &at in these {
                        ended[at] = Ended::Open(CALL_FAILED.to_string());
                    }
                    continue;
                }
                let answers = Answers::<Answer>::of(&runs);
                for asked in &sheet.questions {
                    let answer = answers.by_question.get(&asked.n);
                    ended[asked.question] = judge.settle(answer, &asked.rows);
                }
            }
            Looked::GivenUp { .. } => {
                for &at in these {
                    let why = "the call for this question failed, and failed again on a resume";
                    ended[at] = Ended::Open(why.to_string());
                }
            }
            Looked::Failed(failed) => {
                if !is_a_stop(&failed) {
                    for &at in these {
                        ended[at] = Ended::Open(CALL_FAILED.to_string());
                    }
                }
                in_scan.note(failed);
            }
        }
    }
    let lines = settle_rows(&questions, &ended, &judge, in_scan);
    take_out(discarded, in_scan);
    lines
}

/// What the answers so far still lack. A question without an answer is one of them.
fn lacking(judge: &Judge<'_>, sheet: &Sheet<Asked>, runs: &[AgentRun]) -> Vec<String> {
    let answers = Answers::<Answer>::of(runs);
    let mut lacks = answers.unusable.clone();
    for asked in &sheet.questions {
        match answers.by_question.get(&asked.n) {
            Some(answer) => lacks.extend(judge.lacking(answer, &asked.rows)),
            None => lacks.push(format!("question {}: there is no answer", asked.n)),
        }
    }
    lacks
}

/// Put each answer onto the rows of its question.
fn settle_rows(
    questions: &[Question],
    ended: &[Ended],
    judge: &Judge<'_>,
    in_scan: &mut InScan<'_>,
) -> Vec<Line> {
    let mut lines = Vec::new();
    for (question, ended) in questions.iter().zip(ended) {
        let mut line = Line {
            question: question.open.clone(),
            rows: Vec::new(),
            ended: Err(String::new()),
        };
        for &row in &question.rows {
            let f = &mut in_scan.findings[row];
            let before = f.severity.clone();
            let applied = match ended {
                Ended::Open(why) => Err(why.clone()),
                Ended::Settled(settled) => {
                    let repo = judge.code.iter().find(|c| c.repo == f.repo);
                    let path = repo.map_or_else(|| f.path.clone(), |c| c.in_room(&f.path));
                    let of = in_scan.corpus;
                    match apply::apply(f, &path, &question.open, settled, judge, of) {
                        Applied::Changed(_) => Ok(Traced::of(f)),
                        Applied::Left(why) => Err(why.to_string()),
                    }
                }
            };
            let left = match applied {
                Ok(traced) => {
                    if let (Err(_), Some(traced)) = (&line.ended, traced) {
                        line.ended = Ok(traced);
                    }
                    None
                }
                Err(why) => {
                    if line.ended.is_err() {
                        line.ended = Err(why.clone());
                    }
                    Some(why)
                }
            };
            line.rows.push(LineRow {
                repo: f.repo.clone(),
                path: f.path.clone(),
                line: f.line,
                rule: f.rule_id.clone(),
                before,
                now: (!crate::engine_discard::is_discarded(f)).then(|| f.severity.clone()),
                left,
            });
        }
        lines.push(line);
    }
    lines
}

/// Move the rows that are no fault to the rows the engine threw out, and count them.
fn take_out(discarded: &mut Vec<Finding>, in_scan: &mut InScan<'_>) {
    let rows_in = in_scan.findings.len();
    let rows = std::mem::take(in_scan.findings);
    let (aside, kept) = crate::engine_discard::split_discarded(rows);
    *in_scan.findings = kept;
    if aside.is_empty() {
        return;
    }
    in_scan.ledger.record_discarded(&aside);
    let mut acc = crate::scan_ledger::StageAccounting::default();
    acc.other
        .push(("settled_by_tracing".to_string(), aside.len()));
    in_scan
        .ledger
        .record_stage(STAGE, rows_in, in_scan.findings.len(), acc);
    discarded.extend(aside);
}

/// What the operator reads in the notes of the run: the counts, then each question that nothing
/// settled, with the reason.
pub(crate) fn notes(lines: &[Line]) -> Vec<String> {
    if lines.is_empty() {
        return vec!["no finding waits for an answer from the code.".to_string()];
    }
    let rows = || {
        lines
            .iter()
            .flat_map(|l| l.rows.iter().map(move |r| (l, r)))
    };
    let count = |outcome: Outcome| {
        rows()
            .filter(|(line, row)| {
                row.left.is_none() && line.ended.as_ref().is_ok_and(|t| t.outcome == outcome)
            })
            .count()
    };
    let (none, fault, check) = (
        count(Outcome::NoFault),
        count(Outcome::Fault),
        count(Outcome::CannotTell),
    );
    let total = rows().count();
    let open = total - none - fault - check;
    let settled = |n: usize| if n == 1 { "finding" } else { "findings" };
    let mut notes = vec![format!(
        "{} {} asked {} {}. {none} settled by tracing as no problem, {fault} confirmed as a fault, \
         {check} wait for a check the code cannot answer and {open} stay open as they were.",
        total,
        settled(total),
        lines.len(),
        if lines.len() == 1 { "question" } else { "questions" },
    )];
    for (line, row) in rows() {
        if let Some(why) = &row.left {
            notes.push(format!(
                "still open at {} in {}, line {}: {}. The question: {}",
                own_words(&row.path),
                row.repo,
                row.line,
                own_words(why.trim_end_matches('.')),
                own_words(&line.question)
            ));
        }
    }
    notes
}
