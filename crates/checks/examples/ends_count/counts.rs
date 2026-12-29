//! Keep counts from the typed results and sentences from the checks. The same report feeds
//! text and JSON. In particular, never try to infer an outcome from the wording of a line.

use std::collections::BTreeMap;
use std::time::Duration;

use camerata_checks::arch_checker::RepoView;
use camerata_checks::client_server::Place;
use camerata_checks::ends_files::{is_env_file, may_hold_code};
use camerata_checks::extract::highlight_budget::HighlightBudget;
use camerata_checks::message_ends::{self, Like, Outcome, Reason, Side};
use camerata_checks::stored_ends::form::{Act, Hides, NotCounted};
use camerata_checks::tool_ends::form::{NotRead, RunBy};
use camerata_checks::{schedule_ends, setting_ends, stored_ends, tool_ends};
use serde::Serialize;

use super::{one_line, Check, Folder};

#[derive(Default, Serialize)]
pub(super) struct Counts {
    pub sides: BTreeMap<&'static str, usize>,
    pub basis: &'static str,
    pub agree: usize,
    pub certain: usize,
    pub held: usize,
    pub cant_tell: usize,
    pub no_other_end: usize,
    pub causes: BTreeMap<String, usize>,
    pub extra: BTreeMap<&'static str, usize>,
    pub differences: Vec<String>,
    pub notes: Vec<String>,
}

impl Counts {
    fn open(&mut self, cause: &str) {
        self.cant_tell += 1;
        *self.causes.entry(cause.to_string()).or_default() += 1;
    }

    fn difference(&mut self, held: bool) {
        if held {
            self.held += 1;
        } else {
            self.certain += 1;
        }
    }

    // The public lines give both places where both exist. A paired message has one
    // sentence for two differences. The remaining lines are the check's notes.
    fn lines(&mut self, mut lines: impl Iterator<Item = String>, rows: usize) {
        self.differences.extend(lines.by_ref().take(rows));
        self.notes.extend(lines);
    }

    pub(super) fn print(&self) {
        for (side, n) in &self.sides {
            println!("  {side}: {n}");
        }
        println!("  {}", self.basis);
        println!(
            "  agree: {}, differ for certain: {}, for a person to decide: {}, \
             can't tell: {}, need no other end: {}",
            self.agree, self.certain, self.held, self.cant_tell, self.no_other_end
        );
        for (label, n) in &self.extra {
            println!("  {label}: {n}");
        }
        for (cause, n) in &self.causes {
            println!("  can't tell ({n}): {}", one_line(cause));
        }
        for difference in &self.differences {
            println!("  {}", one_line(difference));
        }
        for note in &self.notes {
            println!("  note: {}", one_line(note));
        }
    }
}

fn missing_code(folder: &Folder) -> impl Iterator<Item = &(String, String)> {
    folder
        .not_given
        .iter()
        .filter(|(path, _)| may_hold_code(path))
}

pub(super) fn messages(folders: &[Folder]) -> Counts {
    let missing: Vec<Vec<_>> = folders
        .iter()
        .map(|folder| missing_code(folder).cloned().collect())
        .collect();
    let sources: Vec<_> = folders
        .iter()
        .zip(&missing)
        .map(|(folder, not_given)| message_ends::Source {
            spec: &folder.name,
            files: &folder.files,
            not_given,
        })
        .collect();
    let lists = message_ends::read(&sources);
    let found = message_ends::compare(&lists);
    let sent = lists.ends.iter().filter(|e| e.side == Side::Sends).count();
    let mut counts = Counts {
        sides: BTreeMap::from([("sent", sent), ("received", lists.ends.len() - sent)]),
        basis: "Each end counts once. One sentence can cover both ends.",
        ..Counts::default()
    };
    for outcome in &found.outcomes {
        match outcome {
            Outcome::Met => counts.agree += 1,
            Outcome::Differs(at) => counts.difference(found.differences[*at].is_held()),
            Outcome::Silent(_) => counts.no_other_end += 1,
            Outcome::NotCompared(reason) => match reason {
                // Group by cause even when the reason also names a place.
                Reason::NotRead { why, .. } => counts.open(why),
                Reason::MayBe { why: Some(why), .. } => counts.open(why),
                Reason::MayBe { why: None, .. } => {
                    counts.open("a name that is put together at run time could fit");
                }
                other => counts.open(&other.to_string()),
            },
        }
    }
    let only_text = found.differences.iter().filter(|d| {
        let spelling = d.alike.as_ref().is_some_and(|a| a.why == Like::Spelling);
        d.beside.is_some() && d.told.is_none() && !spelling
    });
    counts.extra = BTreeMap::from([
        ("distinct differences", found.differences.len()),
        ("held only because of a passed-over text", only_text.count()),
        ("places not read", lists.gaps.len()),
    ]);
    counts.lines(found.lines(&lists).into_iter().skip(1), found.rows());
    counts
}

pub(super) fn in_folder(check: Check, folder: &Folder) -> Counts {
    let view = RepoView {
        spec: &folder.name,
        files: &folder.files,
        highlight_budget: HighlightBudget::batch(Duration::from_secs(5)),
    };
    match check {
        Check::Messages => messages(std::slice::from_ref(folder)),
        Check::Settings => settings(&view, folder),
        Check::Schedules => schedules(&view, folder),
        Check::Tools => tools(&view, folder),
        Check::Stored => stored(&view, folder),
    }
}

fn settings(view: &RepoView<'_>, folder: &Folder) -> Counts {
    let ends = setting_ends::read(view);
    let found = setting_ends::compare::compare(&ends, folder.not_given.is_empty());
    let mut counts = Counts {
        sides: BTreeMap::from([("reads", ends.reads.len()), ("sets", ends.sets.len())]),
        basis: "Names count once per package. Names without an example file appear separately.",
        agree: found.agree,
        no_other_end: found.given + found.not_needed,
        extra: BTreeMap::from([
            ("names", found.names),
            ("set by a tool", found.given),
            ("not needed", found.not_needed),
            ("without an example file", found.not_stated),
        ]),
        ..Counts::default()
    };
    for pair in &found.other_names {
        counts.difference(pair.is_held());
    }
    for open in &found.not_compared {
        counts.open(open.why.words());
    }
    counts.lines(found.lines().into_iter().skip(1), found.other_names.len());
    add_missing(&mut counts, folder, |_| true);
    counts
}

fn schedules(view: &RepoView<'_>, folder: &Folder) -> Counts {
    let ends = schedule_ends::read(view);
    let whole = folder.not_given.iter().all(|(path, _)| is_env_file(path));
    let found = schedule_ends::compare::compare(&ends, whole);
    let routes = ends.apps.iter().map(|app| app.routes.len()).sum();
    let mut counts = Counts {
        sides: BTreeMap::from([("calls", ends.calls.len()), ("routes", routes)]),
        basis: "Each scheduled call counts once.",
        agree: found.agree,
        ..Counts::default()
    };
    for difference in &found.differences {
        counts.difference(difference.is_held());
    }
    for open in &found.not_compared {
        counts.open(open.why.words());
    }
    counts.lines(found.lines().into_iter().skip(1), found.differences.len());
    add_missing(&mut counts, folder, |path| !is_env_file(path));
    counts
}

// Settings and schedules only take a completeness flag. Keep the paths that explain it.
fn add_missing(counts: &mut Counts, folder: &Folder, matters: impl Fn(&str) -> bool) {
    for (path, why) in &folder.not_given {
        if matters(path) {
            counts.notes.push(format!("Not read: {why}, in {path}."));
        }
    }
}

fn top(path: &str) -> Place {
    Place {
        file: path.to_string(),
        line: 1,
        end_line: 1,
    }
}

fn tools(view: &RepoView<'_>, folder: &Folder) -> Counts {
    let mut ends = tool_ends::tool_ends(view);
    if !ends.described.is_empty() {
        let missing = missing_code(folder).map(|(path, why)| NotRead {
            place: top(path),
            reason: why.clone(),
            hides_code: true,
        });
        ends.unread.extend(missing);
    }
    let found = tool_ends::compare::compare(&ends);
    // A dispatch that only displays a tool name does not run it.
    let mut runs: usize = ends
        .dispatches
        .iter()
        .filter(|dispatch| dispatch.uses_arguments)
        .map(|dispatch| dispatch.runs.len())
        .sum();
    let mut no_other_end = 0;
    for tool in &ends.described {
        match &tool.by {
            RunBy::Itself(Some(_)) => runs += 1,
            RunBy::Itself(None) | RunBy::Elsewhere => no_other_end += 1,
            _ => {}
        }
    }
    let mut counts = Counts {
        sides: BTreeMap::from([("described", ends.described.len()), ("runs", runs)]),
        basis: "Agreements count tools. One tool can have differences in several fields.",
        agree: found.agree,
        certain: found.differences.len(),
        held: found.held.len(),
        no_other_end,
        extra: BTreeMap::from([("tools with fields nobody reads", found.unread.len())]),
        ..Counts::default()
    };
    for open in &found.not_compared {
        let cause = open.stuck.as_ref().map_or(&open.reason, |s| &s.reason);
        counts.open(cause);
    }
    counts.lines(found.lines().into_iter(), counts.certain + counts.held);
    // lines() includes doubts and unread code but leaves out harmless leftovers.
    for note in &found.notes {
        counts.notes.push(format!(
            "`{}` in {}:{}: {}.",
            note.tool, note.place.file, note.place.line, note.reason
        ));
    }
    counts
}

fn stored(view: &RepoView<'_>, folder: &Folder) -> Counts {
    let mut ends = stored_ends::stored_ends(view);
    if !ends.uses.is_empty() {
        let missing = missing_code(folder).map(|(path, why)| NotCounted {
            place: top(path),
            reason: why.clone(),
            hides: Hides::of_missing(path),
        });
        ends.not_counted.extend(missing);
    }
    let found = stored_ends::compare::compare(&ends);
    let uses = |act| ends.uses.iter().filter(|u| u.act == act).count();
    let mut counts = Counts {
        basis: "Agreement means a key is written and read. Places that are not read are in extra.",
        sides: BTreeMap::from([
            ("writes", uses(Act::Write)),
            ("reads", uses(Act::Read)),
            ("removals", uses(Act::Remove)),
        ]),
        agree: found.both_ends,
        extra: BTreeMap::from([
            ("keys", found.keys),
            ("keys with one end", found.loose.len()),
            ("fields read", found.with_fields),
            ("fields not shown", found.fields_not_shown.len()),
            ("places not counted", found.not_counted.len()),
        ]),
        ..Counts::default()
    };
    counts.certain = found.differences.len();
    counts.held = found.held.len();
    for one in &found.not_compared {
        counts.open(&one.reason);
    }
    let rows = counts.certain + counts.held;
    let mut lines = found.lines();
    let first = if lines.is_empty() {
        None
    } else {
        Some(lines.remove(0))
    };
    counts.lines(lines.into_iter(), rows);
    counts.notes.extend(first);
    counts
}
