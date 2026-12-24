//! The trial of the questions on every made-up app of the reviews. The answers in
//! `apps/*answers_*.txt` were given on 2026-12-24 by helpers that saw only the questions and the
//! files of the apps. Here they are read again, so the counts need no model.
//!
//! Three things must hold: no wrong difference, no fault that an answer hides, and few lines and
//! questions for each app.

use std::collections::BTreeMap;

use super::apps::{CORRECT, FAULT, HARD, ORDINARY};
use super::ends;
use crate::tool_ends::ask::answer::{parse, Answer};
use crate::tool_ends::ask::apply::{apply, Reviewed};
use crate::tool_ends::ask::{questions, Question};
use crate::tool_ends::compare::{compare, Compared};

/// The apps of the first two reviews, and those of the third, which nobody had seen when the
/// trial was made.
const SEEN: &[&str] = &[CORRECT, FAULT, ORDINARY, HARD];
const UNSEEN: &[&str] = &[include_str!("apps/unseen.txt")];
/// Those of the fourth review, which nobody had seen either, and the ones the reviewer added for
/// single points. In V01 the reviewer forgot a file, so its imports lead nowhere.
const SECOND: &[&str] = &[include_str!("apps/second_unseen.txt")];
const EXTRA: &[&str] = &[include_str!("apps/extra.txt")];

/// Every round of answers, with its apps: `##### APP QUESTION`, then the answer as it came. The
/// first round had a question without the sentence about a class that only checks the fields. The
/// first two rounds of the first set and the first three of the third review were not asked
/// whether names are converted.
const ROUNDS: [(&[&str], &str); 10] = [
    (SEEN, include_str!("apps/answers_1.txt")),
    (SEEN, include_str!("apps/answers_2.txt")),
    (SEEN, include_str!("apps/answers_3.txt")),
    (UNSEEN, include_str!("apps/unseen_answers_1.txt")),
    (UNSEEN, include_str!("apps/unseen_answers_2.txt")),
    (UNSEEN, include_str!("apps/unseen_answers_3.txt")),
    (UNSEEN, include_str!("apps/unseen_answers_4.txt")),
    (SECOND, include_str!("apps/second_unseen_answers_1.txt")),
    (SECOND, include_str!("apps/second_unseen_answers_2.txt")),
    (EXTRA, include_str!("apps/extra_answers.txt")),
];

/// What a kept answer says. The older rounds were not asked whether names are converted, and
/// gave each field the name the model has for it.
fn said(answer: &str) -> Vec<Answer> {
    if answer.contains("CONVERTED") {
        return parse(answer);
    }
    let lines = answer
        .lines()
        .map(|line| match line.starts_with("CALLED ") {
            true => format!("{line}\nNOT CONVERTED\n"),
            false => format!("{line}\n"),
        });
    parse(&lines.collect::<String>())
}

/// The tool with the fault, in each app where something is asked.
const FAULTS: &[(&str, &str)] = &[
    ("BAD 07", "get_order"),
    ("BAD 08", "cancel_order"),
    ("BAD 09", "cancel_order"),
    ("BAD 10", "get_order"),
    ("BAD 11", "get_order"),
    ("BAD 12", "askLocation"),
    ("BAD 13", "cancel_order"),
    ("BAD 14", "cancel_order"),
    ("BAD 15", "get_order"),
    ("BAD 19", "get_order"),
    ("BAD 20", "cancel_order"),
    ("BAD 23", "make_order"),
    ("BAD 26", "get_order"),
    ("BAD 27", "get_order"),
    ("BAD 29", "cancel_order"),
    ("BAD 30", "run_sql"),
    ("BAD 33", "get_order"),
    ("BAD 34", "get_order"),
    ("BAD O14", "list_slots"),
    ("BAD O28", "void_invoice"),
    ("BAD O29", "refund_payment"),
    ("BAD O32", "cancel_room"),
    ("BAD O34", "list_events"),
    ("BAD U02", "check_stock"),
    ("BAD U04", "move_guest"),
    ("BAD U06", "start_return"),
    ("BAD U08", "reschedule_visit"),
    ("BAD U10", "pause_membership"),
    ("BAD U12", "reserve_seat"),
    ("BAD U14", "set_volume"),
    ("BAD U16", "reserve_table"),
    ("BAD U18", "suggest_walk"),
    ("BAD U20", "archive_task"),
    ("BAD U22", "close_account"),
    ("BAD U24", "put_in_cart"),
    ("BAD U28", "nearest_station"),
    ("BAD U30", "water_plants"),
    ("BAD V02", "search_flights"),
    ("BAD V04", "cancel_order"),
    ("BAD V06", "create_issue"),
    ("BAD V08", "send_confirmation"),
    ("BAD V10", "get_neighborhood"),
    ("BAD V12", "contact_sales"),
    ("BAD V14", "search_faq"),
    ("BAD V16", "send_invoice"),
    ("BAD V18", "restore_backup"),
    ("BAD V20", "restart_service"),
    ("BAD V22", "pause_alarm"),
    ("BAD V24", "locate_truck"),
    ("BAD V25", "find_doctor"),
    ("BAD V27", "open_claim"),
    ("BAD X1", "restart"),
    ("BAD Y3", "open_claim"),
];

struct App {
    /// `GOOD 05`, `BAD O28`.
    key: String,
    group: &'static str,
    asked: Vec<Question>,
    texts: Vec<String>,
    first: Compared,
    after: Reviewed,
    files: Vec<(String, String)>,
}

fn tried((all, answers): (&[&'static str], &'static str)) -> Vec<App> {
    let answers: BTreeMap<&str, &str> = answers
        .split("##### ")
        .skip(1)
        .map(|one| one.split_once('\n').unwrap())
        .collect();
    let apps = all.iter().flat_map(|text| text.split("\n=== "));
    apps.map(|app| {
        let (title, body) = app.split_once('\n').unwrap();
        let title = title.trim_start_matches("=== ");
        let key = title.split(' ').take(2).collect::<Vec<_>>().join(" ");
        let files: Vec<(&str, &str)> = body
            .split("--- ")
            .skip(1)
            .map(|file| file.split_once('\n').unwrap())
            .collect();
        let ends = ends(&files);
        let first = compare(&ends);
        let asked = questions(&ends, &first);
        let answered: Vec<_> = asked
            .iter()
            .enumerate()
            .map(|(i, question)| {
                let answer = answers.get(format!("{key} {i}").as_str());
                (question.clone(), said(answer.unwrap_or(&"")))
            })
            .collect();
        let owned: Vec<(String, String)> = files
            .iter()
            .map(|(path, source)| ((*path).to_string(), (*source).to_string()))
            .collect();
        let after = apply(&ends, &first, &owned, &answered);
        let kinds = [
            "GOOD O", "BAD O", "GOOD H", "GOOD U", "BAD U", "GOOD V", "BAD V", "GOOD X", "BAD X",
            "GOOD Y", "BAD Y", "GOOD", "BAD",
        ];
        let groups = [
            "ordinary good",
            "ordinary bad",
            "hard",
            "unseen good",
            "unseen bad",
            "second good",
            "second bad",
            "extra good",
            "extra bad",
            "extra good",
            "extra bad",
            "first good",
            "first bad",
        ];
        let kind = kinds.iter().position(|kind| key.starts_with(kind)).unwrap();
        App {
            group: groups[kind],
            key,
            texts: asked.iter().map(|q| q.text(&ends)).collect(),
            asked,
            first,
            after,
            files: owned,
        }
    })
    .collect()
}

/// What is left for each group of apps: apps with a difference, apps with any other line, apps
/// with none, and how many lines there are in all.
fn counted(apps: &[App], group: &str, of: impl Fn(&App) -> Compared) -> [usize; 4] {
    let mut said = [0; 4];
    for app in apps.iter().filter(|app| app.group == group) {
        let found = of(app);
        let lines = found.lines().len();
        let place = match (found.differences.is_empty(), lines) {
            (false, _) => 0,
            (true, 0) => 2,
            _ => 1,
        };
        said[place] += 1;
        said[3] += lines;
    }
    said
}

#[test]
fn no_answer_makes_a_wrong_difference() {
    let wrong: Vec<_> = ROUNDS
        .into_iter()
        .flat_map(tried)
        .filter(|app| app.key.starts_with("GOOD"))
        .filter(|app| {
            let found = &app.after.compared;
            !found.differences.is_empty() || !found.held.is_empty()
        })
        .map(|app| (app.key, app.after.compared.lines()))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Whether a line is left about the tool with the fault. Where nothing is asked, the readers
/// already said it.
fn is_said(app: &App) -> bool {
    let lines = app.after.compared.lines();
    if app.asked.is_empty() {
        return lines == app.first.lines();
    }
    let (_, tool) = FAULTS.iter().find(|(key, _)| *key == app.key).unwrap();
    let is_about =
        |line: &String| line.contains(&format!("`{tool}`")) || line.starts_with("Not read");
    lines.iter().any(is_about)
}

#[test]
fn no_answer_hides_a_fault() {
    let apps = ROUNDS.into_iter().flat_map(tried);
    let faulty = apps.filter(|app| app.key.starts_with("BAD"));
    let hidden: Vec<String> = faulty.filter(|app| !is_said(app)).map(|a| a.key).collect();
    assert!(hidden.is_empty(), "{hidden:?}");
}

/// Answers written by hand that say of an app with a fault that all is right. One is still
/// believed: `sendInvoice` is taken for `send_invoice`, as an app may convert the name.
#[test]
fn wrong_answers_are_not_believed() {
    let answers = include_str!("apps/wrong_answers.txt");
    let asked = tried((SECOND, answers)).into_iter();
    let given = asked.filter(|app| answers.contains(&format!("##### {} 0", app.key)));
    let (said, hidden): (Vec<App>, Vec<App>) = given.partition(is_said);
    assert_eq!(said.len(), 4);
    let hidden: Vec<String> = hidden.into_iter().map(|app| app.key).collect();
    assert_eq!(hidden, ["BAD V16"]);
}

const GROUPS: [&str; 11] = [
    "first good",
    "first bad",
    "ordinary good",
    "ordinary bad",
    "hard",
    "unseen good",
    "unseen bad",
    "second good",
    "second bad",
    "extra good",
    "extra bad",
];

/// For each group: apps with a difference, with other lines only, with none, and all lines.
fn counts(apps: &[App], of: fn(&App) -> Compared) -> Vec<[usize; 4]> {
    let all = GROUPS.iter().map(|group| counted(apps, group, of));
    all.filter(|said| *said != [0; 4]).collect()
}

/// Before the answers, for each set of apps.
const BEFORE: [&[[usize; 4]]; 4] = [
    &[
        [0, 29, 13, 40],
        [13, 23, 0, 48],
        [0, 5, 12, 10],
        [12, 5, 0, 21],
        [0, 21, 11, 25],
    ],
    &[[0, 14, 1, 31], [1, 14, 0, 30]],
    &[[0, 12, 2, 27], [4, 10, 0, 24]],
    &[[0, 3, 0, 6], [0, 2, 0, 4]],
];
/// With the answers of each round.
const AFTER: [&[[usize; 4]]; 10] = [
    &[
        [0, 9, 33, 11],
        [18, 18, 0, 44],
        [0, 0, 17, 0],
        [12, 5, 0, 17],
        [0, 6, 26, 6],
    ],
    &[
        [0, 10, 32, 13],
        [18, 18, 0, 44],
        [0, 0, 17, 0],
        [13, 4, 0, 17],
        [0, 6, 26, 6],
    ],
    &[
        [0, 6, 36, 8],
        [19, 17, 0, 44],
        [0, 0, 17, 0],
        [13, 4, 0, 17],
        [0, 5, 27, 5],
    ],
    &[[0, 3, 12, 6], [7, 8, 0, 17]],
    &[[0, 4, 11, 9], [6, 9, 0, 18]],
    &[[0, 4, 11, 9], [7, 8, 0, 17]],
    &[[0, 2, 13, 2], [7, 8, 0, 17]],
    &[[0, 3, 11, 10], [5, 9, 0, 17]],
    &[[0, 3, 11, 10], [5, 9, 0, 17]],
    &[[0, 0, 3, 0], [0, 2, 0, 2]],
];

#[test]
fn few_lines_and_questions_are_left_for_each_app() {
    for (n, round) in ROUNDS.into_iter().enumerate() {
        let apps = tried(round);
        let (set, questions) = match n {
            0..3 => (0, 82),
            3..7 => (1, 32),
            7..9 => (2, 26),
            _ => (3, 5),
        };
        assert_eq!(counts(&apps, |app| app.first.clone()), BEFORE[set]);
        let after = AFTER[n];
        assert_eq!(counts(&apps, |app| app.after.compared.clone()), after);
        let asked: usize = apps.iter().map(|app| app.asked.len()).sum();
        assert_eq!(asked, questions);
        // These rounds have the question as it is now.
        for app in &apps {
            assert!(app.asked.len() <= 2, "{}", app.key);
            let left = app.after.compared.lines().len();
            let is_ordinary = matches!(app.group, "ordinary good" | "unseen good");
            if is_ordinary && matches!(n, 2 | 6) {
                assert!(left <= 1, "{}", app.key);
            }
        }
    }
}

/// Writes the questions and files for a new round, in an order that says nothing about the app:
/// `TRIAL=<folder> cargo test -p camerata-checks --lib write_the_questions -- --ignored`.
#[test]
#[ignore = "writes files, for a new round of answers"]
fn write_the_questions() {
    let folder = std::path::PathBuf::from(std::env::var("TRIAL").unwrap());
    let mut index = String::new();
    let mut count = 0;
    for app in ROUNDS[2..4].iter().copied().flat_map(tried) {
        for (i, text) in app.texts.iter().enumerate() {
            let id = format!("q{}", (count * 37) % 211 + 100);
            count += 1;
            let one = folder.join("questions").join(&id);
            std::fs::create_dir_all(&one).unwrap();
            std::fs::write(one.join("question.txt"), text).unwrap();
            for (path, source) in &app.files {
                let path = one.join("app").join(path);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, source).unwrap();
            }
            index.push_str(&format!("{id}\t{} {i}\n", app.key));
        }
    }
    assert!(count < 211, "the numbers would repeat");
    std::fs::write(folder.join("index.txt"), index).unwrap();
}
