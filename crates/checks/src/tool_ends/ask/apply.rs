//! What the answers change: the open tools get what the reviewer found, and are compared again.

use std::collections::{BTreeMap, BTreeSet};

use super::answer::{Answer, Field, Line, Runs};
use super::lines::Files;
use super::Question;
use crate::client_server::Place;
use crate::tool_ends::compare::{compare, Compared, Difference, Kind, NotCompared};
use crate::tool_ends::form::{
    Described, DescribedFields, Dispatch, Need, Read, Run, RunBy, ToolEnds,
};

/// Said of a tool that a person has to look at.
const NOTHING_RUNS: &str = "the reviewer found no code that runs it";

/// What one block says once its lines are checked.
enum Checked {
    Code {
        called: Line,
        run: Run,
    },
    Nothing,
    /// The block does not count, with the reason.
    No(String),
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
    let mut nothing: BTreeSet<String> = BTreeSet::new();
    let open: BTreeSet<&str> = first.not_compared.iter().map(|n| n.tool.as_str()).collect();
    for (question, answers) in asked {
        let mut is_whole = !answers.is_empty();
        for answer in answers {
            let is_known = ends.described.iter().any(|d| d.name == answer.tool);
            let is_done = settled.contains(&answer.tool) || nothing.contains(&answer.tool);
            let is_open = open.contains(answer.tool.as_str());
            // What the readers understood, or another answer settled, stays.
            if is_done || (is_known && !is_open) || (!is_known && !question.finds_tools) {
                continue;
            }
            match check(&files, &ends, question, answer, open.len() == 1) {
                Checked::Code { called, run } => {
                    tell(&mut ends, question, answer, &run.name);
                    put(&mut ends, called, run);
                    settled.insert(answer.tool.clone());
                }
                Checked::Nothing => {
                    tell(&mut ends, question, answer, &answer.tool);
                    nothing.insert(answer.tool.clone());
                }
                Checked::No(reason) => {
                    is_whole = false;
                    refused.push((answer.tool.clone(), reason));
                }
            }
        }
        for tool in &question.tools {
            is_whole &= settled.contains(tool) || nothing.contains(tool);
        }
        if question.finds_tools && is_whole {
            ends.unread.clear();
        }
    }
    let mut compared = compare(&ends);
    person(&ends, first, &nothing, &settled, &mut compared);
    Reviewed { compared, refused }
}

/// Nothing is certain about a tool that no code is found for: it goes to a person.
fn person(
    ends: &ToolEnds,
    first: &Compared,
    nothing: &BTreeSet<String>,
    settled: &BTreeSet<String>,
    compared: &mut Compared,
) {
    let was_said = |d: &Difference| first.differences.contains(d) || first.held.contains(d);
    let is_new = |d: &Difference| {
        nothing.contains(&d.tool) || (matches!(d.kind, Kind::NothingRuns { .. }) && !was_said(d))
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
    compared.not_compared.retain(|n| !nothing.contains(&n.tool));
    for tool in ends.described.iter().filter(|d| nothing.contains(&d.name)) {
        compared.not_compared.push(NotCompared {
            tool: tool.name.clone(),
            place: tool.place.clone(),
            reason: NOTHING_RUNS.to_string(),
            is_likely: true,
            stuck: None,
        });
    }
    // A tool that was open and has no answer stays open, whatever the others changed.
    for open in &first.not_compared {
        let is_kept = compared.not_compared.iter().any(|n| n.tool == open.tool);
        if !is_kept && !settled.contains(&open.tool) && !nothing.contains(&open.tool) {
            compared.not_compared.push(open.clone());
        }
    }
}

/// Whether the model must give `tool` a field that its code does not read.
fn has_left_over(ends: &ToolEnds, tool: &str) -> bool {
    let own = ends.described.iter().filter(|d| d.name == tool);
    let beside = own.clone().filter_map(|d| match &d.by {
        RunBy::Itself(run) => run.as_ref(),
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
        Runs::Nothing => Checked::Nothing,
        Runs::NotSaid(reason) => Checked::No(reason.clone()),
        Runs::Code {
            picked,
            called,
            reads,
        } => {
            let sent_as = answer.sent_as.as_ref().map(|(name, _)| name.as_str());
            let names: Vec<&str> = sent_as.into_iter().chain([answer.tool.as_str()]).collect();
            if let Err(reason) = files.run(&names, only_one, picked, called) {
                return Checked::No(reason);
            }
            // A field that stands only in the description is not read there.
            let is_told_there = |field: &&Field| {
                let mut places = ends.described.iter().map(|d| &d.place);
                places.any(|p| {
                    p.file == field.at.file && (p.line..=p.end_line).contains(&field.at.line)
                }) && !ends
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
            let name = sent_as.unwrap_or(&answer.tool).to_string();
            Checked::Code {
                called: called.clone(),
                run: run(name, called, reads),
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

fn run(name: String, called: &Line, reads: &[Field]) -> Run {
    let mut found: BTreeMap<String, Read> = BTreeMap::new();
    for field in reads {
        let need = match field.needed {
            true => Need::Needed,
            false => Need::Copes,
        };
        found
            .entry(field.name.clone())
            .or_insert_with(|| Read::new(need, place(&field.at)));
    }
    Run {
        name,
        reads: found,
        lost: None,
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
            changed: None,
        });
    }
}

/// Put the code that runs a tool in place of what the readers had for it.
fn put(ends: &mut ToolEnds, called: Line, run: Run) {
    for tool in ends.described.iter_mut().filter(|d| d.name == run.name) {
        if matches!(tool.by, RunBy::NotShown | RunBy::Itself(_)) {
            tool.by = RunBy::Itself(Some(run.clone()));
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
            place: place(&called),
        });
    }
}
