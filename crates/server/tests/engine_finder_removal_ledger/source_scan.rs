//! Reading the source tree for the ledger check (#523): the walk of the caller sweep, the sweep
//! terms with how a term matches and the plain code (comments and literals blanked) that the
//! carry-over check reads item uses from.

use std::collections::HashSet;
use std::path::Path;

/// One search term of the caller sweep.
pub struct Term {
    /// The text searched for, case and all.
    pub text: &'static str,
    /// The term must not run on into a longer identifier: `audit_repo` must not find
    /// `audit_repos`. Off for a term whose longer forms are callers too
    /// (`rescan_alternatives_handler`).
    pub whole_word: bool,
}

const fn word(text: &'static str) -> Term {
    Term {
        text,
        whole_word: true,
    }
}

const fn part(text: &'static str) -> Term {
    Term {
        text,
        whole_word: false,
    }
}

/// The caller sweep: a file outside the ledger's folder that holds any of these is a caller of
/// the Engine finder (or of a route, setting or stage it takes with it) and needs a caller row.
/// The ledger's "How it was measured" lists the same terms; keep the two in step.
pub const SWEEP_TERMS: &[Term] = &[
    // The Engine entry and the consensus that repeats it.
    word("audit_repo"),
    word("run_audit_passes"),
    part("consensus::"),
    word("--consensus"),
    // The alternatives rescan route, its handler, its request types and its UI client.
    part("rescan_alternatives"),
    part("RescanAlternatives"),
    part("rescan-alternatives"),
    // The Engine's scan, calibration and alternatives prompts as the run store reads them.
    word("audit_system_prompt_with"),
    word("verify_system_prompt"),
    word("alternatives_system_prompt"),
    word("is_scan_reply"),
    word("is_recommendations_reply"),
    // The finder choice in code, on the wire, on the command line and in prose.
    word("ProjectFinder::Engine"),
    word("FinderChoice::Engine"),
    part("\"engine\""),
    part("--finder engine"),
    part("Engine finder"),
    part("engine finder"),
    // Engine-only settings, estimates and the carry-forward.
    word("resolve_calibration_model"),
    word("representative_scan_sample"),
    word("uses_prior_manifest"),
    word("RULE_BATCH_SIZE"),
];

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `text` holds `term`. A whole-word term must not touch an identifier character on a
/// side where the term itself starts or ends with one.
pub fn holds(text: &str, term: &Term) -> bool {
    let t = term.text;
    let starts_ident = t.chars().next().is_some_and(is_ident);
    let ends_ident = t.chars().last().is_some_and(is_ident);
    text.match_indices(t).any(|(at, _)| {
        if !term.whole_word {
            return true;
        }
        let before = text[..at].chars().next_back();
        let after = text[at + t.len()..].chars().next();
        let runs_on_before = starts_ident && before.is_some_and(is_ident);
        let runs_on_after = ends_ident && after.is_some_and(is_ident);
        !(runs_on_before || runs_on_after)
    })
}

/// The sweep terms `text` holds, in [`SWEEP_TERMS`] order.
pub fn terms_in(text: &str) -> Vec<&'static str> {
    SWEEP_TERMS
        .iter()
        .filter(|t| holds(text, t))
        .map(|t| t.text)
        .collect()
}

/// Every file under `dir` (written as `rel/...`) whose name passes `keep`, skipping `target`
/// and hidden folders. Sorted.
pub fn walk(dir: &Path, rel: &str, keep: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), rel.to_string())];
    while let Some((dir, rel)) = stack.pop() {
        let entries = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()));
        for entry in entries {
            let entry = entry.expect("a directory entry");
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            let child = format!("{rel}/{name}");
            if path.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    stack.push((path, child));
                }
            } else if keep(&name) {
                out.push(child);
            }
        }
    }
    out.sort();
    out
}

/// The markdown files directly in `dir` (written as `rel/...`, or bare when `rel` is empty).
/// Dated records in subfolders (`docs/decisions/`, `docs/design/`) are history and are not read.
pub fn markdown_in(dir: &Path, rel: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|e| e.expect("a directory entry"))
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".md"))
        .map(|n| {
            if rel.is_empty() {
                n
            } else {
                format!("{rel}/{n}")
            }
        })
        .collect();
    out.sort();
    out
}

/// The names of the top-level `pub` items (any visibility) of a Rust source: functions,
/// constants, statics, structs, enums, type aliases and traits. Items inside an `impl` or a
/// `mod` are indented and are not top level.
pub fn public_items(source: &str) -> Vec<String> {
    const KINDS: &[&str] = &["fn", "const", "static", "struct", "enum", "type", "trait"];
    let mut out = Vec::new();
    for line in source.lines() {
        let Some(rest) = line.strip_prefix("pub") else {
            continue;
        };
        let rest = match rest.strip_prefix('(') {
            Some(inner) => match inner.split_once(')') {
                Some((_, after)) => after,
                None => continue,
            },
            None => rest,
        };
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let words: Vec<&str> = rest.split_whitespace().collect();
        let mut at = 0;
        while let Some(&w) = words.get(at) {
            let const_fn = w == "const" && words.get(at + 1) == Some(&"fn");
            if w == "async" || w == "unsafe" || const_fn {
                at += 1;
            } else {
                break;
            }
        }
        let (Some(&kind), Some(&name)) = (words.get(at), words.get(at + 1)) else {
            continue;
        };
        if !KINDS.contains(&kind) {
            continue;
        }
        let name: String = name.chars().take_while(|c| is_ident(*c)).collect();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// `source` with every comment and the inside of every string and character literal blanked,
/// so a name that only a comment or a message mentions is not read as a use.
pub fn code_only(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            out.push(' ');
        } else if c == 'r'
            && matches!(next, Some('"') | Some('#'))
            && !i.checked_sub(1).is_some_and(|p| is_ident(chars[p]))
        {
            // A raw string: r"..." or r#"..."#, closed by a quote and as many hashes.
            let mut j = i + 1;
            let mut hashes = 0;
            while chars.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if chars.get(j) != Some(&'"') {
                out.push(c);
                i += 1;
                continue;
            }
            j += 1;
            while j < chars.len() {
                if chars[j] == '"' && (1..=hashes).all(|k| chars.get(j + k) == Some(&'#')) {
                    j += 1 + hashes;
                    break;
                }
                j += 1;
            }
            out.push_str("\"\"");
            i = j;
        } else if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            out.push_str("\"\"");
        } else if c == '\'' && next == Some('\\') {
            // An escaped character: the quote, the backslash, the escaped character, then up to
            // the closing quote (`'\u{2014}'`).
            i += 3;
            while i < chars.len() && chars[i] != '\'' {
                i += 1;
            }
            i += 1;
            out.push_str("' '");
        } else if c == '\'' && chars.get(i + 2) == Some(&'\'') {
            i += 3;
            out.push_str("' '");
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// The identifiers of `code` (which [`code_only`] has cleaned), `a::b` read as `a` and `b`.
pub fn identifiers(code: &str) -> HashSet<String> {
    code.split(|c: char| !is_ident(c))
        .filter(|w| {
            w.chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c == '_')
        })
        .map(str::to_string)
        .collect()
}
