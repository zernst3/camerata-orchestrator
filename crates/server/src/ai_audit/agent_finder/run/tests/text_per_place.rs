//! Each place of a finding says what is wrong at that place (`CAMERATA_FEATURE_TEXT_PER_PLACE`).
//! The four apps are made up. No place may get lost, and no severity may fall by itself.

use super::*;
use crate::ai_audit::agent_finder::reply::{FINDER_SURE_CAPTURE, FINDER_UNSURE_WHY_CAPTURE};
use crate::ai_audit::finding_headline;
use crate::onboard::Finding;
use camerata_rules::severity_bounds::severity_rank;

pub(super) fn switched(on: bool) -> FinderOptions {
    FinderOptions {
        text_per_place: on,
        ..options()
    }
}

/// `one` with its further places.
pub(super) fn with_places(mut one: Value, places: Value) -> Value {
    one["places"] = places;
    one
}

async fn rows_of(problems: Vec<Value>, on: bool) -> (Vec<Finding>, Vec<String>) {
    let agent = ScriptedAgent::new(good_script(problems, vec![]));
    let (rows, _, _, failed, _, extras) =
        run_with(&agent, &repo_files(), &rules(), &corpus(), &switched(on)).await;
    assert!(failed.is_empty(), "{failed:?}");
    (rows, extras.notes)
}

pub(super) fn at<'a>(rows: &'a [Finding], path: &str, line: usize) -> &'a Finding {
    let mut found = rows
        .iter()
        .filter(|f| (f.path.as_str(), f.line) == (path, line));
    let one = found
        .next()
        .unwrap_or_else(|| panic!("no row at {path}:{line}: {rows:#?}"));
    assert!(found.next().is_none(), "two rows at {path}:{line}");
    one
}

fn places(rows: &[Finding]) -> Vec<(String, usize)> {
    let mut all: Vec<_> = rows.iter().map(|f| (f.path.clone(), f.line)).collect();
    all.sort();
    all
}

/// Three handlers miss the same kind of check on different fields.
fn three_handlers() -> Value {
    let mut one = problem(1, "src/a.rs", 1, "medium", "fn item_1() { run(1); }");
    one["title"] = json!("`rename_room` takes any `name`");
    one["what"] = json!("`rename_room` stores `name` without a check of its length.");
    one["why"] = json!("Input that nobody checked breaks the pages that show it.");
    let places = json!([
        {"path": "src/a.rs", "line": 3, "end_line": 3, "title": "`move_desk` takes any `floor`",
         "what": "`move_desk` stores `floor`, also one the building does not have."},
        {"path": "src/b.rs", "line": 2, "end_line": 2, "title": "`invite` takes any `email`",
         "what": "`invite` stores `email` without a look at its form."}
    ]);
    with_places(one, places)
}

#[tokio::test]
async fn each_row_names_its_own_fields_and_the_cause_is_the_same() {
    let (rows, notes) = rows_of(vec![three_handlers()], true).await;
    for (path, line, field) in [
        ("src/a.rs", 1, "`name`"),
        ("src/a.rs", 3, "`floor`"),
        ("src/b.rs", 2, "`email`"),
    ] {
        let row = at(&rows, path, line);
        assert!(finding_headline(row).contains(field), "{}", row.detail);
        assert!(row.detail.ends_with("breaks the pages that show it."));
        for other in ["`name`", "`floor`", "`email`"] {
            assert_eq!(row.detail.contains(other), other == field, "{}", row.detail);
        }
    }
    assert!(
        notes
            .iter()
            .any(|n| n.contains("2 with a text of their own")),
        "{notes:?}"
    );
    let ids = one_row::fix_ids_of(rows, |f| f.captures.contains_key("finder-problem"));
    assert_eq!(ids.len(), 1, "the places still share one fix: {ids:?}");
}

/// Today's rows, from the same reply and from one without the new fields: byte for byte alike.
#[tokio::test]
async fn switched_off_the_rows_and_the_notes_are_those_of_today() {
    let mut full = three_handlers();
    full["left_out"] = json!([{"path": "src/b.rs", "line": 4, "why": "Checked."}]);
    let mut plain = full.clone();
    plain.as_object_mut().unwrap().remove("left_out");
    plain["places"] = json!([
        {"path": "src/a.rs", "line": 3, "end_line": 3}, {"path": "src/b.rs", "line": 2, "end_line": 2}
    ]);
    let json_of = |rows: &[Finding]| serde_json::to_string(rows).unwrap();
    let (today, notes) = rows_of(vec![plain.clone()], false).await;
    let (off, off_notes) = rows_of(vec![full], false).await;
    assert_eq!((json_of(&off), off_notes), (json_of(&today), notes));
    assert_eq!(
        at(&today, "src/b.rs", 2).detail,
        at(&today, "src/a.rs", 1).detail
    );
    // Switched on, a reply that says nothing of its places gives the same rows.
    let (silent, _) = rows_of(vec![plain], true).await;
    assert_eq!(json_of(&silent), json_of(&today));
}

/// Two jobs log a link that works, the third the data of a shop. One job deletes, one renames.
#[tokio::test]
async fn a_place_that_does_something_else_says_so_and_is_rated_apart() {
    let mut one = problem(1, "src/a.rs", 2, "high", "fn item_2() { run(2); }");
    one["title"] = json!("The invite job logs a working link");
    one["what"] = json!("The job writes the link with its key to the log.");
    one["why"] = json!("Everyone who reads the log sees it.");
    let entries = json!([
        {"path": "src/a.rs", "line": 5, "title": "The reset job logs a working link",
         "what": "It writes the reset link."},
        {"path": "src/b.rs", "line": 1, "title": "The order job logs the data of a shop",
         "what": "It writes the whole answer of the shop, and no link.", "severity": "low",
         "sure": "unsure", "unsure_why": "The code does not show what the shop answers."}
    ]);
    let (rows, notes) = rows_of(vec![with_places(one, entries)], true).await;
    let shop = at(&rows, "src/b.rs", 1);
    assert_eq!(
        finding_headline(shop),
        "The order job logs the data of a shop"
    );
    assert!(shop.needs_review);
    assert_eq!(shop.severity, "low");
    assert_eq!(shop.captures[FINDER_SURE_CAPTURE], "unsure");
    assert!(shop.captures[FINDER_UNSURE_WHY_CAPTURE].contains("the shop answers"));
    for (path, line) in [("src/a.rs", 2), ("src/a.rs", 5)] {
        let row = at(&rows, path, line);
        assert_eq!((row.severity.as_str(), row.needs_review), ("high", false));
        assert!(!row.captures.contains_key(FINDER_UNSURE_WHY_CAPTURE));
    }
    assert!(
        notes.iter().any(|n| n.contains("1 rated lower")),
        "{notes:?}"
    );
}

/// One place of an unsure problem can be certain.
#[tokio::test]
async fn a_certain_place_of_an_unsure_problem_is_not_held() {
    let mut one = problem(1, "src/a.rs", 2, "medium", "fn item_2() { run(2); }");
    one["sure"] = json!("unsure");
    one["unsure_why"] = json!("The column may only take ids.");
    let entries = json!([
        {"path": "src/a.rs", "line": 4, "title": "`note` is free text", "sure": "yes"},
        {"path": "src/a.rs", "line": 6, "title": "`room_id` may be free text"}
    ]);
    let (rows, _) = rows_of(vec![with_places(one, entries)], true).await;
    let certain = at(&rows, "src/a.rs", 4);
    assert_eq!(certain.confidence.as_deref(), Some("high"));
    assert!(!certain.needs_review);
    assert!(!certain.captures.contains_key(FINDER_UNSURE_WHY_CAPTURE));
    assert!(at(&rows, "src/a.rs", 2).needs_review);
    assert!(at(&rows, "src/a.rs", 6).needs_review);
}

#[tokio::test]
async fn a_place_that_was_left_out_is_no_row_and_the_operator_reads_where_it_is() {
    let mut one = three_handlers();
    one["left_out"] = json!([
        {"path": "src/b.rs", "line": 4, "why": "`list_rooms` only reads."}
    ]);
    let (rows, notes) = rows_of(vec![one], true).await;
    assert_eq!(rows.iter().filter(|f| f.line == 4).count(), 0);
    let note = notes
        .iter()
        .find(|n| n.contains("left out"))
        .expect("a note");
    assert!(note.contains("1 place(s)"), "{note}");
    assert!(note.contains("src/b.rs:4 (problem at src/a.rs:1): `list_rooms` only reads."));
}

/// The words of a row can raise it or hold it down. A place whose own text lacks the words that
/// raise its problem, or has those that hold it down, ends no lower when it names no severity.
#[tokio::test]
async fn a_text_of_its_own_never_lowers_a_place_by_its_words() {
    let raised = |entry: Value| {
        let mut one = problem(1, "src/a.rs", 2, "low", "fn item_2() { run(2); }");
        one["title"] = json!("`export` answers an unauthenticated caller");
        one["what"] = json!("`export` runs without authentication.");
        one["why"] = json!("");
        with_places(one, json!([entry]))
    };
    let held_down = {
        let mut one = problem(1, "src/a.rs", 2, "high", "fn item_2() { run(2); }");
        one["title"] = json!("`next` is not checked");
        one["what"] = json!("`sign_in` sends the visitor on to `next`.");
        one["why"] = json!("");
        with_places(
            one,
            json!([{"path": "src/a.rs", "line": 5, "title": "`back` is an open redirect"}]),
        )
    };
    let silent = json!({"path": "src/a.rs", "line": 5, "title": "`import` skips the session"});
    let mut stated = silent.clone();
    stated["severity"] = json!("low");
    for (one, expected) in [
        (raised(silent), "high"),
        (held_down, "high"),
        (raised(stated), "low"),
    ] {
        let (rows, _) = rows_of(vec![one], true).await;
        let place = at(&rows, "src/a.rs", 5);
        assert_eq!(place.severity, expected, "{place:#?}");
        // A rescan that keeps the row has only the words of this place.
        let mut kept = [place.clone()];
        crate::ai_audit::carried_severity::settle_kept_rows(&mut kept, Some(&corpus()), &[]);
        assert_eq!(kept[0].severity, expected, "after a rescan");
    }
}

/// The counter-check: many replies with every kind of entry, read with the switch off and on.
#[tokio::test]
async fn no_place_is_lost_and_no_severity_falls_by_itself() {
    let severities = ["critical", "high", "medium", "low"];
    let words = [
        "`load` reads the list",
        "`save` runs without authentication",
        "`next` is an open redirect",
        "`import` might be fine",
        "n/a",
    ];
    let spots = [
        ("src/a.rs", 1),
        ("src/a.rs", 3),
        ("src/a.rs", 5),
        ("src/b.rs", 2),
        ("src/b.rs", 4),
        ("src/b.rs", 99),
    ];
    let mut own_rows = 0;
    for case in 0..160_usize {
        let mut problems = Vec::new();
        let mut stated = Vec::new();
        for n in 0..2 {
            let main = spots[(case + n) % 5];
            let mut one = problem(
                u32::try_from(n).unwrap() + 1,
                main.0,
                main.1,
                severities[(case + n) % 4],
                &format!("fn item_{0}() {{ run({0}); }}", main.1),
            );
            one["what"] = json!(words[(case / 5 + n) % 4]);
            let mut entries = Vec::new();
            for (i, (path, line)) in spots.iter().enumerate() {
                let kind = case / 3 + i + n;
                let mut entry = json!({"path": path, "line": line});
                if kind % 4 != 0 {
                    // Two problems that say the same of one place would rightly become one row.
                    entry["title"] = match words[kind % 5] {
                        "n/a" => json!("n/a"),
                        word => json!(format!("{word} in step {n}")),
                    };
                }
                if kind % 3 == 0 {
                    entry["what"] = json!(words[(kind + case) % 5]);
                }
                if kind % 7 == 0 {
                    entry["severity"] = json!(severities[kind % 4]);
                    stated.push((path.to_string(), *line));
                }
                entries.push(entry);
            }
            problems.push(with_places(one, Value::Array(entries)));
        }
        let (off, _) = rows_of(problems.clone(), false).await;
        let (on, _) = rows_of(problems, true).await;
        assert_eq!(
            places(&off)
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>(),
            places(&on)
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>(),
            "case {case}"
        );
        assert!(on.len() >= off.len(), "case {case}: a row is gone");
        for (path, line) in places(&off) {
            let worst = |rows: &[Finding]| {
                let here = rows.iter().filter(|f| (&f.path, f.line) == (&path, line));
                here.map(|f| severity_rank(&f.severity)).min().unwrap()
            };
            if !stated.contains(&(path.clone(), line)) {
                assert!(worst(&on) <= worst(&off), "case {case}: {path}:{line} fell");
            }
        }
        let texts: std::collections::HashSet<&str> =
            off.iter().map(|f| f.detail.as_str()).collect();
        own_rows += on
            .iter()
            .filter(|f| !texts.contains(f.detail.as_str()))
            .count();
    }
    assert!(
        own_rows > 500,
        "the replies hold texts of their own: {own_rows}"
    );
}

/// The rating at the citation comes after the problem was written: a higher one reaches a place
/// that was rated low before.
#[tokio::test]
async fn a_problem_raised_by_its_rule_raises_every_place() {
    let entries = json!([
        {"path": "src/a.rs", "line": 4, "title": "`load` has no check", "severity": "low"}
    ]);
    let one = with_places(
        problem(1, "src/a.rs", 2, "medium", "fn item_2() { run(2); }"),
        entries,
    );
    let cited = vec![json!({"n": 1, "rule": "SEC-TWO-1", "severity": "high"})];
    let agent = ScriptedAgent::new(good_script(vec![one], cited));
    let (rows, ..) = run_with(&agent, &repo_files(), &rules(), &corpus(), &switched(true)).await;
    let place = at(&rows, "src/a.rs", 4);
    assert_eq!(
        (place.severity.as_str(), place.rule_id.as_str()),
        ("high", "SEC-TWO-1")
    );
    assert_eq!(finding_headline(place), "`load` has no check");
}

#[tokio::test]
async fn the_joints_step_writes_a_text_for_each_place_too() {
    for on in [false, true] {
        let mut one = with_places(
            problem(7, "src/a.rs", 1, "high", "fn item_1() { run(1); }"),
            json!([{"path": "src/b.rs", "line": 3, "title": "`send` trusts its caller"}]),
        );
        one["left_out"] = json!([{"path": "src/b.rs", "line": 4, "why": "It checks."}]);
        let (a, b) = joints::parts(vec![], vec![]);
        let last = ScriptedAgent::new(vec![
            out("problems-1.json", &json!([one])),
            out("leads-answers.json", &json!([])),
        ]);
        let agent = ByPiece::new(vec![("src/a.rs", a), ("src/b.rs", b), ("joints", last)]);
        let options = FinderOptions {
            force_pieces: Some(2),
            ..switched(on)
        };
        let (rows, _, _, failed, _, extras) =
            run_with(&agent, &repo_files(), &rules(), &corpus(), &options).await;
        assert!(failed.is_empty(), "{failed:?}");
        let title = if on {
            "`send` trusts its caller"
        } else {
            "Problem 7 needs a fix"
        };
        assert_eq!(finding_headline(at(&rows, "src/b.rs", 3)), title);
        let noted = extras.notes.iter().any(|n| n.contains("src/b.rs:4"));
        assert_eq!(noted, on, "{:?}", extras.notes);
    }
}

/// Plays the scripts and keeps all the model reads: each brief with its checklist.
struct Hears(ByPiece, std::sync::Mutex<Vec<String>>);

#[async_trait::async_trait]
impl PieceAgent for Hears {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let list = room.file_pairs().into_iter();
        let list = list.filter(|(path, _)| path.ends_with("checklist.md"));
        let heard = list.fold(brief.to_string(), |all, (_, text)| all + "\n" + &text);
        self.1.lock().unwrap().push(heard);
        self.0.run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let (text, _) = turn.render(room);
        self.1.lock().unwrap().push(text);
        self.0.follow_up(room, prior, turn, limits).await
    }
}

/// The switch reaches all the model is asked: the brief and the checklist of a part, the joints
/// brief and both requests to write a file again. Off, none of them says a word of it.
#[tokio::test]
async fn the_switch_reaches_every_text_the_model_reads() {
    let broken = || ScriptStep::Write {
        path: "_camerata/out/problems-1.json".to_string(),
        text: "no list".to_string(),
    };
    let mended = || vec![out("problems-1.json", &json!([]))];
    for on in [false, true] {
        let (a, _) = joints::parts(vec![], vec![]);
        let part = |path: &str, lines: usize| {
            let mut steps = full_script(
                &[(path, lines)],
                vec![],
                vec![],
                vec![
                    answer_clean("ARCH-ONE-1", path, 1),
                    answer_clean("SEC-TWO-1", path, 2),
                ],
            );
            steps.push(broken());
            ScriptedAgent::new(steps).with_again(mended())
        };
        let last = ScriptedAgent::new(vec![broken(), out("leads-answers.json", &json!([]))])
            .with_again(mended());
        let scripts = vec![
            ("src/a.rs", a),
            ("src/b.rs", part("src/b.rs", 4)),
            ("joints", last),
        ];
        let agent = Hears(ByPiece::new(scripts), std::sync::Mutex::default());
        let controls = RunControls {
            text_per_place: on,
            finder: crate::ai_audit::agent_finder::FinderChoice::Agent,
            ..RunControls::default()
        };
        let options = FinderOptions {
            force_pieces: Some(2),
            ..super::super::options_for(&controls, &HashMap::new(), crate::llm::Backend::Api)
        };
        let (_, _, _, failed, ..) =
            run_with(&agent, &repo_files(), &rules(), &corpus(), &options).await;
        assert!(failed.is_empty(), "{failed:?}");
        let heard = agent.1.lock().unwrap().clone();
        assert_eq!(heard.len(), 5, "two parts, the joints and two requests");
        for text in &heard {
            assert_eq!(text.contains("`left_out`"), on, "{text}");
        }
        // The brief asks and the checklist reminds.
        let parts = heard.iter().filter(|t| t.contains("# Checklist"));
        let said = parts.map(|t| t.matches("`left_out`").count());
        assert_eq!(said.collect::<Vec<_>>(), [if on { 2 } else { 0 }; 2]);
    }
}
