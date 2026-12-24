//! The trial of the questions on every made-up app of both reviews. The answers in
//! `apps/answers.txt` were given once, on 2026-12-24, by helpers that saw only the questions and
//! the files of the apps. Here they are read again, so the counts need no model.
//!
//! Three things must hold: no wrong difference, no fault that an answer hides, and few lines and
//! questions for each app.

use std::collections::BTreeMap;

use super::apps::{CORRECT, FAULT, HARD, ORDINARY};
use super::ends;
use crate::tool_ends::ask::answer::parse;
use crate::tool_ends::ask::apply::{apply, Reviewed};
use crate::tool_ends::ask::{questions, Question};
use crate::tool_ends::compare::{compare, Compared};

/// `##### APP QUESTION`, then the answer as it came. The first round had a question without the
/// sentence about a class that only checks the fields, and one of its answers hid the fault of
/// O34. The second round has the text as it is now.
const ROUNDS: [&str; 2] = [
    include_str!("apps/answers_1.txt"),
    include_str!("apps/answers_2.txt"),
];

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

fn tried(round: &'static str) -> Vec<App> {
    let answers: BTreeMap<&str, &str> = round
        .split("##### ")
        .skip(1)
        .map(|one| one.split_once('\n').unwrap())
        .collect();
    let all = [CORRECT, FAULT, ORDINARY, HARD];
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
                (question.clone(), parse(answer.unwrap_or(&"")))
            })
            .collect();
        let owned: Vec<(String, String)> = files
            .iter()
            .map(|(path, source)| ((*path).to_string(), (*source).to_string()))
            .collect();
        let after = apply(&ends, &first, &owned, &answered);
        let kinds = ["GOOD O", "BAD O", "GOOD H", "GOOD", "BAD"];
        let groups = [
            "ordinary good",
            "ordinary bad",
            "hard",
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

#[test]
fn no_answer_hides_a_fault() {
    let mut hidden = Vec::new();
    let mut asked = 0;
    for app in ROUNDS
        .into_iter()
        .flat_map(tried)
        .filter(|app| app.key.starts_with("BAD"))
    {
        let lines = app.after.compared.lines();
        if app.asked.is_empty() {
            assert_eq!(lines, app.first.lines(), "{}", app.key);
            continue;
        }
        asked += 1;
        let (_, tool) = FAULTS.iter().find(|(key, _)| *key == app.key).unwrap();
        let is_said =
            |line: &String| line.contains(&format!("`{tool}`")) || line.starts_with("Not read");
        if !lines.iter().any(is_said) {
            hidden.push(app.key.clone());
        }
    }
    assert_eq!(asked, 2 * FAULTS.len());
    assert!(hidden.is_empty(), "{hidden:?}");
}

#[test]
fn few_lines_and_questions_are_left_for_each_app() {
    let groups = [
        "first good",
        "first bad",
        "ordinary good",
        "ordinary bad",
        "hard",
    ];
    let counts =
        |apps: &[App], of: fn(&App) -> Compared| groups.map(|group| counted(apps, group, of));
    // Apps with a difference, with other lines only, with none, and all lines.
    let before = [
        [0, 29, 13, 40],
        [13, 23, 0, 48],
        [0, 5, 12, 10],
        [12, 5, 0, 21],
        [0, 21, 11, 25],
    ];
    let after = [
        [
            [0, 6, 36, 7],
            [19, 17, 0, 44],
            [0, 0, 17, 0],
            [12, 5, 0, 17],
            [0, 5, 27, 5],
        ],
        [
            [0, 7, 35, 8],
            [19, 17, 0, 44],
            [0, 0, 17, 0],
            [13, 4, 0, 17],
            [0, 5, 27, 5],
        ],
    ];
    for (round, after) in ROUNDS.into_iter().zip(after) {
        let apps = tried(round);
        assert_eq!(counts(&apps, |app| app.first.clone()), before);
        assert_eq!(counts(&apps, |app| app.after.compared.clone()), after);
        for app in &apps {
            assert!(app.asked.len() <= 2, "{}", app.key);
            let lines = app.after.compared.lines();
            let open = lines.iter().filter(|line| line.starts_with("Can't tell"));
            if app.group.starts_with("ordinary") {
                assert!(open.count() <= 1, "{}", app.key);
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
    for app in tried(ROUNDS[1]) {
        for (i, text) in app.texts.iter().enumerate() {
            let id = format!("q{}", (count * 37) % 101 + 100);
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
    assert!(count < 101, "the numbers would repeat");
    std::fs::write(folder.join("index.txt"), index).unwrap();
}
