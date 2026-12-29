//! Signs that are written as an escape in an address.

use super::one;

#[test]
fn an_escape_is_the_sign_it_stands_for() {
    for (source, read) in [
        (r"fetch('/v1/\u0061');", "/v1/a"),
        (r"fetch('/v1/\u{61}b');", "/v1/ab"),
        (r"fetch('/v1/\x61');", "/v1/a"),
        (r"fetch('/v1/stra\u00dfe');", "/v1/straße"),
        (r"fetch('\/v1\/a');", "/v1/a"),
        (r"fetch(`/v1/\u0061/${id}`);", "/v1/a/{value}"),
    ] {
        assert_eq!(one(source), [format!("a.ts:1 GET {read}")], "{source}");
    }
}

#[test]
fn an_escape_that_names_no_sign_is_left_as_it_was() {
    // Half of a pair and a number without a sign: neither ends the reading.
    for source in [r"fetch('/v1/\ud83d/a');", r"fetch('/v1/\u{110000}/a');"] {
        assert_eq!(one(source).len(), 1, "{source}");
    }
}
