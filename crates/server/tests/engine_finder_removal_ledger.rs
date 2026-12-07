//! The Engine finder removal ledger cannot go stale while #283 is open (#523).
//!
//! `docs/design/engine-finder-removal-ledger.md` gives every Rust file under
//! `crates/server/src/ai_audit/` (the Agent finder's own folder `agent_finder/` aside) a verdict:
//! keep, move or delete. Every caller of the Engine finder outside that folder gets a change:
//! edit, delete or none. The deletion branch is then a comparison against that list. A file
//! added after the ledger was written would have no verdict, and the comparison would silently
//! miss it. These tests fail when that happens.
//!
//! What they check, on the real tree:
//! * every `.rs` file under the folder, outside `agent_finder/`, has exactly one ledger row;
//! * every row's verdict is `keep`, `move` or `delete`;
//! * every row gives a reason;
//! * every row marked `keep` names a file that exists (a kept file must not disappear unseen);
//! * every file the caller sweep finds (any of [`source_scan::SWEEP_TERMS`] in a `.rs` file
//!   under `crates/`, a file under `.config/` or a markdown file at the root or in `docs/`) has
//!   exactly one caller row, with a change of `edit`, `delete` or `none` and a reason;
//! * every top-level `pub` item of a file marked `move` or `delete` that code elsewhere uses is
//!   named in that file's row, so the carry-over list cannot leave one out.
//!
//! A row is a markdown table line, outside a fenced code block, whose first cell is a path in
//! backticks written from the repository root. Its fourth cell is the verdict (or the change)
//! and its second-to-last cell is the reason:
//!
//! ```text
//! | `crates/server/src/ai_audit/audit_run.rs` | 980 | 0 | delete | ... | <reason> | #526 |
//! ```
//!
//! This test and the ledger are deleted together when #283 closes.

#[path = "engine_finder_removal_ledger/source_scan.rs"]
mod source_scan;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// The ledger, from the repository root.
const LEDGER: &str = "docs/design/engine-finder-removal-ledger.md";

/// The folder the ledger covers, from the repository root.
const FOLDER: &str = "crates/server/src/ai_audit";

/// The Agent finder's own folder, inside [`FOLDER`]. It stays and has no file rows; its files
/// are swept for callers like any other.
const AGENT_FINDER_DIR: &str = "agent_finder";

/// This check's own files: they hold every sweep term as data, so the sweep skips them.
const SELF_PREFIX: &str = "crates/server/tests/engine_finder_removal_ledger";

/// The verdicts a file row may carry.
const VERDICTS: &[&str] = &["keep", "move", "delete"];

/// The changes a caller row may carry.
const CHANGES: &[&str] = &["edit", "delete", "none"];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// One ledger row: the path in its first cell, the verdict or change in its fourth, the reason
/// in its second-to-last and the whole line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    path: String,
    verdict: String,
    reason: String,
    text: String,
}

/// Every table row of `ledger` whose first cell is a backticked path, outside fenced code.
fn table_rows(ledger: &str) -> Vec<Row> {
    let mut fenced = false;
    let mut out = Vec::new();
    for line in ledger.lines() {
        let line = line.trim();
        if line.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced || !line.starts_with('|') {
            continue;
        }
        // An escaped bar (`\|`, inside code in a cell) is text, not a cell boundary.
        let bars_as_text = line.replace("\\|", "\u{1}");
        let cells: Vec<String> = bars_as_text
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().replace('\u{1}', "|"))
            .collect();
        let Some(path) = cells
            .first()
            .and_then(|c| c.strip_prefix('`'))
            .and_then(|c| c.strip_suffix('`'))
        else {
            continue;
        };
        let reason = match cells.len() {
            n if n >= 2 => cells[n - 2].as_str(),
            _ => "",
        };
        out.push(Row {
            path: path.to_string(),
            verdict: cells.get(3).map(String::as_str).unwrap_or("").to_string(),
            reason: reason.to_string(),
            text: line.to_string(),
        });
    }
    out
}

/// Whether `path` is one of the folder's own files (outside `agent_finder/`), which get file
/// rows; every other row is a caller row.
fn in_folder(path: &str) -> bool {
    path.strip_prefix(FOLDER)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(|rest| !rest.starts_with(&format!("{AGENT_FINDER_DIR}/")))
}

/// Problems with how many rows each of `wanted` has: none or more than one.
fn row_counts(
    wanted: &[String],
    rows: &[&Row],
    kind: &str,
    why: &dyn Fn(&str) -> String,
) -> Vec<String> {
    let mut by_path: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows {
        *by_path.entry(row.path.as_str()).or_default() += 1;
    }
    let mut out = Vec::new();
    for file in wanted {
        match by_path.get(file.as_str()).copied().unwrap_or(0) {
            0 => out.push(format!("{file}{} has no {kind} row", why(file))),
            1 => {}
            n => out.push(format!("{file} has {n} {kind} rows, not one")),
        }
    }
    out
}

/// What is wrong with `ledger` for the folder's files `files`, one sentence per problem; empty
/// when the ledger is current. `exists` says whether a path from the repository root is a file.
fn problems(files: &[String], ledger: &str, exists: &dyn Fn(&str) -> bool) -> Vec<String> {
    let rows = table_rows(ledger);
    let rows: Vec<&Row> = rows.iter().filter(|r| in_folder(&r.path)).collect();
    let mut out = row_counts(files, &rows, "ledger", &|_| String::new());
    for row in &rows {
        if !VERDICTS.contains(&row.verdict.as_str()) {
            out.push(format!(
                "{} has the verdict `{}`; a verdict is one of {}",
                row.path,
                row.verdict,
                VERDICTS.join(", ")
            ));
        }
        if row.verdict == "keep" && !exists(&row.path) {
            out.push(format!(
                "{} is marked keep but the file is gone; mark it move or delete, or restore it",
                row.path
            ));
        }
        out.extend(no_reason(row));
    }
    out
}

/// The problem with a row whose reason cell is empty: a verdict nobody can check.
fn no_reason(row: &Row) -> Option<String> {
    row.reason
        .is_empty()
        .then(|| format!("{} gives no reason; a row says why", row.path))
}

/// What is wrong with the caller rows of `ledger` for the files the sweep found (`hits`: each
/// file with the terms it holds); empty when every hit has one row and every row is sound.
fn caller_problems(
    hits: &[(String, Vec<&str>)],
    ledger: &str,
    exists: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let rows = table_rows(ledger);
    let rows: Vec<&Row> = rows.iter().filter(|r| !in_folder(&r.path)).collect();
    let files: Vec<String> = hits.iter().map(|(f, _)| f.clone()).collect();
    let terms: BTreeMap<&str, &Vec<&str>> = hits.iter().map(|(f, t)| (f.as_str(), t)).collect();
    let why = |file: &str| {
        let t = terms.get(file).map(|t| t.join("`, `")).unwrap_or_default();
        format!(" holds `{t}` but")
    };
    let mut out = row_counts(&files, &rows, "caller", &why);
    for row in &rows {
        if !CHANGES.contains(&row.verdict.as_str()) {
            out.push(format!(
                "{} has the change `{}`; a change is one of {}",
                row.path,
                row.verdict,
                CHANGES.join(", ")
            ));
        }
        if row.verdict != "delete" && !exists(&row.path) {
            out.push(format!(
                "{} is marked {} but the file is gone; mark it delete or drop the row",
                row.path, row.verdict
            ));
        }
        out.extend(no_reason(row));
    }
    out
}

/// The items a leaving file shares, each with the files that use it.
type Shared = Vec<(String, Vec<String>)>;

/// What is wrong with the rows of files marked move or delete: every top-level `pub` item such
/// a file defines that code elsewhere uses must be named in its row (where it is carried over,
/// or that it goes with the file). `shared` gives, for a file, each such item and the files using it.
fn carry_over_problems(ledger: &str, shared: &dyn Fn(&str) -> Shared) -> Vec<String> {
    let mut out = Vec::new();
    for row in table_rows(ledger).iter().filter(|r| in_folder(&r.path)) {
        if row.verdict != "move" && row.verdict != "delete" {
            continue;
        }
        for (name, users) in shared(&row.path) {
            if row.text.contains(&format!("`{name}`")) {
                continue;
            }
            let more = match users.len() {
                0 | 1 => String::new(),
                n => format!(" and {} more", n - 1),
            };
            out.push(format!(
                "{} is marked {} but its row does not name `{name}`, which {}{more} uses; say \
                 where it is carried over or that it goes with the file",
                row.path,
                row.verdict,
                users.first().map(String::as_str).unwrap_or("another file"),
            ));
        }
    }
    out
}

/// Every `.rs` file under `folder` (written as `prefix/...`), outside `agent_finder/`, sorted.
fn folder_files(folder: &Path, prefix: &str) -> Vec<String> {
    source_scan::walk(folder, prefix, &|n| n.ends_with(".rs"))
        .into_iter()
        .filter(|f| in_folder(f))
        .collect()
}

/// The files the caller sweep reads: `.rs` files under `crates/` outside the folder's own
/// files, everything under `.config/` and the markdown at the root and directly in `docs/`.
fn sweep_scope(root: &Path) -> Vec<String> {
    let mut files: Vec<String> =
        source_scan::walk(&root.join("crates"), "crates", &|n| n.ends_with(".rs"))
            .into_iter()
            .filter(|f| !in_folder(f) && !f.starts_with(SELF_PREFIX))
            .collect();
    files.extend(source_scan::walk(&root.join(".config"), ".config", &|_| {
        true
    }));
    files.extend(source_scan::markdown_in(root, ""));
    files.extend(source_scan::markdown_in(&root.join("docs"), "docs"));
    files
}

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("cannot read {rel}: {e}"))
}

fn report(found: &[String], what: &str) {
    assert!(
        found.is_empty(),
        "{LEDGER} is out of date with {what}:\n  {}\nSee the ledger's header for what a row \
         holds.",
        found.join("\n  ")
    );
}

#[test]
fn every_engine_finder_file_has_exactly_one_ledger_row() {
    let root = repo_root();
    let ledger = read(&root, LEDGER);
    let files = folder_files(&root.join(FOLDER), FOLDER);
    assert!(
        files.len() > 10,
        "the walk found only {} files under {FOLDER}; it is not reading the folder",
        files.len()
    );
    let exists = |p: &str| root.join(p).is_file();
    report(&problems(&files, &ledger, &exists), FOLDER);
}

#[test]
fn every_caller_the_sweep_finds_has_exactly_one_ledger_row() {
    let root = repo_root();
    let ledger = read(&root, LEDGER);
    let scope = sweep_scope(&root);
    assert!(
        scope.len() > 500,
        "the sweep reads only {} files; it is not reading the tree",
        scope.len()
    );
    let hits: Vec<(String, Vec<&str>)> = scope
        .into_iter()
        .filter_map(|f| {
            let text = std::fs::read(root.join(&f)).ok()?;
            let terms = source_scan::terms_in(&String::from_utf8_lossy(&text));
            (!terms.is_empty()).then_some((f, terms))
        })
        .collect();
    assert!(
        hits.iter()
            .any(|(f, _)| f == "crates/server/src/onboard.rs"),
        "the sweep did not find the Engine branch of onboard.rs; its terms are not matching"
    );
    let exists = |p: &str| root.join(p).is_file();
    report(
        &caller_problems(&hits, &ledger, &exists),
        "the caller sweep",
    );
}

#[test]
fn every_item_a_leaving_file_shares_is_named_in_its_row() {
    let root = repo_root();
    let ledger = read(&root, LEDGER);
    let leaving: Vec<String> = table_rows(&ledger)
        .into_iter()
        .filter(|r| in_folder(&r.path) && (r.verdict == "move" || r.verdict == "delete"))
        .map(|r| r.path)
        .filter(|p| root.join(p).is_file())
        .collect();
    let items: BTreeMap<String, Vec<String>> = leaving
        .iter()
        .map(|p| (p.clone(), source_scan::public_items(&read(&root, p))))
        .collect();
    let names: HashSet<&str> = items.values().flatten().map(String::as_str).collect();
    let rust = source_scan::walk(&root.join("crates"), "crates", &|n| n.ends_with(".rs"));
    let mut users: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for file in &rust {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else {
            continue;
        };
        let used = source_scan::identifiers(&source_scan::code_only(&text));
        for name in names.iter().filter(|n| used.contains(**n)) {
            users.entry(name).or_default().push(file.clone());
        }
    }
    let shared = |path: &str| -> Shared {
        items[path]
            .iter()
            .filter_map(|name| {
                let others: Vec<String> = users
                    .get(name.as_str())
                    .into_iter()
                    .flatten()
                    .filter(|u| u.as_str() != path)
                    .cloned()
                    .collect();
                (!others.is_empty()).then(|| (name.clone(), others))
            })
            .collect()
    };
    report(
        &carry_over_problems(&ledger, &shared),
        "what the leaving files share",
    );
}

#[path = "engine_finder_removal_ledger/unit.rs"]
mod unit;
