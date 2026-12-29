//! The second reader. "No fault" and a lower rating are the two answers that can hide something, so
//! before either counts, another agent is given the finding, its place and the code, and has the
//! opposite task: to show one way in which it can still happen. It never sees the first answer.
//!
//! Only when it finds none, and shows the code that rules it out, does the answer count. When it
//! names a way or can't say, the question stays open and the finding stays as it was.
//!
//! One call has all of a batch that need it, so a resume finds the same questions again.

use camerata_api_types::app_server::Place;
use serde::Deserialize;

use super::answers::{Quoted, Verdict};
use super::in_scan::CALL_FAILED;
use super::judge::{rank, shown, Ended, Judge, Settled};
use super::proof::is_data;
use super::suppliers::runs;
use super::Question;
use crate::ai_audit::agent_finder::brief_text::SECOND_READER_BRIEF;
use crate::ai_audit::agent_finder::reply::FINDER_SURE_TWIN_CAPTURE;
use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::run::compare::{second_look, Call, Look, Looked};
use crate::ai_audit::agent_finder::AgentRun;
use crate::ai_audit::title_and_explanation;
use crate::onboard::Finding;
use crate::two_ends::answers::{Answers, Numbered};
use crate::two_ends::in_scan::InScan;
use crate::two_ends::own_words;
use crate::two_ends::sheet::Sheet;

/// Where the second reader finds the findings.
pub const SHEET_PATH: &str = "_camerata/trace/challenge.md";
/// What the key of a stored answer begins with. The cost of a resume reads it.
pub(crate) const KEY_START: &str = "trace-again:";
/// How many places of one finding are shown with their code.
const MOST_SHOWN: usize = 3;
const MOST_LETTERS: usize = 1200;

fn call() -> Call {
    Call {
        brief: SECOND_READER_BRIEF,
        sheet_path: SHEET_PATH,
        checkpoint: "finder_trace-again",
        key_start: KEY_START,
        what: "the settled questions read a second time".to_string(),
        before: "the settled questions were read a second time".to_string(),
        noun: "the second reading",
        items: "findings",
        unanswered: "They stay as they are.",
        files_per_question: 8,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
enum Can {
    #[serde(rename = "can_happen")]
    Happen,
    #[serde(rename = "cannot_happen")]
    Never,
    #[serde(other)]
    NobodyKnows,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct SecondAnswer {
    n: u32,
    answer: Can,
    /// The way in which it can happen, or why it can't, in one sentence.
    #[serde(default)]
    how: String,
    /// The code that shows it.
    #[serde(default)]
    shown_by: Vec<Quoted>,
}

impl Numbered for SecondAnswer {
    fn n(&self) -> u32 {
        self.n
    }
}

/// Rows of one question that got one answer.
struct Challenge {
    n: u32,
    question: usize,
    /// The rows, by their place in the question.
    rows: Vec<usize>,
    /// What must not be possible, when only the rating rests on it.
    effect: Option<String>,
}

/// Whether an answer hides something when it is wrong.
fn needs_another(settled: &Settled, f: &Finding) -> bool {
    let answer = &settled.answer;
    match answer.answer {
        // This row stays anyway: another source has no doubt about it.
        Verdict::NoFault => !f.captures.contains_key(FINDER_SURE_TWIN_CAPTURE),
        Verdict::Fault => {
            let given = answer.severity.as_deref().and_then(rank);
            given < rank(&f.severity) && settled.complete && settled.keeps_rating.is_none()
        }
        Verdict::CannotTell => false,
    }
}

fn challenges(
    these: &[usize],
    questions: &[Question],
    ended: &[Vec<Ended>],
    findings: &[Finding],
) -> Vec<Challenge> {
    let mut all: Vec<Challenge> = Vec::new();
    for &question in these {
        let mut of: Vec<(&Settled, Challenge)> = Vec::new();
        for (at, ended) in ended[question].iter().enumerate() {
            let Ended::Settled(settled) = ended else {
                continue;
            };
            if !needs_another(settled, &findings[questions[question].rows[at]]) {
                continue;
            }
            let same = of
                .iter_mut()
                .find(|(other, _)| other.answer == settled.answer);
            if let Some((_, challenge)) = same {
                challenge.rows.push(at);
                continue;
            }
            let rating = settled.answer.rating.as_ref();
            let is_fault = settled.answer.answer == Verdict::Fault;
            let effect = rating.filter(|_| is_fault).map(|r| r.effect.clone());
            let new = Challenge {
                n: 0,
                question,
                rows: vec![at],
                effect,
            };
            of.push((settled, new));
        }
        all.extend(of.into_iter().map(|(_, challenge)| challenge));
    }
    for (n, challenge) in (1..).zip(&mut all) {
        challenge.n = n;
    }
    all
}

/// The findings for the second reader, with their places and code. Nothing on it says that anybody
/// answered before.
fn sheet(
    challenges: Vec<Challenge>,
    questions: &[Question],
    findings: &[Finding],
    judge: &Judge<'_>,
) -> Sheet<Challenge> {
    let mut sheet = Sheet::default();
    sheet.line("# Findings");
    sheet.line("");
    sheet.line("The repositories:");
    for repo in judge.code {
        sheet.line(&format!("- `{}/`", repo.folder));
    }
    let words = |text: &str| own_words(&crate::name_links::cut(text, MOST_LETTERS));
    for challenge in challenges {
        let question = &questions[challenge.question];
        let rows = || {
            challenge
                .rows
                .iter()
                .map(|at| &findings[question.rows[*at]])
        };
        sheet.line("");
        sheet.line(&format!("## Finding {}", challenge.n));
        let mut said = Vec::new();
        for f in rows() {
            let (title, more) = title_and_explanation(f);
            let text = format!("{}. {}", words(title).trim_end_matches('.'), words(more));
            if !said.contains(&text) {
                sheet.line("");
                sheet.line(&text);
                said.push(text);
            }
        }
        if let Some(effect) = &challenge.effect {
            sheet.line("");
            sheet.line(&format!("Show that this can happen: {}", words(effect)));
        }
        for (at, f) in rows().enumerate() {
            let Some(repo) = judge.code.iter().find(|c| c.repo == f.repo) else {
                continue;
            };
            let line = f.line.max(1);
            sheet.line("");
            let path = own_words(&repo.in_room(&f.path));
            sheet.line(&format!("Place: {path} line {line}"));
            if at < MOST_SHOWN && repo.text_of(&f.path).is_some() {
                let line = u32::try_from(line).unwrap_or(u32::MAX) as usize;
                let place = Place {
                    path: f.path.clone(),
                    line,
                    end_line: line,
                };
                sheet.code(repo, &place);
            }
        }
        sheet.questions.push(challenge);
    }
    sheet
}

/// Why the code quoted at a place shows nothing, when it doesn't.
fn shows_nothing(judge: &Judge<'_>, at: &Quoted) -> Option<String> {
    judge.holds(at).err().or_else(|| {
        (!runs(&at.path) || is_data(&at.path))
            .then(|| format!("{} is a test, a document or a file with data", shown(at)))
    })
}

fn lacking(judge: &Judge<'_>, sheet: &Sheet<Challenge>, runs: &[AgentRun]) -> Vec<String> {
    let answers = Answers::<SecondAnswer>::of(runs);
    let mut lacks = answers.unusable.clone();
    for Challenge { n, .. } in &sheet.questions {
        let Some(answer) = answers.by_question.get(n) else {
            lacks.push(format!("finding {n}: there is no answer"));
            continue;
        };
        if answer.answer == Can::NobodyKnows {
            continue;
        }
        if answer.shown_by.is_empty() {
            let why = "`shown_by` needs the code that shows it, with its lines";
            lacks.push(format!("finding {n}: {why}"));
        }
        let wrong = answer
            .shown_by
            .iter()
            .filter_map(|at| shows_nothing(judge, at));
        lacks.extend(wrong.map(|why| format!("finding {n}: {why}")));
    }
    lacks
}

/// The code that rules the finding out for the second reader too, or why the question stays open.
fn verdict(judge: &Judge<'_>, answer: Option<&SecondAnswer>) -> Result<Vec<Quoted>, String> {
    let Some(answer) = answer else {
        return Err("a second reader gave no answer to it".to_string());
    };
    let how = own_words(&crate::name_links::cut(&answer.how, 300));
    let how = how.trim().trim_end_matches('.');
    let holds = |at: &&Quoted| shows_nothing(judge, at).is_none();
    let first = answer.shown_by.iter().find(holds);
    match (answer.answer, first) {
        (Can::Happen, Some(at)) => Err(format!(
            "a second reader, who saw no answer, names a way in which it can still happen: {how} \
             ({})",
            shown(at)
        )),
        (Can::Never, Some(_)) if answer.shown_by.iter().all(|at| holds(&at)) => {
            Ok(answer.shown_by.clone())
        }
        _ => Err(match how {
            "" => "a second reader could not rule it out".to_string(),
            how => format!("a second reader could not rule it out: {how}"),
        }),
    }
}

/// What the calls of this step read: the same for each of them.
pub(super) struct Reading<'a> {
    pub names: &'a str,
    pub files: &'a [(String, String)],
    pub room: &'a Room,
}

/// Have the answers of one batch that need it read by somebody else. What isn't confirmed is opened
/// again in `ended`.
pub(super) async fn read_again(
    these: &[usize],
    questions: &[Question],
    ended: &mut [Vec<Ended>],
    judge: &Judge<'_>,
    reading: &Reading<'_>,
    in_scan: &mut InScan<'_>,
) {
    let challenges = challenges(these, questions, ended, in_scan.findings);
    if challenges.is_empty() {
        return;
    }
    let sheet = sheet(challenges, questions, in_scan.findings, judge);
    let call = call();
    let looked = {
        let lacking = |_: &_, runs: &[AgentRun]| lacking(judge, &sheet, runs);
        let look = Look {
            call: &call,
            repo: reading.names,
            files: reading.files,
            room: Some(reading.room),
            sheet: &sheet.text,
            questions: sheet.questions.len(),
            lacking: &lacking,
        };
        second_look(&in_scan.run, &look).await
    };
    let answers = match looked {
        Looked::Done {
            runs, failed: None, ..
        } => Ok(Answers::<SecondAnswer>::of(&runs)),
        Looked::Done {
            failed: Some(failed),
            ..
        }
        | Looked::Failed(failed) => {
            in_scan.note(failed);
            Err(CALL_FAILED)
        }
        Looked::GivenUp { .. } => Err("the second reading failed, and failed again on a resume"),
    };
    for Challenge {
        n, question, rows, ..
    } in &sheet.questions
    {
        let read = match &answers {
            Ok(answers) => verdict(judge, answers.by_question.get(n)),
            Err(why) => Err((*why).to_string()),
        };
        for &at in rows {
            let ended = &mut ended[*question][at];
            match (&read, &mut *ended) {
                (Ok(shown), Ended::Settled(settled)) => settled.ruled_out.clone_from(shown),
                (Err(why), _) => *ended = Ended::Open(why.clone()),
                (Ok(_), Ended::Open(_)) => {}
            }
        }
    }
}
