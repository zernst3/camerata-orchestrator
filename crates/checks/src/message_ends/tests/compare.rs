//! The comparison with lists written by hand: every difference, everything that is right and
//! stays silent, and every "not compared".

use super::super::fields::Body;
use super::super::form::{End, Gap, Lists, OtherEnd, Road, Side};
use super::super::pattern::Pattern;
use super::super::{compare, Alike, Comparison, Difference, Kind, Like, Outcome, Reason, Silence};
use super::pattern::pattern;
use crate::client_server::Place;

const JOBS: Road = Road {
    name: "jobs",
    back: None,
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: false,
    signs: &[],
};
const DOWN: Road = Road {
    name: "server to app",
    back: Some("app to server"),
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: false,
    signs: &[],
};
const UP: Road = Road {
    name: "app to server",
    back: Some("server to app"),
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: false,
    signs: &[],
};

fn place(line: u32) -> Place {
    Place {
        file: "a.ts".to_string(),
        line,
        end_line: line,
    }
}

fn end(side: Side, road: Road, name: &str) -> End {
    let (channel, name) = name.split_once('#').unwrap_or(("*", name));
    End {
        side,
        road,
        channel: pattern(channel),
        name: pattern(name),
        other_end: OtherEnd::InTheCode,
        handler: None,
        proven: true,
        not_shown: None,
        body: Body::NotShown,
        repo: "acme/shop".to_string(),
        place: place(1),
    }
}

/// `name` or `channel#name`.
fn sends(name: &str) -> End {
    end(Side::Sends, JOBS, name)
}

fn receives(name: &str) -> End {
    end(Side::Receives, JOBS, name)
}

fn gap(side: Option<Side>, road: Option<&'static str>, name: &str) -> Gap {
    Gap {
        repo: "acme/shop".to_string(),
        place: place(9),
        why: "calls in this file type are not read".to_string(),
        side,
        road,
        channel: Pattern::any(),
        name: pattern(name),
        is_channel_in_text: false,
        is_built: false,
    }
}

fn of(ends: Vec<End>) -> Comparison {
    with(ends, Vec::new())
}

/// Every end has one result, every difference has its ends, and nothing is counted twice.
fn with(ends: Vec<End>, gaps: Vec<Gap>) -> Comparison {
    let lists = Lists {
        ends,
        gaps,
        ..Lists::default()
    };
    let found = compare(&lists);
    assert_eq!(found.outcomes.len(), lists.ends.len());
    for (at, outcome) in found.outcomes.iter().enumerate() {
        let holding: Vec<usize> = (0..found.differences.len())
            .filter(|d| found.differences[*d].ends.contains(&at))
            .collect();
        match outcome {
            Outcome::Differs(d) => assert_eq!(holding, [*d], "end {at}"),
            _ => assert!(holding.is_empty(), "end {at}"),
        }
    }
    found
}

fn difference(kind: Kind, ends: &[usize]) -> Difference {
    Difference {
        kind,
        ends: ends.to_vec(),
        alike: None,
        told: None,
        beside: None,
        part: None,
    }
}

/// A sender and a receiver that look like each other's other end: two differences, linked.
fn linked(
    why: Like,
    (sender, sent): (usize, usize),
    (receiver, got): (usize, usize),
) -> [Difference; 2] {
    let one = |kind, end, other, difference| Difference {
        alike: Some(Alike {
            why,
            ends: vec![other],
            difference: Some(difference),
        }),
        ..difference_of(kind, end)
    };
    [
        one(Kind::NobodyReceives, sender, receiver, got),
        one(Kind::NobodySends, receiver, sender, sent),
    ]
}

fn difference_of(kind: Kind, end: usize) -> Difference {
    difference(kind, &[end])
}

fn not_compared(outcome: &Outcome) -> &Reason {
    match outcome {
        Outcome::NotCompared(reason) => reason,
        other => panic!("{other:?}"),
    }
}

// ── differences ──────────────────────────────────────────────────────────────

#[test]
fn a_name_that_is_sent_and_never_received_is_a_difference() {
    let found = of(vec![sends("mail"), sends("invoice"), receives("mail")]);
    assert_eq!(found.differences, [difference(Kind::NobodyReceives, &[1])]);
    assert_eq!(
        found.outcomes,
        [Outcome::Met, Outcome::Differs(0), Outcome::Met]
    );
}

#[test]
fn a_name_that_is_received_and_never_sent_is_a_difference() {
    let found = of(vec![sends("mail"), receives("invoice"), receives("mail")]);
    assert_eq!(found.differences, [difference(Kind::NobodySends, &[1])]);
}

#[test]
fn one_name_that_is_sent_at_two_places_is_one_difference() {
    let found = of(vec![
        sends("invoice"),
        sends("mail"),
        sends("invoice"),
        receives("mail"),
    ]);
    assert_eq!(
        found.differences,
        [difference(Kind::NobodyReceives, &[0, 2])]
    );
}

#[test]
fn two_spellings_of_one_name_keep_a_row_each_and_wait_for_a_person() {
    for (sent, received) in [
        ("order:paid", "order:payed"),
        ("send-reciept", "send-receipt"),
        ("order.paid", "orders.paid"),
    ] {
        let found = of(vec![
            sends(sent),
            receives(received),
            sends("stock"),
            receives("stock"),
        ]);
        assert_eq!(
            found.differences,
            linked(Like::Spelling, (0, 0), (1, 1)),
            "{sent} and {received}"
        );
        assert!(found.differences.iter().all(Difference::is_held));
    }
}

/// Only capitals and signs differ, so it is one name for sure.
#[test]
fn one_name_in_two_ways_of_writing_waits_for_nobody() {
    for (sent, received) in [("orderPaid", "order_paid"), ("Order.Paid", "order.paid")] {
        let found = of(vec![
            sends(sent),
            receives(received),
            sends("stock"),
            receives("stock"),
        ]);
        assert_eq!(found.differences, linked(Like::Writing, (0, 0), (1, 1)));
        assert!(!found.differences.iter().any(Difference::is_held));
    }
}

#[test]
fn two_names_that_only_look_a_little_alike_stay_two_differences() {
    for (sent, received) in [
        ("item:added", "item:removed"),
        ("a", "b"),
        ("on", "off"),
        ("user:left", "user:joined"),
    ] {
        let found = of(vec![sends(sent), receives(received)]);
        let kinds: Vec<Kind> = found.differences.iter().map(|d| d.kind).collect();
        assert_eq!(
            kinds,
            [Kind::NobodyReceives, Kind::NobodySends],
            "{sent} and {received}"
        );
    }
}

#[test]
fn a_name_that_has_its_other_end_is_no_misspelling_of_another_one() {
    let found = of(vec![
        sends("order:paid"),
        receives("order:paid"),
        receives("order:payed"),
    ]);
    assert_eq!(found.differences, [difference(Kind::NobodySends, &[2])]);
}

#[test]
fn the_closest_spelling_is_taken() {
    let found = of(vec![
        sends("order:paidd"),
        receives("order:paxx"),
        receives("order:paid"),
    ]);
    let [sent, received] = linked(Like::Spelling, (0, 0), (2, 2));
    assert_eq!(
        found.differences,
        [sent, difference(Kind::NobodySends, &[1]), received]
    );
    assert!(!found.differences[1].is_held());
}

#[test]
fn a_message_in_another_queue_is_not_received() {
    let found = of(vec![
        sends("mail#welcome"),
        receives("stock#welcome"),
        sends("stock#count"),
        receives("stock#count"),
    ]);
    let kinds: Vec<Kind> = found.differences.iter().map(|d| d.kind).collect();
    assert_eq!(kinds, [Kind::NobodyReceives, Kind::NobodySends]);
}

#[test]
fn a_misspelled_queue_links_both_differences() {
    let found = of(vec![sends("emails#*"), receives("email#*")]);
    assert_eq!(found.differences, linked(Like::Spelling, (0, 0), (1, 1)));
}

/// Two faults that only look like one: what is sent has no receiver, what is received no sender.
#[test]
fn two_names_with_opposite_meanings_are_two_differences() {
    let found = of(vec![sends("cell.unlock"), receives("cell.lock")]);
    let kinds: Vec<Kind> = found.differences.iter().map(|d| d.kind).collect();
    assert_eq!(kinds, [Kind::NobodyReceives, Kind::NobodySends]);
    assert_eq!(found.outcomes, [Outcome::Differs(0), Outcome::Differs(1)]);
}

#[test]
fn both_ends_on_the_same_side_of_a_connection_are_linked() {
    // The app sends `typing` to the server, and only the app listens to it.
    let ends = vec![
        end(Side::Sends, UP, "typing"),
        end(Side::Receives, DOWN, "typing"),
        end(Side::Receives, UP, "join"),
        end(Side::Sends, UP, "join"),
        end(Side::Sends, DOWN, "joined"),
        end(Side::Receives, DOWN, "joined"),
    ];
    let found = of(ends);
    assert_eq!(found.differences, linked(Like::SameSide, (0, 0), (1, 1)));
    assert!(!found.differences[0].is_held());
    // With a server that hands it on, everything is right.
    let found = of(vec![
        end(Side::Sends, UP, "typing"),
        end(Side::Receives, UP, "typing"),
        end(Side::Sends, DOWN, "typing"),
        end(Side::Receives, DOWN, "typing"),
    ]);
    assert_eq!(found.outcomes, vec![Outcome::Met; 4]);
}

// ── right, and silent ────────────────────────────────────────────────────────

#[test]
fn what_is_right_gives_no_difference() {
    let cases: Vec<(&str, Vec<End>)> = vec![
        (
            "several receivers",
            vec![sends("mail"), receives("mail"), receives("mail")],
        ),
        (
            "several senders",
            vec![sends("mail"), sends("mail"), receives("mail")],
        ),
        (
            "a receiver for all names",
            vec![sends("mail"), sends("invoice"), receives("*")],
        ),
        (
            "a wildcard that fits",
            vec![sends("order.paid"), receives("order.*")],
        ),
        (
            "a channel with an id in it",
            vec![sends("room:{}#typing"), receives("room:{}#typing")],
        ),
    ];
    for (what, ends) in cases {
        let count = ends.len();
        assert_eq!(of(ends).outcomes, vec![Outcome::Met; count], "{what}");
    }
}

#[test]
fn what_the_library_sends_itself_is_silent() {
    let own = |mut end: End| {
        end.other_end = OtherEnd::TheLibrary;
        end
    };
    let found = of(vec![
        own(receives("disconnect")),
        own(sends("dead-letters")),
        sends("mail"),
        receives("mail"),
    ]);
    assert_eq!(found.differences, []);
    assert_eq!(found.outcomes[0], Outcome::Silent(Silence::TheLibrary));
    assert_eq!(found.outcomes[1], Outcome::Silent(Silence::TheLibrary));
}

#[test]
fn an_old_name_beside_a_new_one_with_the_same_handler_is_silent_while_the_new_one_is_sent() {
    let handled = |name: &str, by: &str| {
        let mut end = receives(name);
        end.handler = Some(by.to_string());
        end
    };
    let found = of(vec![
        sends("order.paid"),
        handled("order.paid", "ship"),
        handled("payment", "ship"),
    ]);
    assert_eq!(found.outcomes[2], Outcome::Silent(Silence::SameHandler));
    // Another handler, or a new name that nothing sends either: a difference.
    let found = of(vec![
        sends("order.paid"),
        handled("order.paid", "ship"),
        handled("payment", "book"),
    ]);
    assert_eq!(found.outcomes[2], Outcome::Differs(0));
    let found = of(vec![
        sends("stock"),
        receives("stock"),
        handled("order.paid", "ship"),
        handled("payment", "ship"),
    ]);
    assert_eq!(found.differences.len(), 2);
}

// ── not compared ─────────────────────────────────────────────────────────────

#[test]
fn a_name_that_is_built_at_run_time_is_not_compared_and_hides_only_what_it_may_be() {
    let found = of(vec![
        sends("order.{}"),
        receives("order.paid"),
        receives("stock"),
        sends("mail"),
        receives("mail"),
    ]);
    assert_eq!(not_compared(&found.outcomes[0]), &Reason::BuiltAtRunTime);
    assert_eq!(
        not_compared(&found.outcomes[1]),
        &Reason::MayBe {
            repo: "acme/shop".to_string(),
            place: place(1),
            why: None,
        }
    );
    assert_eq!(found.differences, [difference(Kind::NobodySends, &[2])]);
}

#[test]
fn a_built_name_that_fits_nothing_is_still_not_a_difference() {
    let found = of(vec![sends("order.{}"), sends("mail"), receives("mail")]);
    assert_eq!(not_compared(&found.outcomes[0]), &Reason::BuiltAtRunTime);
}

#[test]
fn a_gap_hides_only_the_side_the_road_and_the_names_it_may_hold() {
    let ends = || {
        vec![
            sends("order.paid"),
            receives("stock"),
            sends("mail"),
            receives("mail"),
        ]
    };
    let hidden = |gap: Gap| {
        let found = with(ends(), vec![gap]);
        let is_hidden = |at: usize| {
            matches!(
                found.outcomes[at],
                Outcome::NotCompared(Reason::NotRead { .. })
            )
        };
        (is_hidden(0), is_hidden(1))
    };
    assert_eq!(hidden(gap(None, None, "*")), (true, true));
    assert_eq!(hidden(gap(Some(Side::Receives), None, "*")), (true, false));
    assert_eq!(hidden(gap(Some(Side::Sends), None, "*")), (false, true));
    assert_eq!(hidden(gap(None, Some("jobs"), "*")), (true, true));
    assert_eq!(hidden(gap(None, Some("another"), "*")), (false, false));
    assert_eq!(hidden(gap(None, None, "order.{}")), (true, false));
}

#[test]
fn a_gap_names_its_place_and_its_reason() {
    let found = with(vec![sends("a"), receives("b")], vec![gap(None, None, "*")]);
    assert_eq!(
        not_compared(&found.outcomes[0]).to_string(),
        "calls in this file type are not read (a.ts:9)"
    );
}

#[test]
fn nothing_at_all_on_the_other_side_is_not_compared() {
    let found = of(vec![sends("mail"), sends("invoice")]);
    assert_eq!(not_compared(&found.outcomes[0]), &Reason::NoOtherSide);
    assert_eq!(found.differences, []);
    // An end on another road, or one the library handles, is no other side.
    let mut own = receives("completed");
    own.other_end = OtherEnd::TheLibrary;
    let found = of(vec![sends("mail"), own, end(Side::Receives, UP, "join")]);
    assert_eq!(not_compared(&found.outcomes[0]), &Reason::NoOtherSide);
}

#[test]
fn an_end_whose_other_end_is_outside_the_code_says_why() {
    let mut outside = receives("customer.created");
    outside.other_end = OtherEnd::Outside("a webhook may send it");
    let found = of(vec![outside, sends("mail"), receives("mail")]);
    assert_eq!(
        not_compared(&found.outcomes[0]),
        &Reason::Outside("a webhook may send it")
    );
}

#[test]
fn an_end_that_is_not_proven_clears_another_one_and_is_never_a_fault_itself() {
    let perhaps = |mut end: End| {
        end.proven = false;
        end
    };
    let found = of(vec![
        sends("mail"),
        perhaps(receives("mail")),
        perhaps(receives("click")),
        receives("stock"),
        sends("stock"),
    ]);
    assert_eq!(found.differences, []);
    assert_eq!(found.outcomes[0], Outcome::Met);
    assert_eq!(not_compared(&found.outcomes[2]), &Reason::NotProven);
    // It may still be what a misspelled name was meant for.
    let found = of(vec![sends("order:payed"), perhaps(receives("order:paid"))]);
    let alike = found.differences[0].alike.clone().expect("a likeness");
    assert_eq!((alike.ends, alike.difference), (vec![1], None));
    assert_eq!(found.differences.len(), 1);
}

#[test]
fn with_several_servers_a_name_must_be_missing_on_all_of_them() {
    let in_repo = |repo: &str, mut end: End| {
        end.repo = repo.to_string();
        end
    };
    let found = of(vec![
        in_repo("acme/app", sends("mail")),
        in_repo("acme/one", receives("stock")),
        in_repo("acme/two", receives("mail")),
        in_repo("acme/app", sends("stock")),
    ]);
    assert_eq!(found.outcomes, vec![Outcome::Met; 4]);
}

#[test]
fn many_ends_take_no_long_time() {
    let mut ends = Vec::new();
    for i in 0..8_000 {
        ends.push(sends(&format!("name-{i}")));
        ends.push(receives(&format!("name-{i}")));
    }
    ends.push(sends("nobody"));
    assert_eq!(of(ends).differences.len(), 1);
}
