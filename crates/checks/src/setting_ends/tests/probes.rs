//! The small apps of the two independent reviews (#1808), made up at weak spots. `GOOD` is a correct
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

/// What one list of apps gives. How often "can't tell" is said is part of it: said about nearly
/// everything, the comparison has no value.
#[derive(Debug, Default, PartialEq, Eq)]
struct Count {
    /// Settings of the correct apps: names, agree, held for a person, can't tell, not stated.
    settings: [usize; 5],
    /// Schedules of the correct apps: calls, agree, differences, can't tell.
    schedules: [usize; 4],
    /// Apps with a fault: a difference, only something open, nothing at all.
    faults: [usize; 3],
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
        println!(
            "{name}\n    {:?}\n    {:?}",
            lines(&one),
            schedules::lines(&two)
        );
        let differences = one.other_names.len() + two.differences.len();
        let open = one.not_compared.len()
            + one.not_read.len()
            + one.set_and_not_used.len()
            + two.not_compared.len()
            + two.not_read.len();
        if name.starts_with("GOOD") {
            let held = one.other_names.len();
            let unsure = one.not_compared.len();
            add(
                &mut count.settings,
                [one.names, one.agree, held, unsure, one.not_stated],
            );
            let unsure = two.not_compared.len();
            add(
                &mut count.schedules,
                [two.calls, two.agree, two.differences.len(), unsure],
            );
        } else if name.starts_with("BAD") {
            let silent = differences + open == 0;
            add(
                &mut count.faults,
                [
                    usize::from(differences > 0),
                    usize::from(differences == 0 && !silent),
                    usize::from(silent),
                ],
            );
        }
    }
    count
}

#[test]
fn no_correct_app_gets_a_certain_difference_and_no_fault_passes_without_a_word() {
    for (text, settings, schedules, faults) in [
        (
            include_str!("probes/first.txt"),
            [42, 34, 0, 8, 0],
            [9, 6, 0, 3],
            [4, 12, 0],
        ),
        (
            include_str!("probes/first-more.txt"),
            [15, 10, 0, 5, 0],
            [3, 0, 0, 3],
            [1, 1, 0],
        ),
        (
            include_str!("probes/second-settings.txt"),
            [27, 16, 7, 2, 2],
            [0; 4],
            [4, 4, 0],
        ),
        (
            include_str!("probes/second-schedules.txt"),
            [0; 5],
            [19, 10, 0, 9],
            [3, 6, 0],
        ),
    ] {
        let expected = Count {
            settings,
            schedules,
            faults,
        };
        assert_eq!(count(text), expected);
    }
}
