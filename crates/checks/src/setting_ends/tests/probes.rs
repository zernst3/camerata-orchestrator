//! The small apps of the independent reviews (#1808), made up at weak spots. `GOOD` is a correct
//! app, `BAD` one with a fault, `UNSURE` one that may be either.

use super::{compared, lines};
use crate::ends_shared::made_up_apps;
use crate::schedule_ends::tests as schedules;

fn apps(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    let owned = |(a, b): (&str, &str)| (a.to_string(), b.to_string());
    let all = made_up_apps(text).into_iter();
    all.map(|(name, files)| (name.to_string(), files.into_iter().map(owned).collect()))
        .collect()
}

/// What one list of apps gives. How often "can't tell" is said is part of it, and how much a person
/// has to read: a check that says it about nearly everything has no value.
#[derive(Debug, Default, PartialEq, Eq)]
struct Count {
    /// Settings of the correct apps: names, agree, set by a tool, not needed, held for a person,
    /// can't tell, not stated, left out of the example file.
    settings: [usize; 8],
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
        // A correct app has at most a row that waits for a person.
        let is_certain = one.other_names.iter().any(|o| !o.is_held())
            || !one.missing.is_empty()
            || two.starts.rows() > 0;
        assert!(!is_certain || !name.starts_with("GOOD"), "{name}");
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
        let differences =
            one.other_names.len() + one.missing.len() + two.differences.len() + two.starts.rows();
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
                    one.left_out.len(),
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
                [45, 36, 0, 1, 0, 0, 0, 8],
                [9, 7, 0, 2],
                [7, 9, 0],
                [15, 2, 23, 3],
            ),
        ),
        (
            include_str!("probes/first-more.txt"),
            expected(
                [15, 10, 0, 0, 1, 0, 0, 4],
                [3, 0, 0, 3],
                [2, 0, 0],
                [7, 2, 2, 1],
            ),
        ),
        (
            include_str!("probes/second-settings.txt"),
            expected(
                [28, 17, 0, 0, 4, 3, 2, 2],
                [0; 4],
                [5, 3, 0],
                [17, 3, 10, 2],
            ),
        ),
        (
            include_str!("probes/second-schedules.txt"),
            expected([0; 8], [19, 10, 0, 9], [3, 6, 0], [9, 1, 9, 1]),
        ),
        (
            include_str!("probes/third-settings.txt"),
            // E09 reads a name of Vercel, and no file shows that the app runs there.
            expected([66, 49, 4, 9, 0, 0, 2, 2], [0; 4], [5, 1, 0], [11, 2, 6, 1]),
        ),
        (
            include_str!("probes/third-schedules.txt"),
            expected(
                [9, 0, 0, 0, 0, 0, 9, 0],
                [17, 17, 0, 0],
                [6, 0, 0],
                [3, 1, 6, 1],
            ),
        ),
        // Here only the sentence of a row is in question.
        (
            include_str!("probes/third-sentences.txt"),
            expected([5, 1, 0, 0, 1, 2, 0, 1], [0; 4], [1, 0, 0], [6, 3, 1, 1]),
        ),
        (
            include_str!("probes/last-apps.txt"),
            expected(
                [17, 9, 2, 4, 1, 1, 0, 0],
                [13, 12, 0, 1],
                [6, 7, 0],
                [9, 2, 15, 3],
            ),
        ),
        (
            include_str!("probes/last-more.txt"),
            expected([0; 8], [0; 4], [3, 11, 0], [0, 0, 15, 2]),
        ),
        (
            include_str!("probes/last-breaks.txt"),
            expected([0; 8], [1, 0, 0, 1], [1, 0, 0], [1, 1, 1, 1]),
        ),
        (
            include_str!("probes/final-apps.txt"),
            expected([0; 8], [1, 1, 0, 0], [1, 8, 0], [0, 0, 11, 2]),
        ),
        (
            include_str!("probes/final-variants.txt"),
            expected([0; 8], [0; 4], [2, 9, 0], [0, 0, 14, 2]),
        ),
        // Correct apps with several hosts: a setting that one of them may not get is a note.
        (
            include_str!("probes/own-hosts.txt"),
            expected(
                [20, 7, 1, 1, 0, 0, 0, 11],
                [2, 2, 0, 0],
                [0; 3],
                [8, 2, 0, 0],
            ),
        ),
    ] {
        assert_eq!(count(text), expected);
    }
}
