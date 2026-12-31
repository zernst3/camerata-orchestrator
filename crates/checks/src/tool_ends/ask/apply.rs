//! What the answers change: the open tools get what the reviewer found, and are compared again.

use std::collections::{BTreeMap, BTreeSet};

use super::answer::{Answer, Conversion, Field, Line, Runs};
use super::lines::Files;
use super::Question;
use crate::client_server::Place;
use crate::tool_ends::compare::{compare, words, Compared, Difference, Kind, NotCompared};
use crate::tool_ends::form::{
    Described, DescribedFields, Dispatch, Need, Read, Run, RunBy, ToolEnds,
};

/// Said of a tool that a person has to look at.
const NOTHING_RUNS: &str = "the reviewer found no code that runs it";

/// What one block says once its lines are checked.
enum Checked {
    Code {
        called: Line,
        run: Box<Run>,
        names: Names,
    },
    /// What the block says is for a person to look at.
    Person(String),
    /// The block does not count, with the reason.
    No(String),
}

/// How the names of the fields a tool reads come to its code.
#[derive(Default)]
struct Names {
    /// Some are converted, and whether to other words than before.
    converted: Option<bool>,
    /// Those that are read as the model gives them.
    kept: Vec<String>,
    /// A call that may change names of more than one word, though the answer names none: what it
    /// calls, and where.
    doubt: Option<(String, Line)>,
}

/// The result with the answers of a reviewer, and why a block did not count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reviewed {
    pub compared: Compared,
    /// The tool, and the reason.
    pub refused: Vec<(String, String)>,
}

/// Compare again with the answers to `asked`. What an answer does not settle stays as it was.
pub fn apply(
    ends: &ToolEnds,
    first: &Compared,
    files: &[(String, String)],
    asked: &[(Question, Vec<Answer>)],
) -> Reviewed {
    let files = Files::new(files);
    let mut ends = ends.clone();
    let mut refused = Vec::new();
    let mut settled: BTreeSet<String> = BTreeSet::new();
    // The tools for a person, with the reason.
    let mut person: BTreeMap<String, String> = BTreeMap::new();
    // Whether names are converted for any tool of the app, and to other words.
    let mut converted: Option<bool> = None;
    let mut kept: Vec<(String, Vec<String>)> = Vec::new();
    let mut doubts: BTreeMap<(String, Line), Vec<String>> = BTreeMap::new();
    let open: BTreeSet<&str> = first.not_compared.iter().map(|n| n.tool.as_str()).collect();
    for (question, answers) in asked {
        let mut is_whole = !answers.is_empty();
        for answer in answers {
            let is_known = ends.described.iter().any(|d| d.name == answer.tool);
            let is_done = settled.contains(&answer.tool) || person.contains_key(&answer.tool);
            let is_open = open.contains(answer.tool.as_str());
            // What the readers understood, or another answer settled, stays.
            if is_done || (is_known && !is_open) || (!is_known && !question.finds_tools) {
                continue;
            }
            if is_respelled(&files, answer) {
                converted = converted.or(Some(false));
            }
            match check(&files, &ends, question, answer, open.len() == 1) {
                Checked::Code { called, run, names } => {
                    converted = converted.max(names.converted);
                    kept.push((run.name.clone(), names.kept));
                    if let Some(doubt) = names.doubt {
                        doubts.entry(doubt).or_default().push(run.name.clone());
                    }
                    tell(&mut ends, question, answer, &run.name);
                    put(&mut ends, called, *run);
                    settled.insert(answer.tool.clone());
                }
                Checked::Person(reason) => {
                    tell(&mut ends, question, answer, &answer.tool);
                    person.insert(answer.tool.clone(), reason);
                }
                Checked::No(reason) => {
                    is_whole = false;
                    refused.push((answer.tool.clone(), reason));
                }
            }
        }
        for tool in &question.tools {
            is_whole &= settled.contains(tool) || person.contains_key(tool);
        }
        if question.finds_tools && is_whole {
            ends.unread.clear();
        }
    }
    // Names are converted for some fields, and others are read as the model gives them. One of
    // the two is likely forgotten.
    if let Some(to_other_words) = converted {
        for (tool, names) in kept {
            let is_changed = |name: &&String| to_other_words || words(name).len() > 1;
            if let Some(name) = names.iter().find(is_changed) {
                settled.remove(&tool);
                let reason = format!(
                    "the app converts names of fields, and by the reviewer the code reads `{name}` as the model gives it"
                );
                person.insert(tool, reason);
            }
        }
    }
    let mut compared = compare(&ends);
    leave(&ends, first, &person, &settled, &mut compared);
    for ((callee, at), tools) in doubts {
        doubt(&ends, &callee, &at, tools, &mut compared);
    }
    Reviewed { compared, refused }
}

/// One line for a call that may change names, whatever number of tools get what it gives. A tool
/// with a line of its own needs no other.
fn doubt(ends: &ToolEnds, callee: &str, at: &Line, tools: Vec<String>, compared: &mut Compared) {
    let differences = compared.differences.iter().chain(&compared.held);
    let said = differences.map(|d| &d.tool);
    let said: BTreeSet<&String> = said
        .chain(compared.not_compared.iter().map(|n| &n.tool))
        .collect();
    let left: Vec<String> = tools.into_iter().filter(|t| !said.contains(t)).collect();
    let Some((tool, others)) = left.split_first() else {
        return;
    };
    let Some(described) = ends.described.iter().find(|d| d.name == *tool) else {
        return;
    };
    let others: String = others
        .iter()
        .map(|t| format!(", like those of `{t}`"))
        .collect();
    compared.agree = compared.agree.saturating_sub(left.len());
    compared.not_compared.push(NotCompared {
        tool: tool.clone(),
        place: described.place.clone(),
        reason: format!(
            "its arguments go through `{callee}` in {}:{}, which may change the names of fields{others}",
            at.file, at.line
        ),
        is_likely: false,
        stuck: None,
    });
}

/// Whether an answer names a field in another spelling than its line has: something converts it,
/// and the answer does not say what.
fn is_respelled(files: &Files<'_>, answer: &Answer) -> bool {
    let Runs::Code { reads, .. } = &answer.runs else {
        return false;
    };
    let mut others = reads.iter().filter(|field| !files.has(field));
    others.any(|field| files.has_words(field))
}

/// Nothing is certain about a tool that goes to a person.
fn leave(
    ends: &ToolEnds,
    first: &Compared,
    person: &BTreeMap<String, String>,
    settled: &BTreeSet<String>,
    compared: &mut Compared,
) {
    let was_said = |d: &Difference| first.differences.contains(d) || first.held.contains(d);
    let is_new = |d: &Difference| {
        person.contains_key(&d.tool) || (matches!(d.kind, Kind::NothingRuns { .. }) && !was_said(d))
    };
    compared.differences.retain(|d| !is_new(d));
    compared.held.retain(|d| !is_new(d));
    // That the model has to give a field is the word of the answer: the app may fill it in. It is
    // certain only where a field that is described is left over too.
    let is_weak =
        |d: &Difference| settled.contains(&d.tool) && !was_said(d) && !has_left_over(ends, &d.tool);
    let weak: Vec<Difference> = compared
        .differences
        .extract_if(.., |d| is_weak(d))
        .chain(compared.held.extract_if(.., |d| is_weak(d)))
        .collect();
    for difference in weak {
        let Kind::FieldNotDescribed { field, .. } = &difference.kind else {
            continue;
        };
        let at = &difference.run;
        compared.not_compared.push(NotCompared {
            reason: format!(
                "the reviewer found that `{field}` is needed in {}:{}, and the description has no such field",
                at.file, at.line
            ),
            tool: difference.tool,
            place: difference.described,
            is_likely: true,
            stuck: None,
        });
    }
    compared
        .not_compared
        .retain(|n| !person.contains_key(&n.tool));
    let mut said: BTreeSet<&str> = BTreeSet::new();
    for tool in &ends.described {
        let Some(reason) = person.get(&tool.name) else {
            continue;
        };
        if !said.insert(&tool.name) {
            continue;
        }
        compared.not_compared.push(NotCompared {
            tool: tool.name.clone(),
            place: tool.place.clone(),
            reason: reason.clone(),
            is_likely: true,
            stuck: None,
        });
    }
    // A tool that was open and has no answer stays open, whatever the others changed.
    for open in &first.not_compared {
        let is_kept = compared.not_compared.iter().any(|n| n.tool == open.tool);
        if !is_kept && !settled.contains(&open.tool) && !person.contains_key(&open.tool) {
            compared.not_compared.push(open.clone());
        }
    }
}

/// Whether the model must give `tool` a field that its code does not read.
fn has_left_over(ends: &ToolEnds, tool: &str) -> bool {
    let own = ends.described.iter().filter(|d| d.name == tool);
    let beside = own.clone().filter_map(|d| match &d.by {
        RunBy::Itself(run) => run.as_deref(),
        _ => None,
    });
    let runs: Vec<&Run> = ends
        .dispatches
        .iter()
        .flat_map(|d| &d.runs)
        .filter(|r| r.name == tool)
        .chain(beside)
        .collect();
    let mut needed = own.flat_map(|d| &d.fields.needed).filter(|(_, n)| **n);
    needed.any(|(field, _)| runs.iter().all(|run| !run.reads.contains_key(field)))
}

fn check(
    files: &Files<'_>,
    ends: &ToolEnds,
    question: &Question,
    answer: &Answer,
    only_one: bool,
) -> Checked {
    let is_known = ends.described.iter().any(|d| d.name == answer.tool);
    if question.asks_told {
        let Some((name, at)) = &answer.sent_as else {
            return Checked::No("the name the model sees is not given".to_string());
        };
        if !is_known && !files.has_text(at, name) {
            return Checked::No(format!("`{name}` does not stand on the line given for it"));
        }
        if let Some(field) = answer.told.iter().find(|field| !files.has(field)) {
            return Checked::No(not_there(field));
        }
    }
    match &answer.runs {
        Runs::Nothing => Checked::Person(NOTHING_RUNS.to_string()),
        Runs::NotSaid(reason) => Checked::No(reason.clone()),
        Runs::Code {
            picked,
            called,
            converted,
            reads,
        } => {
            let sent_as = answer.sent_as.as_ref().map(|(name, _)| name.as_str());
            let names: Vec<&str> = sent_as.into_iter().chain([answer.tool.as_str()]).collect();
            let all: Vec<&str> = ends.described.iter().map(|d| d.name.as_str()).collect();
            if let Err(reason) = files.run(&names, &all, only_one, picked, called) {
                return Checked::No(reason);
            }
            let is_described = |file: &str, line: u32| {
                let mut places = ends.described.iter().map(|d| &d.place);
                places.any(|p| p.file == file && (p.line..=p.end_line).contains(&line))
            };
            // A field that stands only in the description is not read there.
            let is_told_there = |field: &&Field| {
                is_described(&field.at.file, field.at.line)
                    && !ends
                        .described
                        .iter()
                        .any(|d| matches!(d.by, RunBy::Itself(_)))
            };
            let wrong = reads
                .iter()
                .find(|field| !files.reads(field) || is_told_there(field));
            if let Some(field) = wrong {
                return Checked::No(format!(
                    "the line given for `{}` does not read it",
                    field.name
                ));
            }
            for conversion in converted {
                if let Err(reason) = files.converts(conversion, called, reads, is_described) {
                    return Checked::No(reason);
                }
            }
            let changed = |name: &str| converted.iter().find(|c| c.from == name && c.to != name);
            if let Some((field, c)) = reads.iter().find_map(|f| Some((f, changed(&f.name)?))) {
                return Checked::Person(format!(
                    "the reviewer found that the code reads `{}` in {}:{}, and gets it as `{}` from {}:{}",
                    field.name, field.at.file, field.at.line, c.to, c.at.file, c.at.line
                ));
            }
            let name = sent_as.unwrap_or(&answer.tool).to_string();
            Checked::Code {
                called: called.clone(),
                names: names_of(files, ends, &name, answer, called, converted, reads),
                run: Box::new(run(name, called, converted, reads)),
            }
        }
    }
}

fn not_there(field: &Field) -> String {
    format!(
        "`{}` is not described in {}:{}",
        field.name, field.at.file, field.at.line
    )
}

fn names_of(
    files: &Files<'_>,
    ends: &ToolEnds,
    tool: &str,
    answer: &Answer,
    called: &Line,
    converted: &[Conversion],
    reads: &[Field],
) -> Names {
    let is_told = |name: &str| {
        let mut own = ends.described.iter().filter(|d| d.name == tool);
        answer.told.iter().any(|told| told.name == name)
            || own.any(|d| d.fields.needed.contains_key(name))
    };
    let kept = reads.iter().map(|field| &field.name);
    let kept: Vec<String> = kept
        .filter(|name| !converted.iter().any(|c| c.to == **name) && is_told(name))
        .cloned()
        .collect();
    let is_open = converted.is_empty() && kept.iter().any(|name| words(name).len() > 1);
    let doubt = is_open.then(|| files.may_change(called, reads)).flatten();
    let changed = converted.iter().filter(|c| c.from != c.to);
    Names {
        converted: changed.map(|c| words(&c.from) != words(&c.to)).max(),
        kept,
        doubt: doubt.map(|(callee, at)| (callee.to_string(), at)),
    }
}

/// What the code reads, by the names the model gives.
fn run(name: String, called: &Line, converted: &[Conversion], reads: &[Field]) -> Run {
    let mut found: BTreeMap<String, Read> = BTreeMap::new();
    for field in reads {
        let need = match field.needed {
            true => Need::Needed,
            false => Need::Copes,
        };
        let given = converted.iter().find(|c| c.to == field.name);
        found
            .entry(given.map_or(&field.name, |c| &c.from).clone())
            .or_insert_with(|| Read::new(need, place(&field.at)));
    }
    Run {
        name,
        reads: found,
        uses: BTreeMap::new(),
        lost: None,
        handed: None,
        other_way: None,
        answers_all: false,
        set_on_call: BTreeSet::new(),
        place: place(called),
    }
}

fn place(at: &Line) -> Place {
    Place {
        file: at.file.clone(),
        line: at.line,
        end_line: at.line,
    }
}

/// What the model is told, where the readers did not know it.
fn tell(ends: &mut ToolEnds, question: &Question, answer: &Answer, name: &str) {
    let Some((_, at)) = answer.sent_as.as_ref().filter(|_| question.asks_told) else {
        return;
    };
    let told = answer.told.iter().map(|f| (f.name.clone(), f.needed));
    let fields = DescribedFields {
        needed: told.collect(),
        about: BTreeMap::new(),
        whole: true,
    };
    let mut known = false;
    for tool in ends.described.iter_mut().filter(|d| d.name == answer.tool) {
        known = true;
        tool.name = name.to_string();
        tool.fields = fields.clone();
        tool.changed = None;
    }
    if !known {
        ends.described.push(Described {
            name: name.to_string(),
            fields,
            by: RunBy::Code,
            place: place(at),
            named_at: None,
            changed: None,
            added: Default::default(),
            changed_alone: false,
        });
    }
}

/// Put the code that runs a tool in place of what the readers had for it.
fn put(ends: &mut ToolEnds, called: Line, run: Run) {
    for tool in ends.described.iter_mut().filter(|d| d.name == run.name) {
        if matches!(tool.by, RunBy::NotShown | RunBy::Itself(_)) {
            tool.by = RunBy::Itself(Some(Box::new(run.clone())));
        }
    }
    let mut is_put = false;
    for known in ends.dispatches.iter_mut().flat_map(|d| &mut d.runs) {
        if known.name == run.name {
            *known = run.clone();
            is_put = true;
        }
    }
    for dispatch in &mut ends.dispatches {
        dispatch.uses_arguments |= dispatch.runs.iter().any(|r| r.name == run.name);
    }
    if !is_put {
        ends.dispatches.push(Dispatch {
            runs: vec![run],
            uses_arguments: true,
            gives_up: None,
            place: place(&called),
        });
    }
}
