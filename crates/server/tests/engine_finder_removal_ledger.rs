//! The Engine finder removal ledger cannot go stale while #283 is open (#523).
//!
//! `docs/design/engine-finder-removal-ledger.md` gives every Rust file under
//! `crates/server/src/ai_audit/` (the Agent finder's own folder `agent_finder/` aside) a verdict:
//! keep, move or delete. The deletion branch is then a comparison against that list. A file added
//! to the folder after the ledger was written would have no verdict, and the comparison would
//! silently miss it. This test fails when that happens.
//!
//! What it checks, on the real tree:
//! * every `.rs` file under the folder, outside `agent_finder/`, has exactly one ledger row;
//! * every row's verdict is `keep`, `move` or `delete`;
//! * every row marked `keep` names a file that exists (a kept file must not disappear unseen).
//!
//! A row is a markdown table line whose first cell is the file's path in backticks, written from
//! the repository root, and whose fourth cell is the verdict:
//!
//! ```text
//! | `crates/server/src/ai_audit/audit_run.rs` | 980 | 0 | delete | ... | #526 |
//! ```
//!
//! Rows for files outside the folder (the callers) are allowed and are not checked here.
//!
//! This test and the ledger are deleted together when #283 closes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The ledger, from the repository root.
const LEDGER: &str = "docs/design/engine-finder-removal-ledger.md";

/// The folder the ledger covers, from the repository root.
const FOLDER: &str = "crates/server/src/ai_audit";

/// The Agent finder's own folder, inside [`FOLDER`]. It stays and is not in the ledger.
const AGENT_FINDER_DIR: &str = "agent_finder";

/// The verdicts a row may carry.
const VERDICTS: &[&str] = &["keep", "move", "delete"];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// One ledger row: the path in its first cell and the verdict in its fourth.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    path: String,
    verdict: String,
}

/// Every table row of `ledger` whose first cell is a backticked path under [`FOLDER`].
fn folder_rows(ledger: &str) -> Vec<Row> {
    let prefix = format!("{FOLDER}/");
    ledger
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if !line.starts_with('|') {
                return None;
            }
            let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
            let path = cells.first()?.strip_prefix('`')?.strip_suffix('`')?;
            if !path.starts_with(&prefix) {
                return None;
            }
            let verdict = cells.get(3).copied().unwrap_or("").to_string();
            Some(Row {
                path: path.to_string(),
                verdict,
            })
        })
        .collect()
}

/// Every `.rs` file under `folder` (written as `prefix/...`), outside `agent_finder/`, sorted.
fn folder_files(folder: &Path, prefix: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![(folder.to_path_buf(), prefix.to_string())];
    while let Some((dir, rel)) = stack.pop() {
        let entries = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()));
        for entry in entries {
            let entry = entry.expect("a directory entry");
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            let child = format!("{rel}/{name}");
            if path.is_dir() {
                if rel == prefix && name == AGENT_FINDER_DIR {
                    continue;
                }
                stack.push((path, child));
            } else if name.ends_with(".rs") {
                out.push(child);
            }
        }
    }
    out.sort();
    out
}

/// What is wrong with `ledger` for the files `files`, one sentence per problem; empty when the
/// ledger is current. `exists` says whether a path from the repository root is a file today.
fn problems(files: &[String], ledger: &str, exists: &dyn Fn(&str) -> bool) -> Vec<String> {
    let rows = folder_rows(ledger);
    let mut by_path: BTreeMap<&str, Vec<&Row>> = BTreeMap::new();
    for row in &rows {
        by_path.entry(row.path.as_str()).or_default().push(row);
    }
    let mut out = Vec::new();
    for file in files {
        match by_path.get(file.as_str()).map(Vec::len).unwrap_or(0) {
            0 => out.push(format!("{file} has no ledger row")),
            1 => {}
            n => out.push(format!("{file} has {n} ledger rows, not one")),
        }
    }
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
    }
    out
}

#[test]
fn every_engine_finder_file_has_exactly_one_ledger_row() {
    let root = repo_root();
    let ledger = std::fs::read_to_string(root.join(LEDGER))
        .unwrap_or_else(|e| panic!("cannot read {LEDGER}: {e}"));
    let files = folder_files(&root.join(FOLDER), FOLDER);
    assert!(
        files.len() > 10,
        "the walk found only {} files under {FOLDER}; it is not reading the folder",
        files.len()
    );
    let exists = |p: &str| root.join(p).is_file();
    let found = problems(&files, &ledger, &exists);
    assert!(
        found.is_empty(),
        "{LEDGER} is out of date with {FOLDER}:\n  {}\nGive each file a row with a verdict \
         (keep, move or delete) and a reason; see the ledger's header.",
        found.join("\n  ")
    );
}

/// The check itself: a file with no row is named, and so are a doubled row, an unknown verdict
/// and a kept file that is gone. Rows for other folders and the Agent finder are left alone.
#[test]
fn the_check_names_a_file_with_no_row_and_every_other_fault() {
    let files: Vec<String> = [
        "crates/server/src/ai_audit/a.rs",
        "crates/server/src/ai_audit/b.rs",
        "crates/server/src/ai_audit/c.rs",
        "crates/server/src/ai_audit/d.rs",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let ledger = "\
| Path | Lines | Tests | Verdict | Reason | Story |
|---|---|---|---|---|---|
| `crates/server/src/ai_audit/b.rs` | 1 | 0 | keep | used | |
| `crates/server/src/ai_audit/c.rs` | 1 | 0 | delete | engine | #526 |
| `crates/server/src/ai_audit/c.rs` | 1 | 0 | delete | twice | #526 |
| `crates/server/src/ai_audit/d.rs` | 1 | 0 | maybe | unsure | |
| `crates/server/src/ai_audit/gone.rs` | 1 | 0 | keep | was used | |
| `crates/server/src/ai_audit/gone_too.rs` | 1 | 0 | delete | engine | #526 |
| `crates/server/src/onboard.rs` | 1 | 0 | edit | a caller | #526 |
";
    let exists = |p: &str| files.iter().any(|f| f == p);
    let found = problems(&files, ledger, &exists);
    assert_eq!(
        found,
        vec![
            "crates/server/src/ai_audit/a.rs has no ledger row".to_string(),
            "crates/server/src/ai_audit/c.rs has 2 ledger rows, not one".to_string(),
            "crates/server/src/ai_audit/d.rs has the verdict `maybe`; a verdict is one of keep, \
             move, delete"
                .to_string(),
            "crates/server/src/ai_audit/gone.rs is marked keep but the file is gone; mark it move \
             or delete, or restore it"
                .to_string(),
        ]
    );
}

/// The walk skips the Agent finder's own folder and nothing else.
#[test]
fn the_walk_skips_only_the_agent_finder_folder() {
    let root = repo_root();
    let files = folder_files(&root.join(FOLDER), FOLDER);
    assert!(files.iter().all(|f| !f.contains("/agent_finder/")));
    assert!(files.contains(&format!("{FOLDER}/agent_finder.rs")));
    assert!(files.contains(&format!("{FOLDER}/usage_meter/checkpoint.rs")));
    assert!(files.contains(&format!("{FOLDER}/tests/audit_repo.rs")));
}
