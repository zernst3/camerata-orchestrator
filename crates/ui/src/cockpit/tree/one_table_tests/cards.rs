//! The table's cursor and the Engine Check cards beside it, while an answer on a card is out: what
//! the cursor asks for waits for the answer, and is dropped when something else is asked for.

use super::*;
use crate::cockpit::engine_check::{ENGINE_NO, ENGINE_YES};

/// The page with its first card on screen and in hand, and two more rows of the sample.
async fn three_cards() -> (Page, [SiteRow; 3]) {
    let mut on = with_an_engine_card().await;
    let ds = dataset_base();
    let mut rows = ds.engine.cards.iter().map(|c| {
        let row = ds.rows.iter().find(|r| r.site_key == c.site.site_key);
        row.expect("the sampled row").clone()
    });
    let three = std::array::from_fn(|_| rows.next().expect("three cards"));
    on.page.pump(200).await;
    let on_first = (on.card(), on.row_in_hand());
    let first = Some(three[0].site_key.clone());
    assert_eq!(on_first, (first.clone(), first));
    VISITED.with(|v| v.borrow_mut().clear());
    (on, three)
}

impl Page {
    fn card(&self) -> Option<String> {
        let (card, _) = CARDS.with(|c| c.borrow().expect("the page"));
        self.page
            .vdom
            .in_scope(ScopeId::APP, || card.peek().clone())
    }

    fn asked_for(&self) -> Option<String> {
        let (_, wanted) = CARDS.with(|c| c.borrow().expect("the page"));
        self.page
            .vdom
            .in_scope(ScopeId::APP, || wanted.peek().clone())
    }

    async fn point_at(&mut self, at: TreeRef) {
        let (_, kept, _, _) = PAGE.with(|p| p.borrow().expect("the page"));
        let mut state = kept.state;
        // Only a row or a group that is on the table can be pointed at: what is above it is open.
        let index = camerata_ui_core::tree::state::TreeIndex::new(&dataset_base().tree);
        self.page.vdom.in_scope(ScopeId::APP, || {
            let mut state = state.write();
            state.open.extend(index.path_to(at.node_id()));
            state.cursor = Some(at);
        });
        self.page.pump(100).await;
    }

    /// A No on the card, with its correction half made.
    async fn begin_a_no(&mut self) {
        self.page.click(ENGINE_NO);
        self.page.pump(100).await;
        self.page.click("engine-wrong-1");
        self.page.pump(100).await;
        assert!(self.written().is_empty());
    }

    /// The rows the cursor was on since the three cards came on.
    fn visited(&self) -> Vec<String> {
        VISITED.with(|v| v.borrow().clone())
    }
}

fn site(row: &SiteRow) -> TreeRef {
    TreeRef::Site {
        node: row.group_path[2].clone(),
        key: row.site_key.clone(),
    }
}

fn some(row: &SiteRow) -> Option<String> {
    Some(row.site_key.clone())
}

#[tokio::test(flavor = "current_thread")]
async fn a_row_picked_while_a_yes_is_out_has_its_card_afterwards_not_the_next_one() {
    let (mut on, [first, next, picked]) = three_cards().await;
    on.writes.held_back.set(true);
    on.page.click(ENGINE_YES);
    on.page.pump(50).await;
    on.point_at(site(&picked)).await;
    assert_eq!((on.card(), on.asked_for()), (some(&first), some(&picked)));
    on.writes.held_back.set(false);
    on.page.pump(300).await;
    assert_eq!(on.written().len(), 1, "{:?}", on.written());
    assert_eq!((on.card(), on.asked_for()), (some(&picked), None));
    assert_eq!(on.row_in_hand(), some(&picked));
    assert!(!on.visited().contains(&next.site_key), "{:?}", on.visited());
}

#[tokio::test(flavor = "current_thread")]
async fn a_row_picked_over_a_no_that_is_refused_stays_in_hand_and_the_card_says_why() {
    let (mut on, [first, _, picked]) = three_cards().await;
    on.begin_a_no().await;
    *on.writes.refuse.borrow_mut() = Some("The project is locked.".to_string());
    on.writes.held_back.set(true);
    on.point_at(site(&picked)).await;
    assert_eq!(on.asked_for(), some(&picked));
    on.writes.held_back.set(false);
    on.page
        .until("the refusal", |h| h.contains("The project is locked."))
        .await;
    on.page.pump(300).await;
    assert_eq!((on.card(), on.asked_for()), (some(&first), None));
    assert_eq!(on.row_in_hand(), some(&picked), "{:?}", on.visited());
}

/// The way from the export panel to a held row, pressed while the card of another row is awaited.
#[tokio::test(flavor = "current_thread")]
async fn a_door_to_a_card_takes_the_place_of_what_the_cursor_asked_for() {
    let (mut on, [_, picked, held]) = three_cards().await;
    on.begin_a_no().await;
    on.writes.held_back.set(true);
    on.point_at(site(&picked)).await;
    assert_eq!(on.asked_for(), some(&picked));
    let mut slot = DOOR_SLOT.with(|d| d.borrow().expect("the page"));
    on.page.vdom.in_scope(ScopeId::APP, || {
        slot.set(Some(Door::EngineCard {
            key: held.site_key.clone(),
        }));
    });
    on.page.pump(100).await;
    assert_eq!(on.asked_for(), some(&held));
    on.writes.held_back.set(false);
    on.page.pump(300).await;
    assert_eq!((on.card(), on.asked_for()), (some(&held), None));
    assert_eq!(on.row_in_hand(), some(&held));
    let written = on.written();
    assert!(
        matches!(written.as_slice(), [Written::EngineVerdict(_, no)] if !no.right),
        "the half made No is kept, once: {written:?}"
    );
}

/// The door alone, with a correction half made: it left the card without keeping its No.
#[tokio::test(flavor = "current_thread")]
async fn a_door_to_a_card_keeps_the_no_that_is_half_made() {
    let (mut on, [first, _, held]) = three_cards().await;
    on.begin_a_no().await;
    let mut slot = DOOR_SLOT.with(|d| d.borrow().expect("the page"));
    on.page.vdom.in_scope(ScopeId::APP, || {
        slot.set(Some(Door::EngineCard {
            key: held.site_key.clone(),
        }));
    });
    on.page.pump(300).await;
    assert_eq!((on.card(), on.row_in_hand()), (some(&held), some(&held)));
    let written = on.written();
    assert!(
        matches!(written.as_slice(), [Written::EngineVerdict(key, _)] if *key == first.site_key),
        "{written:?}"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_cursor_that_goes_on_to_a_group_ends_what_it_asked_for() {
    let (mut on, [first, picked, _]) = three_cards().await;
    on.begin_a_no().await;
    on.writes.held_back.set(true);
    on.point_at(site(&picked)).await;
    assert_eq!(on.asked_for(), some(&picked));
    let group = TreeRef::Node(picked.group_path[1].clone());
    on.point_at(group.clone()).await;
    assert_eq!(on.asked_for(), None);
    on.writes.held_back.set(false);
    on.page.pump(300).await;
    assert_eq!(on.written().len(), 1, "{:?}", on.written());
    assert_eq!(on.card(), some(&first), "the card stays");
    assert_eq!(on.state(|s| s.cursor.clone()), Some(group));
}

/// The keys of the answers that were written, and whether each was a Yes.
fn answers(on: &Page) -> Vec<(String, bool)> {
    let written = on.written();
    let of = |w: &Written| match w {
        Written::EngineVerdict(key, answer) => (key.clone(), answer.right),
        other => panic!("only answers: {other:?}"),
    };
    written.iter().map(of).collect()
}

/// The region that takes the keys of the cards: the one drawn after the table.
fn cards_region(on: &Page) -> dioxus::dioxus_core::ElementId {
    *on.page.keyed_regions().last().expect("the cards")
}

fn letter(key: &str) -> Key {
    Key::Character(key.to_string())
}

async fn until_card(on: &mut Page, row: &SiteRow) {
    for _ in 0..200 {
        on.page.pump(10).await;
        if on.card() == some(row) {
            return;
        }
    }
    panic!("the card of {} never came: {:?}", row.site_key, on.card());
}

#[tokio::test(flavor = "current_thread")]
async fn down_and_up_go_from_card_to_card() {
    let (mut on, [first, second, _]) = three_cards().await;
    for (key, row) in [
        (Key::ArrowDown, &second),
        (Key::ArrowUp, &first),
        // There is no card before the first.
        (Key::ArrowUp, &first),
        (Key::ArrowDown, &second),
    ] {
        on.page.press_key(cards_region(&on), key);
        on.page.pump(100).await;
        until_card(&mut on, row).await;
    }
    assert_eq!(answers(&on), []);
}

/// Review of the tester's fixes, must-fix 2: "Yes" goes on to the next card by itself, so the
/// second click of a double click answered a card nobody had read. So did a second `Y`.
#[tokio::test(flavor = "current_thread")]
async fn a_second_yes_right_after_the_next_card_came_up_answers_nothing() {
    for by_key in [false, true] {
        let (mut on, [first, second, _]) = three_cards().await;
        let yes = |on: &Page| match by_key {
            true => on.page.press_key(cards_region(on), letter("y")),
            false => on.page.click(ENGINE_YES),
        };
        yes(&on);
        until_card(&mut on, &second).await;
        yes(&on);
        on.page.pump(50).await;
        assert_eq!(answers(&on), [(first.site_key.clone(), true)]);
        assert!(
            on.toasts().contains("only just come up"),
            "by key {by_key}: {}",
            on.toasts()
        );
        assert_eq!(on.card(), some(&second));
        // "No" and a Down that asks for the step already made are taken the same way.
        on.page.click(ENGINE_NO);
        on.page.press_key(cards_region(&on), Key::ArrowDown);
        on.page.pump(50).await;
        assert!(!on.html().contains("What was wrong?"), "by key {by_key}");
        assert_eq!(on.card(), some(&second), "no card is stepped over");
        // After a look at the card its answer is one press.
        on.page.pump(HANDED_OVER_MS + 50).await;
        yes(&on);
        on.page.pump(100).await;
        let want = [(first.site_key, true), (second.site_key, true)];
        assert_eq!(answers(&on), want);
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_key_held_down_answers_one_card() {
    let (mut on, [first, second, _]) = three_cards().await;
    let region = cards_region(&on);
    on.page.press_key(region, letter("y"));
    for _ in 0..40 {
        on.page.pump(25).await;
        on.page.repeat_key(region, letter("y"));
    }
    on.page.pump(100).await;
    assert_eq!(answers(&on), [(first.site_key, true)]);
    assert_eq!(on.card(), some(&second));
}

/// While the answer is being saved nothing else is taken, so one answer is sent once, and the step
/// goes from the card that was answered.
#[tokio::test(flavor = "current_thread")]
async fn nothing_is_taken_while_an_answer_is_being_saved_and_no_card_is_skipped() {
    let (mut on, [first, second, _]) = three_cards().await;
    let region = cards_region(&on);
    on.writes.held_back.set(true);
    on.page.press_key(region, letter("y"));
    on.page.pump(100).await;
    for key in [
        letter("y"),
        Key::ArrowDown,
        letter("n"),
        letter("m"),
        letter("y"),
    ] {
        on.page.press_key(region, key);
        on.page.pump(20).await;
    }
    on.page.click(ENGINE_YES);
    on.page.pump(20).await;
    assert_eq!(answers(&on), [(first.site_key.clone(), true)]);
    assert_eq!(on.card(), some(&first), "the card waits for its answer");
    assert!(!on.html().contains("What was wrong?"));
    on.writes.held_back.set(false);
    until_card(&mut on, &second).await;
    on.page.pump(300).await;
    assert_eq!(answers(&on), [(first.site_key, true)], "sent once");
    assert_eq!(on.card(), some(&second), "the next card, not the one after");
}

/// The second click of a double click is stopped in the browser for the buttons that say so.
#[tokio::test(flavor = "current_thread")]
async fn yes_and_no_take_one_click_of_a_double_click() {
    let (on, _) = three_cards().await;
    let html = on.html();
    for mark in [ENGINE_YES, ENGINE_NO] {
        let at = html.find(&format!("data-control=\"{mark}\"")).expect(mark);
        let from = html[..at].rfind('<').expect("its start");
        let to = at + html[at..].find('>').expect("its end");
        assert!(html[from..to].contains("data-one-click"), "{mark}");
    }
}

/// A refused answer leaves the card as it was before: the same Yes goes out on the next press, or
/// the reviewer could answer no card any more.
#[tokio::test(flavor = "current_thread")]
async fn after_a_refused_yes_the_card_can_be_answered_again() {
    let (mut on, [first, next, _]) = three_cards().await;
    *on.writes.refuse.borrow_mut() = Some("The project is locked.".to_string());
    on.page.click(ENGINE_YES);
    on.page
        .until("the refusal", |h| h.contains("The project is locked."))
        .await;
    assert!(on.written().is_empty());
    *on.writes.refuse.borrow_mut() = None;
    on.page.click(ENGINE_YES);
    on.page.pump(300).await;
    let written = on.written();
    let [Written::EngineVerdict(key, answer)] = written.as_slice() else {
        panic!("one answer: {written:?}");
    };
    assert_eq!((key, answer.right), (&first.site_key, true));
    assert_eq!(on.card(), some(&next));
}

/// "Duplicate of another row" offers the rows of the group to merge into, read for this card, and
/// no other answer reads them.
#[tokio::test(flavor = "current_thread")]
async fn a_duplicate_can_be_merged_into_a_row_of_its_group() {
    let mut data = dataset_base();
    let sampled = data.engine.cards.iter().position(|c| {
        let node = &c.site.group_path[2];
        data.node_rows
            .iter()
            .any(|(id, at)| id == node && at.len() > 1)
    });
    let card = data
        .engine
        .cards
        .swap_remove(sampled.expect("a card of a group"));
    let (node, own) = (card.site.group_path[2].clone(), card.site.site_key.clone());
    let others: Vec<String> = data
        .rows
        .iter()
        .filter(|r| r.group_path.last() == Some(&node) && r.site_key != own)
        .map(|r| r.site_key.clone())
        .collect();
    assert!(!others.is_empty());
    data.engine.cards = vec![card];
    data.engine.cards[0].verdict = None;
    let mut on = Page::over(data, None).await;
    on.page.click(&format!("chip:{ENGINE_CHIP}"));
    on.page.until("the card", |h| h.contains(ENGINE_NO)).await;
    on.page.click(ENGINE_NO);
    on.page.pump(100).await;
    on.page.click("engine-wrong-3");
    let html = on
        .page
        .until("the rows", |h| {
            h.contains("Pick the row this one duplicates")
        })
        .await;
    for key in &others {
        assert!(html.contains(&format!("<option value=\"{key}\"")), "{key}");
    }
}
