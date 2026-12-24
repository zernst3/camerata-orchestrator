use super::super::pattern::{Fit, Pattern, Piece};

/// `*` is anything, `+` one word, `{}` a part put together at run time.
pub(super) fn pattern(written: &str) -> Pattern {
    let mut pieces = Vec::new();
    let mut rest = written;
    while !rest.is_empty() {
        let (piece, length) = if rest.starts_with("{}") {
            (Piece::Open, 2)
        } else if rest.starts_with('*') {
            (Piece::Any, 1)
        } else if rest.starts_with('+') {
            (Piece::Word, 1)
        } else {
            let end = rest.find(['*', '+', '{']).unwrap_or(rest.len());
            (Piece::Text(rest[..end].to_string()), end)
        };
        pieces.push(piece);
        rest = &rest[length..];
    }
    Pattern::new(pieces)
}

#[test]
fn two_patterns_fit_for_sure_perhaps_or_not_at_all() {
    let cases = [
        ("order.paid", "order.paid", Fit::Yes),
        ("order.paid", "order.payed", Fit::No),
        ("order.paid", "Order.paid", Fit::No),
        // Wildcards that are meant as such.
        ("order.paid", "*", Fit::Yes),
        ("order.paid", "order.*", Fit::Yes),
        ("order.paid", "stock.*", Fit::No),
        ("order.paid", "order.+", Fit::Yes),
        ("order.paid.twice", "order.+", Fit::No),
        ("order.paid.twice", "order.+.twice", Fit::Yes),
        ("order.", "order.+", Fit::No),
        ("order", "order.*", Fit::No),
        ("+.paid", "order.+", Fit::Yes),
        // Parts that are put together at run time.
        ("order.paid", "{}", Fit::Perhaps),
        ("order.paid", "order.{}", Fit::Perhaps),
        ("order.paid", "stock.{}", Fit::No),
        ("order.{}", "{}.paid", Fit::Perhaps),
        ("order.{}.a", "order.{}.b", Fit::No),
        ("{}", "{}", Fit::Perhaps),
        ("{}", "*", Fit::Yes),
        ("order.{}", "order.*", Fit::Yes),
        ("{}", "order.*", Fit::Perhaps),
        // The same hole on both sides is meant to be the same.
        ("room:{}", "room:{}", Fit::Yes),
        ("", "", Fit::Yes),
        ("", "a", Fit::No),
    ];
    for (one, other, fit) in cases {
        let (a, b) = (pattern(one), pattern(other));
        assert_eq!(a.fits(&b), fit, "{one} and {other}");
        assert_eq!(b.fits(&a), fit, "{other} and {one}");
    }
}

#[test]
fn a_very_long_name_ends_as_perhaps_and_takes_no_time() {
    let long = "a".repeat(200_000);
    let (one, other) = (
        pattern(&format!("{long}{{}}")),
        pattern(&format!("{{}}{long}")),
    );
    assert_eq!(one.fits(&other), Fit::Perhaps);
}

#[test]
fn a_pattern_is_shown_as_it_is_meant() {
    assert_eq!(pattern("a.{}.*").to_string(), "a.{}.*");
    assert_eq!(pattern("a.+").to_string(), "a.<word>");
}
