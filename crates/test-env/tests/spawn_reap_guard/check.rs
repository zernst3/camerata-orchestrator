//! The verdict on a set of source files: every production construction of a
//! `tokio::process::Command` is reaped when its future is dropped, or is on the reviewed list
//! with evidence the guard can still see.
//!
//! A construction passes on its own when the function that builds it calls
//! `kill_on_drop(true)` at least as many times as it constructs commands. Anything else needs a
//! reviewed entry ([`crate::reviewed`]), and each entry's evidence is re-checked on every run,
//! so an entry goes stale (and fails) when its helper stops setting the flag or its site goes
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

const FLAG_ON: &str = "kill_on_drop(true)";
const FLAG_OFF: &str = "kill_on_drop(false)";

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
            if count(body_text, FLAG_ON) >= lines.len() {
                continue;
            }
            let entry = reviewed
                .iter()
                .position(|r| r.file == file.path && r.func == func);
            let Some(index) = entry else {
                problems.push(format!(
                    "{}:{}: `{func}` builds {} tokio::process::Command(s) but sets \
                     kill_on_drop(true) {} time(s): a dropped future would leave the child \
                     running. Set the flag, or add a reviewed entry (crates/test-env/tests/\
                     spawn_reap_guard/reviewed.rs) naming the helper or owner that reaps it",
                    file.path,
                    lines[0],
                    lines.len(),
                    count(body_text, FLAG_ON)
                ));
                continue;
            };
            used[index] = true;
            if let Err(why) = evidence(&reviewed[index], body_text, &scan.masked, &scanned) {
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
                "reviewed entry {}::{} is stale: that function no longer builds an unflagged \
                 tokio::process::Command; remove the entry",
                entry.file, entry.func
            ));
        }
    }
    problems
}

/// Whether a reviewed entry's evidence is still in the code.
fn evidence(
    entry: &Reviewed,
    body: &str,
    file_masked: &str,
    all: &[Scanned<'_>],
) -> Result<(), String> {
    match entry.verdict {
        Verdict::OneFlagForArms => (count(body, FLAG_ON) >= 1)
            .then_some(())
            .ok_or_else(|| "the function no longer sets kill_on_drop(true) at all".to_string()),
        Verdict::OwnerDrop { owner } => {
            if count(body, FLAG_OFF) == 0 {
                return Err("the function no longer states kill_on_drop(false)".into());
            }
            let needle = format!("impl Drop for {owner}");
            file_masked
                .contains(&needle)
                .then_some(())
                .ok_or_else(|| format!("the file no longer has `{needle}`"))
        }
        Verdict::Helper { file, func } => {
            if !file_masked.contains(&format!("{func}(")) {
                return Err(format!("the file no longer calls `{func}`"));
            }
            let Some(scan) = all.iter().find(|s| s.path == file) else {
                return Err(format!("the helper's file {file} is gone"));
            };
            let Some(helper) = scan.regions.fns.iter().find(|f| f.name == func) else {
                return Err(format!("the helper `{func}` is gone from {file}"));
            };
            let helper_body = &scan.masked[helper.body.clone()];
            if helper_body.contains(FLAG_ON) {
                return Ok(());
            }
            // One forwarding step: the helper hands the command to another function of its
            // own file that sets the flag (`stream_subprocess` -> `stream_subprocess_with_stdin`).
            let forwards = scan.regions.fns.iter().any(|f| {
                f.name != func
                    && helper_body.contains(&format!("{}(", f.name))
                    && scan.masked[f.body.clone()].contains(FLAG_ON)
            });
            forwards.then_some(()).ok_or_else(|| {
                format!("the helper `{func}` in {file} no longer sets kill_on_drop(true)")
            })
        }
    }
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
