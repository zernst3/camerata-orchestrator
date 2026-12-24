//! The made-up apps of the first review (`docs/review-probes/1808/` on its own branch): 42 correct
//! ones and 36 with a fault, most of them chosen at weak spots. Two things must hold: no
//! difference in a correct app, and at least one line about every app with a fault.

use super::ends;
use crate::tool_ends::compare::{compare, Compared};

const CORRECT: &str = include_str!("apps/correct.txt");
const FAULT: &str = include_str!("apps/fault.txt");
const SENTENCES: &str = include_str!("apps/sentences.txt");

/// The apps of one file: `=== TITLE`, then `--- path` before each of its files.
fn apps(text: &'static str) -> Vec<(&'static str, Compared)> {
    let app = |app: &'static str| {
        let (title, body) = app.split_once('\n').unwrap();
        let files: Vec<(&str, &str)> = body
            .split("--- ")
            .skip(1)
            .map(|file| file.split_once('\n').unwrap())
            .collect();
        (title.trim_start_matches("=== "), compare(&ends(&files)))
    };
    text.split("\n=== ").map(app).collect()
}

#[test]
fn no_correct_app_gets_a_difference() {
    let apps = apps(CORRECT);
    assert_eq!(apps.len(), 42);
    let wrong: Vec<_> = apps
        .iter()
        .filter(|(_, found)| !found.differences.is_empty())
        .map(|(title, found)| (title, found.lines()))
        .collect();
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}

#[test]
fn nothing_is_missed_without_a_word_in_an_app_with_a_fault() {
    let apps = apps(FAULT);
    assert_eq!(apps.len(), 36);
    let missed: Vec<_> = apps
        .iter()
        .filter(|(_, found)| found.lines().is_empty())
        .map(|(title, _)| title)
        .collect();
    assert!(missed.is_empty(), "{} missed: {missed:#?}", missed.len());
}

#[test]
fn the_reader_is_told_what_stands_where() {
    let apps = apps(SENTENCES);
    let lines: Vec<Vec<String>> = apps.iter().map(|(_, found)| found.lines()).collect();
    // The branch stands there, so nobody says that no code was found.
    assert_eq!(
        lines[0],
        ["Can't tell whether both ends of `get_order` (agent.ts:5) say the same: the arguments go to `camelizeKeys`, which is not read, in agent.ts:10."]
    );
    // A lookup in another service says nothing about this one.
    assert_eq!(
        lines[1],
        ["`cancel_order` is described in shop/agent.ts:4 and nothing runs it. shop/agent.ts:7 runs another tool of its list."]
    );
}

/// Each app counts once, for the strongest thing that is said about it.
#[test]
fn what_is_said_about_the_apps_is_counted() {
    let count = |text| {
        let mut said = [0; 4];
        for (_, found) in apps(text) {
            let which = [
                !found.differences.is_empty(),
                !found.held.is_empty(),
                !found.lines().is_empty(),
                true,
            ];
            said[which.iter().position(|is| *is).unwrap()] += 1;
        }
        said
    };
    // Certain, for a person to decide, "can't tell" or "not read", nothing.
    assert_eq!(count(CORRECT), [0, 0, 29, 13]);
    assert_eq!(count(FAULT), [13, 2, 21, 0]);
}
