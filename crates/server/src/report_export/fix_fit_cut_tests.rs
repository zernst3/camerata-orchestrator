//! What is left of one sentence, or of one list, when a name in it is not used here. The test over
//! the whole library (`fix_fit_tests`) says that a cut text still reads as sentences; these say
//! which part has to go and which has to stay.

use super::fix_fit::{for_row, note_the_stack, sentences, Stack};
use super::*;

/// `text` as the advice for a repository that uses `labels`.
fn fit(labels: &[&str], text: &str) -> String {
    Stack::of(labels.iter().copied()).fit("ACME-X-1 A rule", text)
}

/// For an app in TypeScript: a text, and what is left of it.
fn left_of(table: &[(&str, &str)]) {
    for (text, left) in table {
        assert_eq!(fit(&["TypeScript"], text), *left, "of {text:?}");
    }
}

/// The items of a list for something else go, and what joins and leads the others stays right.
#[test]
fn a_list_keeps_the_items_in_use() {
    left_of(&[
        (
            "Compare both: `a` in Django, `b` in Flask, `c` in TypeScript.",
            "Compare both: `c` in TypeScript.",
        ),
        (
            "Compare both: `a` in TypeScript, `b` in Flask and `c` in Django.",
            "Compare both: `a` in TypeScript.",
        ),
        // The word that leads into the list stays before a thing, and only there.
        (
            "Compare both: with `a` in Django, `b` in TypeScript, `c` in Express.",
            "Compare both: with `b` in TypeScript.",
        ),
        (
            "Compare both: with `a` in Django, the call `b` in TypeScript.",
            "Compare both: with the call `b` in TypeScript.",
        ),
        (
            "Compare both: with `a` in Django, use `b` in TypeScript.",
            "Compare both: use `b` in TypeScript.",
        ),
        // Three calls of one library are one item.
        (
            "Load it: `filter()`, `count()` and `sum()` in Django, or `reduce()` in TypeScript.",
            "Load it: `reduce()` in TypeScript.",
        ),
    ]);
    // The last two of what is left are joined as the last two of the whole list were.
    let three = "Compare both: `a` in TypeScript, `b` in Express and `c` in Django.";
    let two = "Compare both: `a` in TypeScript and `b` in Express.";
    assert_eq!(fit(&["TypeScript", "Express"], three), two);
}

/// A sentence loses a clause only when a sentence is left.
#[test]
fn a_sentence_is_cut_only_where_a_sentence_is_left() {
    left_of(&[
        (
            "In Django use `a`, in TypeScript use `b`.",
            "In TypeScript use `b`.",
        ),
        (
            "In TypeScript use `b`, in Django use `a`.",
            "In TypeScript use `b`.",
        ),
        (
            "A value, such as `x` in Django, changes the result.",
            "A value changes the result.",
        ),
        (
            "If only a type is needed, import it, in Django with `a`.",
            "If only a type is needed, import it.",
        ),
        (
            "Import the type alone, in Django with `a`.",
            "Import the type alone.",
        ),
        // A sentence with no full stop gets one when it is cut.
        (
            "Then store the value, in Django with `a`",
            "Then store the value.",
        ),
        ("In Django import it. Then store it!", "Then store it!"),
    ]);
    // Half a condition, two words, a clause without its verb, what the sentence says of itself and
    // what stands before a list are no sentence without the rest: each stays whole.
    for whole in [
        "If only a type is needed, in Django.",
        "Import it, in Django with `a`.",
        "In Django use `a`, in TypeScript the `b`.",
        "In Django use `a`, with TypeScript use `b`.",
        "Store the value once, Django writes it twice, and read it from there.",
        "Django: use `a`, then `b`.",
    ] {
        assert_eq!(fit(&["TypeScript"], whole), whole);
    }
}

/// What stands in brackets is cut as a list, and code is no bracket.
#[test]
fn brackets_are_cut_and_code_is_not() {
    left_of(&[
        (
            "Check the input (in Django `a`, in TypeScript `b`) before you store it.",
            "Check the input (in TypeScript `b`) before you store it.",
        ),
        (
            "Check the input (once) before you store it (in Django `a`).",
            "Check the input (once) before you store it.",
        ),
        (
            "Call `check(in Django)` before you store it, in Django `a`.",
            "Call `check(in Django)` before you store it.",
        ),
        (
            "Call `check(x)` before you store it (`a(b)` in Django).",
            "Call `check(x)` before you store it.",
        ),
    ]);
}

/// A name is a name of its own, in prose or in code as the library writes it.
#[test]
fn a_name_is_found_only_where_it_is_the_name() {
    left_of(&[
        (
            "Store the Django_value of a.Django and of Djangos. Use Django.",
            "Store the Django_value of a.Django and of Djangos.",
        ),
        // Verbs of two languages' names.
        (
            "Store the value. Go to the next one. Write it in Go.",
            "Store the value. Go to the next one.",
        ),
        (
            "React to the error. Render it in React.",
            "React to the error.",
        ),
        (
            "Call selectinload first. Call `selectinload` first.",
            "Call selectinload first.",
        ),
    ]);
    // `.NET` is no name of its own in `ASP.NET`.
    let text = "Use the ASP.NET filter. Use the Django filter.";
    assert_eq!(fit(&["ASP.NET"], text), "Use the ASP.NET filter.");
}

#[test]
fn a_sentence_ends_where_the_next_one_starts() {
    let text = "Say `a. B`. (See c. D.) Then e; `f` g. 3 h! i. J? K";
    let all = [
        "Say `a. B`. (See c. D.) Then e;",
        "`f` g.",
        "3 h! i.",
        "J?",
        "K",
    ];
    assert_eq!(sentences(text), all);
    assert_eq!(
        sentences("1. Store it. 2. Use it."),
        ["1. Store it.", "2. Use it."]
    );
}

/// A name inside another word of the row's code does not say that the library is in use.
#[test]
fn a_part_of_a_word_in_the_code_is_no_name() {
    let text = "Store it once. Render it in Vue.";
    let advice = |snippet: &str| {
        let mut report = crate::release_gate::tests::scan_report();
        report.findings = vec![Finding {
            snippet: snippet.to_string(),
            path: "src/a.ts".to_string(),
            ..Finding::default()
        }];
        report.stacks = vec![serde_json::from_value(serde_json::json!({
            "repo": "", "languages": ["Python"], "frameworks": []
        }))
        .expect("a stack")];
        note_the_stack(&mut report);
        for_row(&report.findings[0], "ACME-X-1 A rule", text)
    };
    for other in ["vuedoo()", "is_revue()", "vue2()"] {
        assert_eq!(advice(other), "Store it once.", "{other}");
    }
    assert_eq!(advice("import x from 'vue'"), text);
}
