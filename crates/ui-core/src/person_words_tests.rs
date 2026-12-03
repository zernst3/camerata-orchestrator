//! #614, one word per concept: the rows of one rule that share one cause are a "Rule group"
//! wherever a person reads about them. The code may still call them a sub-group (`Subgroup`,
//! `subgroup_label`), but no text the app shows may: this guard reads every string literal of the
//! app's code (`crates/ui-core/src` and `crates/ui/src`, test files and inline test modules left
//! out) and fails on "sub-group", "subgroup" or "sub group" in any of them.

use std::path::{Path, PathBuf};

/// The retired spellings, matched in lower case.
const RETIRED: [&str; 3] = ["sub-group", "subgroup", "sub group"];

/// Whether a file is test code: a `tests.rs`, a `*_tests.rs` or `tests_*.rs`, or any file under a
/// `tests` or `*_tests` folder.
fn is_test_file(path: &Path) -> bool {
    path.components().any(|c| {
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

/// The file without its inline test module: everything from a `#[cfg(test)]` line that opens a
/// `mod name {` block on. Such a module sits at the end of its file.
fn without_inline_tests(src: &str) -> &str {
    let mut offset = 0;
    let mut lines = src.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        if line.trim() == "#[cfg(test)]" {
            let next = lines.peek().map(|l| l.trim()).unwrap_or_default();
            if next.starts_with("mod ") && next.ends_with('{') {
                return &src[..offset];
            }
        }
        offset += line.len();
    }
    src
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

/// Every string literal of `src` (plain and raw), with the line it starts on. Comments and char
/// literals are skipped, so a quote inside them does not open a string.
fn string_literals(src: &str) -> Vec<(usize, String)> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let line_at = |at: usize| src[..at].matches('\n').count() + 1;
    while i < b.len() {
        if b[i..].starts_with(b"//") {
            i = src[i..].find('\n').map_or(b.len(), |j| i + j);
        } else if b[i..].starts_with(b"/*") {
            i = src[i + 2..].find("*/").map_or(b.len(), |j| i + 2 + j + 2);
        } else if let Some(hashes) = raw_string_hashes(b, i) {
            let start = i + 1 + hashes + 1;
            let close = format!("\"{}", "#".repeat(hashes));
            let end = src[start..].find(&close).map_or(b.len(), |j| start + j);
            out.push((line_at(start), src[start..end].to_string()));
            i = end + close.len();
        } else if b[i] == b'"' {
            let start = i + 1;
            let mut j = start;
            while j < b.len() && b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            out.push((line_at(start), src[start..j.min(b.len())].to_string()));
            i = j + 1;
        } else if b[i] == b'\'' {
            // A char literal ('x', '\n', '\u{201c}', or a character of several bytes); anything
            // else is a lifetime.
            if b.get(i + 1) == Some(&b'\\') {
                i = src[i + 2..].find('\'').map_or(b.len(), |j| i + 2 + j + 1);
            } else if let Some(c) = src[i + 1..].chars().next() {
                let after = i + 1 + c.len_utf8();
                i = if b.get(after) == Some(&b'\'') {
                    after + 1
                } else {
                    i + 1
                };
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

#[test]
fn no_text_the_app_shows_says_sub_group() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for root in [here.join("src"), here.join("../ui/src")] {
        rust_files(&root, &mut files);
    }
    assert!(
        files.len() > 100,
        "the app's code was found: {}",
        files.len()
    );
    let mut found = Vec::new();
    for path in files.iter().filter(|p| !is_test_file(p)) {
        let src = std::fs::read_to_string(path).expect("a source file");
        for (line, text) in string_literals(without_inline_tests(&src)) {
            let lower = text.to_lowercase();
            if RETIRED.iter().any(|w| lower.contains(w)) {
                found.push(format!("{}:{line}: {text:?}", path.display()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "the app calls a group of one rule's rows with one cause a Rule group; these strings say \
         sub-group:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_guard_reads_literals_and_skips_comments_and_test_code() {
    let src = "// a sub-group in a comment\nlet a = \"Open its sub-group\"; let c = '\"';\n\
               let r = r#\"raw \"subgroup\"\"#;\n#[cfg(test)]\nmod tests {\n    \"sub group\"\n}\n";
    let literals: Vec<String> = string_literals(without_inline_tests(src))
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    assert_eq!(literals, ["Open its sub-group", "raw \"subgroup\""]);
    assert!(is_test_file(Path::new("src/tree/tests.rs")));
    assert!(is_test_file(Path::new(
        "src/cockpit/scan/held_rows_tests.rs"
    )));
    assert!(is_test_file(Path::new("src/cockpit/stack/tests_b.rs")));
    assert!(is_test_file(Path::new("src/tree/place/tests/ruling.rs")));
    assert!(!is_test_file(Path::new("src/tree.rs")));
}
