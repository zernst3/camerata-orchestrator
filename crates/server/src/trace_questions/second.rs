//! The second reader. "No fault", a lower rating and "another finding has it already" are the answers
//! that can hide something, so before one counts, another agent is given the finding, its place and
//! the code, and is asked the opposite: to show one way in which it can still happen, to name the
//! worst that can still happen, or whether two findings are the same problem. It never sees the
//! first answer.
//!
//! Only when it agrees, with a reason and with code ([`super::second_says`]), does the answer count.
//! A rating falls only as far as the reader rates what is left. In every other case the finding
//! stays as it was.
//!
//! One call has all of a batch that need it, so a resume finds the same questions again.

use camerata_api_types::app_server::Place;

use super::answers::Verdict;
use super::in_scan::{Beside, CALL_FAILED};
use super::judge::{rank, Ended, Judge, Settled};
use super::second_says::{Asked, Readings, Task};
use super::Question;
use crate::ai_audit::agent_finder::brief_text::SECOND_READER_BRIEF;
use crate::ai_audit::agent_finder::reply::FINDER_SURE_TWIN_CAPTURE;
use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::run::compare::{second_look, Call, Look, Looked};
use crate::ai_audit::agent_finder::AgentRun;
use crate::ai_audit::title_and_explanation;
use crate::onboard::Finding;
use crate::two_ends::in_scan::InScan;
use crate::two_ends::own_words;
use crate::two_ends::sheet::Sheet;

/// Where the second reader finds the findings.
pub const SHEET_PATH: &str = "_camerata/trace/challenge.md";
/// What the key of a stored answer begins with. The cost of a resume reads it.
pub(crate) const KEY_START: &str = "trace-again:";
/// How much of a finding is repeated. It is given whole: an effect that is cut off is never looked at.
const MOST_LETTERS: usize = 8000;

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

/// Rows of one question that got one answer, say the same and stand under the same rule.
struct Challenge {
    n: u32,
    task: Task,
    question: usize,
    /// The rows, by their place in the question.
    rows: Vec<usize>,
    /// What they say, and where they stand in the room.
    said: String,
    lines: Vec<(String, usize)>,
    /// Their highest rating.
    severity: String,
}

impl Challenge {
    fn asked(&self) -> Asked<'_> {
        Asked {
            n: self.n,
            task: &self.task,
            lines: &self.lines,
            severity: &self.severity,
        }
    }
}

/// What is asked about an answer that hides something when it is wrong.
fn task_of(
    settled: &Settled,
    f: &Finding,
    same_as: Option<usize>,
    rule: Option<String>,
) -> Option<Task> {
    let answer = &settled.answer;
    match answer.answer {
        // This row stays anyway: another source has no doubt about it.
        Verdict::NoFault => {
            (!f.captures.contains_key(FINDER_SURE_TWIN_CAPTURE)).then_some(Task::CanHappen)
        }
        Verdict::Fault => {
            if let Some(other) = same_as.filter(|_| super::is_a_lead(f)) {
                return Some(Task::SameProblem { other });
            }
            let given = answer.severity.as_deref().and_then(rank);
            let is_lower =
                given < rank(&f.severity) && settled.complete && settled.keeps_rating.is_none();
            is_lower.then_some(Task::Worst { rule })
        }
        Verdict::CannotTell => None,
    }
}

/// What a finding says, title first.
fn text_of(f: &Finding) -> String {
    let words = |text: &str| own_words(&crate::name_links::cut(text, MOST_LETTERS));
    let (title, _) = title_and_explanation(f);
    let more = super::wording::all_of(f);
    let more = more.strip_prefix(title).unwrap_or(&more);
    let more = more
        .strip_prefix(crate::ai_audit::HEADLINE_SEP)
        .unwrap_or(more);
    let title = words(title);
    format!("{}. {}", title.trim_end_matches('.'), words(more))
}

fn challenges(
    these: &[usize],
    questions: &[Question],
    ended: &[Vec<Ended>],
    others: &[Beside],
    judge: &Judge<'_>,
    in_scan: &InScan<'_>,
) -> Vec<Challenge> {
    let findings = &*in_scan.findings;
    let mut all: Vec<Challenge> = Vec::new();
    for &question in these {
        let mut of: Vec<(&Settled, Challenge)> = Vec::new();
        for (at, ended) in ended[question].iter().enumerate() {
            let Ended::Settled(settled) = ended else {
                continue;
            };
            let row = questions[question].rows[at];
            let f = &findings[row];
            let same_as = others.iter().find(|b| b.row == row).and_then(|b| b.same_as);
            let rule = super::rating::text_of_rule(f, in_scan.corpus);
            // No rule rates a place that nobody reported as a problem.
            let rule = rule.filter(|_| !super::is_a_lead(f));
            let Some(task) = task_of(settled, f, same_as, rule) else {
                continue;
            };
            let said = text_of(f);
            let repo = judge.code.iter().find(|c| c.repo == f.repo);
            let path = repo.map_or_else(|| f.path.clone(), |repo| repo.in_room(&f.path));
            let line = (path, f.line.max(1));
            let same = of.iter_mut().find(|(other, challenge)| {
                other.answer == settled.answer && challenge.task == task && challenge.said == said
            });
            if let Some((_, challenge)) = same {
                challenge.rows.push(at);
                challenge.lines.push(line);
                if rank(&f.severity) > rank(&challenge.severity) {
                    challenge.severity.clone_from(&f.severity);
                }
                continue;
            }
            let new = Challenge {
                n: 0,
                task,
                question,
                rows: vec![at],
                said,
                lines: vec![line],
                severity: f.severity.clone(),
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

/// A place with its code. `is` says whose it is.
fn place(sheet: &mut Sheet<Challenge>, judge: &Judge<'_>, f: &Finding, is: &str) {
    let Some(repo) = judge.code.iter().find(|c| c.repo == f.repo) else {
        return;
    };
    let line = f.line.max(1);
    sheet.line("");
    let path = own_words(&repo.in_room(&f.path));
    sheet.line(&format!("{is}: {path} line {line}"));
    if repo.text_of(&f.path).is_some() {
        let line = u32::try_from(line).unwrap_or(u32::MAX) as usize;
        let place = Place {
            path: f.path.clone(),
            line,
            end_line: line,
        };
        sheet.code(repo, &place);
    }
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
    for challenge in challenges {
        let question = &questions[challenge.question];
        sheet.line("");
        sheet.line(&format!("## Finding {}", challenge.n));
        sheet.line("");
        sheet.line(&challenge.said);
        for at in &challenge.rows {
            place(&mut sheet, judge, &findings[question.rows[*at]], "Place");
        }
        sheet.line("");
        match &challenge.task {
            Task::CanHappen => sheet.line("Can this happen?"),
            Task::Worst { rule } => {
                sheet.line("What is the worst that can still happen here? Rate it.");
                if let Some(rule) = rule {
                    sheet.line("");
                    sheet.line("What its rule says:");
                    for sentence in rule.lines() {
                        sheet.line(&format!("- {sentence}"));
                    }
                }
            }
            Task::SameProblem { other } => {
                let f = &findings[*other];
                sheet.line("Is this the same problem as the following finding?");
                sheet.line("");
                sheet.line(&format!("The other finding: {}", text_of(f)));
                place(&mut sheet, judge, f, "Its place");
            }
        }
        sheet.questions.push(challenge);
    }
    sheet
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
    others: &[Beside],
    judge: &Judge<'_>,
    reading: &Reading<'_>,
    in_scan: &mut InScan<'_>,
) {
    let challenges = challenges(these, questions, ended, others, judge, in_scan);
    if challenges.is_empty() {
        return;
    }
    let sheet = sheet(challenges, questions, in_scan.findings, judge);
    let call = call();
    let looked = {
        let lacking = |_: &_, runs: &[AgentRun]| {
            let read = Readings::of(runs);
            let of_each = sheet.questions.iter();
            let of_each = of_each.flat_map(|c| read.lacking(judge, &c.asked()));
            read.unusable.iter().cloned().chain(of_each).collect()
        };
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
    let readings = match looked {
        Looked::Done {
            runs, failed: None, ..
        } => Ok(Readings::of(&runs)),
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
    for challenge in &sheet.questions {
        let rows = &questions[challenge.question].rows;
        for &at in &challenge.rows {
            let one = &mut ended[challenge.question][at];
            let Ended::Settled(settled) = &mut *one else {
                continue;
            };
            let severity = &in_scan.findings[rows[at]].severity;
            let done = match &readings {
                Ok(readings) => settled.read_again(readings, judge, challenge, severity),
                Err(why) => Err((*why).to_string()),
            };
            if let Err(why) = done {
                *one = Ended::Open(why);
            }
        }
    }
}

impl Settled {
    /// Take over what the second reader says for a row rated `had`, or why nothing is settled.
    fn read_again(
        &mut self,
        readings: &Readings,
        judge: &Judge<'_>,
        challenge: &Challenge,
        had: &str,
    ) -> Result<(), String> {
        let read = readings.verdict(judge, &challenge.asked());
        if matches!(challenge.task, Task::SameProblem { .. }) {
            let Err(why) = read else {
                return Ok(());
            };
            // The place is a problem of its own then, and needs words of its own for it.
            let title = self.answer.title.as_deref().unwrap_or_default();
            if title.trim().is_empty() {
                return Err(why);
            }
            self.answer.same_as = None;
            // Nobody asked what is the worst here, so its rating may rise and not fall.
            self.keeps_rating = Some(why);
            return Ok(());
        }
        let read = read?;
        self.ruled_out = read.shown;
        if let Some(worst) = read.worst {
            let severity = worst.severity.as_deref();
            if severity.and_then(rank) >= rank(had) {
                self.ruled_out.clear();
                self.keeps_rating = Some(format!(
                    "a second reader rates the worst that can still happen as {}: {}",
                    severity.unwrap_or_default(),
                    own_words(&crate::name_links::cut(&worst.how, 300))
                ));
            } else {
                self.worst = Some(worst);
            }
        }
        Ok(())
    }
}
