//! Compares the ignore attributes of a tree with its allowlist. Every problem is one refusal
//! sentence that names the test and its file (or the list line), and the check fails closed: a
//! file it cannot read, or a tree with no Rust file, is a refusal too.

use crate::list::{self, Allowlist, Reason, Row};
use crate::scan;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Embedded template trees: data that is generated into another project, not workspace code
/// (the root `Cargo.toml` excludes it from the workspace for the same reason).
const TEMPLATE_TREES: [&str; 1] = ["crates/scaffold/templates"];

pub struct Outcome {
    /// The `.rs` files read.
    pub files: usize,
    /// The ignored tests found (a test with two ignore attributes counts once).
    pub ignored: usize,
    /// The ignored tests that have a row.
    pub listed: usize,
    pub refusals: Vec<String>,
}

/// An ignored test: its file and name, with the line and reason of its first ignore attribute.
struct Found {
    line: usize,
    reason: String,
}

/// Checks every `.rs` file under `root` against the allowlist text. `label` names the list.
pub fn check_tree(root: &Path, list_text: &str, label: &str) -> Outcome {
    let mut refusals = Vec::new();
    let mut files = Vec::new();
    collect_rust_files(root, root, &mut files, &mut refusals);
    files.sort();
    if files.is_empty() && refusals.is_empty() {
        refusals.push(format!(
            "no .rs file was found under {}; the check would pass on nothing, so it refuses.",
            root.display()
        ));
    }

    // (file, test) -> the first ignore attribute on it.
    let mut found: BTreeMap<(String, String), Found> = BTreeMap::new();
    for path in &files {
        let rel = relative(root, path);
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) => {
                refusals.push(format!(
                    "{rel}: the file could not be read ({e}), so its ignored tests cannot be checked."
                ));
                continue;
            }
        };
        for ignore in scan::ignores_in(&text) {
            let Some(name) = ignore.name else {
                refusals.push(format!(
                    "{rel}: no fn follows the #[ignore] at line {}, so no test can be named; \
                     ignore only a test fn. Its ignore reason: {}",
                    ignore.line, ignore.reason
                ));
                continue;
            };
            found.entry((rel.clone(), name)).or_insert(Found {
                line: ignore.line,
                reason: ignore.reason,
            });
        }
    }

    let list = list::parse(list_text, label);
    refusals.extend(list.refusals.iter().cloned());
    let rows = index_rows(&list, label, &mut refusals);

    let mut listed = 0;
    for ((file, name), f) in &found {
        if rows.contains_key(&(file.clone(), name.clone())) {
            listed += 1;
            continue;
        }
        refusals.push(format!(
            "{file}: the test {name} (line {}) is #[ignore]d and has no row on {label}. A test \
             that exposes a bug is never ignored: remove the ignore and leave the test red until \
             the fix lands. Only a harness ignore gets a row. {} Its ignore reason: {}",
            f.line,
            list::PERMITTED_SENTENCE,
            f.reason
        ));
    }
    for ((file, name), row) in &rows {
        if !found.contains_key(&(file.clone(), name.clone())) {
            refusals.push(format!(
                "{label} line {}: the row for the test {name} in {file} matches no ignored test: \
                 the test no longer exists in {file} or is no longer #[ignore]d; remove the row.",
                row.line
            ));
        }
    }
    check_steps(root, &list, &rows, label, &mut refusals);

    Outcome {
        files: files.len(),
        ignored: found.len(),
        listed,
        refusals,
    }
}

/// The rows by (file, test). A second row for the same test is refused.
fn index_rows<'a>(
    list: &'a Allowlist,
    label: &str,
    refusals: &mut Vec<String>,
) -> BTreeMap<(String, String), &'a Row> {
    let mut rows: BTreeMap<(String, String), &Row> = BTreeMap::new();
    for row in &list.rows {
        let key = (row.file.clone(), row.name.clone());
        if let Some(first) = rows.get(&key) {
            refusals.push(format!(
                "{label} line {}: the test {} in {} has a row already at line {}; keep one.",
                row.line, row.name, row.file, first.line
            ));
            continue;
        }
        rows.insert(key, row);
    }
    rows
}

/// Every wall time row's step exists and has a command that runs the test with `--ignored`,
/// and every step runs at least one wall time row.
fn check_steps(
    root: &Path,
    list: &Allowlist,
    rows: &BTreeMap<(String, String), &Row>,
    label: &str,
    refusals: &mut Vec<String>,
) {
    let mut used = Vec::new();
    for row in rows.values() {
        let Reason::WallTime { step } = &row.reason else {
            continue;
        };
        used.push(step.as_str());
        let commands: Vec<&str> = list
            .steps
            .iter()
            .filter(|s| &s.name == step)
            .map(|s| s.command.as_str())
            .collect();
        let at = format!(
            "{label} line {}: the row for the test {} in {}",
            row.line, row.name, row.file
        );
        if commands.is_empty() {
            refusals.push(format!(
                "{at} names the gate step {step}, which is not defined: add a \
                 `gate step {step}: <command>` line that runs the test with --ignored."
            ));
            continue;
        }
        let needs = command_needs(root, &row.file, &row.name);
        if !commands.iter().any(|c| runs(c, &needs)) {
            refusals.push(format!(
                "{at} names the gate step {step}, but the step does not run it: one of its \
                 commands needs {}.",
                needs.join(", ")
            ));
        }
    }
    for step in &list.steps {
        if !used.contains(&step.name.as_str()) {
            refusals.push(format!(
                "{label} line {}: the gate step {} has no wall time row that names it; remove \
                 the step or give its test a row.",
                step.line, step.name
            ));
        }
    }
}

/// The words a command must hold to run `name` from `file`: `-p <package>`, the target
/// (`--test <stem>` for a file under `tests/`, `--lib` for one under `src/`), `--ignored`, and
/// the test name. A filter that matches nothing makes `cargo test` pass, so a step that names
/// the wrong package or target would pass without running the test.
fn command_needs(root: &Path, file: &str, name: &str) -> Vec<String> {
    let mut needs = Vec::new();
    if let Some((crate_dir, package)) = owning_package(root, file) {
        needs.push(format!("-p {package}"));
        let inner = file
            .strip_prefix(&crate_dir)
            .unwrap_or(file)
            .trim_start_matches('/');
        if let Some(rest) = inner.strip_prefix("tests/") {
            let stem = rest
                .split('/')
                .next()
                .unwrap_or(rest)
                .trim_end_matches(".rs");
            needs.push(format!("--test {stem}"));
        } else if inner.starts_with("src/")
            && !inner.starts_with("src/bin/")
            && inner != "src/main.rs"
        {
            needs.push("--lib".to_string());
        }
    } else {
        needs.push("-p <the package of the file, which has no Cargo.toml above it>".to_string());
    }
    needs.push("--ignored".to_string());
    needs.push(format!("the test name {name}"));
    needs
}

/// True when `command` holds every need, each as whole words.
fn runs(command: &str, needs: &[String]) -> bool {
    let words: Vec<&str> = command.split_whitespace().collect();
    needs.iter().all(|need| {
        if let Some(name) = need.strip_prefix("the test name ") {
            // The name as a whole path segment of a filter: `name` or `module::name`.
            return words
                .iter()
                .any(|w| *w == name || w.ends_with(&format!("::{name}")));
        }
        let parts: Vec<&str> = need.split_whitespace().collect();
        words.windows(parts.len()).any(|w| w == parts.as_slice())
    })
}

/// The crate folder (relative to `root`) and package name of the nearest `Cargo.toml` with a
/// `[package]` table above `file`.
fn owning_package(root: &Path, file: &str) -> Option<(String, String)> {
    let mut dir = Path::new(file).parent();
    while let Some(d) = dir {
        if let Ok(text) = fs::read_to_string(root.join(d).join("Cargo.toml")) {
            if let Some(package) = package_name(&text) {
                return Some((d.to_string_lossy().replace('\\', "/"), package));
            }
        }
        dir = d.parent();
    }
    None
}

/// The `name` of the `[package]` table.
fn package_name(cargo_toml: &str) -> Option<String> {
    let mut in_package = false;
    for line in cargo_toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some(value) = line.strip_prefix("name").map(str::trim_start) {
            if let Some(value) = value.strip_prefix('=') {
                return Some(value.trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

/// Every `.rs` file under `dir`, skipping build output (`target`), hidden folders (other
/// worktrees, editor state) and the embedded template trees.
fn collect_rust_files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>, refusals: &mut Vec<String>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            refusals.push(format!(
                "{}: the folder could not be read ({e}), so its tests cannot be checked.",
                dir.display()
            ));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                refusals.push(format!(
                    "{}: an entry of the folder could not be read ({e}), so its tests cannot \
                     be checked.",
                    dir.display()
                ));
                continue;
            }
        };
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // A symbolic link to a file is read through; a linked folder is not followed (a link
        // back up the tree would loop), and the workspace has none.
        let kind = match entry.file_type() {
            Ok(kind) if kind.is_symlink() => match fs::metadata(&path) {
                Ok(meta) if meta.is_file() => meta.file_type(),
                _ => continue,
            },
            Ok(kind) => kind,
            Err(e) => {
                refusals.push(format!(
                    "{}: its type could not be read ({e}), so it cannot be checked.",
                    path.display()
                ));
                continue;
            }
        };
        if kind.is_dir() {
            if name == "target"
                || name.starts_with('.')
                || TEMPLATE_TREES.contains(&relative(root, &path).as_str())
            {
                continue;
            }
            collect_rust_files(root, &path, out, refusals);
        } else if kind.is_file() && name.ends_with(".rs") {
            out.push(path);
        }
    }
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}
