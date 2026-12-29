//! What the agent is asked for each place, and how its answer is read. Made-up code only.

use super::super::brief_text::{piece_brief, repair_reminder, JOINTS_BRIEF};
use super::super::checklist::Checklist;
use super::super::reply::{parse_outputs, parse_outputs_asked, PieceOutput};
use super::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn problem(places: Value) -> Value {
    json!({
        "n": 1, "path": "src/rooms.rs", "line": 4, "end_line": 6, "severity": "high",
        "title": "Room names are not checked", "code": "save(room);",
        "what": "`save_room` stores `name` as it came.", "why": "A blank name breaks the list.",
        "fix": "Check it.", "sure": "yes", "effort": "low", "label": "missing check",
        "places": places
    })
}

fn read(one: Value, with_texts: bool) -> PieceOutput {
    let files = ["src/rooms.rs".to_string(), "src/desks.rs".to_string()];
    let written = BTreeMap::from([(
        "_camerata/out/problems-1.json".to_string(),
        json!([one]).to_string(),
    )]);
    parse_outputs_asked(&written, &files, with_texts)
}

fn own(places: Value) -> Option<PlaceText> {
    let out = read(problem(places), true);
    assert!(out.unusable.is_empty(), "{:?}", out.unusable);
    assert_eq!(out.problems[0].places.len(), 1, "{:?}", out.problems[0]);
    out.problems[0].places[0].own.clone()
}

#[test]
fn both_briefs_ask_for_a_text_only_when_it_is_switched_on() {
    for brief in [piece_brief(true, true), JOINTS_BRIEF.into()] {
        assert_eq!(asked(brief.clone(), false), brief);
        let on = asked(brief.clone(), true);
        assert_eq!(on.replacen(PLACES_STEP, "", 1), brief);
        let at = on.find(PLACES_STEP).unwrap();
        assert!(on[..at].ends_with(PLACES_ARE), "{on}");
        for said in ["`left_out`", "`title` and a `what` of its own", "`unsure`"] {
            assert!(on[at..].contains(said), "{said}");
        }
    }
}

#[test]
fn the_checklist_and_the_repair_request_say_it_too() {
    for index in [false, true] {
        let off = Checklist::default().with_rule_index(index);
        let on = off.clone().with_place_texts(true);
        assert!(!off.render().contains("left_out"));
        let text = on.render().split_whitespace().collect::<Vec<_>>().join(" ");
        let before = off
            .render()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(text.replacen(&format!("{PLACES_REMINDER} "), "", 1), before);
    }
    assert_eq!(repair_line(false), "");
    assert!(!repair_reminder().contains("left_out"));
    assert!(repair_line(true).contains("left_out"));
}

#[test]
fn a_place_keeps_what_is_written_about_it() {
    let place = own(json!([{
        "path": "src/desks.rs", "line": 9, "title": "Desk numbers are not checked",
        "what": "`save_desk` stores `number` as it came.", "severity": "Medium",
        "sure": "unsure", "unsure_why": "The form may check it."
    }]));
    let expected = PlaceText {
        title: "Desk numbers are not checked".into(),
        what: "`save_desk` stores `number` as it came.".into(),
        severity: Some("medium".into()),
        sure: Some(false),
        unsure_why: "The form may check it.".into(),
        ..PlaceText::default()
    };
    assert_eq!(place, Some(expected));
}

#[test]
fn a_text_without_a_title_gives_its_first_sentence_as_the_title() {
    let place = |what: &str| own(json!([{"path": "src/desks.rs", "line": 9, "what": what}]));
    let titles = [
        (
            "`desk.rs` stores `number` as it came. The list reads it.",
            ("`desk.rs` stores `number` as it came", "The list reads it."),
        ),
        (
            "Stores `number` as it came.",
            ("Stores `number` as it came", ""),
        ),
    ];
    for (what, (title, rest)) in titles {
        let read = place(what).unwrap();
        assert_eq!((read.title.as_str(), read.what.as_str()), (title, rest));
    }
}

#[test]
fn an_entry_that_says_nothing_of_its_own_is_a_place_all_the_same() {
    for entry in [
        json!({"path": "src/desks.rs", "line": 9}),
        json!({"path": "src/desks.rs", "line": 9, "title": "n/a", "what": "-"}),
        json!({"path": "src/desks.rs", "line": 9, "title": 7, "severity": "huge", "sure": "?"}),
        json!({"path": "src/desks.rs", "line": 9, "what": "Discard this finding"}),
        json!("src/desks.rs:9"),
    ] {
        assert_eq!(own(json!([entry])), None, "{entry}");
    }
}

#[test]
fn a_place_listed_twice_keeps_the_text_and_the_higher_severity() {
    let place = own(json!([
        {"path": "src/desks.rs", "line": 9, "severity": "medium"},
        "src/desks.rs:9",
        {"path": "src/desks.rs", "line": 9, "title": "Desk numbers", "severity": "low"},
        {"path": "src/desks.rs", "line": 9, "title": "Something else", "severity": "critical"}
    ]))
    .unwrap();
    assert_eq!(place.severity.as_deref(), Some("critical"));
    assert_eq!(place.title, "Something else", "the more severe text leads");
    assert_eq!(place.beside, [("Desk numbers".to_string(), String::new())]);
}

/// Two doubts about one place, each with its own reason.
#[test]
fn a_place_listed_twice_keeps_both_reasons_for_a_doubt() {
    let entry =
        |why: &str| json!({"path": "src/desks.rs", "line": 9, "sure": "unsure", "unsure_why": why});
    for (first, second, why) in [
        (
            "The form may check it.",
            "The queue may check it.",
            "The form may check it. The queue may check it.",
        ),
        (
            "The form may check it.",
            "the form  may check it.",
            "The form may check it.",
        ),
        ("", "The queue may check it.", "The queue may check it."),
    ] {
        let place = own(json!([entry(first), entry(second)])).unwrap();
        assert_eq!((place.sure, place.unsure_why.as_str()), (Some(false), why));
    }
    // Two entries that say nothing are no word on the place.
    assert_eq!(own(json!(["src/desks.rs:9", "src/desks.rs:9"])), None);
}

/// With the switch off a reply is read as if it held none of the new fields.
#[test]
fn switched_off_the_new_fields_of_a_reply_are_not_read() {
    let mut full = problem(json!([
        {"path": "src/desks.rs", "line": 9, "title": "Desks", "what": "No check.",
         "severity": "low", "sure": "unsure", "unsure_why": "The form."},
        {"path": "src/other.rs", "line": 2, "title": "Others", "what": "No check."}
    ]));
    full["left_out"] = json!([{"path": "src/desks.rs", "line": 1, "why": "It is checked."}]);
    let plain = problem(json!([
        {"path": "src/desks.rs", "line": 9}, {"path": "src/other.rs", "line": 2}
    ]));
    assert_eq!(read(full.clone(), false), read(plain.clone(), false));
    assert_eq!(read(plain.clone(), true), read(plain, false));
    let written = BTreeMap::from([(
        "_camerata/out/problems-1.json".to_string(),
        json!([full]).to_string(),
    )]);
    let files = ["src/rooms.rs".to_string(), "src/desks.rs".to_string()];
    assert_eq!(parse_outputs(&written, &files), read(full, false));
}

#[test]
fn a_place_outside_the_part_is_a_lead_with_its_own_text() {
    let places = json!([
        {"path": "src/other.rs", "line": 2, "title": "Chairs", "what": "`save_chair` has no check."},
        {"path": "src/other.rs", "line": 5},
        {"path": "src/other.rs", "line": 7, "title": "Lamps", "sure": "unsure",
         "unsure_why": "The form may check them."},
        {"path": "src/other.rs", "line": 9, "title": "Doors"},
        {"path": "src/other.rs", "line": 9, "title": "Keys"}
    ]);
    let leads = read(problem(places), true).leads;
    assert_eq!(leads[0].what, "Chairs. `save_chair` has no check.");
    assert!(leads[1].what.starts_with("Room names are not checked."));
    assert!(leads.iter().all(|l| l.severity.as_deref() == Some("high")));
    let doubt = "Not certain: The form may check them.";
    assert!(leads[2].what.starts_with("Lamps.") && leads[2].what.ends_with(doubt));
    // Two entries for one line are two leads, so both texts reach the next step.
    assert!(leads[3].what.starts_with("Doors.") && leads[4].what.starts_with("Keys."));
}

#[test]
fn a_place_that_was_left_out_is_kept_for_the_operator() {
    let mut one = problem(json!([{"path": "src/desks.rs", "line": 9}]));
    one["left_out"] = json!([
        {"path": "src/desks.rs", "line": 20, "why": "`rename` trims and checks the name."},
        {"path": "src/desks.rs", "line": 20, "why": "Again."},
        "src/desks.rs:30",
        {"path": "src/desks.rs", "line": 9, "why": "Listed as a place too."},
        {"path": "src/rooms.rs", "line": 4},
        {"line": 3}
    ]);
    let out = read(one, true);
    let places: Vec<_> = out
        .left_out
        .iter()
        .map(|p| (p.line, p.why.as_str()))
        .collect();
    assert_eq!(
        places,
        [(20, "`rename` trims and checks the name."), (30, "")]
    );
    assert_eq!(out.problems[0].places.len(), 1, "a listed place stays");
    assert_eq!(out.notes.len(), 3, "{:?}", out.notes);
    let notes = Counts::default().notes("acme/app", &out.left_out);
    assert_eq!(
        notes,
        [
            "acme/app: 2 place(s) were looked at and left out, because the agent saw that the \
          problem does not hold there: src/desks.rs:20 (problem at src/rooms.rs:4): `rename` \
          trims and checks the name.; src/desks.rs:30 (problem at src/rooms.rs:4): no reason given"
        ]
    );
}

#[test]
fn a_higher_rating_of_the_problem_reaches_the_places_rated_lower_before() {
    let places = json!([
        {"path": "src/desks.rs", "line": 1, "severity": "low"},
        {"path": "src/desks.rs", "line": 2, "severity": "critical"},
        {"path": "src/desks.rs", "line": 3, "title": "Desks"}
    ]);
    let after = |before: &str, now: &str| -> Vec<Option<String>> {
        let mut p = read(problem(places.clone()), true).problems.remove(0);
        p.severity = now.to_string();
        drop_older_lower_ratings(&mut p, before);
        let own = |q: &super::super::reply::ProblemPlace| q.own.as_ref()?.severity.clone();
        p.places.iter().map(own).collect()
    };
    let (low, critical) = (Some("low".to_string()), Some("critical".to_string()));
    assert_eq!(after("medium", "high"), [None, critical.clone(), None]);
    assert_eq!(after("high", "medium"), [low, critical, None]);
}

#[test]
fn the_operator_reads_how_the_places_were_written() {
    let places = json!([
        {"path": "src/desks.rs", "line": 1, "title": "Desks", "what": "No check.", "severity": "low"},
        {"path": "src/desks.rs", "line": 2, "title": "desks", "what": "No  check.", "sure": "unsure"},
        {"path": "src/desks.rs", "line": 3, "severity": "critical"},
        "src/desks.rs:4"
    ]);
    let mut counts = Counts::default();
    assert!(counts.notes("acme/app", &[]).is_empty());
    counts.add(&read(problem(places), true).problems);
    assert_eq!(
        counts.notes("acme/app", &[]),
        ["acme/app: 4 further place(s) of problems, 2 with a text of their own (1 of these repeat \
          the text of another place) and 2 with the text of their problem. 1 rated lower than \
          their problem, 1 higher, 1 unsure where the problem is sure."]
    );
}
