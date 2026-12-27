//! #614, one word per concept: the rows of one rule that share one cause are a "Rule group"
//! wherever a person reads about them. The code may still call them a sub-group (`Subgroup`,
//! `subgroup_label`, the `subgroups` field of the group reviewer's reply), but no text a person
//! reads may: this guard reads every string literal of the app, the engine and the command line
//! (`crates/ui-core/src`, `crates/ui/src`, `crates/server/src` and `crates/cli/src`; test files
//! and inline test modules left out) and fails on "sub-group", "subgroup" or "sub group" in any of
//! them. Two kinds of literal are not text a person reads and are skipped: a machine identifier
//! (lower case, no spaces, such as `subgroups[].label`), and the items named one by one in
//! [`NOT_FOR_A_PERSON`]: the prompts written for the group reviewer and the few tables that name
//! code words on purpose.

use std::ops::Range;
use std::path::{Path, PathBuf};

/// The retired spellings, matched in lower case.
const RETIRED: [&str; 3] = ["sub-group", "subgroup", "sub group"];

/// The source folders read, under `crates/`.
const ROOTS: [&str; 4] = ["ui-core/src", "ui/src", "server/src", "cli/src"];

/// Text no person reads as words: a file under `crates/` and the function or constant whose
/// literals may say sub-group, each with why. The group reviewer's reply schema names its groups
/// `subgroups`, so its prompts say sub-group on purpose. A name here that no longer holds a retired
/// word fails the guard, so the list cannot go stale.
const NOT_FOR_A_PERSON: [(&str, &str); 9] = [
    // A model prompt: the system prompt and its reply format.
    (
        "server/src/ai_audit/group_review.rs",
        "group_review_system_prompt",
    ),
    // A model prompt: the form of a reply, which a second try gives the model again.
    ("server/src/ai_audit/group_review.rs", "GROUP_FORM"),
    // A model prompt: the system prompt of the summary call over a large rule's parts.
    (
        "server/src/ai_audit/group_review.rs",
        "rule_summary_system_prompt",
    ),
    // A model prompt: the reply format again, for the second try after a reply that can't be read.
    ("server/src/ai_audit/group_review.rs", "GROUP_FORM"),
    // A model prompt: the hint labels the chunk prompt lists ("Not in a sub-group").
    ("server/src/ai_audit/group_review.rs", "build_works"),
    // A model prompt: one chunk of a rule's sites, with the hint groups.
    ("server/src/ai_audit/group_review.rs", "chunk_prompt"),
    // A model prompt: the summary call's user message.
    ("server/src/ai_audit/group_review.rs", "summary_prompt"),
    // A code map: each reply field and the code field it lands in (`subgroup_label`).
    ("server/src/ai_audit/group_review.rs", "STAGE2_FIELD_HOMES"),
    // The retired words themselves, which the client-text guards look for.
    ("server/src/xlsx_export/vocabulary.rs", "CONCEPTS"),
    // A fixture error naming the level ids a seed file may use (`subgroup`).
    ("server/src/seed.rs", "decide"),
];

/// Whether a file is test code: a `tests.rs`, a `*_tests.rs` or `tests_*.rs`, or any file under a
/// `tests` or `*_tests` folder. `rel` is the path under its source folder, so a folder above the
/// source folder never makes a file count as a test.
fn is_test_file(rel: &Path) -> bool {
    rel.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        let stem = name.strip_suffix(".rs").unwrap_or(&name);
        stem == "tests" || stem.ends_with("_tests") || stem.starts_with("tests_")
    })
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for entry in entries {
        let path = entry.expect("a folder entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The number of `#` of a raw string that opens at `i` (`r"`, `r#"`, ...), or `None` when no raw
/// string opens there.
fn raw_string_hashes(b: &[u8], i: usize) -> Option<usize> {
    let starts_word = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
    if b[i] != b'r' || !starts_word {
        return None;
    }
    let hashes = b[i + 1..].iter().take_while(|&&c| c == b'#').count();
    (b.get(i + 1 + hashes) == Some(&b'"')).then_some(hashes)
}

/// One source file read for the guard: its string literals (plain and raw, with the byte each
/// starts at) and which bytes are code (not inside a comment, a string or a char literal).
struct Scanned<'a> {
    src: &'a str,
    literals: Vec<(usize, String)>,
    code: Vec<bool>,
}

impl<'a> Scanned<'a> {
    fn of(src: &'a str) -> Self {
        let b = src.as_bytes();
        let mut code = vec![true; b.len()];
        let mut literals = Vec::new();
        let mut mask = |r: Range<usize>| code[r.start.min(b.len())..r.end.min(b.len())].fill(false);
        let mut i = 0;
        while i < b.len() {
            if b[i..].starts_with(b"//") {
                let end = src[i..].find('\n').map_or(b.len(), |j| i + j);
                mask(i..end);
                i = end;
            } else if b[i..].starts_with(b"/*") {
                let end = src[i + 2..].find("*/").map_or(b.len(), |j| i + 2 + j + 2);
                mask(i..end);
                i = end;
            } else if let Some(hashes) = raw_string_hashes(b, i) {
                let start = i + 1 + hashes + 1;
                let close = format!("\"{}", "#".repeat(hashes));
                let end = src[start..].find(&close).map_or(b.len(), |j| start + j);
                literals.push((start, src[start..end].to_string()));
                mask(i..end + close.len());
                i = end + close.len();
            } else if b[i] == b'"' {
                let start = i + 1;
                let mut j = start;
                while j < b.len() && b[j] != b'"' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                literals.push((start, src[start..j.min(b.len())].to_string()));
                mask(i..j + 1);
                i = j + 1;
            } else if b[i] == b'\'' {
                // A char literal ('x', '\n', '\u{201c}', or a character of several bytes); anything
                // else is a lifetime.
                let end = if b.get(i + 1) == Some(&b'\\') {
                    src[i + 2..].find('\'').map_or(b.len(), |j| i + 2 + j + 1)
                } else if let Some(c) = src[i + 1..].chars().next() {
                    let after = i + 1 + c.len_utf8();
                    if b.get(after) == Some(&b'\'') {
                        after + 1
                    } else {
                        i + 1
                    }
                } else {
                    i + 1
                };
                if end > i + 1 {
                    mask(i..end);
                }
                i = end;
            } else {
                i += 1;
            }
        }
        Self {
            src,
            literals,
            code,
        }
    }

    /// The byte spans of the inline test modules: each `#[cfg(test)]` that opens a `mod name {`
    /// block, to its closing brace. Every one is found, wherever it sits in the file.
    fn test_modules(&self) -> Vec<Range<usize>> {
        let b = self.src.as_bytes();
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(j) = self.src[from..].find("#[cfg(test)]") {
            let at = from + j;
            from = at + 1;
            if !self.code[at] {
                continue;
            }
            let rest = self.src[at + "#[cfg(test)]".len()..].trim_start();
            let Some(after_mod) = rest.strip_prefix("mod ") else {
                continue;
            };
            let head = &after_mod[..after_mod.find([';', '{']).unwrap_or(after_mod.len())];
            if after_mod[head.len()..].starts_with(';') {
                continue;
            }
            let open = b.len() - after_mod.len() + head.len();
            let mut depth = 0usize;
            let mut end = b.len();
            for (k, &c) in b.iter().enumerate().skip(open) {
                if !self.code[k] {
                    continue;
                }
                match c {
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = k + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            out.push(at..end);
        }
        out
    }

    /// The name of the last `fn`, `const` or `static` declared in code before byte `at`: the item
    /// a literal belongs to, for [`NOT_FOR_A_PERSON`].
    fn item_before(&self, at: usize) -> &'a str {
        let b = self.src.as_bytes();
        let mut last = None;
        for kw in ["fn ", "const ", "static "] {
            let mut from = 0;
            while let Some(j) = self.src[from..at].find(kw) {
                let k = from + j;
                from = k + 1;
                let boundary = k == 0 || !(b[k - 1].is_ascii_alphanumeric() || b[k - 1] == b'_');
                if self.code[k] && boundary && last.is_none_or(|(l, _)| k > l) {
                    last = Some((k, k + kw.len()));
                }
            }
        }
        let Some((_, start)) = last else {
            return "";
        };
        let len = self.src[start..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(0);
        &self.src[start..start + len]
    }

    fn line_of(&self, at: usize) -> usize {
        self.src[..at].matches('\n').count() + 1
    }
}

/// A machine identifier, not words: lower case, digits and `_ . : [ ] { }` only, no spaces.
fn is_identifier(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_.:[]{}".contains(c))
}

fn says_retired(text: &str) -> bool {
    let lower = text.to_lowercase();
    RETIRED.iter().any(|w| lower.contains(w))
}

/// Every literal of `src` a person may read that says a retired word, as `(line, item, text)`.
fn person_text_saying_sub_group(src: &str) -> Vec<(usize, String, String)> {
    let scanned = Scanned::of(src);
    let tests = scanned.test_modules();
    scanned
        .literals
        .iter()
        .filter(|(at, _)| !tests.iter().any(|t| t.contains(at)))
        .filter(|(_, text)| says_retired(text) && !is_identifier(text))
        .map(|(at, text)| {
            (
                scanned.line_of(*at),
                scanned.item_before(*at).to_string(),
                text.clone(),
            )
        })
        .collect()
}

#[test]
fn no_text_a_person_reads_says_sub_group() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut read = 0;
    let mut found = Vec::new();
    let mut allowed_used = [false; NOT_FOR_A_PERSON.len()];
    for root in ROOTS {
        let dir = crates.join(root);
        let mut files = Vec::new();
        rust_files(&dir, &mut files);
        for path in files {
            if is_test_file(path.strip_prefix(&dir).expect("under its folder")) {
                continue;
            }
            read += 1;
            let file = path
                .strip_prefix(&crates)
                .expect("under crates")
                .to_string_lossy()
                .replace('\\', "/");
            let src = std::fs::read_to_string(&path).expect("a source file");
            for (line, item, text) in person_text_saying_sub_group(&src) {
                match NOT_FOR_A_PERSON
                    .iter()
                    .position(|(f, i)| *f == file && *i == item)
                {
                    Some(k) => allowed_used[k] = true,
                    None => found.push(format!("{file}:{line} ({item}): {text:?}")),
                }
            }
        }
    }
    assert!(read > 400, "the code was found: {read} files");
    assert!(
        found.is_empty(),
        "a group of one rule's rows with one cause is a Rule group wherever a person reads it; \
         these strings say sub-group:\n{}",
        found.join("\n")
    );
    for (k, used) in allowed_used.iter().enumerate() {
        assert!(
            used,
            "{:?} is listed as text no person reads but says no retired word: take it off the \
             list",
            NOT_FOR_A_PERSON[k]
        );
    }
}

#[test]
fn the_guard_reads_literals_and_skips_comments_identifiers_and_test_code() {
    let src = "// a sub-group in a comment\nfn shown() { let a = \"Open its sub-group\"; \
               let c = '\"'; }\nconst KEY: &str = \"subgroups[].label\";\n\
               static RAW: &str = r#\"raw \"subgroup\"\"#;\n#[cfg(test)]\nmod tests {\n    \
               fn t() { let s = \"sub group {\"; }\n}\nfn after_the_tests() { \"one sub group\"; }\n\
               #[cfg(test)]\nmod more;\n";
    let hits = person_text_saying_sub_group(src);
    let seen: Vec<(&str, &str)> = hits
        .iter()
        .map(|(_, item, text)| (item.as_str(), text.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            ("shown", "Open its sub-group"),
            ("RAW", "raw \"subgroup\""),
            ("after_the_tests", "one sub group"),
        ]
    );
    assert!(is_test_file(Path::new("tree/tests.rs")));
    assert!(is_test_file(Path::new("cockpit/scan/held_rows_tests.rs")));
    assert!(is_test_file(Path::new("cockpit/stack/tests_b.rs")));
    assert!(is_test_file(Path::new("tree/place/tests/ruling.rs")));
    assert!(!is_test_file(Path::new("tree.rs")));
}
