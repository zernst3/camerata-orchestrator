//! The step in an inspection: it runs when every repository was reviewed, behind the joints calls
//! and before the report is put together, so the group reviewers read the settled rows.

use super::answers::{for_place, Answer, Verdict};
use super::apply::{self, Applied};
use super::judge::{Ended, Judge};
use super::others::Named;
use super::record::{Disagrees, Outcome, Traced};
use super::second::{self, Reading};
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

const NOT_ASKED: &str = "the question was not asked";
pub(super) const CALL_FAILED: &str = "the call for this question failed";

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
}

/// One row of a question.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LineRow {
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub rule: String,
    pub before: String,
    /// The severity now. `None` for a row that was thrown out.
    pub now: Option<String>,
    /// What was settled.
    pub traced: Option<Traced>,
    /// The finding that already reports the same problem.
    pub same_as: Option<String>,
    /// Why the row stays open, when it does.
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
                // The room numbers its lines. A quote and a comment are read without the number.
                let own =
                    |line: &'_ str| line.split_once('\t').map_or("", |(_, own)| own).to_string();
                *text = shown.lines().map(own).collect::<Vec<_>>().join("\n");
            }
        }
    }
    let suppliers = Suppliers::new(&code, unread);
    let judge = Judge {
        code: &code,
        suppliers: &suppliers,
    };
    let call = call();
    let mut ended: Vec<Vec<Ended>> = questions
        .iter()
        .map(|question| vec![Ended::Open(NOT_ASKED.to_string()); question.rows.len()])
        .collect();
    let reading = Reading {
        names: &names,
        files: &files,
        room: &room,
    };
    let mut others = Vec::new();
    let named = Named::of(in_scan.findings);
    let all: Vec<usize> = (0..questions.len()).collect();
    for these in all.chunks(PER_SHEET) {
        let of = &*in_scan.findings;
        let asking = {
            let corpus = in_scan.corpus;
            sheet::sheet(these, &questions, of, &named, &code, &suppliers, corpus)
        };
        let sheet = asking.sheet;
        let looked = {
            let lacking = |_: &_, runs: &[AgentRun]| lacking(&judge, &sheet, runs);
            let look = Look {
                call: &call,
                repo: &names,
                files: &files,
                room: Some(&room),
                sheet: &sheet.text,
                questions: these.len(),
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
                    all_open(&mut ended, these, CALL_FAILED);
                    continue;
                }
                let answers = Answers::<Answer>::of(&runs);
                for asked in &sheet.questions {
                    let answer = for_place(answers.by_question.values(), asked.n, asked.place);
                    let settled = judge.settle(answer, &asked.row);
                    // The numbers of this sheet as rows.
                    if let Some(answer) = answer {
                        let row = questions[asked.question].rows[asked.at];
                        others.extend(named_rows(row, answer, &asking.others));
                    }
                    ended[asked.question][asked.at] = settled;
                }
                second::read_again(
                    these, &questions, &mut ended, &others, &judge, &reading, in_scan,
                )
                .await;
            }
            Looked::GivenUp { .. } => {
                let why = "the call for this question failed, and failed again on a resume";
                all_open(&mut ended, these, why);
            }
            Looked::Failed(failed) => {
                if !is_a_stop(&failed) {
                    all_open(&mut ended, these, CALL_FAILED);
                } else {
                    all_open(&mut ended, these, "the call for this question did not run");
                }
                in_scan.note(failed);
            }
        }
    }
    let lines = settle_rows(&questions, &ended, &others, &judge, in_scan);
    take_out(discarded, in_scan);
    lines
}

fn all_open(ended: &mut [Vec<Ended>], these: &[usize], why: &str) {
    for &at in these {
        ended[at].fill(Ended::Open(why.to_string()));
    }
}

/// The other rows an answer names, for the row it is about.
pub(super) struct Beside {
    pub row: usize,
    pub same_as: Option<usize>,
    disagrees: Vec<(usize, String)>,
}

/// The rows behind the numbers of an answer. A number the sheet doesn't have is none.
fn named_rows(row: usize, answer: &Answer, others: &[(u32, usize)]) -> Option<Beside> {
    let of = |n: u32| others.iter().find(|(known, _)| *known == n).map(|o| o.1);
    let disagrees = answer.disagrees.iter();
    let disagrees: Vec<(usize, String)> = disagrees
        .filter(|d| !d.why.trim().is_empty())
        .filter_map(|d| Some((of(d.finding)?, apply::clean(&d.why))))
        .collect();
    let same_as = answer.same_as.and_then(of);
    (same_as.is_some() || !disagrees.is_empty()).then_some(Beside {
        row,
        same_as,
        disagrees,
    })
}

/// What the answers so far still lack. A place without an answer is one of them.
fn lacking(judge: &Judge<'_>, sheet: &Sheet<Asked>, runs: &[AgentRun]) -> Vec<String> {
    let answers = Answers::<Answer>::of(runs);
    let mut lacks = answers.unusable.clone();
    let of = |asked: &Asked| for_place(answers.by_question.values(), asked.n, asked.place);
    for asked in &sheet.questions {
        if of(asked).is_none() {
            let Asked { n, place, .. } = asked;
            lacks.push(format!("question {n}, place {place}: there is no answer"));
        }
    }
    for answer in answers.by_question.values() {
        let rows = sheet.questions.iter();
        let rows: Vec<_> = rows
            .filter(|asked| of(asked).is_some_and(|given| std::ptr::eq(given, answer)))
            .map(|asked| &asked.row)
            .collect();
        if !rows.is_empty() {
            lacks.extend(judge.lacking(answer, &rows));
        }
    }
    lacks
}

/// Put each answer onto its row.
fn settle_rows(
    questions: &[Question],
    ended: &[Vec<Ended>],
    others: &[Beside],
    judge: &Judge<'_>,
    in_scan: &mut InScan<'_>,
) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    // A problem that another row reports goes there once every row has its own answer.
    let mut reported = Vec::new();
    for (question, ended) in questions.iter().zip(ended) {
        let mut rows = Vec::new();
        for (&row, ended) in question.rows.iter().zip(ended) {
            let beside = others.iter().find(|b| b.row == row);
            let disagrees = beside.map(|b| said_elsewhere(&b.disagrees, in_scan.findings));
            let f = &mut in_scan.findings[row];
            let mut line = LineRow {
                repo: f.repo.clone(),
                path: f.path.clone(),
                line: f.line,
                rule: f.rule_id.clone(),
                before: f.severity.clone(),
                now: Some(f.severity.clone()),
                traced: None,
                same_as: None,
                left: None,
            };
            match ended {
                Ended::Open(why) => line.left = Some(why.clone()),
                Ended::Settled(settled) => {
                    // The second reader may have said that they are two problems.
                    let same_as = beside.and_then(|b| b.same_as);
                    let same_as = same_as.filter(|_| settled.answer.same_as.is_some());
                    let is_fault = settled.answer.answer == Verdict::Fault;
                    if let (Some(other), true, true) = (same_as, is_fault, super::is_a_lead(f)) {
                        reported.push((lines.len(), rows.len(), row, other, settled));
                    } else {
                        let (code, of) = (judge.code, in_scan.corpus);
                        let open = (question.open.as_str(), disagrees.unwrap_or_default());
                        if let Applied::Left(why) = apply::apply(f, open, settled, code, of) {
                            line.left = Some(why.to_string());
                        }
                        after(&mut line, f);
                    }
                }
            }
            rows.push(line);
        }
        lines.push(Line {
            question: question.open.clone(),
            rows,
        });
    }
    for (at, row_at, lead, other, settled) in reported {
        let open = lines[at].question.clone();
        let line = &mut lines[at].rows[row_at];
        let findings = &mut *in_scan.findings;
        let (Some(mut f), Some(mut to)) =
            (findings.get(lead).cloned(), findings.get(other).cloned())
        else {
            continue;
        };
        if let Some(why) = reports_nothing(&to) {
            line.left = Some(why.to_string());
            continue;
        }
        apply::already_reported(&mut f, &mut to, &open, settled, judge.code, in_scan.corpus);
        after(line, &f);
        line.same_as = Some(format!("{}:{} in {}", to.path, to.line, to.repo));
        findings[lead] = f;
        findings[other] = to;
    }
    lines
}

/// Why the finding an answer names in `same_as` is no report of a problem, when it is none.
fn reports_nothing(f: &Finding) -> Option<&'static str> {
    let outcome = Traced::of(f).map(|t| t.outcome);
    if crate::engine_discard::is_discarded(f) {
        Some("the finding it names turned out to be no problem")
    } else if outcome == Some(Outcome::CannotTell) {
        Some("the finding it names depends on a check itself")
    } else if f.rule_id == crate::ai_audit::OPEN_QUESTION_RULE && outcome != Some(Outcome::Fault) {
        Some("the finding it names is an open question itself")
    } else {
        None
    }
}

/// What a line says once its row has its answer.
fn after(line: &mut LineRow, f: &Finding) {
    line.now = (!crate::engine_discard::is_discarded(f)).then(|| f.severity.clone());
    line.traced = Traced::of(f).filter(|_| line.left.is_none());
}

fn said_elsewhere(disagrees: &[(usize, String)], findings: &[Finding]) -> Vec<Disagrees> {
    let all = disagrees.iter().map(|(other, why)| {
        let f = &findings[*other];
        Disagrees {
            repo: f.repo.clone(),
            path: f.path.clone(),
            line: f.line,
            title: apply::clean(crate::ai_audit::title_and_explanation(f).0),
            why: why.clone(),
        }
    });
    all.collect()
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

/// What the operator reads when the step didn't run because another part of the run is missing.
pub(crate) fn not_run(findings: &[Finding], because: Option<&str>) -> Option<String> {
    let questions = super::collect(findings);
    let open: usize = questions.iter().map(|q| q.rows.len()).sum();
    if open == 0 {
        return None;
    }
    let because = own_words(because.unwrap_or("the run stopped"));
    Some(format!(
        "not run, so {open} {} open as before: {}. \"Run what remains\" traces them once the rest \
         is there.",
        if open == 1 {
            "finding stays"
        } else {
            "findings stay"
        },
        because.trim_end_matches('.')
    ))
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
        let settled = rows().filter(|(_, row)| row.same_as.is_none());
        settled
            .filter(|(_, row)| row.traced.as_ref().is_some_and(|t| t.outcome == outcome))
            .count()
    };
    let (none, fault, check) = (
        count(Outcome::NoFault),
        count(Outcome::Fault),
        count(Outcome::CannotTell),
    );
    let same = rows().filter(|(_, row)| row.same_as.is_some()).count();
    let total = rows().count();
    let open = total - none - fault - check - same;
    let settled = |n: usize| if n == 1 { "finding" } else { "findings" };
    let mut notes = vec![format!(
        "{} {} asked {} {}. {none} settled by tracing as no problem, {fault} confirmed as a fault, \
         {check} wait for a check the code cannot answer and {open} stay open as they were.",
        total,
        settled(total),
        lines.len(),
        if lines.len() == 1 { "question" } else { "questions" },
    )];
    if same > 0 {
        notes.push(format!(
            "{same} {} asked about a problem that another finding already reports.",
            settled(same)
        ));
    }
    for (line, row) in rows() {
        for other in row.traced.iter().flat_map(|t| &t.disagrees_with) {
            notes.push(format!(
                "the finding at {} in {}, line {} says something else about the value of {}, line \
                 {}: {}",
                own_words(&other.path),
                other.repo,
                other.line,
                own_words(&row.path),
                row.line,
                own_words(&other.why)
            ));
        }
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
