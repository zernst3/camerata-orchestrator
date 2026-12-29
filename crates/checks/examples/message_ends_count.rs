//! Count what the comparison of messages reads in one or more folders (#1808, slice 5 of the
//! design in `docs/design/2026-12-23_compare-messages.md`):
//!
//! ```text
//! cargo run -p camerata-checks --example message_ends_count -- <folder> [<folder> ...]
//! ```
//!
//! Each folder is one repository of the same app. Prints counts only. With `--list` it prints
//! every end, every gap and every difference, for a check by hand on this machine. It reads files
//! and runs nothing. The differences are no findings.

use std::collections::BTreeMap;

use camerata_checks::message_ends::{compare, notes, read, End, Outcome, Reason, Side, Source};

pub mod shared;

use shared::{Folder, Selection};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let list = arguments.iter().any(|a| a == "--list");
    let folders: Vec<Folder> = arguments
        .iter()
        .filter(|a| !a.starts_with("--"))
        .filter_map(|name| shared::read(name, Selection::Messages).ok())
        .collect();
    if folders.is_empty() {
        eprintln!("usage: message_ends_count <folder> [<folder> ...] [--list]");
        return;
    }
    let sources: Vec<Source<'_>> = folders
        .iter()
        .map(|f| Source {
            spec: &f.name,
            files: &f.files,
            not_given: &f.not_given,
        })
        .collect();
    let lists = read(&sources);
    let found = compare(&lists);

    let shown = |end: &End| {
        format!(
            "{} {:?} {} on {} at {}:{} in {}",
            end.road.name,
            end.side,
            end.name,
            end.channel,
            end.place.file,
            end.place.line,
            end.repo
        )
    };
    if list {
        for (end, outcome) in lists.ends.iter().zip(&found.outcomes) {
            println!("{}: {}", shown(end), words(outcome));
            if arguments.iter().any(|a| a == "--parts") {
                println!("  proven {} {:?}", end.proven, end.body);
            }
        }
        for gap in &lists.gaps {
            println!(
                "not read: {}:{} in {}: {}, {}",
                gap.place.file,
                gap.place.line,
                gap.repo,
                gap.why,
                gap.road.unwrap_or("every library")
            );
        }
        for doubt in &found.doubts {
            println!(
                "doubt: {:?} {:?} read at {}:{} of {}",
                doubt.why,
                doubt.path,
                doubt.place.file,
                doubt.place.line,
                shown(&lists.ends[doubt.end])
            );
        }
        for (number, difference) in found.differences.iter().enumerate() {
            let held = if difference.is_held() {
                ", for a person to decide"
            } else {
                ""
            };
            println!("difference {number}: {:?}{held}", difference.kind);
            if let Some(part) = &difference.part {
                println!(
                    "  part {:?} {:?} read at {}:{}",
                    part.wrong, part.path, part.read.file, part.read.line
                );
            }
            for end in &difference.ends {
                println!("  {}", shown(&lists.ends[*end]));
            }
            if let Some((repo, place)) = &difference.told {
                println!("  told in {}:{} in {repo}", place.file, place.line);
            }
            for end in difference.alike.iter().flat_map(|a| &a.ends) {
                println!("  looks like {}", shown(&lists.ends[*end]));
            }
        }
    }

    let files: usize = folders.iter().map(|f| f.files.len()).sum();
    println!("files: {files}");
    let mut roads: BTreeMap<&str, (usize, usize, BTreeMap<String, usize>)> = BTreeMap::new();
    for (end, outcome) in lists.ends.iter().zip(&found.outcomes) {
        let (sent, received, outcomes) = roads.entry(end.road.name).or_default();
        match end.side {
            Side::Sends => *sent += 1,
            Side::Receives => *received += 1,
        }
        *outcomes.entry(kind(outcome)).or_default() += 1;
    }
    for (road, (sent, received, outcomes)) in &roads {
        println!("{road}: {sent} sent, {received} received");
        for (outcome, count) in outcomes {
            println!("  {outcome}: {count}");
        }
    }
    let held = found.differences.iter().filter(|d| d.is_held()).count();
    println!(
        "differences: {}, of these for a person to decide: {held}",
        found.differences.len()
    );
    println!("places not read: {}", lists.gaps.len());
    let open = found.outcomes.iter();
    let open = open
        .filter(|o| matches!(o, Outcome::NotCompared(_)))
        .count();
    println!("nobody can tell: {open} of {} ends", lists.ends.len());
    let notes = notes(&lists, &found);
    for note in notes.iter().filter(|_| list) {
        println!("note: {} messages, {}", note.messages, note.cause);
        for (repo, place) in &note.places {
            println!("  {}:{} in {repo}", place.file, place.line);
        }
    }
    let rows = found.rows();
    println!(
        "lines for a person: {}, rows {rows} and notes {}",
        rows + notes.len(),
        notes.len()
    );
}

fn words(outcome: &Outcome) -> String {
    match outcome {
        Outcome::NotCompared(reason) => format!("not compared: {reason}"),
        Outcome::Differs(number) => format!("difference {number}"),
        other => kind(other),
    }
}

/// The outcome without the places, to count by.
fn kind(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Met => "met".to_string(),
        Outcome::Silent(_) => "right by itself".to_string(),
        Outcome::Differs(_) => "difference".to_string(),
        Outcome::NotCompared(reason) => {
            let why = match reason {
                Reason::BuiltAtRunTime => "its name is put together at run time",
                Reason::NotShown(why) => why,
                Reason::MayBe { why: Some(why), .. } => why,
                Reason::MayBe { why: None, .. } => "a name put together at run time could fit",
                Reason::NotRead { .. } => "something that is not read may hold the other end",
                Reason::NoOtherSide => "no other side in the code",
                Reason::Outside(_) => "the other end is outside the code",
                Reason::NotProven => "it may belong to something else",
            };
            format!("not compared, {why}")
        }
    }
}
