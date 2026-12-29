//! What the finder wrote about one place stays with the row of that place through the last merge of
//! the inspection and through "Rescan changes" (`CAMERATA_FEATURE_TEXT_PER_PLACE`), also where the
//! places of a problem have the same line of code or are named twice.

use super::text_per_place::{at, switched, with_places};
use super::*;
use crate::ai_audit::agent_finder::reply::{
    FINDER_FIX_CAPTURE, FINDER_PIECE_CAPTURE, FINDER_PLACE_CAPTURE, FINDER_PROBLEM_CAPTURE,
    FINDER_SURE_CAPTURE, FINDER_UNSURE_WHY_CAPTURE,
};
use crate::ai_audit::carried_severity::settle_kept_rows;
use crate::ai_audit::finding_headline;
use crate::onboard::{merged_as_in_an_inspection, Finding};
use crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE;

const APP: &str = "src/rooms.rs";
const SAVE: &str = "save(row);";

/// A file of 24 lines with the same line of code at each of `lines`.
fn files(lines: &[usize]) -> Vec<(String, String)> {
    let text: String = (1..=24)
        .map(|n| match lines.contains(&n) {
            true => format!("    {SAVE}\n"),
            false => format!("fn step_{n}() {{ go({n}); }}\n"),
        })
        .collect();
    vec![(APP.to_string(), text)]
}

/// The rows of the finder and its notes.
async fn found(problem: Value, lines: &[usize], on: bool) -> (Vec<Finding>, Vec<String>) {
    let script = full_script(
        &[(APP, 24)],
        vec![problem],
        vec![],
        vec![
            answer_clean("ARCH-ONE-1", APP, 1),
            answer_clean("SEC-TWO-1", APP, 1),
        ],
    );
    let agent = ScriptedAgent::new(script);
    let (rows, _, _, failed, _, extras) =
        run_with(&agent, &files(lines), &rules(), &corpus(), &switched(on)).await;
    assert!(failed.is_empty(), "{failed:?}");
    (rows, extras.notes)
}

/// The rows as the report has them, and as a rescan keeps them.
async fn reported(problem: Value, lines: &[usize], on: bool) -> [Vec<Finding>; 2] {
    let (rows, _) = found(problem, lines, on).await;
    let merged = merged_as_in_an_inspection(rows, &files(lines));
    let mut kept = merged.clone();
    settle_kept_rows(&mut kept, Some(&corpus()), &[]);
    [merged, kept]
}

fn main_at(line: usize, severity: &str, title: &str, what: &str) -> Value {
    let mut one = problem(1, APP, line, severity, SAVE);
    one["title"] = json!(title);
    one["what"] = json!(what);
    one["why"] = json!("");
    one
}

fn why_unsure(row: &Finding) -> &str {
    row.captures
        .get(FINDER_UNSURE_WHY_CAPTURE)
        .map_or("", String::as_str)
}

/// Must-fix 1 of the first review.
#[tokio::test]
async fn places_with_the_same_code_keep_their_own_doubt_through_the_merge_and_a_rescan() {
    let mut one = main_at(2, "low", "`a` saves a room", "`a` saves what it gets.");
    one["sure"] = json!("unsure");
    one["unsure_why"] = json!("The caller of `a` may check it.");
    let one = with_places(
        one,
        json!([
            {"path": APP, "line": 12, "title": "`b` runs without authentication", "sure": "yes"},
            {"path": APP, "line": 22, "title": "`c` saves without a check", "sure": "unsure",
             "unsure_why": "The queue of `c` may check it."}
        ]),
    );
    for rows in reported(one, &[2, 12, 22], true).await {
        assert_eq!(rows.len(), 3);
        for (line, severity, unsure, why) in [
            (2, "low", true, "The caller of `a` may check it."),
            (12, "high", false, ""),
            (22, "low", true, "The queue of `c` may check it."),
        ] {
            let row = at(&rows, APP, line);
            assert_eq!(row.severity, severity, "line {line}");
            assert_eq!(row.needs_review, unsure, "line {line}");
            assert_eq!(row.captures[FINDER_SURE_CAPTURE] == "unsure", unsure);
            assert_eq!(why_unsure(row), why);
            let moved = row.captures.contains_key(SEVERITY_ADJUSTMENTS_CAPTURE);
            assert_eq!(moved, line == 12, "the note of a raise is at its own row");
        }
    }
}

fn three_statements(second: Value, third: Value) -> Value {
    let one = main_at(
        2,
        "medium",
        "`a` saves a room without a check",
        "It saves all.",
    );
    with_places(one, json!([second, third]))
}

/// Must-fix 2 of the first review, with the look-alikes that stay one row.
#[tokio::test]
async fn close_places_with_the_same_code_stay_apart_when_each_has_something_of_its_own() {
    let own = || {
        three_statements(
            json!({"path": APP, "line": 5, "title": "`b` lets anyone delete a bill",
                   "severity": "critical"}),
            json!({"path": APP, "line": 8, "title": "`c` logs a password"}),
        )
    };
    for rows in reported(own(), &[2, 5, 8], true).await {
        let told: Vec<_> = rows
            .iter()
            .map(|f| (f.line, finding_headline(f), f.severity.as_str()))
            .collect();
        assert_eq!(
            told,
            [
                (2, "`a` saves a room without a check".to_string(), "medium"),
                (5, "`b` lets anyone delete a bill".to_string(), "critical"),
                (8, "`c` logs a password".to_string(), "medium"),
            ]
        );
    }
    // Switched off, and where the agent says nothing or the same of each place, it stays one row.
    let bare = |line: usize| json!({"path": APP, "line": line});
    let same = |line: usize| {
        json!({"path": APP, "line": line, "title": "`a` saves a room without a check.",
               "what": "It saves  all."})
    };
    for (one, on) in [
        (own(), false),
        (three_statements(bare(5), bare(8)), true),
        (three_statements(same(5), same(8)), true),
    ] {
        for rows in reported(one, &[2, 5, 8], on).await {
            assert_eq!(rows.len(), 1, "{rows:#?}");
            assert_eq!(rows[0].flagged_by.len(), 2);
        }
    }
}

/// A row that took in another place keeps its own word first and takes nothing from the places that
/// have a row themselves.
#[tokio::test]
async fn a_row_that_takes_in_a_place_takes_nothing_from_the_others() {
    let same = "`a` saves a room without a check";
    let mut main = main_at(6, "medium", same, "It saves all.");
    main["sure"] = json!("unsure");
    let places = json!([
        {"path": APP, "line": 9, "title": same, "what": "It saves all.", "sure": "unsure",
         "unsure_why": "The form may check it."},
        {"path": APP, "line": 20, "title": "`d` logs a password", "sure": "unsure"},
        {"path": APP, "line": 1, "title": "`e` logs a bill", "sure": "unsure",
         "unsure_why": "The log may be off."}
    ]);
    let lines = [1, 6, 9, 20];
    for rows in reported(with_places(main, places), &lines, true).await {
        let whys: Vec<_> = rows.iter().map(|f| (f.line, why_unsure(f))).collect();
        let mut expected = [
            (6, "The form may check it."),
            (20, ""),
            (1, "The log may be off."),
        ];
        expected.sort_by_key(|(line, _)| whys.iter().position(|(at, _)| at == line));
        assert_eq!(whys, expected);
        assert!(rows.iter().all(|f| f.needs_review));
    }
}

const WIPES: &str = "`wipe` deletes every tenant";

/// Must-fix 3 of the first review: a place that is no line of the file.
#[tokio::test]
async fn a_place_that_cannot_be_checked_keeps_what_was_written_about_it() {
    for place in [
        json!({"path": APP, "line": 99}),
        json!({"path": APP}),
        json!({"path": APP, "line": "somewhere"}),
    ] {
        let mut place = place;
        for (key, text) in [
            ("title", WIPES),
            ("what", "It asks for no tenant."),
            ("severity", "critical"),
        ] {
            place[key] = json!(text);
        }
        let one = with_places(
            main_at(2, "medium", "`a` saves a room", "It saves all."),
            json!([place]),
        );
        let [_, kept] = reported(one.clone(), &[2], true).await;
        let held = kept.iter().find(|f| f.line != 2).expect("a held row");
        assert_eq!(
            (held.severity.as_str(), held.needs_review),
            ("critical", true)
        );
        assert!(held
            .detail
            .contains("another place of \"`a` saves a room\""));
        assert!(held.detail.contains(WIPES) && held.detail.contains("It asks for no tenant."));
        assert_eq!(at(&kept, APP, 2).severity, "medium");
        // Off, the row is the one of before.
        let [_, off] = reported(one, &[2], false).await;
        let held = off.iter().find(|f| f.line != 2).expect("a held row");
        assert_eq!(held.severity, "medium");
        assert!(held.detail.ends_with("It needs a decision."), "{held:#?}");
    }
}

/// Two entries without a line are two places of the file, and the words of one never lower it.
#[tokio::test]
async fn places_without_a_line_stay_apart() {
    let one = with_places(
        main_at(2, "high", "`a` saves a room", "It saves all."),
        json!([
            {"path": APP, "title": WIPES},
            {"path": APP, "title": "`next` is an open redirect"}
        ]),
    );
    let [_, kept] = reported(one, &[2], true).await;
    let held: Vec<_> = kept.iter().filter(|f| f.line == 0).collect();
    assert_eq!(held.len(), 2, "{kept:#?}");
    assert!(held.iter().all(|f| f.severity == "high"), "{held:#?}");
}

#[tokio::test]
async fn a_line_that_is_written_as_text_is_the_line() {
    for line in ["12", " 12-14 "] {
        let place = json!({"path": APP, "line": line, "title": WIPES, "severity": "critical"});
        let one = with_places(
            main_at(2, "medium", "`a` saves a room", "It saves all."),
            json!([place]),
        );
        let [_, kept] = reported(one, &[2], true).await;
        let row = at(&kept, APP, 12);
        assert_eq!(finding_headline(row), WIPES);
        assert_eq!(
            (row.severity.as_str(), row.needs_review),
            ("critical", false)
        );
    }
}

/// Two entries for one line, in both orders: the more severe one counts and a doubt stays.
#[tokio::test]
async fn of_two_statements_about_one_place_the_more_severe_one_counts() {
    let grave = json!({"path": APP, "line": 12, "end_line": 12, "title": WIPES,
                       "severity": "critical"});
    let light = json!({"path": APP, "line": 12, "end_line": 14, "title": "`next` is an open redirect",
                       "severity": "low", "sure": "unsure", "unsure_why": "The proxy may check it."});
    let silent = json!({"path": APP, "line": 12});
    let main = || main_at(2, "medium", "`a` saves a room", "It saves all.");
    for (first, second, severity, title) in [
        (&grave, &light, "critical", WIPES),
        (&light, &grave, "critical", WIPES),
        (&light, &silent, "medium", "`next` is an open redirect"),
        (&silent, &light, "medium", "`next` is an open redirect"),
    ] {
        let one = with_places(main(), json!([first, second]));
        for rows in reported(one, &[2], true).await {
            assert_eq!(rows.len(), 2);
            let row = at(&rows, APP, 12);
            assert_eq!((row.severity.as_str(), row.needs_review), (severity, true));
            assert_eq!(finding_headline(row), title);
            assert!(row.detail.contains("open redirect"), "nothing is lost");
            assert_eq!(why_unsure(row), "The proxy may check it.");
        }
    }
}

/// An entry for the line where the problem itself stands.
#[tokio::test]
async fn an_entry_for_the_main_place_counts_for_the_main_place_alone() {
    let main = || main_at(2, "medium", "`a` saves a room", "It saves all.");
    let other = json!({"path": APP, "line": 12});
    let grave = json!({"path": APP, "line": 2, "title": WIPES, "severity": "critical"});
    let doubt = json!({"path": APP, "line": 2, "title": "`a` saves a room", "severity": "low",
                       "sure": "unsure", "unsure_why": "The form may check it."});
    for (entry, severity, title, unsure) in [
        (&grave, "critical", WIPES, false),
        (&doubt, "medium", "`a` saves a room", true),
    ] {
        let one = with_places(main(), json!([entry, other]));
        for rows in reported(one, &[2, 12], true).await {
            let row = at(&rows, APP, 2);
            assert_eq!(
                (row.severity.as_str(), row.needs_review),
                (severity, unsure)
            );
            assert_eq!(finding_headline(row), title);
            assert!(row.detail.contains("It saves all."), "{}", row.detail);
            let row = at(&rows, APP, 12);
            assert_eq!((row.severity.as_str(), row.needs_review), ("medium", false));
            assert_eq!(finding_headline(row), "`a` saves a room");
        }
    }
}

/// Of two entries that are rated alike both texts are in the report, also at the line of the problem.
#[tokio::test]
async fn two_texts_that_are_rated_alike_are_both_in_the_report() {
    let main = || main_at(2, "medium", "`a` saves a room", "It saves all.");
    let entry = |line: usize, title: &str| json!({"path": APP, "line": line, "title": title});
    let (calm, grave) = ("`a` saves a room", "`b` runs without authentication");
    let of_a_problem = |places: Value| with_places(main(), places);
    for (line, places) in [
        (12, json!([entry(12, calm), entry(12, grave)])),
        (12, json!([entry(12, grave), entry(12, calm)])),
        (2, json!([entry(2, grave)])),
        (99, json!([entry(99, calm), entry(99, grave)])),
        (99, json!([entry(99, grave), entry(99, calm)])),
    ] {
        for rows in reported(of_a_problem(places.clone()), &[2, 12], true).await {
            let row = at(&rows, APP, line);
            let texts = row.detail.contains(calm) && row.detail.contains(grave);
            assert!(texts, "{places}: {}", row.detail);
            // A place that isn't in the file is held for a person, and its words rate nothing.
            let severity = if line == 99 { "medium" } else { "high" };
            assert_eq!(row.severity, severity, "{places}");
        }
    }
    // A text that is there already isn't written again.
    let places = json!([
        entry(12, calm),
        entry(12, grave),
        entry(12, "`A` saves  a room")
    ]);
    let [rows, _] = reported(of_a_problem(places), &[2, 12], true).await;
    let detail = at(&rows, APP, 12).detail.to_lowercase();
    assert_eq!(detail.matches("saves").count(), 1, "{detail}");

    // One entry only rates the place and the other one only writes about it.
    let main = main_at(2, "low", grave, "As it is.");
    let rates = json!({"path": APP, "line": 12, "severity": "medium"});
    let writes = entry(12, "`d` might be fine");
    for places in [json!([rates, writes]), json!([writes, rates])] {
        for rows in reported(with_places(main.clone(), places), &[2, 12], true).await {
            assert_eq!(at(&rows, APP, 12).severity, "high");
        }
    }
}

/// The counter-check over pairs of entries, for a further place, the line of the problem and a line that is
/// not in the file: together they are never rated lower than one of them alone, and both texts are there. Only a
/// doubt keeps a row from being raised for its words, and that row waits for a person.
#[tokio::test]
async fn two_entries_for_a_place_say_and_rate_no_less_than_each_alone() {
    let entries = [
        json!({}),
        json!({"severity": "medium"}),
        json!({"title": "`b` runs without authentication"}),
        json!({"title": "`d` might be fine"}),
        json!({"title": "`c` logs a password", "severity": "critical"}),
        json!({"title": "`next` is an open redirect", "severity": "low"}),
        json!({"title": "`e` saves a name", "sure": "unsure", "unsure_why": "The form may check it."}),
        json!({"title": "`f` might log a bill", "severity": "high", "sure": "yes"}),
    ];
    let unsure = {
        let mut one = main_at(2, "medium", "`a` saves a room", "As it is.");
        one["sure"] = json!("unsure");
        one
    };
    let mains = [
        main_at(2, "medium", "`a` saves a room", "As it is."),
        main_at(2, "low", "`g` runs without authentication", "As it is."),
        unsure,
    ];
    let rank = |f: &Finding| camerata_rules::severity_bounds::severity_rank(&f.severity);
    for (main, line) in mains.iter().flat_map(|m| [2, 12, 99].map(|line| (m, line))) {
        let row_of = |which: Vec<usize>| {
            let mut places = vec![json!({"path": APP, "line": 20, "title": "`h` saves a desk"})];
            for i in which {
                let mut entry = entries[i].clone();
                entry["path"] = json!(APP);
                entry["line"] = json!(line);
                places.push(entry);
            }
            let one = with_places(main.clone(), json!(places));
            async move {
                let [_, kept] = reported(one, &[2, 12, 20], true).await;
                at(&kept, APP, line).clone()
            }
        };
        let mut alone = Vec::new();
        for i in 0..entries.len() {
            alone.push(row_of(vec![i]).await);
        }
        for (i, j) in (0..entries.len()).flat_map(|i| (0..entries.len()).map(move |j| (i, j))) {
            let both = row_of(vec![i, j]).await;
            for one in [i, j] {
                let case = format!(
                    "{} at {line}: {} and {}",
                    main["title"], entries[i], entries[j]
                );
                if let Some(title) = entries[one]["title"].as_str() {
                    assert!(both.detail.contains(title), "{case}: {}", both.detail);
                }
                let of_one = &alone[one];
                assert!(both.needs_review || !of_one.needs_review, "{case}");
                if !both.needs_review || of_one.needs_review {
                    assert!(rank(&both) <= rank(of_one), "{case}: {}", both.severity);
                }
            }
        }
    }
}

/// The line that is written for the problem is off by one, and an entry names the real line there.
#[tokio::test]
async fn an_entry_for_the_line_that_the_problem_only_seems_to_stand_at_has_its_own_row() {
    let mut main = main_at(3, "medium", "`a` saves a room", "It saves all.");
    main["code"] = json!(SAVE);
    let entry = json!({"path": APP, "line": 3, "title": WIPES, "severity": "critical"});
    for rows in reported(with_places(main.clone(), json!([entry])), &[2], true).await {
        let told: Vec<_> = (rows.iter())
            .map(|f| (f.line, finding_headline(f), f.severity.as_str()))
            .collect();
        let of_the_problem = (2, "`a` saves a room".to_string(), "medium");
        assert_eq!(told, [of_the_problem, (3, WIPES.to_string(), "critical")]);
        let is_marked = |f: &Finding| f.captures[FINDER_PLACE_CAPTURE] == f.line.to_string();
        assert!(rows.iter().all(is_marked), "{rows:#?}");
    }
    // An entry for the line of the quote is about the problem's own place.
    let entry = json!({"path": APP, "line": 2, "title": WIPES, "severity": "critical"});
    for rows in reported(with_places(main, json!([entry])), &[2], true).await {
        assert_eq!(rows.len(), 1, "{rows:#?}");
        let row = at(&rows, APP, 2);
        assert_eq!(row.severity, "critical");
        assert!(row.detail.contains("saves a room"), "{}", row.detail);
    }
}

/// A place that isn't in the file: the words of one entry raise the row, and those of another one don't take
/// that back.
#[tokio::test]
async fn the_entries_of_a_place_that_is_not_there_never_lower_each_other() {
    let entry = |title: &str| json!({"path": APP, "line": 99, "title": title});
    let (raised, other) = ("`e` is an open redirect", "`b` runs without authentication");
    let last = "`d` might be fine";
    for (titles, severity) in [
        (vec![raised], "medium"),
        (vec![other], "low"),
        (vec![raised, other], "medium"),
        (vec![other, raised], "medium"),
        (vec![last, other, raised], "medium"),
        (vec![other, last], "low"),
    ] {
        let places: Vec<Value> = titles.iter().map(|t| entry(t)).collect();
        let main = main_at(2, "low", "`a` saves a room", "It saves all.");
        for rows in reported(with_places(main, json!(places)), &[2], true).await {
            let row = at(&rows, APP, 99);
            assert_eq!(
                (row.severity.as_str(), row.needs_review),
                (severity, true),
                "{titles:?}"
            );
            assert!(
                titles.iter().all(|t| row.detail.contains(t)),
                "{}",
                row.detail
            );
        }
    }
}

/// The severity of a place that can't be found stays within the limits of the rule.
#[tokio::test]
async fn a_place_that_cannot_be_checked_keeps_to_the_limits_of_its_rule() {
    let place = json!({"path": APP, "line": 99, "title": WIPES, "severity": "critical"});
    let one = with_places(
        main_at(2, "medium", "`a` saves a room", "It saves all."),
        json!([place]),
    );
    for (limit, severity) in [(None, "critical"), (Some("medium"), "medium")] {
        let mut corpus = camerata_rules::RuleSet::default();
        let mut rule = camerata_rules::bare_rule("ARCH-ONE-1", "universal");
        rule.max_severity = limit.map(str::to_string);
        corpus.push(rule);
        let cited = json!({"n": 1, "rule": "ARCH-ONE-1", "severity": "medium"});
        let answer = json!({"rule": "ARCH-ONE-1", "answer": "problems", "problems": [1]});
        let script = full_script(&[(APP, 24)], vec![one.clone()], vec![cited], vec![answer]);
        let rules = [AuditRule::new("ARCH-ONE-1", "Keep one thing in one place.")];
        let agent = ScriptedAgent::new(script);
        let (rows, ..) = run_with(&agent, &files(&[2]), &rules, &corpus, &switched(true)).await;
        assert_eq!(at(&rows, APP, 99).severity, severity, "{rows:#?}");
    }
}

/// Two rows that say the same become one. It keeps what was noted for itself, and takes a note of the other
/// one only when it has none.
#[test]
fn a_joined_row_has_its_own_note_first_and_else_that_of_the_row_it_took_in() {
    let row = |line: usize, key: &str, note: Option<&str>| {
        let mut row = Finding {
            path: APP.to_string(),
            line,
            rule_id: "ARCH-ONE-1".to_string(),
            severity: "medium".to_string(),
            snippet: SAVE.to_string(),
            detail: "`a` saves a room: It saves all.".to_string(),
            needs_review: true,
            located: true,
            ..Finding::default()
        };
        for (key, value) in [
            (FINDER_PLACE_CAPTURE, Some(line.to_string())),
            (FINDER_PIECE_CAPTURE, Some("part".to_string())),
            (FINDER_PROBLEM_CAPTURE, Some("1".to_string())),
            (FINDER_SURE_CAPTURE, Some("unsure".to_string())),
            (key, note.map(str::to_string)),
        ] {
            if let Some(value) = value {
                row.captures.insert(key.to_string(), value);
            }
        }
        row
    };
    let of_line = |line: usize| ["Of the first place.", "Of the second place."][line / 9];
    // The merge holds the first kind of note aside, and the collapse moves the second kind.
    for key in [FINDER_FIX_CAPTURE, FINDER_UNSURE_WHY_CAPTURE] {
        for (six, nine) in [(true, true), (true, false), (false, true)] {
            // The more severe row is the one that stays, also when it comes second.
            for stays in [6, 9] {
                let note = |line: usize, has: bool| has.then(|| of_line(line));
                let mut both = vec![row(6, key, note(6, six)), row(9, key, note(9, nine))];
                both.iter_mut()
                    .filter(|f| f.line == stays)
                    .for_each(|f| f.severity = "high".into());
                let merged = merged_as_in_an_inspection(both, &files(&[6, 9]));
                assert_eq!(merged.len(), 1, "{merged:#?}");
                assert_eq!(merged[0].line, stays);
                let from = match (six, nine) {
                    (true, true) => stays,
                    (true, false) => 6,
                    _ => 9,
                };
                let case = format!("{key}: {six} {nine} {stays}");
                let told = merged[0].captures.get(key).map(String::as_str);
                assert_eq!(told, Some(of_line(from)), "{case}");
            }
        }
    }
}

/// A place outside the agent's part that no later step settles.
#[tokio::test]
async fn a_place_outside_the_part_keeps_its_severity() {
    let entry = json!({"path": "src/b.rs", "line": 3, "title": WIPES, "severity": "critical"});
    let one = with_places(
        problem(1, "src/a.rs", 1, "low", "fn item_1() { run(1); }"),
        json!([entry]),
    );
    for (on, severity) in [(false, "low"), (true, "critical")] {
        let (a, b) = joints::parts(vec![one.clone()], vec![]);
        let last = ScriptedAgent::new(vec![
            out("problems-1.json", &json!([])),
            out("leads-answers.json", &json!([])),
        ]);
        let agent = ByPiece::new(vec![("src/a.rs", a), ("src/b.rs", b), ("joints", last)]);
        let options = FinderOptions {
            force_pieces: Some(2),
            ..switched(on)
        };
        let (rows, ..) = run_with(&agent, &repo_files(), &rules(), &corpus(), &options).await;
        let row = at(&rows, "src/b.rs", 3);
        assert_eq!((row.severity.as_str(), row.needs_review), (severity, true));
        assert_eq!(row.detail.contains(WIPES), on);
    }
}

/// With the switch off no row has the mark of its place.
#[tokio::test]
async fn the_mark_of_a_place_is_only_there_when_something_is_written_about_one() {
    let entries = |own: bool| {
        let mut entry = json!({"path": APP, "line": 12});
        if own {
            entry["title"] = json!(WIPES);
        }
        with_places(
            main_at(2, "medium", "`a` saves a room", "It saves all."),
            json!([entry]),
        )
    };
    for (own, on, marked) in [(true, false, 0), (false, true, 0), (true, true, 2)] {
        let [rows, _] = reported(entries(own), &[2, 12], on).await;
        let marks = rows
            .iter()
            .filter(|f| f.captures.contains_key(FINDER_PLACE_CAPTURE));
        assert_eq!(marks.count(), marked);
    }
}

/// A rule that waits for a person's choice holds a place that the agent is sure of, and the place's
/// own rating is what stage 1 is said to have rated.
#[test]
fn a_certain_place_stays_held_by_its_rule_and_has_its_own_rating() {
    use super::super::own_texts::{write_on, OwnTexts};
    use crate::ai_audit::agent_finder::place_texts::PlaceText;
    use crate::ai_audit::agent_finder::reply::{self, FINDER_RULES_CAPTURE};
    let mut one = main_at(2, "medium", "`a` saves a room", "It saves all.");
    one["sure"] = json!("unsure");
    let written = std::collections::BTreeMap::from([(
        "_camerata/out/problems-1.json".to_string(),
        json!([one]).to_string(),
    )]);
    let p = reply::parse_outputs(&written, &[APP.to_string()])
        .problems
        .remove(0);
    let own = PlaceText {
        sure: Some(true),
        severity: Some("low".to_string()),
        ..PlaceText::default()
    };
    let hold = "The team has to choose a way.";
    for (choices, held) in [(vec!["ARCH-ONE-1"], true), (vec![], false)] {
        let mut row = Finding {
            path: APP.to_string(),
            severity: "medium".to_string(),
            needs_review: true,
            rule_id: "ARCH-ONE-1".to_string(),
            ..Finding::default()
        };
        for (key, value) in [
            (FINDER_RULES_CAPTURE, "ARCH-ONE-1"),
            (FINDER_UNSURE_WHY_CAPTURE, hold),
        ] {
            row.captures.insert(key.to_string(), value.to_string());
        }
        let choices = choices.into_iter().map(str::to_string).collect();
        write_on(&mut row, &p, &own, &mut OwnTexts::new(choices, &[]));
        assert_eq!(row.needs_review, held);
        assert_eq!(why_unsure(&row), if held { hold } else { "" });
        assert_eq!(row.captures[FINDER_SURE_CAPTURE], "yes");
        let rated = crate::ai_audit::stage1_of(&row).expect("the rating is recorded");
        assert_eq!(rated.severity.as_deref(), Some("low"));
        assert_eq!(rated.real, crate::ai_audit::Real::Yes);
    }
}

/// The counter-check: made-up replies about a file with one line of code at many places, through the
/// merge and a rescan. Every text stays with a row that names its place, no row ends lower than the
/// finder's, and a row that took nothing in is the finder's row.
#[tokio::test]
async fn nothing_that_was_written_about_a_place_is_lost_on_the_way_to_the_report() {
    let titles = [
        "`a` saves a room",
        "`b` runs without authentication",
        "`c` logs a password",
        "`next` is an open redirect",
        "`d` might be fine",
    ];
    let whys = ["The form may check it.", "The queue may check it.", ""];
    let severities = ["critical", "high", "medium", "low"];
    let lines = [2, 4, 7, 9, 15, 18, 22];
    let (mut texts, mut taken_in) = (0, 0);
    for seed in 0..150_u64 {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) + 1;
        let mut pick = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state >> 33).unwrap() % n
        };
        let mut one = main_at(
            lines[pick(7)],
            severities[pick(4)],
            titles[pick(5)],
            "As it is.",
        );
        if pick(2) == 0 {
            one["sure"] = json!("unsure");
            one["unsure_why"] = json!(whys[pick(3)]);
        }
        let mut entries = Vec::new();
        for _ in 0..2 + pick(5) {
            let mut entry = json!({"path": APP, "line": lines[pick(7)]});
            if pick(12) == 0 {
                entry["line"] = json!(99);
            }
            if pick(4) > 0 {
                entry["title"] = json!(titles[pick(5)]);
                entry["what"] = json!("As it is.");
            }
            if pick(3) == 0 {
                entry["severity"] = json!(severities[pick(4)]);
            }
            match pick(4) {
                0 => entry["sure"] = json!("yes"),
                1 => {
                    entry["sure"] = json!("unsure");
                    entry["unsure_why"] = json!(whys[pick(3)]);
                }
                _ => {}
            }
            entries.push(entry);
        }
        let (rows, _) = found(with_places(one, json!(entries)), &lines, true).await;
        let merged = merged_as_in_an_inspection(rows.clone(), &files(&lines));
        let mut kept = merged.clone();
        settle_kept_rows(&mut kept, Some(&corpus()), &[]);
        let rank = |f: &Finding| camerata_rules::severity_bounds::severity_rank(&f.severity);
        for f in &rows {
            texts += 1;
            for after in [&merged, &kept] {
                let has_it = |g: &&Finding| {
                    let took = g.flagged_by.iter().any(|by| by.line == f.line);
                    (g.line == f.line || took) && g.detail == f.detail
                };
                let g = after.iter().find(has_it).unwrap_or_else(|| {
                    panic!(
                        "seed {seed}: line {}: {} is gone: {after:#?}",
                        f.line, f.detail
                    )
                });
                assert!(rank(g) <= rank(f), "seed {seed}: line {} fell", f.line);
                assert!(
                    g.needs_review || !f.needs_review,
                    "seed {seed}: a doubt is gone"
                );
                if g.flagged_by.len() > f.flagged_by.len() {
                    taken_in += 1;
                } else {
                    assert_eq!(g.severity, f.severity, "seed {seed}: line {}", f.line);
                    assert_eq!(g.captures, f.captures, "seed {seed}: line {}", f.line);
                }
            }
        }
    }
    assert!(texts > 400, "{texts} rows");
    println!("{texts} rows, {taken_in} taken in by another");
}
