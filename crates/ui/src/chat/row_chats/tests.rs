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
    desk.leave_project();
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
    assert!(desk.drop_repo("p", "Acme/App"), "it was on screen");
    assert_eq!(desk.talk(gone), None);
    assert!(desk.talk(other_repo).is_some() && desk.talk(other_project).is_some());
    assert!(!desk.drop_repo("p", "acme/app"));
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
