#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #1108: the operator's action is "review", never "sign off" (one word for one idea, after
//! #1107 changed the client's report). No string the app, the command line or the server can show
//! and no sentence of the User Guide says "sign off". Identifiers keep their names: `sign_off`,
//! `SignOff`, `SignedOff`, the `/sign-off` route and the `signoff` style classes.

use std::path::{Path, PathBuf};

/// Every way the old word is written for a person.
const OLD_WORDS: [&str; 10] = [
    "sign off",
    "sign-off",
    "signed off",
    "signed-off",
    "signing off",
    "signing-off",
    "signs off",
    "signs-off",
    "sign offs",
    "sign-offs",
];

/// The sources whose strings reach the operator: the app, the command line, the labels they share,
/// the server's messages and what is written to a tracker or a story's files.
const SOURCES: [&str; 8] = [
    "crates/ui/src",
    "crates/ui-core/src",
    "crates/cli/src",
    "crates/app-core/src",
    "crates/api-types/src",
    "crates/server/src",
    "crates/agent/src",
    "crates/worktracker/src",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn is_test_source(path: &Path) -> bool {
    path.components().any(|c| {
        let c = c.as_os_str().to_string_lossy();
        c == "tests" || c == "tests.rs" || c.ends_with("_tests.rs") || c.starts_with("tests_")
    })
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a source folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") && !is_test_source(&path) {
            out.push(path);
        }
    }
}

/// The lines of `source` outside comments that say the old word: an identifier or the route is no
/// hit, and the unit tests at the end of a file are not read.
fn hits(source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (n, line) in source.lines().enumerate() {
        if line.starts_with("mod tests {") {
            break;
        }
        let text = line.trim();
        if text.starts_with("//") {
            continue;
        }
        // A comment after code on the same line.
        let text = text.split(" // ").next().unwrap_or(text);
        let lower = text.to_lowercase().replace("/sign-off", "");
        if OLD_WORDS.iter().any(|w| lower.contains(w)) {
            found.push((n + 1, text.to_string()));
        }
    }
    found
}

#[test]
fn no_string_an_operator_reads_says_sign_off() {
    let mut wrong = Vec::new();
    for dir in SOURCES {
        let mut files = Vec::new();
        rust_files(&root().join(dir), &mut files);
        assert!(!files.is_empty(), "{dir} was read");
        for file in files {
            let source = std::fs::read_to_string(&file).expect("a source file");
            for (line, text) in hits(&source) {
                wrong.push(format!("{}:{line}: {text}", file.display()));
            }
        }
    }
    assert!(wrong.is_empty(), "say \"review\":\n{}", wrong.join("\n"));
}

#[test]
fn the_user_guide_says_review_and_quotes_the_buttons() {
    let guide = std::fs::read_to_string(root().join("docs/USER_GUIDE.md")).expect("the guide");
    // One line at a time and joined, so a word broken over two lines is seen too.
    let joined = guide.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = joined.to_lowercase();
    for word in OLD_WORDS {
        if let Some(at) = lower.find(word) {
            let around: String = lower[..at].chars().rev().take(60).collect();
            let around: String = around.chars().rev().collect();
            panic!("the User Guide says \"{word}\" after: {around}");
        }
    }
    for label in ["**✓ Mark reviewed**", "**✓ Mark reviewed with waiver**"] {
        assert!(joined.contains(label), "the User Guide quotes {label}");
    }
}

#[test]
fn the_scan_sees_a_string_and_passes_an_identifier() {
    for planted in [
        "                            \"✓ Sign off this run\"",
        "    span { \"not signed off\" }",
        "        \"Could not sign off the run.\".to_string(),",
    ] {
        assert_eq!(hits(planted).len(), 1, "{planted}");
    }
    for right in [
        "    UowStage::SignedOff => \"Reviewed\",",
        "    \"{}/api/runs/{}/sign-off\",",
        "    /// The architect's sign-off.",
        "    div { class: \"run-signoff-row\", // the sign-off row",
        "    state.uow.append_history(id, \"sign_off\", text)",
    ] {
        assert!(hits(right).is_empty(), "{right}");
    }
}
