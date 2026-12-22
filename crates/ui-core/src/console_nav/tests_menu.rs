//! The menu cursor: each key, disabled items skipped, the ends and every menu up to six items.

use super::*;

const ALL_ON: [bool; 4] = [true, true, true, true];
/// Items 0 and 2 disabled, like a paused project's repository items.
const GAPS: [bool; 5] = [false, true, false, true, true];

fn cursor(index: usize, enabled: &[bool]) -> MenuCursor {
    MenuCursor::on(index, enabled)
}

fn moved_to(press: MenuPress) -> Option<usize> {
    match press {
        MenuPress::Move(c) => c.index(),
        other => panic!("expected a move, got {other:?}"),
    }
}

#[test]
fn the_cursor_starts_on_the_first_enabled_item() {
    assert_eq!(MenuCursor::first(&ALL_ON).index(), Some(0));
    assert_eq!(MenuCursor::first(&GAPS).index(), Some(1));
}

#[test]
fn a_menu_with_nothing_enabled_has_no_cursor() {
    assert_eq!(MenuCursor::first(&[]).index(), None);
    assert_eq!(MenuCursor::first(&[false, false]).index(), None);
    assert_eq!(MenuCursor::on(1, &[false, false]).index(), None);
    for key in [MenuKey::Up, MenuKey::Down, MenuKey::Home, MenuKey::End] {
        assert_eq!(moved_to(MenuCursor::default().press(key, &[false])), None);
    }
    assert_eq!(
        MenuCursor::default().press(MenuKey::Enter, &[false]),
        MenuPress::Nothing
    );
}

#[test]
fn down_and_up_move_one_item() {
    assert_eq!(
        moved_to(cursor(1, &ALL_ON).press(MenuKey::Down, &ALL_ON)),
        Some(2)
    );
    assert_eq!(
        moved_to(cursor(2, &ALL_ON).press(MenuKey::Up, &ALL_ON)),
        Some(1)
    );
}

#[test]
fn down_and_up_skip_disabled_items() {
    assert_eq!(
        moved_to(cursor(1, &GAPS).press(MenuKey::Down, &GAPS)),
        Some(3)
    );
    assert_eq!(
        moved_to(cursor(3, &GAPS).press(MenuKey::Up, &GAPS)),
        Some(1)
    );
}

#[test]
fn the_cursor_stops_at_the_ends_and_does_not_wrap() {
    assert_eq!(
        moved_to(cursor(3, &ALL_ON).press(MenuKey::Down, &ALL_ON)),
        Some(3)
    );
    assert_eq!(
        moved_to(cursor(0, &ALL_ON).press(MenuKey::Up, &ALL_ON)),
        Some(0)
    );
    assert_eq!(
        moved_to(cursor(1, &GAPS).press(MenuKey::Up, &GAPS)),
        Some(1),
        "item 0 is disabled, so item 1 is the top"
    );
}

#[test]
fn home_and_end_go_to_the_first_and_last_enabled_items() {
    let enabled = [false, true, true, true, false];
    assert_eq!(
        moved_to(cursor(3, &enabled).press(MenuKey::Home, &enabled)),
        Some(1)
    );
    assert_eq!(
        moved_to(cursor(1, &enabled).press(MenuKey::End, &enabled)),
        Some(3)
    );
}

#[test]
fn enter_opens_the_item_under_the_cursor() {
    assert_eq!(
        cursor(3, &GAPS).press(MenuKey::Enter, &GAPS),
        MenuPress::Open(3)
    );
}

#[test]
fn enter_never_opens_an_item_that_became_disabled() {
    let before = cursor(1, &ALL_ON);
    let now = [true, false, true, true];
    assert_eq!(before.press(MenuKey::Enter, &now), MenuPress::Nothing);
}

#[test]
fn enter_never_opens_an_item_that_is_gone() {
    let before = cursor(3, &ALL_ON);
    assert_eq!(
        before.press(MenuKey::Enter, &[true, true]),
        MenuPress::Nothing
    );
}

#[test]
fn focus_returns_to_the_item_left_from() {
    assert_eq!(MenuCursor::on(3, &GAPS).index(), Some(3));
    assert_eq!(MenuCursor::on(2, &ALL_ON).index(), Some(2));
}

#[test]
fn focus_returning_to_a_disabled_item_goes_to_the_next_enabled_one() {
    assert_eq!(MenuCursor::on(2, &GAPS).index(), Some(3));
    assert_eq!(MenuCursor::on(0, &GAPS).index(), Some(1));
}

#[test]
fn focus_returning_past_the_last_enabled_item_goes_to_the_last_one() {
    let enabled = [true, true, false, false];
    assert_eq!(MenuCursor::on(3, &enabled).index(), Some(1));
    assert_eq!(MenuCursor::on(9, &enabled).index(), Some(1));
}

#[test]
fn a_cursor_with_no_item_enters_the_menu_at_the_end_its_key_points_to() {
    let none = MenuCursor::default();
    assert_eq!(moved_to(none.press(MenuKey::Down, &GAPS)), Some(1));
    assert_eq!(moved_to(none.press(MenuKey::Home, &GAPS)), Some(1));
    assert_eq!(moved_to(none.press(MenuKey::Up, &GAPS)), Some(4));
    assert_eq!(moved_to(none.press(MenuKey::End, &GAPS)), Some(4));
    assert_eq!(none.press(MenuKey::Enter, &GAPS), MenuPress::Nothing);
}

#[test]
fn a_cursor_left_on_a_disabled_item_moves_to_an_enabled_one() {
    let stale = cursor(1, &ALL_ON);
    let now = [true, false, true, true];
    assert_eq!(moved_to(stale.press(MenuKey::Down, &now)), Some(2));
    assert_eq!(moved_to(stale.press(MenuKey::Up, &now)), Some(0));
}

/// Every menu of up to six items, every cursor (none or each index up to one past the end)
/// and every key: the cursor only ever rests on an enabled item, Enter only opens an enabled
/// item, and there is no cursor exactly when nothing is enabled.
#[test]
fn no_key_ever_lands_on_or_opens_a_disabled_item() {
    let keys = [
        MenuKey::Up,
        MenuKey::Down,
        MenuKey::Home,
        MenuKey::End,
        MenuKey::Enter,
    ];
    for len in 0..=6usize {
        for bits in 0u32..(1 << len) {
            let enabled: Vec<bool> = (0..len).map(|i| bits & (1 << i) != 0).collect();
            let any = enabled.iter().any(|on| *on);
            let mut cursors = vec![MenuCursor::default()];
            cursors.extend((0..=len).map(|i| MenuCursor { at: Some(i) }));
            for start in cursors {
                for key in keys {
                    match start.press(key, &enabled) {
                        MenuPress::Move(c) => match c.index() {
                            Some(i) => assert!(enabled[i], "{enabled:?} {start:?} {key:?}"),
                            None => assert!(!any, "{enabled:?} {start:?} {key:?}"),
                        },
                        MenuPress::Open(i) => {
                            assert_eq!(key, MenuKey::Enter);
                            assert!(enabled[i], "{enabled:?} {start:?}");
                            assert_eq!(start.index(), Some(i));
                        }
                        MenuPress::Nothing => assert_eq!(key, MenuKey::Enter),
                    }
                }
            }
        }
    }
}
