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
