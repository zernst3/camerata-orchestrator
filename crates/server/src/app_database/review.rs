//! The second look at an app and its database (#1776): before a difference is a problem, a reviewer
//! reads the query and the schema files again and answers.
//!
//! Code reads both sides by itself, so there is nothing to correct in it. When the reviewer reads
//! something else than code did, two readings stand against each other. A name that the files
//! themselves take away or rename then keeps its row, which is held for a person and shows both.
//! Every other difference is not confirmed, and keeps all that the comparison found.

pub mod answers;
pub mod sheet;

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{
    Comparison, Difference, NotConfirmed, RepoDatabase, Saved, Schema, SecondLook, What,
};

use answers::{Answer, Answers};
use sheet::{Question, Sheet};

use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::AgentRun;
use crate::app_server::entries::spells_name;
use crate::two_ends::answers::Verdict;
use crate::two_ends::evidence::{all_read, lacks, searched, was_read, Lacks, NOT_SAID, NO_ANSWER};
use crate::two_ends::{
    out_of_room, own_words, reasons, severity, Confirmed, Ended as EndedOf, RepoCode,
};

pub type Ended = EndedOf<Difference>;

const NOT_SEARCHED: &str = "the reviewer did not search all schema files for the name";
const READS_ANOTHER_QUERY: &str = "the reviewer reads other names in the query than code does";

/// What the answers still lack, in words for the reviewer.
pub fn lacking(
    sheet: &Sheet,
    code: &[RepoCode],
    schema_files: &[String],
    room: &Room,
    runs: &[AgentRun],
) -> Vec<String> {
    let answers = Answers::of(runs);
    let mut out = answers.unusable.clone();
    for question in &sheet.questions {
        let Err(why) = check(question, &answers, code, schema_files, room, runs, sheet) else {
            continue;
        };
        if !why.to_reviewer.is_empty() {
            out.push(format!("Question {}: {}", question.n, why.to_reviewer));
        }
    }
    out
}

/// What each question of a sheet came to.
pub fn settle(
    sheet: &Sheet,
    differences: &[Difference],
    code: &[RepoCode],
    schema_files: &[String],
    room: &Room,
    runs: &[AgentRun],
) -> Vec<(usize, Ended)> {
    let answers = Answers::of(runs);
    let one = |question: &Question| {
        let d = &differences[question.difference];
        match check(question, &answers, code, schema_files, room, runs, sheet) {
            Ok(answer) => {
                let read = |path: &str, line: usize| was_read(path, line, runs, &sheet.excerpts);
                let spelling = question.spelling.as_ref();
                let held = spelling.map(|s| s.held(answer.spelling.as_ref(), code, read));
                settle_one(d, answer, held, code)
            }
            Err(why) => Ended::Open(why.reason),
        }
    };
    let ended = sheet.questions.iter().map(|q| (q.difference, one(q)));
    ended.collect()
}

fn settle_one(
    d: &Difference,
    answer: &Answer,
    held: Option<crate::two_ends::spelling::Held>,
    code: &[RepoCode],
) -> Ended {
    // What the files prove is not taken away by an answer: a person sees both.
    if answer.answer == Verdict::Agree && d.why.is_proven() && held.is_none() {
        return Ended::Confirmed(Box::new(Confirmed {
            severity: severity(answer.severity.as_deref(), true),
            covered_by: answer.covered_by,
            read_at: None,
            difference: d.clone(),
            held,
            disagrees: Some(other_reading(d, answer, code)),
        }));
    }
    if !shows(d, answer) {
        return Ended::Open(format!("{READS_ANOTHER_QUERY}: {}", own_words(&answer.why)));
    }
    // Only the spelling differs: whatever the reviewer says, a person decides.
    if answer.answer == Verdict::Differ || held.is_some() {
        return Ended::Confirmed(Box::new(Confirmed {
            severity: severity(answer.severity.as_deref(), held.is_some()),
            covered_by: answer.covered_by,
            read_at: None,
            difference: d.clone(),
            held,
            disagrees: None,
        }));
    }
    Ended::Open(other_reading(d, answer, code))
}

/// What a reviewer says that reads the code as if nothing were missing, with the lines it names.
fn other_reading(d: &Difference, answer: &Answer, code: &[RepoCode]) -> String {
    let names = answer.schema.as_ref().map_or(String::new(), |s| {
        let (repo, path) = match out_of_room(code, &s.path) {
            Some((there, path)) if there.repo == d.repo => (String::new(), path),
            Some((there, path)) => (format!(" in {}", there.repo), path),
            None => (String::new(), s.path.as_str()),
        };
        format!(" and names `{}`, line {}{repo}", own_words(path), s.line)
    });
    format!(
        "The reviewer reads it the other way{names}: {}",
        own_words(&answer.why)
    )
}

/// Whether the query, as the reviewer read it, has the difference: it uses the name, or leaves it
/// out.
fn shows(d: &Difference, answer: &Answer) -> bool {
    let query = &answer.query;
    let of = query.of.rsplit('.').next().unwrap_or(&query.of);
    let same_table = of == d.of.name;
    let names = |name: &Option<String>| {
        let mut read = query.names.iter();
        name.as_ref().is_some_and(|name| read.any(|n| n == name))
    };
    same_table
        && match d.what {
            What::Table | What::Function => true,
            What::Column | What::Argument => names(&d.name),
            What::ArgumentLeftOut | What::ColumnLeftOut => query.all && !names(&d.name),
        }
}

/// The name a difference is about.
pub fn name_of(d: &Difference) -> &str {
    d.name.as_deref().unwrap_or(&d.of.name)
}

/// The answer to `question` when it rests on the code.
fn check<'a>(
    question: &Question,
    answers: &'a Answers,
    code: &[RepoCode],
    schema_files: &[String],
    room: &Room,
    runs: &[AgentRun],
    sheet: &Sheet,
) -> Result<&'a Answer, Lacks> {
    let Some(answer) = answers.by_question.get(&question.n) else {
        return Err(lacks("it has no answer.", NO_ANSWER));
    };
    if answer.why.trim().is_empty() {
        return Err(lacks("`why` is empty.", NO_ANSWER));
    }
    // Names that only their spelling sets apart are left to a person, whatever it can tell.
    if answer.answer == Verdict::CannotTell && question.spelling.is_none() {
        return Err(lacks(
            "",
            &format!("{}: {}", reasons::COULD_NOT_TELL, own_words(&answer.why)),
        ));
    }
    let read =
        |path: &str, from: usize, to: usize| all_read(path, &(from..=to), runs, &sheet.excerpts);
    let (path, lines) = &question.query;
    read(path, *lines.start(), *lines.end())?;
    if let Some((path, lines)) = &question.schema {
        read(path, *lines.start(), *lines.end())?;
    }
    match &answer.schema {
        Some(there) => {
            let last = there.last_line();
            let text = out_of_room(code, &there.path).and_then(|(c, path)| c.text_of(path));
            let known = text.is_some_and(|text| last <= text.lines().count()) && there.line > 0;
            if !known {
                return Err(lacks(
                    "`path` and `line` of `schema` name no lines of the room.",
                    NOT_SAID,
                ));
            }
            read(&there.path, there.line, last)?;
            let lines = text.unwrap_or_default().lines();
            let mut lines = lines.skip(there.line - 1).take(last + 1 - there.line);
            let says_it = lines.any(|line| spells_name(line, &question.name));
            if answer.answer == Verdict::Agree && !says_it && question.spelling.is_none() {
                return Err(lacks(
                    format!(
                        "the lines of `schema` do not write `{}`. Name the lines that make or fill \
                         it, or answer `differ` or `cannot_tell`.",
                        question.name
                    ),
                    NOT_SAID,
                ));
            }
        }
        None if answer.answer == Verdict::Agree && question.spelling.is_none() => {
            return Err(lacks(
                "`schema` is missing: write down the lines that make the name or fill it.",
                NOT_SAID,
            ));
        }
        None => {}
    }
    let word = [question.name.clone()];
    if answer.answer == Verdict::Differ && !searched(room, runs, &word, schema_files) {
        return Err(lacks(
            format!(
                "search all schema files for `{}`, in one search whose result is not cut off, and \
                 answer again.",
                question.name
            ),
            NOT_SEARCHED,
        ));
    }
    Ok(answer)
}

/// The files of the room that describe a database: the ones that make, change or take away
/// something, and every other SQL file in the same folders.
pub fn schema_files(
    repos: &BTreeMap<String, Saved<RepoDatabase>>,
    code: &[RepoCode],
) -> Vec<String> {
    let mut all = BTreeSet::new();
    for side in code {
        let found = repos.get(&side.repo).and_then(Saved::read);
        let schemas = found.iter().flat_map(|found| &found.schemas);
        let named: BTreeSet<&str> = schemas.flat_map(named_in).collect();
        let folders: BTreeSet<&str> = named.iter().map(|path| folder_of(path)).collect();
        let its_own = side.files.iter().map(|(path, _)| path.as_str());
        let its_own = its_own.filter(|path| {
            named.contains(path) || (path.ends_with(".sql") && folders.contains(folder_of(path)))
        });
        all.extend(its_own.map(|path| side.in_room(path)));
    }
    all.into_iter().collect()
}

/// The same files in few words: `folder/*.sql`, and each other file by its path.
pub fn in_few_words(schema_files: &[String]) -> Vec<String> {
    let words = schema_files
        .iter()
        .map(|path| match path.ends_with(".sql") {
            true => format!("{}*.sql", folder_of(path)),
            false => path.clone(),
        });
    let words: BTreeSet<String> = words.collect();
    words.into_iter().collect()
}

/// The folder a path stands in, with its last slash.
fn folder_of(path: &str) -> &str {
    path.rfind('/').map_or("", |at| &path[..=at])
}

fn named_in(schema: &Schema) -> BTreeSet<&str> {
    let tables = schema.tables.iter();
    let columns = tables.clone().flat_map(|t| &t.columns).map(|c| &c.place);
    let gone = schema.removed.iter().chain(&schema.may_be_gone);
    let places = tables
        .map(|t| &t.place)
        .chain(columns)
        .chain(schema.views.iter().map(|v| &v.place))
        .chain(schema.functions.iter().map(|f| &f.place))
        .chain(gone.map(|r| &r.place));
    places.map(|p| p.path.as_str()).collect()
}

/// Put how each difference ended into the comparison. `ended` is in the order of its differences.
/// The confirmed ones come back with their place in that order, and nothing is lost: what nobody
/// confirmed is kept whole, with why.
pub fn apply(done: &mut Comparison, ended: Vec<Ended>) -> Vec<(usize, Confirmed<Difference>)> {
    let differences = std::mem::take(&mut done.differences);
    let mut look = SecondLook {
        asked: differences.len(),
        ..SecondLook::default()
    };
    let mut confirmed = Vec::new();
    for (at, (difference, ended)) in differences.into_iter().zip(ended).enumerate() {
        match ended {
            Ended::Confirmed(one) => {
                if let Some(why) = &one.disagrees {
                    let why = why.clone();
                    look.disagreed.push(NotConfirmed { difference, why });
                }
                done.differences.push(one.difference.clone());
                confirmed.push((at, *one));
            }
            Ended::Open(why) | Ended::Agrees(why) => {
                look.not_confirmed.push(NotConfirmed { difference, why });
            }
        }
    }
    look.left_open = look.not_confirmed.len();
    done.second_look = Some(look);
    confirmed
}
