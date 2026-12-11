//! The verdict on a set of source files: every production construction of a
//! `tokio::process::Command` is started through `camerata-process-tree` (#867), so stopping it
//! stops its whole process tree, or is on the reviewed list with evidence the guard can still
//! see.
//!
//! A construction passes on its own when the function that builds it starts commands only
//! through the tree (`spawn_tree`, `output_tree`, `status_tree`), at least as many times as it
//! constructs them, and never with a plain start (`.spawn()`, `.output()`, `.status()`), which
//! would kill only the direct child. Anything else needs a reviewed entry ([`crate::reviewed`]),
//! and each entry's evidence is re-checked on every run, so an entry goes stale (and fails) when
//! its helper or a caller of its builder stops starting through the tree, or its site goes
//! away.

use crate::lex::{is_ident_byte, mask};
use crate::regions::{regions, Regions};
use crate::reviewed::{Reviewed, Verdict};
use crate::sites::{bindings, constructions, Binding, Bindings};

/// One source file: its workspace-relative path (`/`-separated), its text and whether the
/// crate compiles it only for tests (a `tests/` target, or a module declared under
/// `#[cfg(test)]`).
pub struct Source<'a> {
    pub path: &'a str,
    pub text: &'a str,
    pub test_only: bool,
}

struct Scanned<'a> {
    path: &'a str,
    masked: String,
    regions: Regions,
}

/// The starts that put the child in a process group of its own and stop the whole group.
const TREE_STARTS: [&str; 3] = ["spawn_tree(", "output_tree(", "status_tree("];

/// tokio's own starts: the child joins the engine's process group and a stop kills it alone.
/// tokio's `spawn`, `output` and `status` take no argument, so other types' `spawn(task)` and the
/// like do not match.
const PLAIN_STARTS: [&str; 3] = [".spawn()", ".output()", ".status()"];

/// How many tree starts `body` makes.
fn tree_starts(body: &str) -> usize {
    TREE_STARTS.iter().map(|start| count(body, start)).sum()
}

/// The first plain start in `body`, if any.
fn plain_start(body: &str) -> Option<&'static str> {
    PLAIN_STARTS
        .iter()
        .copied()
        .find(|start| count(body, start) > 0)
}

/// Every problem in `files` against `reviewed`, as one readable line each. Empty means pass.
pub fn check(files: &[Source<'_>], reviewed: &[Reviewed]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut used = vec![false; reviewed.len()];
    let scanned: Vec<Scanned<'_>> = files
        .iter()
        .map(|f| {
            let masked = mask(f.text);
            let regions = regions(f.text, &masked);
            Scanned {
                path: f.path,
                masked,
                regions,
            }
        })
        .collect();

    for (file, scan) in files.iter().zip(&scanned) {
        if file.test_only {
            continue;
        }
        // Imports inside test items are scoped to them, so the names production code sees
        // are read with the test regions blanked out.
        let b = bindings(&without_test_regions(&scan.masked, &scan.regions));
        if let Some(line) = reexport_line(&scan.masked, &b) {
            problems.push(format!(
                "{}:{line}: re-exports tokio::process (a `pub use` or a public `type` alias, \
                 at any visibility); a renamed Command cannot be followed across files, so \
                 import tokio::process::Command where it is used",
                file.path
            ));
        }
        let sites: Vec<_> = constructions(&scan.masked, &b)
            .into_iter()
            .filter(|c| !scan.regions.is_test(c.at))
            .collect();
        // Constructions per enclosing function, in order of first appearance.
        let mut per_fn: Vec<(String, std::ops::Range<usize>, Vec<usize>)> = Vec::new();
        for site in &sites {
            let line = line_of(&scan.masked, site.at);
            if site.kind == Binding::Unknown {
                problems.push(format!(
                    "{}:{line}: `{}` may build a tokio::process::Command, but the guard cannot \
                     tell which Command this is; import it unambiguously \
                     (tokio::process::Command or std::process::Command)",
                    file.path, site.text
                ));
                continue;
            }
            let Some(func) = scan.regions.enclosing_fn(site.at) else {
                problems.push(format!(
                    "{}:{line}: `{}` outside any function; build commands in a function that \
                     sets kill_on_drop(true)",
                    file.path, site.text
                ));
                continue;
            };
            match per_fn
                .iter_mut()
                .find(|(n, r, _)| *n == func.name && *r == func.body)
            {
                Some((_, _, lines)) => lines.push(line),
                None => per_fn.push((func.name.clone(), func.body.clone(), vec![line])),
            }
        }
        for (func, body, lines) in per_fn {
            let body_text = &scan.masked[body];
            if let Some(start) = plain_start(body_text) {
                problems.push(format!(
                    "{}:{}: `{func}` builds a tokio::process::Command and calls `{start}`, which \
                     kills only the direct child when stopped: start it with spawn_tree, \
                     output_tree or status_tree (camerata-process-tree) so a stop reaches \
                     everything it started",
                    file.path, lines[0]
                ));
                continue;
            }
            if tree_starts(body_text) >= lines.len() {
                continue;
            }
            let entry = reviewed
                .iter()
                .position(|r| r.file == file.path && r.func == func);
            let Some(index) = entry else {
                problems.push(format!(
                    "{}:{}: `{func}` builds {} tokio::process::Command(s) but starts {} through \
                     the process tree: a stop would leave what the child started running. \
                     Start each with spawn_tree, output_tree or status_tree \
                     (camerata-process-tree), or add a reviewed entry (crates/test-env/tests/\
                     spawn_reap_guard/reviewed.rs) naming the helper or the callers that start it",
                    file.path,
                    lines[0],
                    lines.len(),
                    tree_starts(body_text)
                ));
                continue;
            };
            used[index] = true;
            if let Err(why) = evidence(&reviewed[index], &scan.masked, &scanned, files) {
                problems.push(format!(
                    "{}:{}: reviewed entry for `{func}` ({}) no longer holds: {why}",
                    file.path, lines[0], reviewed[index].why
                ));
            }
        }
    }

    for (entry, used) in reviewed.iter().zip(used) {
        if !used {
            problems.push(format!(
                "reviewed entry {}::{} is stale: that function no longer builds a tokio::process::\
                 Command it does not start through the process tree itself; remove the entry",
                entry.file, entry.func
            ));
        }
    }
    problems
}

/// Whether a reviewed entry's evidence is still in the code.
fn evidence(
    entry: &Reviewed,
    file_masked: &str,
    all: &[Scanned<'_>],
    files: &[Source<'_>],
) -> Result<(), String> {
    match entry.verdict {
        Verdict::Helper { file, func } => {
            if !mentions(file_masked, func) {
                return Err(format!("the file no longer calls `{func}`"));
            }
            let Some(scan) = all.iter().find(|s| s.path == file) else {
                return Err(format!("the helper's file {file} is gone"));
            };
            let Some(helper) = scan.regions.fns.iter().find(|f| f.name == func) else {
                return Err(format!("the helper `{func}` is gone from {file}"));
            };
            let helper_body = &scan.masked[helper.body.clone()];
            if let Some(start) = plain_start(helper_body) {
                return Err(format!(
                    "the helper `{func}` in {file} calls `{start}`, which kills only the direct \
                     child"
                ));
            }
            if tree_starts(helper_body) > 0 {
                return Ok(());
            }
            // One forwarding step: the helper hands the command to another function of its
            // own file that starts it through the tree (`stream_subprocess` ->
            // `stream_subprocess_with_stdin`).
            let forwards = scan.regions.fns.iter().any(|f| {
                let target = &scan.masked[f.body.clone()];
                f.name != func
                    && mentions(helper_body, &f.name)
                    && tree_starts(target) > 0
                    && plain_start(target).is_none()
            });
            forwards.then_some(()).ok_or_else(|| {
                format!("the helper `{func}` in {file} no longer starts through the process tree")
            })
        }
        Verdict::Builder => {
            // The production functions that start through the tree, by name: a caller may hand
            // the built command to one of them (`run_check(cargo_check_command(..))`).
            let starters: Vec<&str> = all
                .iter()
                .zip(files)
                .filter(|(_, source)| !source.test_only)
                .flat_map(|(scan, _)| {
                    scan.regions.fns.iter().filter_map(|f| {
                        let body = &scan.masked[f.body.clone()];
                        let starts = tree_starts(body) > 0 && plain_start(body).is_none();
                        (starts && !scan.regions.is_test(f.body.start)).then_some(f.name.as_str())
                    })
                })
                .collect();
            let mut callers = 0;
            for (scan, source) in all.iter().zip(files) {
                if source.test_only {
                    continue;
                }
                for f in &scan.regions.fns {
                    let caller = &scan.masked[f.body.clone()];
                    if f.name == entry.func || !mentions(caller, entry.func) {
                        continue;
                    }
                    if scan.regions.is_test(f.body.start) {
                        continue;
                    }
                    callers += 1;
                    if let Some(start) = plain_start(caller) {
                        return Err(format!(
                            "`{}` in {} calls `{start}`, which kills only the direct child",
                            f.name, scan.path
                        ));
                    }
                    let hands_on = starters
                        .iter()
                        .any(|s| *s != f.name && *s != entry.func && mentions(caller, s));
                    if tree_starts(caller) == 0 && !hands_on {
                        return Err(format!(
                            "`{}` in {} calls `{}` but starts nothing through the process tree",
                            f.name, scan.path, entry.func
                        ));
                    }
                }
            }
            (callers > 0).then_some(()).ok_or_else(|| {
                format!(
                    "no production function calls `{}` any more, so nothing shows how its \
                     command is started",
                    entry.func
                )
            })
        }
    }
}

/// Whether `masked` uses a function named `name`: a call (`name(`, `.name(`, `::name(`) or the
/// function passed as a value (`.and_then(name)`), never the tail or head of a longer name and
/// never its own `fn name` definition.
fn mentions(masked: &str, name: &str) -> bool {
    let bytes = masked.as_bytes();
    masked.match_indices(name).any(|(at, _)| {
        let end = at + name.len();
        let whole = (at == 0 || !is_ident_byte(bytes[at - 1]))
            && !bytes.get(end).is_some_and(|c| is_ident_byte(*c));
        let before = masked[..at].trim_end();
        let definition = before.ends_with("fn")
            && !before[..before.len() - 2]
                .bytes()
                .next_back()
                .is_some_and(is_ident_byte);
        whole && !definition
    })
}

/// `masked` with every test-only range blanked (newlines kept).
fn without_test_regions(masked: &str, regions: &Regions) -> String {
    if regions.whole_file_test {
        return String::new();
    }
    let mut bytes = masked.as_bytes().to_vec();
    for range in &regions.test_ranges {
        for byte in &mut bytes[range.clone()] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    }
    // Only whole lines of masked (ASCII-blanked or untouched) text change.
    String::from_utf8(bytes).unwrap_or_default()
}

/// The line of the first item that makes a tokio command reachable under another path from
/// outside this file: a `pub use` or a `pub type` alias, with any visibility scope
/// (`pub(crate)`, `pub(super)`, `pub(self)`, `pub(in path)`). It is one when it names
/// `tokio::..process` (a group such as `tokio::{process::Command}` too), or names a `Command` or
/// `process` module this file binds to tokio's or cannot place (`use tokio::process::Command;`
/// then `pub type Launch = Command;`). A private alias is followed inside its own file by
/// [`crate::sites`], so it is not one.
fn reexport_line(masked: &str, b: &Bindings) -> Option<usize> {
    let bytes = masked.as_bytes();
    let mut i = 0;
    while let Some(at) = masked[i..].find("pub").map(|p| p + i) {
        i = at + 3;
        let starts_word = at == 0 || !is_ident_byte(bytes[at - 1]);
        if !starts_word || bytes.get(at + 3).is_some_and(|c| is_ident_byte(*c)) {
            continue;
        }
        let mut k = skip_ws(bytes, at + 3);
        if bytes.get(k) == Some(&b'(') {
            // The scope never nests parentheses: `crate`, `super`, `self` or `in a::b`.
            let Some(close) = masked[k..].find(')') else {
                continue;
            };
            k = skip_ws(bytes, k + close + 1);
        }
        let keyword_end = (k..bytes.len())
            .find(|&e| !is_ident_byte(bytes[e]))
            .unwrap_or(bytes.len());
        if !matches!(&masked[k..keyword_end], "use" | "type") {
            continue;
        }
        let end = masked[keyword_end..]
            .find(';')
            .map_or(masked.len(), |p| p + keyword_end);
        let decl = &masked[keyword_end..end];
        let names_tokio = decl.contains("tokio") && decl.contains("process");
        let names_a_binding = decl
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .any(|word| b.may_be_tokio(word));
        if names_tokio || names_a_binding {
            return Some(line_of(masked, at));
        }
    }
    None
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn count(haystack: &str, needle: &str) -> usize {
    let squashed: String = haystack.chars().filter(|c| !c.is_whitespace()).collect();
    squashed.matches(needle).count()
}

fn line_of(text: &str, at: usize) -> usize {
    text[..at].matches('\n').count() + 1
}
