//! Compares the ignore attributes of a tree with its allowlist. Every problem is one refusal
//! sentence that names the test and its file (or the list line), and the check fails closed: a
//! file it cannot read, or a tree with no Rust file, is a refusal too.

use crate::list::{self, Allowlist, Reason, Row};
use crate::paths::{self, ModuleIndex};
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

/// An ignored test: its file and name, with its full path inside its test target and the line
/// and reason of its first ignore attribute.
struct Found {
    full_path: String,
    line: usize,
    reason: String,
    /// The first of its ignore attributes whose own reason admits a known failure: (line,
    /// the failure word as written, the reason).
    failure: Option<(usize, String, String)>,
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

    // Every file is scanned first: a `#[path]` declaration in one file sets the module path
    // of another.
    let mut scans = Vec::new();
    for path in &files {
        let rel = relative(root, path);
        match fs::read_to_string(path) {
            Ok(text) => scans.push((rel, scan::scan(&text))),
            Err(e) => refusals.push(format!(
                "{rel}: the file could not be read ({e}), so its ignored tests cannot be checked."
            )),
        }
    }
    let mut declarations = Vec::new();
    let mut ignores = Vec::new();
    for (rel, scanned) in scans {
        ignores.push((rel.clone(), scanned.ignores));
        declarations.push((rel, scanned.path_mods, scanned.child_mods));
    }
    let modules = ModuleIndex::new(root, &declarations);

    // (file, test) -> the first ignore attribute on it.
    let mut found: BTreeMap<(String, String), Found> = BTreeMap::new();
    for (rel, file_ignores) in ignores {
        for ignore in file_ignores {
            let Some(name) = ignore.name else {
                refusals.push(format!(
                    "{rel}: the ignore at line {} cannot be tied to a named test fn (no fn follows \
                     it directly, or a macro makes the fn), so no row can cover it; ignore only a \
                     plain test fn. Its ignore reason: {}",
                    ignore.line, ignore.reason
                ));
                continue;
            };
            let mut full = modules.module_of(root, &rel);
            full.extend(ignore.inline_mods);
            full.push(name.clone());
            let full_path = full.join("::");
            let failure = list::known_failure(&ignore.reason)
                .map(|word| (ignore.line, word, ignore.reason.clone()));
            match found.get_mut(&(rel.clone(), name.clone())) {
                Some(first) if first.full_path != full_path => refusals.push(format!(
                    "{rel}: two ignored tests are named {name} ({} at line {} and {full_path} at \
                     line {}), and a row names a test by file and name; rename one.",
                    first.full_path, first.line, ignore.line
                )),
                // A second ignore attribute on the same test: its reason is read too.
                Some(first) => {
                    if first.failure.is_none() {
                        first.failure = failure;
                    }
                }
                None => {
                    found.insert(
                        (rel.clone(), name),
                        Found {
                            full_path,
                            line: ignore.line,
                            reason: ignore.reason,
                            failure,
                        },
                    );
                }
            }
        }
    }

    let list = list::parse(list_text, label);
    refusals.extend(list.refusals.iter().cloned());
    let rows = index_rows(&list, label, &mut refusals);

    let mut listed = 0;
    for ((file, name), f) in &found {
        let has_row = rows.contains_key(&(file.clone(), name.clone()));
        if has_row {
            listed += 1;
        }
        // The attribute's own reason is where an author admits the real cause, and no row
        // can bless that: a row would not help, so this is the one refusal for the test.
        if let Some((line, word, reason)) = &f.failure {
            refusals.push(format!(
                "{file}: the test {name} (line {line}) is #[ignore]d with a reason that reads as \
                 a known failure (\"{word}\"), whatever its row says. A test that exposes a bug \
                 is never ignored: remove the ignore, leave the test red until the fix lands and \
                 file an issue for the bug. Its ignore reason: {reason}"
            ));
            continue;
        }
        if has_row {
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
    check_steps(root, &list, &rows, &found, label, &mut refusals);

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

/// Every row that names a gate step has a step that exists and a command that runs the test
/// with `--ignored`, and every step is named by at least one row.
fn check_steps(
    root: &Path,
    list: &Allowlist,
    rows: &BTreeMap<(String, String), &Row>,
    found: &BTreeMap<(String, String), Found>,
    label: &str,
    refusals: &mut Vec<String>,
) {
    let mut used = Vec::new();
    for row in rows.values() {
        let step = match &row.reason {
            Reason::WallTime { step } => step,
            Reason::Plain { step: Some(step) } => step,
            Reason::Plain { step: None } => continue,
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
        // A row with no ignored test is refused above; its step cannot be judged.
        let Some(test) = found.get(&(row.file.clone(), row.name.clone())) else {
            continue;
        };
        let needs = command_needs(root, &row.file, &test.full_path);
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
                "{label} line {}: the gate step {} has no row that names it; remove the step or \
                 give its test a row.",
                step.line, step.name
            ));
        }
    }
}

/// The words a command must hold to run the test at `full_path` from `file`: `-p <package>`,
/// the target (`--test <stem>` for a file under `tests/`, `--lib` for one under `src/`),
/// `--ignored` and `--exact` with the full test path. A filter that matches nothing makes
/// `cargo test` pass with no test run, so a step that names the wrong package, target or path
/// would pass without running the test.
fn command_needs(root: &Path, file: &str, full_path: &str) -> Vec<String> {
    let mut needs = Vec::new();
    match paths::target_of(root, file) {
        Some(target) => {
            needs.push(format!("-p {}", target.package));
            needs.extend(target.selector);
        }
        None => {
            needs.push("-p <the package of the file, which has no Cargo.toml above it>".to_string())
        }
    }
    needs.push("--ignored".to_string());
    needs.push(format!("--exact {full_path}"));
    needs
}

/// True when `command` holds every need: `--exact <path>` as the two words anywhere, the
/// others as adjacent whole words.
fn runs(command: &str, needs: &[String]) -> bool {
    let words: Vec<&str> = command.split_whitespace().collect();
    needs.iter().all(|need| {
        if let Some(path) = need.strip_prefix("--exact ") {
            return words.contains(&"--exact") && words.contains(&path);
        }
        let parts: Vec<&str> = need.split_whitespace().collect();
        words.windows(parts.len()).any(|w| w == parts.as_slice())
    })
}

/// Every `.rs` file under `dir`, tracked or not, skipping build output ([`is_build_output`]),
/// `node_modules`, hidden folders (other worktrees, editor state) and the embedded template
/// trees. An untracked scratch file with an ignore fails the check locally; CI reads a clean
/// checkout.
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
        // A symbolic link to a file is read through. A linked folder is not followed (a link
        // back up the tree would loop), so it is refused rather than left unchecked.
        let kind = match entry.file_type() {
            Ok(kind) if kind.is_symlink() => match fs::metadata(&path) {
                Ok(meta) if meta.is_file() => meta.file_type(),
                Ok(meta) if meta.is_dir() => {
                    refusals.push(format!(
                        "{}: a linked folder. The check does not follow links, so the tests \
                         under it would go unchecked; replace the link with the folder.",
                        relative(root, &path)
                    ));
                    continue;
                }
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
            if is_build_output(root, &path, &name)
                || name == "node_modules"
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

/// Cargo's build output: the `target` folder at the root, or any folder named `target` that
/// holds the `CACHEDIR.TAG` cargo writes into every build folder. A source module folder named
/// `target` (`src/target/mod.rs`) has no tag, so it is read.
fn is_build_output(root: &Path, path: &Path, name: &str) -> bool {
    name == "target" && (path.parent() == Some(root) || path.join("CACHEDIR.TAG").is_file())
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}
