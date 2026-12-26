//! The apps of the last look at this comparison, all made up: `GOOD` ones are correct and `BAD`
//! ones have a fault. Each has its counts, so that a change that opens or closes one is seen.

use super::{repo, Seen};
use crate::message_ends::notes;

const APPS: [&str; 4] = [
    include_str!("last_look/apps.txt"),
    include_str!("last_look/more.txt"),
    include_str!("last_look/python-names.txt"),
    include_str!("last_look/breaks.txt"),
];

struct App<'t> {
    id: &'t str,
    is_good: bool,
    files: Vec<(&'t str, &'t str)>,
}

fn apps() -> Vec<App<'static>> {
    let all = APPS.iter().flat_map(|text| text.split("\n=== ").skip(1));
    all.map(|app| {
        let (title, files) = app.split_once('\n').expect("a title");
        let mut words = title.split(' ');
        let files = files.strip_prefix("--- ").expect("a first file");
        App {
            is_good: words.next() == Some("GOOD"),
            id: words.next().expect("a number"),
            files: files
                .split("\n--- ")
                .map(|file| file.split_once('\n').expect("a path"))
                .collect(),
        }
    })
    .collect()
}

/// Differences, messages that nobody can tell about, and notes.
fn counts(seen: &Seen) -> [usize; 3] {
    [
        seen.differences().len(),
        seen.not_compared().len(),
        notes(&seen.lists, &seen.found).len(),
    ]
}

/// The apps with nothing to read at all aren't listed.
const COUNTS: &[(&str, [usize; 3])] = &[
    ("G05", [0, 3, 1]),
    ("G06", [0, 5, 1]),
    ("G07", [0, 1, 1]),
    ("G09", [0, 3, 1]),
    ("G10", [0, 1, 1]),
    ("G11", [0, 2, 2]),
    ("G12", [0, 3, 1]),
    ("G14", [0, 1, 1]),
    ("G15", [0, 1, 1]),
    ("G18", [0, 2, 1]),
    ("G30", [2, 0, 0]),
    ("G31", [1, 1, 1]),
    ("G32", [1, 0, 0]),
    ("G33", [2, 0, 0]),
    ("G34", [0, 3, 1]),
    ("G35", [1, 0, 0]),
    ("G36", [1, 0, 0]),
    ("G37", [2, 0, 0]),
    ("H01", [0, 6, 1]),
    ("H02", [0, 5, 1]),
    ("H03", [0, 8, 1]),
    ("H04", [0, 2, 1]),
    ("H05", [0, 1, 1]),
    ("H06", [0, 4, 1]),
    ("H20", [2, 0, 0]),
    ("H21", [2, 0, 0]),
    ("H22", [2, 0, 0]),
    ("H23", [2, 0, 0]),
    ("H24", [2, 0, 0]),
    ("H25", [1, 0, 0]),
    ("H30", [0, 2, 1]),
    ("H31", [0, 3, 1]),
    ("H32", [0, 3, 1]),
    ("H33", [0, 2, 1]),
    ("H34", [1, 2, 1]),
    ("H35", [0, 2, 1]),
    ("P3", [0, 1, 1]),
    ("P6", [0, 2, 1]),
];

#[test]
fn no_correct_app_has_a_difference_and_no_fault_is_silent() {
    let mut found = Vec::new();
    for app in apps() {
        let counts = counts(&repo(&app.files));
        match app.is_good {
            true => assert_eq!(counts[0], 0, "{}: a wrong difference", app.id),
            false => assert_ne!(counts, [0; 3], "{}: a silent fault", app.id),
        }
        if counts != [0; 3] {
            found.push((app.id, counts));
        }
    }
    assert_eq!(found, COUNTS);
}
