//! What is typed in the stacked view's reason prompt stays for the cards it is for (decision 6 of
//! the navigation plan).

use super::tests_a::*;
use super::tests_b::{field_text, seeded, shaped_deviation};
use super::*;
use camerata_ui_core::order_preset::OrderPreset;
use dioxus::dioxus_core::ElementId;

const FIELD: &str = "queue-reason-input";

/// Press **Ignored** in the stack and answer the reason field's element.
async fn ignore(vdom: &mut VirtualDom, seen: &mut Seen) -> ElementId {
    let mark = seen.mark();
    click(vdom, seen.element(STACK_IGNORE_ID));
    settle(vdom, seen).await;
    seen.first_after(mark, "keydown")
}

async fn type_in(vdom: &mut VirtualDom, seen: &mut Seen, text: &str) {
    typed(vdom, seen.element(STACK_REASON_ID), text);
    settle(vdom, seen).await;
}

async fn press(vdom: &mut VirtualDom, seen: &mut Seen, at: ElementId, what: &str) {
    key(vdom, at, what);
    settle(vdom, seen).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_in_the_stacked_views_prompt_keeps_its_text() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    let field = ignore(&mut vdom, &mut seen).await;
    type_in(&mut vdom, &mut seen, "all three are gen").await;
    press(&mut vdom, &mut seen, field, "Escape").await;
    assert!(
        !html(&vdom).contains("queue-reason-prompt"),
        "Esc closes it"
    );
    assert!(
        probe().dispositions.peek().is_empty(),
        "and decides nothing"
    );
    let field = ignore(&mut vdom, &mut seen).await;
    assert_eq!(field_text(&html(&vdom), FIELD), "all three are gen");
    press(&mut vdom, &mut seen, field, "Escape").await;

    // One card less: the reason is not about those two. All three again: it is there.
    press(&mut vdom, &mut seen, panel, " ").await;
    assert_eq!(checked_cards(&html(&vdom)), 2);
    let field = ignore(&mut vdom, &mut seen).await;
    assert_eq!(field_text(&html(&vdom), FIELD), "");
    press(&mut vdom, &mut seen, field, "Escape").await;
    press(&mut vdom, &mut seen, panel, " ").await;
    assert_eq!(checked_cards(&html(&vdom)), 3);
    ignore(&mut vdom, &mut seen).await;
    assert_eq!(field_text(&html(&vdom), FIELD), "all three are gen");
}

/// The field opens with the reason the draft gave for the same shape. What the reviewer began to
/// type since then goes before it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn kept_text_wins_over_the_reason_filled_in() {
    let rows: Vec<_> = (1..=4).map(|n| shaped_deviation(n, "same line")).collect();
    let initial = seeded(&[&rows[0]], TriageState::Ignored, "vendored code");
    let (mut vdom, mut seen, _server, _env) = mount_in(
        rows,
        OrderPreset::Curated,
        "ok",
        TriageState::Unresolved,
        initial,
    )
    .await;
    open_from_bar(&mut vdom, &mut seen).await;
    let field = ignore(&mut vdom, &mut seen).await;
    assert_eq!(field_text(&html(&vdom), FIELD), "vendored code");
    type_in(&mut vdom, &mut seen, "vendored code, but").await;
    press(&mut vdom, &mut seen, field, "Escape").await;
    ignore(&mut vdom, &mut seen).await;
    assert_eq!(field_text(&html(&vdom), FIELD), "vendored code, but");
}
