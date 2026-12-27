//! Which names of the client's files matter, and where a word in a text is one of them.

use super::super::{engine_words_in, EngineWord};
use super::*;

fn words(text: &str, names: &ClientPaths) -> Vec<EngineWord> {
    engine_words_in(text, names)
        .into_iter()
        .map(|(_, word)| word)
        .collect()
}

#[test]
fn a_name_without_such_a_word_does_not_matter() {
    let names = ClientPaths::of(["src/a.ts", "src/non_github.rs", "docs/week 3.md"]);
    assert!(names.is_empty());
    assert_eq!(names.as_text(), "");
}

#[test]
fn every_form_a_package_prints_of_such_a_name_is_the_clients() {
    for (path, printed) in [
        (
            "src/hw (problem 3) solution.rs",
            &[
                "src/hw (problem 3) solution.rs",
                "src/hw (problem 3) solution.rs:12",
                "acme/app:src/hw (problem 3) solution.rs line 4",
                "The file hw (problem 3) solution.rs is not read.",
                // The text of a PDF, broken at the end of a line.
                "src/hw\n(problem\n3) solution.rs",
            ][..],
        ),
        (
            "src/hw (problem 3)-old.rs",
            &["src/hw (problem 3)-old.rs, line 4"][..],
        ),
        (
            "src/hw (problem 3)",
            &["src/hw (problem 3)", "src/hw (problem 3): 2 places"][..],
        ),
        ("src/hw (problem 3)/a.rs", &["src/hw (problem 3) (4)"][..]),
        (
            "(problem 3)/a.rs",
            &[
                "(problem 3)/a.rs",
                "(problem 3) (4)",
                "(problem 3)",
                "(problem 3) (1)\nsrc (1)",
                "src/a.rs:4 (problem 3):4 src/b.rs:4",
                "acme/app, (problem 3) (1.2 MB): over the 1 MB file size limit",
                "acme/app,\n(problem 3): a symbolic link",
            ][..],
        ),
        (
            "non_github/a.rs",
            &["non_github/a.rs", "In non_github/a.rs."][..],
        ),
    ] {
        let names = ClientPaths::of([path]);
        for text in printed {
            assert!(words(text, &names).is_empty(), "{path}: {text}");
        }
    }
}

/// The names excuse themselves and nothing else.
#[test]
fn a_word_of_ours_beside_such_a_name_is_still_found() {
    let names = ClientPaths::of([
        "src/hw (problem 3) solution.rs",
        "(problem 7)/a.rs",
        "non_github/a.rs",
    ]);
    for (text, word) in [
        (
            "The total is sent on (problem 3).",
            EngineWord::ProblemNumber,
        ),
        (
            "The total (problem 3) solution is sent on.",
            EngineWord::ProblemNumber,
        ),
        (
            "The total is sent on (problem 7).",
            EngineWord::ProblemNumber,
        ),
        (
            "src/hw (problem 4) solution.rs is not read",
            EngineWord::ProblemNumber,
        ),
        (
            "The total, (problem 7): it is sent on.",
            EngineWord::ProblemNumber,
        ),
        ("non_github/orders", EngineWord::LocalOwner),
        (
            "In non_github/orders and non_github/a.rs.",
            EngineWord::LocalOwner,
        ),
    ] {
        assert_eq!(words(text, &names), [word], "{text}");
    }
}

/// A name counts up to the end of a word: a longer name that starts like it is another one.
#[test]
fn a_name_does_not_excuse_a_longer_one() {
    let names = ClientPaths::of(["non_github/a"]);
    for text in ["non_github/app", "In non_github/a_b.", "non_github/a2:4"] {
        assert_eq!(words(text, &names), [EngineWord::LocalOwner], "{text}");
    }
    for text in [
        "non_github/a",
        "non_github/a:4",
        "In non_github/a and b.",
        "In non_github/a. Then",
        "non_github/\na",
    ] {
        assert!(words(text, &names).is_empty(), "{text}");
    }
}
