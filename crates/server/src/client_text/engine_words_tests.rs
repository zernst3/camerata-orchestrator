//! The words that mean something inside Camerata only: each is taken out of a text, and each is
//! found in a finished file.

use super::*;

fn clean(text: &str) -> String {
    without_engine_words(text).into_owned()
}

#[test]
fn a_text_without_them_is_borrowed_unchanged() {
    for text in [
        "The problem is in (src/a.ts:4).",
        "Problem 4 of the list",
        "The CI pipeline of this repository runs no tests.",
        // A finding about the client's own pipeline, and names of the client's own files.
        "The browser tests are not yet part of the CI pipeline.",
        "The type check has not yet been added to the CI pipeline.",
        "exams/week 2 (problem 3).md",
        "The answer stands in exams/sheet (problem 12)/key.ts.",
        "camerata",
    ] {
        assert!(matches!(without_engine_words(text), Cow::Borrowed(_)));
        assert!(
            engine_words_in(text, &ClientPaths::default()).is_empty(),
            "{text}"
        );
    }
}

#[test]
fn a_problem_number_goes_with_its_brackets() {
    assert_eq!(
        clean("The total (problem 4) is sent on (see problem 12)."),
        "The total is sent on."
    );
    assert_eq!(
        clean("Grouped with X at a.rs:4 in acme/api (problem 0123456789abcdef), ruled out."),
        "Grouped with X at a.rs:4 in acme/api, ruled out."
    );
}

#[test]
fn the_row_of_a_tool_ends_with_its_message() {
    let semgrep = "Possible logging of a secret. Mask the value before logging it. \
                   [Grounded to SEC-NO-SENSITIVE-DATA-IN-LOGS-1.] (found by semgrep during this \
                   inspection; not yet part of the CI pipeline).";
    assert_eq!(
        clean(semgrep),
        "Possible logging of a secret. Mask the value before logging it."
    );
    // A message without a full stop of its own keeps the one that ended the row.
    assert_eq!(
        clean(
            "Unexpected any (found by eslint during this inspection; not yet part of the CI \
             pipeline)."
        ),
        "Unexpected any."
    );
    // A cut inside the mark leaves no half of it.
    assert_eq!(clean("Mask it. [Grounded to SEC-NO-SENS"), "Mask it.");
    assert_eq!(
        clean(
            "Found by semgrep during this inspection (camerata.security.weak-hash-js). This check \
             has not yet been added to the CI pipeline, so it does not block builds on its own yet."
        ),
        "Found by semgrep during this inspection."
    );
}

#[test]
fn taking_them_out_twice_changes_nothing_more() {
    let once = clean("A (problem 4) (problem 5). [Grounded to X-1.]");
    assert_eq!(once, "A.");
    assert_eq!(clean(&once), once);
}

#[test]
fn each_word_is_found_in_a_finished_text() {
    use EngineWord::*;
    for (text, word) in [
        ("sent on (problem 4)", ProblemNumber),
        ("in acme/api (problem 0123456789abcdef)", ProblemNumber),
        ("Mask it. [Grounded to SEC-1.]", GroundedMark),
        (
            "(found by eslint during this\ninspection; not yet part\nof the CI pipeline)",
            CiNote,
        ),
        (
            "Preview check by eslint (no-undef); not yet part of the CI pipeline",
            CiNote,
        ),
        (
            "This check has not yet been added to the CI pipeline, so",
            CiNote,
        ),
        ("Camerata.security.taint log secret js", CheckId),
        ("non_github/orders", LocalOwner),
        ("Inspected with Camerata 0.0.0 (reference 1a2b)", NoVersion),
        ("camerata 0.0.0", NoVersion),
        ("Built with Camerata 0.0.0.", NoVersion),
    ] {
        let found: Vec<_> = engine_words_in(text, &ClientPaths::default())
            .into_iter()
            .map(|(_, w)| w)
            .collect();
        assert_eq!(found, [word], "{text}");
    }
    for text in [
        "src/non_github/orders.ts",
        "Camerata 0.0.01",
        "Camerata 0.4.0",
        // The id in the column for ids is not a name.
        "camerata.security.taint-log-secret-js",
    ] {
        assert!(
            engine_words_in(text, &ClientPaths::default()).is_empty(),
            "{text}"
        );
    }
}

#[test]
fn the_backticks_around_code_go_and_those_of_the_code_stay() {
    let plain = |text: &str| without_code_marks(text).into_owned();
    assert_eq!(plain("Set `DEBUG` to `false`."), "Set DEBUG to false.");
    assert_eq!(plain("Use ``a `b` c`` here"), "Use a b c here");
    // A pair the parser of code spans is not sure of.
    assert_eq!(
        plain("Two `Finding`s share a key"),
        "Two Findings share a key"
    );
    for code in [
        "sql`select * from t where id = ${id}`",
        "a lone ` stays",
        "no code at all",
    ] {
        assert_eq!(plain(code), code);
    }
    for text in ["Use ``a `b` c`` here", "Two `Finding`s", "`a` and `b"] {
        let once = plain(text);
        assert!(
            matches!(without_code_marks(&once), Cow::Borrowed(_)),
            "{once}"
        );
    }
}

/// Every check in the rule files Camerata ships for Semgrep has a name in plain words.
#[test]
fn every_check_of_our_own_has_a_plain_name() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/semgrep-rules");
    let mut ids = Vec::new();
    for file in ["security.yml", "taint-security.yml"] {
        let text = std::fs::read_to_string(dir.join(file)).expect("the rule file");
        ids.extend(
            text.lines()
                .filter_map(|l| l.trim().strip_prefix("- id: "))
                .map(str::to_string),
        );
    }
    assert!(ids.len() > 50, "{}", ids.len());
    for id in &ids {
        let own = id.strip_prefix("camerata.security.").expect("our own id");
        assert!(
            OWN_CHECKS.iter().any(|(start, _)| own.starts_with(start)),
            "{id} has no plain name"
        );
    }
    for (start, _) in OWN_CHECKS {
        assert!(
            ids.iter()
                .any(|id| id.starts_with(&format!("camerata.security.{start}"))),
            "{start} names no check"
        );
    }
}

#[test]
fn a_check_id_is_never_the_name_of_a_rule() {
    use crate::client_text::plain_rule_name;
    assert_eq!(
        plain_rule_name("camerata.security.taint-log-secret-js"),
        "Secret written to a log"
    );
    assert_eq!(
        plain_rule_name("react-hooks/exhaustive-deps"),
        "Exhaustive deps"
    );
    assert_eq!(plain_rule_name("clippy::unwrap_used"), "Unwrap used");
    assert_eq!(plain_rule_name("SEC-NO-RAW-SQL-1"), "Sec no raw sql");
}

/// A name nobody told us about is never cut in half: the number stays, and the release gate finds it
/// if it was one of ours.
#[test]
fn a_number_that_may_stand_in_a_name_is_left_to_the_ones_who_know_the_names() {
    for text in [
        "The caller in src/hw (problem 3) solution.rs passes it on.",
        "See src/hw (problem 3)-old.rs.",
        "See src/hw (problem 3).",
    ] {
        assert!(
            matches!(without_engine_words(text), Cow::Borrowed(_)),
            "{text}"
        );
    }
    assert_eq!(
        clean("In src/a.ts (problem 4) it is cut."),
        "In src/a.ts it is cut."
    );
    assert_eq!(clean("In src/a.ts:12 (problem 4)."), "In src/a.ts:12.");
}

#[test]
fn a_name_of_the_clients_stays_whole_and_every_other_number_goes() {
    let names = ClientPaths::of(["src/hw (problem 3) solution.rs", "exams/(problem 5)/a.rs"]);
    let clean = |text: &str| without_engine_words_but(text, &names).into_owned();
    assert_eq!(
        clean("In src/hw (problem 3) solution.rs and src/hw (problem 4) the total (problem 3) is cut."),
        "In src/hw (problem 3) solution.rs and src/hw the total is cut."
    );
    assert_eq!(
        clean("In exams/(problem 5) twice (problem 5)."),
        "In exams/(problem 5) twice."
    );
}
