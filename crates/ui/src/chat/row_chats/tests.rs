//! What the open chat holds of the conversations about rows.

use camerata_api_types::row_chat::RowExchange;

use super::*;

fn row(key: &str) -> ChatRow {
    ChatRow {
        key: key.to_string(),
        rule_id: "ACME-1".to_string(),
        path: format!("src/{key}.rs"),
        ..ChatRow::default()
    }
}

fn place(key: &str, inspection: &str) -> RowPlace {
    RowPlace {
        row: Some(row(key)),
        inspection: inspection.to_string(),
        ..RowPlace::default()
    }
}

/// The row `key` as the server has it, with a question per `(inspection, answer)`.
fn opened(key: &str, asked: &[(&str, Option<&str>)]) -> OpenedRowChat {
    let exchange = |(i, (inspection, answer)): (usize, &(&str, Option<&str>))| RowExchange {
        id: ExchangeId(format!("{key}-{i}")),
        question: format!("question {i} on {key}"),
        asked_at: String::new(),
        inspection: inspection.to_string(),
        line_before: None,
        answer: answer.map(|text| RowAnswer {
            text: text.to_string(),
            ..RowAnswer::default()
        }),
    };
    let chat = RowChat {
        id: ChatId(format!("chat-{key}")),
        row: row(key),
        exchanges: asked.iter().enumerate().map(exchange).collect(),
    };
    OpenedRowChat {
        chat: (!asked.is_empty()).then_some(chat),
        place: place(key, "insp-1"),
    }
}

fn questions(desk: &Desk) -> Vec<String> {
    let talk = desk.shown().expect("a row's conversation");
    talk.asked.iter().map(|a| a.question.clone()).collect()
}

#[test]
fn an_answer_finds_its_question_after_the_person_went_to_another_row_and_came_back() {
    let mut desk = Desk::default();
    let a = desk.take_in("p", "a", opened("a", &[]));
    desk.show(Some(a), String::new());
    let ask = desk.asking(a, "Is a reachable?", None).expect("asked");
    let b = desk.take_in("p", "b", opened("b", &[("insp-1", Some("yes"))]));
    desk.park(String::new());
    desk.show(Some(b), String::new());
    assert_eq!(questions(&desk), ["question 0 on b"]);

    // Back on row a while the answer is on its way: the server may not know the question yet.
    let again = desk.take_in("p", "a", opened("a", &[]));
    assert_eq!(again, a, "the conversation the answer is on its way to");
    desk.show(Some(again), String::new());
    let asked = desk.asked_mut(a, ask).expect("still there");
    asked.answer = Some(RowAnswer::default());
    asked.waiting = false;
    assert_eq!(questions(&desk), ["Is a reachable?"]);
    let b = desk.talk(b).expect("row b's");
    assert_eq!(b.asked.len(), 1, "nothing of it is on row b");
}

#[test]
fn what_stands_in_the_compose_box_stays_with_its_conversation() {
    let mut desk = Desk::default();
    let a = desk.take_in("p", "a", opened("a", &[]));
    assert_eq!(desk.park("to the general chat".into()), "");
    assert_eq!(desk.show(Some(a), String::new()), "");
    assert_eq!(desk.park("about a".into()), "");
    // Typed while the next one was being read: it is for that one.
    assert_eq!(desk.park("typed early".into()), "typed early");
    let b = desk.take_in("p", "b", opened("b", &[]));
    assert_eq!(desk.show(Some(b), "typed early".into()), "typed early");
    desk.park(String::new());
    let a = desk.take_in("p", "a", opened("a", &[]));
    assert_eq!(desk.show(Some(a), String::new()), "about a");
    assert_eq!(
        desk.show_general("more about a".into()),
        "to the general chat"
    );
    // Chosen again while it is on screen: what stands there stays.
    assert_eq!(desk.show_general("general".into()), "general");
    let a = desk.take_in("p", "a", opened("a", &[]));
    assert_eq!(desk.park("general".into()), "");
    assert_eq!(desk.show(Some(a), String::new()), "more about a");
}

#[test]
fn only_answered_questions_go_with_the_next_one() {
    let mut desk = Desk::default();
    let asked = [("insp-1", Some("yes")), ("insp-1", None)];
    let a = desk.take_in("p", "a", opened("a", &asked));
    let talk = desk.talk(a).expect("held");
    let history = talk.history();
    let said: Vec<_> = history.iter().map(|t| (t.role, &*t.content)).collect();
    assert_eq!(said, [("user", "question 0 on a"), ("assistant", "yes")]);
    assert!(history.iter().all(|t| t.project.as_deref() == Some("p")));
    assert!(talk.asked[1].unanswered() && !talk.asked[0].unanswered());
}

#[test]
fn the_line_of_an_earlier_inspection_stands_after_its_last_question() {
    let mut desk = Desk::default();
    let mut held = |asked: &[(&str, Option<&str>)]| {
        let no = desk.take_in("p", "a", opened("a", asked));
        desk.talk(no).expect("held").held_earlier()
    };
    assert_eq!(held(&[("insp-1", None)]), 0);
    assert_eq!(held(&[("insp-0", None), ("insp-0", None)]), 2);
    assert_eq!(held(&[("insp-0", None), ("insp-1", None)]), 1);
}

#[test]
fn the_model_is_told_after_the_last_answer_about_an_earlier_inspection() {
    let mut desk = Desk::default();
    let mut opened = opened("a", &[("insp-0", Some("yes")), ("insp-1", Some("no"))]);
    let chat = opened.chat.as_mut().expect("a chat");
    for e in &mut chat.exchanges {
        let answer = e.answer.as_mut().expect("answered");
        answer.summary = Some("short".to_string());
    }
    let a = desk.take_in("p", "a", opened);
    let history = desk.talk(a).expect("held").history();
    let told = |i: usize| {
        let summary = history[i].summary.as_deref().unwrap_or_default();
        let told = |t: &str| t.ends_with(ABOUT_AN_EARLIER_ONE);
        (told(&history[i].content), told(summary))
    };
    assert!(history[1].content.starts_with("yes"));
    assert_eq!((told(1), told(3)), ((true, true), (false, false)));
}

#[test]
fn what_is_only_here_is_still_held_after_the_project_was_left() {
    let mut desk = Desk::default();
    let has_one = || opened("a", &[("insp-1", Some("yes"))]);
    let waits = desk.take_in("p", "a", has_one());
    desk.asking(waits, "Is a reachable?", None).expect("asked");
    let saved = desk.take_in("p", "b", opened("b", &[("insp-1", Some("yes"))]));
    desk.show(Some(waits), String::new());
    desk.leave_project("p", String::new());
    assert_eq!(desk.shown(), None);
    assert_eq!(desk.talk(saved), None, "it is read from disk again");
    // Another project has a row with the same key, and its conversation the same number.
    assert_ne!(desk.take_in("q", "a", has_one()), waits);
    assert_eq!(desk.take_in("p", "a", has_one()), waits);
}

#[test]
fn a_deleted_source_takes_the_conversations_held_about_its_rows() {
    let mut desk = Desk::default();
    let mut of = |repo: &str, project: &str, key: &str| {
        let mut opened = opened(key, &[("insp-1", Some("yes"))]);
        let row = opened.place.row.as_mut().expect("a row");
        row.repo = repo.to_string();
        desk.take_in(project, key, opened)
    };
    let gone = of("acme/app", "p", "a");
    let other_repo = of("acme/api", "p", "b");
    let other_project = of("acme/app", "q", "a");
    desk.show(Some(gone), String::new());
    assert!(desk.shows_repo("p", "Acme/App"));
    desk.drop_repo("p", "Acme/App");
    assert_eq!(desk.talk(gone), None);
    assert!(desk.talk(other_repo).is_some() && desk.talk(other_project).is_some());
    assert!(!desk.shows_repo("p", "acme/app"));
}

#[test]
fn a_text_that_was_not_sent_comes_back_with_its_own_project_only() {
    let mut desk = Desk::default();
    let a = desk.take_in("p", "a", opened("a", &[("insp-1", Some("yes"))]));
    assert_eq!(desk.show(Some(a), String::new()), "");
    // The general chat of p gets a text, then the row does, and p is left from the row.
    desk.show_general("on the row".to_string());
    desk.park("in the general chat".to_string());
    let on_the_row = desk.show(Some(a), String::new());
    assert_eq!(on_the_row, "on the row");
    desk.leave_project("p", on_the_row);

    assert_eq!(
        desk.enter_project("q", "typed at home".to_string()),
        "typed at home"
    );
    let again = desk.take_in("q", "a", opened("a", &[]));
    assert_eq!(desk.show(Some(again), String::new()), "");
    desk.leave_project("q", String::new());

    assert_eq!(
        desk.enter_project("p", String::new()),
        "in the general chat"
    );
    assert_eq!(
        desk.enter_project("p", String::new()),
        "",
        "given back once"
    );
    let a = desk.take_in("p", "a", opened("a", &[("insp-1", Some("yes"))]));
    assert_eq!(desk.show(Some(a), String::new()), "on the row");
}

#[test]
fn a_saved_conversation_can_be_opened_beside_one_that_could_not_be_saved() {
    let mut desk = Desk::default();
    let has_one = || opened("a", &[("insp-1", Some("yes"))]);
    let saved = desk.take_in("p", "a", has_one());
    let fresh = desk.afresh(saved).expect("a new one");
    let ask = desk.asking(fresh, "And now?", None).expect("asked");
    let asked = desk.asked_mut(fresh, ask).expect("held");
    (asked.waiting, asked.problem) = (false, Some("The disk is full.".to_string()));
    desk.is_not_kept(fresh, ask);

    let named = desk.take_in_named("p", "a", has_one());
    desk.show(Some(named), String::new());
    assert_eq!(questions(&desk), ["question 0 on a"]);
    // A row is opened on what was asked last.
    assert_eq!(desk.take_in("p", "a", has_one()), fresh);
}

/// The server knows nothing of a question that could not be saved, so the chat compares the line.
#[test]
fn an_unsaved_conversation_says_which_of_several_equal_lines_it_was_about() {
    let stands = |line: usize, places: usize| {
        let mut opened = opened("a", &[]);
        let row = opened.place.row.as_mut().expect("a row");
        (row.line, row.places) = (line, Some(places));
        opened
    };
    let mut desk = Desk::default();
    let no = desk.take_in("p", "a", stands(10, 2));
    let ask = desk.asking(no, "Is it reachable?", None).expect("asked");
    desk.is_not_kept(no, ask);
    let asked = desk.asked_mut(no, ask).expect("held");
    (asked.waiting, asked.problem) = (false, Some("The disk is full.".to_string()));
    let mut said = |opened| {
        assert_eq!(desk.take_in("p", "a", opened), no);
        desk.talk(no).expect("held").place.other_place_than
    };
    assert_eq!(said(stands(10, 2)), None);
    assert_eq!(said(stands(50, 2)), Some(10));
    assert_eq!(said(stands(40, 1)), Some(10), "it stood in two places");
    // Asked again there, it is about that one, and the first question is still about line 10.
    let ask = desk.asking(no, "And this one?", None).expect("asked");
    desk.is_not_kept(no, ask);
    let talk = desk.talk(no).expect("held");
    assert_eq!(talk.place.other_place_than, None);
    let lines: Vec<_> = talk.asked.iter().map(|a| a.line_before).collect();
    assert_eq!(lines, [None, Some(10)]);
}

#[test]
fn the_model_is_told_which_line_the_earlier_answers_were_about() {
    let mut desk = Desk::default();
    let mut opened = opened("a", &[("insp-0", Some("yes")), ("insp-0", None)]);
    let chat = opened.chat.as_mut().expect("a chat");
    let answer = chat.exchanges[0].answer.as_mut().expect("answered");
    answer.summary = Some("short".to_string());
    let a = desk.take_in("p", "a", opened);
    let ask = desk.asking(a, "And this one?", None).expect("asked");
    let kept = AskedRowChat {
        chat: ChatId("chat-a".to_string()),
        exchange: ExchangeId("new".to_string()),
        row: row("a"),
        inspection: "insp-1".to_string(),
        line_before: Some(10),
    };
    desk.is_kept(a, ask, &kept);
    let talk = desk.talk(a).expect("held");
    let history = talk.history();
    let summary = history[1].summary.as_deref().expect("a summary");
    for told in [&*history[1].content, summary] {
        assert!(told.contains("were about line 10 of the file"), "{told}");
        assert!(told.contains(ABOUT_AN_EARLIER_ONE.trim()), "{told}");
    }

    // The question that says so is asked again: the new one says it.
    let again = desk.asking(a, "And this one?", Some(ask)).expect("asked");
    let asked = &desk.talk(a).expect("held").asked;
    let last = asked.last().expect("the new one");
    assert_eq!((last.no, last.line_before), (again, Some(10)));
}

/// The question without an answer is not in the history, so both lines would stand under the first
/// answer, which was about line 50.
#[test]
fn the_model_hears_one_line_about_one_answer() {
    let mut desk = Desk::default();
    let mut opened = opened(
        "a",
        &[
            ("insp-1", Some("yes")),
            ("insp-1", None),
            ("insp-1", Some("no")),
        ],
    );
    let exchanges = &mut opened.chat.as_mut().expect("a chat").exchanges;
    exchanges[1].line_before = Some(50);
    exchanges[2].line_before = Some(60);
    let a = desk.take_in("p", "a", opened);
    let history = desk.talk(a).expect("held").history();
    assert!(history[1]
        .content
        .contains("were about line 50 of the file"));
    let all: String = history.iter().map(|t| t.content.as_str()).collect();
    assert!(!all.contains("line 60"), "{all}");
}

#[test]
fn a_row_started_afresh_has_nothing_asked_and_the_old_conversation_is_whole() {
    let mut desk = Desk::default();
    let a = desk.take_in("p", "a", opened("a", &[("insp-1", Some("yes"))]));
    let fresh = desk.afresh(a).expect("the same row");
    let talk = desk.talk(fresh).expect("held");
    assert_eq!(
        (&talk.row, &talk.id, talk.asked.len()),
        (&row("a"), &None, 0)
    );
    assert_eq!(desk.talk(a).expect("held").asked.len(), 1);
}
