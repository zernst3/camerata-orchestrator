//! The small apps of the independent reviews (#1808), made up at weak spots. `GOOD` is a correct
//! app, `BAD` one with a fault, `UNSURE` one that may be either.

use super::{compared, lines};
use crate::schedule_ends::tests as schedules;

fn apps(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    format!("\n{text}")
        .split("\n=== ")
        .skip(1)
        .map(|app| {
            let (name, body) = app.split_once('\n').unwrap();
            let files = format!("\n{body}")
                .split("\n--- ")
                .skip(1)
                .map(|f| {
                    let (path, code) = f.split_once('\n').unwrap();
                    (path.to_string(), code.to_string())
                })
                .collect();
            (name.to_string(), files)
        })
        .collect()
}

/// What one list of apps gives. How often "can't tell" is said is part of it, and how much a person
/// has to read: a check that says it about nearly everything has no value.
#[derive(Debug, Default, PartialEq, Eq)]
struct Count {
    /// Settings of the correct apps: names, agree, set by a tool, not needed, held for a person,
    /// can't tell, not stated.
    settings: [usize; 7],
    /// Schedules of the correct apps: calls, agree, differences, can't tell.
    schedules: [usize; 4],
    /// Apps with a fault: a difference, only a note, nothing at all.
    faults: [usize; 3],
    /// Lines to read, differences and notes together: all correct apps, the longest of them, all
    /// apps with a fault, the longest of them.
    lines: [usize; 4],
}

fn add<const N: usize>(sums: &mut [usize; N], more: [usize; N]) {
    for (sum, more) in sums.iter_mut().zip(more) {
        *sum += more;
    }
}

fn count(text: &str) -> Count {
    let mut count = Count::default();
    for (name, files) in apps(text) {
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, code)| (path.as_str(), code.as_str()))
            .collect();
        let one = compared(&files);
        let two = schedules::compared(&files);
        assert!(one.other_names.iter().all(|o| o.is_held()), "{name}");
        let mut notes = one.notes();
        notes.extend(two.notes());
        println!(
            "{name}\n    {:?}\n    {:?}",
            lines(&one),
            schedules::lines(&two)
        );
        for note in &notes {
            println!("    note: {} ({})", note.cause, note.count);
        }
        let differences = one.other_names.len() + two.differences.len();
        let read = differences + notes.len();
        if name.starts_with("GOOD") {
            add(
                &mut count.settings,
                [
                    one.names,
                    one.agree,
                    one.given,
                    one.not_needed,
                    one.other_names.len(),
                    one.not_compared.len(),
                    one.not_stated,
                ],
            );
            let (wrong, open) = (two.differences.len(), two.not_compared.len());
            add(&mut count.schedules, [two.calls, two.agree, wrong, open]);
            count.lines[0] += read;
            count.lines[1] = count.lines[1].max(read);
        } else if name.starts_with("BAD") {
            let how = match (differences, read) {
                (_, 0) => 2,
                (0, _) => 1,
                _ => 0,
            };
            count.faults[how] += 1;
            count.lines[2] += read;
            count.lines[3] = count.lines[3].max(read);
        }
    }
    count
}

#[test]
fn no_correct_app_gets_a_certain_difference_and_no_fault_passes_without_a_word() {
    let expected = |settings, schedules, faults, lines| Count {
        settings,
        schedules,
        faults,
        lines,
    };
    for (text, expected) in [
        (
            include_str!("probes/first.txt"),
            expected(
                [42, 34, 0, 1, 0, 7, 0],
                [9, 7, 0, 2],
                [5, 11, 0],
                [13, 2, 22, 3],
            ),
        ),
        (
            include_str!("probes/first-more.txt"),
            expected(
                [15, 10, 0, 0, 1, 4, 0],
                [3, 0, 0, 3],
                [1, 1, 0],
                [7, 2, 2, 1],
            ),
        ),
        (
            include_str!("probes/second-settings.txt"),
            expected([27, 16, 0, 0, 7, 2, 2], [0; 4], [4, 4, 0], [14, 2, 11, 3]),
        ),
        (
            include_str!("probes/second-schedules.txt"),
            expected([0; 7], [19, 10, 0, 9], [3, 6, 0], [9, 1, 9, 1]),
        ),
        (
            include_str!("probes/third-settings.txt"),
            // E09 reads a name of Vercel, and no file shows that the app runs there.
            expected([51, 35, 4, 8, 0, 2, 2], [0; 4], [4, 2, 0], [9, 2, 7, 2]),
        ),
        (
            include_str!("probes/third-schedules.txt"),
            expected(
                [9, 0, 0, 0, 0, 0, 9],
                [17, 17, 0, 0],
                [6, 0, 0],
                [3, 1, 6, 1],
            ),
        ),
        // Here only the sentence of a held row is in question.
        (
            include_str!("probes/third-sentences.txt"),
            expected([5, 0, 0, 0, 2, 3, 0], [0; 4], [0; 3], [8, 3, 0, 0]),
        ),
        (
            include_str!("probes/last-apps.txt"),
            expected(
                [17, 9, 2, 5, 1, 0, 0],
                [13, 12, 0, 1],
                [6, 7, 0],
                [5, 2, 14, 2],
            ),
        ),
        (
            include_str!("probes/last-more.txt"),
            expected([0; 7], [0; 4], [2, 12, 0], [0, 0, 14, 1]),
        ),
        (
            include_str!("probes/last-breaks.txt"),
            expected([0; 7], [1, 0, 0, 1], [0, 1, 0], [1, 1, 1, 1]),
        ),
        (
            include_str!("probes/final-apps.txt"),
            expected([0; 7], [1, 1, 0, 0], [1, 8, 0], [0, 0, 10, 2]),
        ),
        (
            include_str!("probes/final-variants.txt"),
            expected([0; 7], [0; 4], [2, 9, 0], [0, 0, 13, 2]),
        ),
        // Correct apps with several hosts: a setting that one of them may not get is a note.
        (
            include_str!("probes/own-hosts.txt"),
            expected([20, 7, 1, 1, 0, 11, 0], [2, 2, 0, 0], [0; 3], [7, 2, 0, 0]),
        ),
    ] {
        assert_eq!(count(text), expected);
    }
}
