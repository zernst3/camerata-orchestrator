//! What a key acts on is what the table marks (tester, 26 December, points 1, 6, 7 and 12). A group
//! was in hand, an area was pressed, and `C` asked for the reason of the group that was not on the
//! table any more.

use camerata_ui_core::decide_now::NEXT_ROW_JUST_CAME;
use camerata_ui_core::tree::state::TreeIndex;

use super::*;
use crate::cockpit::tree::review_table::go_to_row;

impl Page {
    /// What the table says is in hand: what the palette, the keys and the pane act on.
    fn in_hand(&self) -> Option<TreeRef> {
        let link = LINK.with(|l| l.borrow().expect("the page"));
        self.page.vdom.in_scope(ScopeId::APP, || {
            link.peek()
                .expect("the table is on the page")
                .cursor
                .call(())
        })
    }

    /// Press `key` with the table in focus.
    pub(super) async fn key(&mut self, key: &str) {
        let table = *self.page.keyed_regions().first().expect("the table");
        self.page.press_key(table, Key::Character(key.to_string()));
        self.page.pump(200).await;
    }

    pub(super) async fn press(&mut self, mark: &str) {
        self.page.click(mark);
        self.page.pump(150).await;
    }

    /// The marks the table draws: `(groups, rows)`.
    fn marks(&self) -> (usize, usize) {
        let html = self.html();
        let of = |class: &str| {
            let opened = format!("class=\"{class}");
            let found = html.match_indices(&opened).filter(|(at, _)| {
                let rest = &html[at + "class=\"".len()..];
                let class = &rest[..rest.find('"').expect("the end of the class")];
                class.split_whitespace().any(|c| c == "focused")
            });
            found.count()
        };
        (of("tree-node"), of("site-row"))
    }

    /// The mark, the keys and the pane are on one thing, or there is none of them.
    fn agrees(&self, after: &str) {
        let marks = self.marks();
        let html = self.html();
        // The button of a group's pane, and a row's.
        let group_pane = html.contains(BATCH_DEBT_NOW);
        let row_pane = html.contains(CONFIRM);
        let want = match self.in_hand() {
            None => ((0, 0), false, false),
            Some(TreeRef::Node(_)) => ((1, 0), group_pane, false),
            // A row far down the list is marked and not drawn yet.
            Some(TreeRef::Site { .. }) => ((0, marks.1.min(1)), false, true),
        };
        assert_eq!((marks, group_pane, row_pane), want, "after {after}");
    }

    pub(super) fn area_buttons(&self) -> Vec<String> {
        let index = TreeIndex::new(&dataset_base().tree);
        index.roots().map(|n| n.id.clone()).collect()
    }
}

fn number_on_area(html: &str, area: &str) -> usize {
    let button = &html[html
        .find(&format!("data-area=\"{area}\""))
        .unwrap_or_else(|| panic!("no {area}"))..];
    let from = button.find("review-area-open\">").expect("a number") + "review-area-open\">".len();
    let digits = button[from..].chars().take_while(|c| *c != '<');
    let digits: String = digits.filter(char::is_ascii_digit).collect();
    digits.parse().expect("a number")
}

/// Points 7 and 12, as the tester did it: a group is marked, another area is pressed, then `C` and
/// `T`. Both asked for the reason of the hidden group.
#[tokio::test(flavor = "current_thread")]
async fn a_key_after_an_area_button_does_nothing_to_the_group_that_is_hidden_now() {
    let (data, node, _) = group_with_major_rows();
    let area = data.tree.nodes.iter().find(|n| n.id == node).cloned();
    let area = TreeIndex::new(&data.tree)
        .path_to(&area.expect("the group").id)
        .first()
        .cloned()
        .expect("its area");
    let mut on = Page::over(data, Some(Door::Node { id: node.clone() })).await;
    assert_eq!(on.in_hand(), Some(TreeRef::Node(node)));
    on.agrees("the door");
    let areas = on.area_buttons();
    let other = areas.into_iter().find(|a| *a != area).expect("another");
    on.press(&format!("area:{other}")).await;
    assert_eq!(on.in_hand(), None);
    on.agrees("another area");
    for key in ["c", "t", "i", "f", "e"] {
        on.key(key).await;
        let html = on.html();
        for form in ["batch-sentence", PROMPT_REASON, PROMPT_ABOUT] {
            assert!(
                !html.contains(&format!("data-control=\"{form}\""))
                    && !html.contains(&format!("class=\"{form}")),
                "{key} opened {form}"
            );
        }
    }
    assert!(on.written().is_empty(), "{:?}", on.written());
    assert!(
        !on.toasts().contains("Nothing is decided"),
        "{}",
        on.toasts()
    );
}

/// Every button of the toolbar, one after the other and two together, with a row in hand and with a
/// group: the number on the button is the rows that come up, and the mark, the pane and the keys
/// stay on one thing.
#[tokio::test(flavor = "current_thread")]
async fn after_every_filter_the_number_the_rows_and_the_mark_agree() {
    let row = open_row(&dataset_base());
    let group = row.group_path[2].clone();
    for door in [door_to(&row), Door::Node { id: group }] {
        let mut on = Page::on(Some(door)).await;
        on.agrees("the door");
        let statuses = StateTab::ALL.map(|t| format!("tab:{}", t.slug()));
        let areas = on.area_buttons();
        let chips = Chip::ALL.map(|c| format!("chip:{}", c.slug()));
        for status in &statuses {
            on.press(status).await;
            on.agrees(status);
            for area in &areas {
                let said = number_on_area(&on.html(), area);
                on.press(&format!("area:{area}")).await;
                let after = format!("{status} and {area}");
                assert_eq!(rows_shown(&on.html()).0, said, "{after}");
                on.agrees(&after);
            }
            on.press("area:all").await;
        }
        on.press("tab:all").await;
        for chip in &chips {
            on.press(chip).await;
            on.agrees(chip);
            for area in &areas {
                let said = number_on_area(&on.html(), area);
                on.press(&format!("area:{area}")).await;
                let after = format!("{chip} and {area}");
                assert_eq!(rows_shown(&on.html()).0, said, "{after}");
                on.agrees(&after);
            }
            on.press("area:all").await;
            on.press(chip).await;
        }
    }
}

/// The Engine Check's number follows the other filters like every other one (point 6).
#[tokio::test(flavor = "current_thread")]
async fn the_engine_check_says_how_many_rows_it_shows_under_the_other_filters() {
    let mut on = Page::on(None).await;
    for area in on.area_buttons() {
        on.press(&format!("area:{area}")).await;
        let said = number_on(&on.html(), &format!("data-chip=\"{ENGINE_CHIP}\""));
        on.press(&format!("chip:{ENGINE_CHIP}")).await;
        assert_eq!(rows_shown(&on.html()).0, said, "{area}");
        on.press(&format!("chip:{ENGINE_CHIP}")).await;
    }
}

/// Another order: a row in hand keeps its mark, and a group has none in a list without groups.
#[tokio::test(flavor = "current_thread")]
async fn after_every_order_the_mark_and_the_keys_agree() {
    let row = open_row(&dataset_base());
    let mut on = Page::on(Some(door_to(&row))).await;
    let link = LINK.with(|l| l.borrow().expect("the page"));
    for order in ReviewOrder::ALL.into_iter().chain(ReviewOrder::ALL) {
        on.page.vdom.in_scope(ScopeId::APP, || {
            let table = link.peek().expect("the table");
            table
                .run
                .call(camerata_ui_core::palette::PaletteAction::SetTableOrder(
                    order,
                ))
        });
        on.page.pump(200).await;
        on.agrees(order.label());
        assert!(
            matches!(on.in_hand(), Some(TreeRef::Site { key, .. }) if key == row.site_key),
            "{order:?}"
        );
    }
}

/// A form for a reason is open, nothing typed, and its row leaves the table: the form closes. With
/// a reason typed it stays, and says which row it is for.
#[tokio::test(flavor = "current_thread")]
async fn an_open_form_never_outlives_its_row_unseen() {
    let row = open_row(&dataset_base());
    for typed in ["", "a generated file"] {
        let mut on = Page::on(Some(door_to(&row))).await;
        on.key("i").await;
        assert!(on.html().contains("queue-reason-prompt"));
        if !typed.is_empty() {
            on.page.type_text(PROMPT_REASON, typed);
            on.page.pump(50).await;
        }
        on.press("tab:confirmed").await;
        assert_eq!(on.in_hand(), None);
        if typed.is_empty() {
            assert!(!on.html().contains("queue-reason-prompt"), "it closed");
            continue;
        }
        assert_eq!(on.prompt_is_for(), format!("{}:{}", row.path, row.line));
        assert!(on.html().contains(typed));
        on.page.click(PROMPT_COMMIT);
        on.page.pump(200).await;
        let written = on.written();
        let [Written::Decision(req)] = written.as_slice() else {
            panic!("one decision: {written:?}");
        };
        assert_eq!(req.key, row.site_key, "the row the form named");
    }
}

/// In a list without groups there is no group in hand, whatever the table was on before, and a way
/// to a group goes to the order that has groups.
#[tokio::test(flavor = "current_thread")]
async fn a_way_to_a_group_from_a_list_without_groups_shows_the_group() {
    let (data, node, _) = group_with_major_rows();
    for order in [ReviewOrder::Flat, ReviewOrder::CriticalFirst] {
        let mut on = Page::over(data.clone(), None).await;
        let mut state = on.kept(|k| k.state);
        on.page.vdom.in_scope(ScopeId::APP, || {
            state.write().set_order(&TreeIndex::new(&data.tree), order);
        });
        on.press("tab:merged").await;
        let mut slot = DOOR_SLOT.with(|d| d.borrow().expect("the page"));
        on.page.vdom.in_scope(ScopeId::APP, || {
            slot.set(Some(Door::Node { id: node.clone() }));
        });
        on.page.pump(300).await;
        assert_eq!(on.in_hand(), Some(TreeRef::Node(node.clone())), "{order:?}");
        on.agrees("the way to a group");
    }
}

/// The table is over the Queue, and a jump goes to a row in a closed group: it is in hand at once.
#[tokio::test(flavor = "current_thread")]
async fn a_jump_marks_the_row_it_goes_to() {
    let row = open_row(&dataset_base());
    let mut on = Page::on(None).await;
    on.press("tab:confirmed").await;
    go_to_row(
        &on.page.vdom,
        &row.site_key,
        &row.rule_id,
        &row.group_path[2],
    );
    on.page.pump(400 + HANDED_OVER_MS).await;
    assert!(matches!(on.in_hand(), Some(TreeRef::Site { key, .. }) if key == row.site_key));
    on.agrees("the jump");
    on.key("c").await;
    let written = on.written();
    let [Written::Decision(req)] = written.as_slice() else {
        panic!("one decision: {written:?}");
    };
    assert_eq!(
        (&req.key, &req.state),
        (&row.site_key, &DecisionState::Confirmed)
    );
}

/// Point 10: under Unresolved the next row is in hand by itself after a decision, one key a row.
/// A key pressed in the same breath may be meant for the row that left: it decides nothing and
/// says so, and a Down steps over no row.
#[tokio::test(flavor = "current_thread")]
async fn after_a_decision_the_next_row_is_in_hand_and_a_quick_second_press_decides_nothing() {
    let row = open_row(&dataset_base());
    let mut on = Page::on(Some(door_to(&row))).await;
    on.press("tab:unresolved").await;
    let first = on.in_hand().expect("the row");
    let table = *on.page.keyed_regions().first().expect("the table");
    let c = || Key::Character("c".to_string());
    on.page.press_key(table, c());
    for _ in 0..100 {
        on.page.pump(10).await;
        if on.in_hand().is_some_and(|now| now != first) {
            break;
        }
    }
    let next = on.in_hand().expect("the next row");
    assert!(next != first && matches!(next, TreeRef::Site { .. }));
    // At once: a second press of the same key, then the Down that used to be needed.
    let table = *on.page.keyed_regions().first().expect("the table");
    on.page.press_key(table, c());
    on.page.pump(10).await;
    assert_eq!(on.written().len(), 1, "one key, one row");
    assert!(on.toasts().contains(NEXT_ROW_JUST_CAME), "{}", on.toasts());
    on.page.press_key(table, Key::ArrowDown);
    on.page.pump(10).await;
    assert_eq!(on.in_hand(), Some(next.clone()), "no row is stepped over");
    // After a look at it the same key decides it, with no Down in between.
    on.page.pump(HANDED_OVER_MS + 50).await;
    on.agrees("the first decision");
    on.key("c").await;
    let written = on.written();
    let [_, Written::Decision(second)] = written.as_slice() else {
        panic!("two decisions: {written:?}");
    };
    assert!(matches!(&next, TreeRef::Site { key, .. } if *key == second.key));
}

/// Pump until the row in hand is not `first` any more, and give back the one that is.
async fn the_next_row(on: &mut Page, first: &TreeRef) -> TreeRef {
    for _ in 0..200 {
        on.page.pump(10).await;
        if let Some(now) = on.in_hand().filter(|now| now != first) {
            return now;
        }
    }
    panic!("the next row never came into hand");
}

/// Review of the tester's fixes, must-fix 1: the save is slow, "Confirmed" is pressed again and
/// lands just after the next row has come up. So for the pane's other two decisions, which are
/// under the pointer when the row before went to another status.
#[tokio::test(flavor = "current_thread")]
async fn a_press_with_the_mouse_right_after_the_next_row_came_up_decides_nothing() {
    for (tab, first_press, second_press) in [
        ("tab:unresolved", CONFIRM, CONFIRM),
        ("tab:tech-debt", CONFIRM, MOVE_TO_UNRESOLVED),
        ("tab:tech-debt", CONFIRM, DEBT_BUCKET),
    ] {
        // One list without groups, so Down marks its first row.
        let mut on = Page::on(None).await;
        on.flat().await;
        on.press(tab).await;
        let table = *on.page.keyed_regions().first().expect("the table");
        on.page.press_key(table, Key::ArrowDown);
        on.page.pump(150).await;
        let first = on.in_hand().expect("a row");
        on.writes.held_back.set(true);
        on.page.click(first_press);
        on.page.pump(600).await;
        assert_eq!(
            on.in_hand(),
            Some(first.clone()),
            "{tab}: still being saved"
        );
        on.writes.held_back.set(false);
        let next = the_next_row(&mut on, &first).await;
        on.page.click(second_press);
        on.page.pump(50).await;
        let written = on.written();
        assert_eq!(written.len(), 1, "{tab}, {second_press}: {written:?}");
        assert_eq!(on.in_hand(), Some(next.clone()));
        assert!(
            on.toasts().contains("only just come up"),
            "{tab}, {second_press}: {}",
            on.toasts()
        );
        // After a look at the row the same button is for it.
        on.page.pump(HANDED_OVER_MS + 50).await;
        on.page.click(second_press);
        on.page.pump(100).await;
        assert_eq!(on.written().len(), 2, "{tab}, {second_press}");
    }
}

/// A key held down decides the row it was pressed on, however many rows come up while it is down.
#[tokio::test(flavor = "current_thread")]
async fn a_key_held_down_in_the_table_decides_one_row() {
    let row = open_row(&dataset_base());
    let mut on = Page::on(Some(door_to(&row))).await;
    on.press("tab:unresolved").await;
    let first = on.in_hand().expect("the row");
    let table = *on.page.keyed_regions().first().expect("the table");
    let c = || Key::Character("c".to_string());
    on.page.press_key(table, c());
    // Longer than the time in which a key is still taken for the row before.
    for _ in 0..40 {
        on.page.pump(25).await;
        on.page.repeat_key(table, c());
    }
    on.page.pump(100).await;
    let written = on.written();
    let [Written::Decision(req)] = written.as_slice() else {
        panic!("one decision: {written:?}");
    };
    assert!(matches!(&first, TreeRef::Site { key, .. } if *key == req.key));
    assert_ne!(on.in_hand(), Some(first), "the next row is in hand");
}
