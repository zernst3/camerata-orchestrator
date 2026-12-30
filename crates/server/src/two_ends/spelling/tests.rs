//! What a row says of the places that could change how a name is written.

use super::*;

fn list(n: usize) -> Vec<String> {
    (1..=n).map(|n| format!("place {n}")).collect()
}

fn words(read: usize, not_read: usize, more: usize) -> String {
    let held = Held {
        read: list(read),
        not_read: list(not_read),
        more,
        changed_at: Vec::new(),
    };
    held.in_words("Both sides")
}

/// What was not read is always said, also when no place of it has a name.
#[test]
fn a_row_never_hides_that_a_place_was_not_read() {
    const NONE: &str = "No place that could change the spelling was found.";
    assert_eq!(words(0, 0, 0), format!("Both sides were read. {NONE}"));
    let all_read = words(2, 0, 0);
    assert!(!all_read.contains(NONE), "{all_read}");
    assert!(!all_read.contains("were not read"), "{all_read}");
    assert!(
        all_read.contains("were read: place 1; place 2."),
        "{all_read}"
    );
    let one_left = words(1, 0, 1);
    assert!(one_left.contains("were not read: 1 more."), "{one_left}");
    let left = words(0, 9, 3);
    assert!(!left.contains(NONE), "{left}");
    assert!(left.contains("place 8; and 4 more."), "{left}");
}

/// Of several differences one read a place that another did not: together it was read.
#[test]
fn what_one_difference_read_counts_for_the_row_about_all() {
    let one = Held {
        read: vec!["a".to_string()],
        not_read: vec!["b".to_string()],
        more: 2,
        changed_at: Vec::new(),
    };
    let other = Held {
        read: vec!["b".to_string()],
        not_read: vec!["a".to_string(), "c".to_string()],
        more: 5,
        changed_at: Vec::new(),
    };
    let all = Held::of_all([&one, &other]);
    assert_eq!(all.read, ["a", "b"]);
    assert_eq!(all.not_read, ["c"]);
    assert_eq!(all.more, 5);
}

#[test]
fn a_place_found_twice_is_looked_at_once() {
    let spot = |line| Spot {
        path: "1-web/a.ts".to_string(),
        line,
        shown: format!("line {line}"),
    };
    let found = Spelling::new(vec![spot(1), spot(2), spot(1)], None);
    assert_eq!((found.places.len(), found.more), (2, 0));
    let many = Spelling::new((1..=MOST_PLACES + 3).map(spot).collect(), None);
    assert_eq!((many.places.len(), many.more), (MOST_PLACES, 3));
}

/// The row lists at most so many places, and says how many it leaves out.
#[test]
fn a_row_says_how_many_places_it_does_not_list() {
    const STEP: Step = Step {
        rule: "ARCH-TEST-ENDS-1",
        checkpoint: "test",
        with: "its store",
        brief: "",
        stage: "test",
        added: "",
        one_cause: "One cause.",
    };
    let text = |n: usize| {
        let all: Vec<Spelled> = (1..=n)
            .map(|line| Spelled {
                call: "`read`".to_string(),
                line,
                names: "`a` and `b`".to_string(),
                there: String::new(),
            })
            .collect();
        in_one_row(&all, &STEP, "columns", "", "")
    };
    let whole = text(MOST_LISTED);
    assert!(
        whole.contains(&format!("in {MOST_LISTED} places")),
        "{whole}"
    );
    assert!(!whole.contains("more"), "{whole}");
    let cut = text(MOST_LISTED + 2);
    assert!(
        cut.contains("- and 2 more, which the saved report lists\n"),
        "{cut}"
    );
    assert_eq!(cut.matches("`read`, line").count(), MOST_LISTED);
}
