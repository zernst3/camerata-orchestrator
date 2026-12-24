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
use std::path::Path;

use camerata_checks::message_ends::{compare, notes, read, End, Outcome, Reason, Side, Source};

/// Files past this size are data or built code, as in the inspection.
const MAX_BYTES: u64 = 1_000_000;

struct Folder {
    name: String,
    files: Vec<(String, String)>,
    not_given: Vec<(String, String)>,
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let list = arguments.iter().any(|a| a == "--list");
    let folders: Vec<Folder> = arguments
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(|name| {
            let mut folder = Folder {
                name: name.clone(),
                files: Vec::new(),
                not_given: Vec::new(),
            };
            read_folder(Path::new(name), "", &mut folder);
            folder.files.sort();
            folder.not_given.sort();
            folder
        })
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
        for (number, difference) in found.differences.iter().enumerate() {
            let held = if difference.is_held() {
                ", for a person to decide"
            } else {
                ""
            };
            println!("difference {number}: {:?}{held}", difference.kind);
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

fn read_folder(folder: &Path, prefix: &str, into: &mut Folder) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // A link may lead out of the folder: `file_type` does not follow it.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = format!("{prefix}{name}");
        if kind.is_dir() {
            if !matches!(name.as_str(), ".git" | "node_modules") {
                read_folder(&entry.path(), &format!("{path}/"), into);
            }
        } else if kind.is_file() {
            let is_code = [
                ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".vue", ".svelte",
            ]
            .iter()
            .any(|end| name.ends_with(end));
            if entry.metadata().is_ok_and(|m| m.len() > MAX_BYTES) {
                if is_code {
                    into.not_given.push((path, "the file is too large".into()));
                }
            } else if let Ok(text) = std::fs::read_to_string(entry.path()) {
                into.files.push((path, text));
            } else if is_code {
                into.not_given.push((path, "the file can't be read".into()));
            }
        }
    }
}
