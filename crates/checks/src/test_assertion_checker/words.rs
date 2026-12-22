//! The vocabulary shared by the three ecosystems: which call names assert, and which module
//! paths are test-support places whose helpers the checker cannot see into.

use crate::clone_rules::split_words;

/// Lowercase substrings of a called name that mark it as checking something (an assertion,
/// an assertion helper, a matcher, a snapshot, an expected failure). Deliberately broad: a name
/// matched by mistake only keeps a test from being reported.
const ASSERTING_WORDS: &[&str] = &[
    "assert", "expect", "verify", "check", "should", "ensure", "validate", "match", "snapshot",
    "fail", "raise", "throw", "warns",
];

/// Whole names that check something without an assertion word in them: nose's `eq_` and `ok_`,
/// pytest-assume's `assume`.
const ASSERTING_NAMES: &[&str] = &["eq_", "ok_", "assume"];

/// Lowercase substrings of a module path that mark it as a place for test helpers.
const SUPPORT_WORDS: &[&str] = &[
    "test", "spec", "helper", "support", "fixture", "util", "common", "harness", "mock", "setup",
    "conftest", "assert", "check",
];

/// Whether a called name (the last segment of a path or member chain) reads as a check.
pub(super) fn names_an_assertion(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ASSERTING_NAMES.contains(&lower.as_str()) || ASSERTING_WORDS.iter().any(|w| lower.contains(w))
}

/// Whether a module path or specifier names a test-support place.
pub(super) fn is_support_module(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    SUPPORT_WORDS.iter().any(|w| lower.contains(w))
}

/// Word stems for a failure, as they follow `without`, `no` and `does not` in a test's name.
const FAILURE_STEMS: &[&str] = &[
    "crash",
    "throw",
    "rais",
    "panic",
    "fail",
    "error",
    "exception",
    "explod",
    "hang",
    "blow",
    "warning",
];

/// Whether a test's name says that it shows only that nothing fails (`renders without crashing`,
/// `does not throw`, `smoke`), which the rule accepts without an assertion.
pub(super) fn says_nothing_fails(name: &str) -> bool {
    let words = split_words(&name.replace(['\'', '\u{2019}'], ""));
    let is_failure = |i: usize| {
        words
            .get(i)
            .is_some_and(|w| FAILURE_STEMS.iter().any(|stem| w.starts_with(stem)))
    };
    words.iter().enumerate().any(|(i, word)| {
        match word.trim_matches(|c: char| !c.is_alphanumeric()) {
            "smoke" => true,
            "without" => {
                let skip = words
                    .get(i + 1)
                    .is_some_and(|w| matches!(w.as_str(), "an" | "any" | "a"));
                is_failure(i + 1 + usize::from(skip))
            }
            "not" | "never" | "doesnt" | "dont" | "shouldnt" | "wont" | "cant" | "cannot"
            | "didnt" => is_failure(i + 1),
            // `shows no error` promises a result; `no crash` and `no exceptions` do not.
            "no" => words.get(i + 1).is_some_and(|w| {
                ["crash", "panic", "exception"]
                    .iter()
                    .any(|stem| w.starts_with(stem))
            }),
            // A compiler is the check: `it compiles`.
            "compiles" => i + 1 == words.len(),
            _ => false,
        }
    })
}

/// Whether a test's name says that it only imports something. The caller checks that it does.
pub(super) fn says_it_imports(name: &str) -> bool {
    split_words(name).iter().any(|w| w.starts_with("import"))
}

/// How deep a same-file helper is followed when looking for an assertion inside it.
pub(super) const HELPER_DEPTH: usize = 3;

/// The shared sentence of every finding, after the test is named.
pub(super) fn message(subject: &str, empty: bool) -> String {
    let way_out = if empty {
        "Add an assertion on the behavior the test is named for, or remove the test."
    } else {
        "Add an assertion on the behavior the test is named for. If it is meant to show only that \
         nothing fails, say so in its name (\"renders without crashing\")."
    };
    let what = if empty {
        "has an empty body"
    } else {
        "has no assertion: nothing in its body checks a result (no assertion call, no assertion \
         helper, no expected error)"
    };
    format!(
        "{subject} {what}. It passes whenever the code it runs does not fail, whatever that code \
         returns, so it reports green for broken behavior and counts toward coverage it does not \
         provide. {way_out}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assertion_names_are_matched_case_insensitively() {
        for name in [
            "expect",
            "assertEqual",
            "assert_called_once_with",
            "toMatchSnapshot",
            "verifyAll",
            "checkResult",
            "shouldRender",
            "pytest_raises",
            "toThrow",
            "eq_",
            "ok_",
            "assume",
        ] {
            assert!(names_an_assertion(name), "{name}");
        }
        for name in [
            "render",
            "click",
            "fetch",
            "new",
            "build",
            "book_order",
            "assumed",
        ] {
            assert!(!names_an_assertion(name), "{name}");
        }
    }

    #[test]
    fn support_modules_are_recognised() {
        for path in [
            "../test-utils",
            "./helpers",
            "tests.common",
            "crate::support",
            "@/testing",
        ] {
            assert!(is_support_module(path), "{path}");
        }
        assert!(!is_support_module("../src/orders"));
    }
}
