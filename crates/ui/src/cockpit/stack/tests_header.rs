//! #800: the Queue's group header, driven the way a reviewer drives it. The real `FindingsTable`
//! (with the rule options source around it) is mounted over a fake server; each control of the
//! header is clicked or keyed through the element ids the VirtualDom reports, and the assertions
//! read what the screen then shows and what the table did.
//!
//! Covers the ruling's Tests section: the header renders the sentence and count; each bulk
//! button does what the old bar's did; **Option** opens the popover and **Change** stages the
//! override; **Esc** moves the focus; the **Rule options** view lists a zero-violation rule and
//! its Change works. **G** is a document-level key (chorale's grid stops every key that reaches
//! it), so its decision is tested as the pure function the bridge calls, and the whole path in
//! the click-through.

use super::tests_a::*;
use super::*;

use camerata_ui_core::order_preset::OrderPreset;
use dioxus::dioxus_core::ElementId;

use super::super::scan::{
    header_control_id, header_first_control_id, header_rule_for_cursor, option_button_id,
    QUEUE_KEYS_JS,
};

fn change(vdom: &VirtualDom, id: ElementId, value: &str) {
    send(
        vdom,
        "change",
        id,
        Box::new(dioxus::html::SerializedFormData::new(
            value.to_string(),
            Vec::new(),
        )),
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_header_renders_the_sentence_and_the_row_count_on_one_line() {
    WITH_OPTIONS.with(|o| o.set(false));
    let (vdom, _seen, _server, _env) = mount(deviations(3), OrderPreset::Curated, "ok").await;
    let page = html(&vdom);
    assert!(
        page.contains("3 of 40 sites deviate from"),
        "the sentence on the header; html=\n{page}"
    );
    assert!(page.contains("3 rows"), "the row count; html=\n{page}");
    assert_eq!(
        page.matches("class=\"queue-hdr\"").count(),
        1,
        "one line for the (collapsed) rule group; html=\n{page}"
    );
    for label in ["Review stacked", "Confirm all 3", "False positive all 3"] {
        assert!(page.contains(label), "{label}; html=\n{page}");
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn confirm_all_on_the_header_confirms_every_row_of_the_group() {
    WITH_OPTIONS.with(|o| o.set(false));
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    click(&vdom, seen.element(&header_control_id("confirm", "API-1")));
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 3, "all three rows");
    assert!(
        !html(&vdom).contains("Confirm all"),
        "the decided group leaves the Unresolved table"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn false_positive_all_on_the_header_asks_for_the_reason_first() {
    WITH_OPTIONS.with(|o| o.set(false));
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    click(&vdom, seen.element(&header_control_id("fp", "API-1")));
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("<textarea"),
        "the on-demand reason prompt is up; html=\n{page}"
    );
    assert!(
        page.contains("3 findings"),
        "naming the count; html=\n{page}"
    );
    assert_eq!(
        state_count(TriageState::FalsePositive),
        0,
        "nothing moves until the reason is written"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn review_stacked_on_the_header_sends_one_batch_for_the_groups_rows() {
    WITH_OPTIONS.with(|o| o.set(false));
    let (mut vdom, mut seen, server, _env) = mount(deviations(3), OrderPreset::Curated, "ok").await;
    click(&vdom, seen.element(&bar_door_id(0)));
    settle(&mut vdom, &mut seen).await;
    let sent = batches(&server).await;
    assert_eq!(sent.len(), 1, "one batch request: {sent:?}");
    assert_eq!(sent[0]["items"].as_array().map(Vec::len), Some(3));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_rule_id_on_the_header_opens_the_rule_hub() {
    WITH_OPTIONS.with(|o| o.set(false));
    HUB_REQUESTS.with(|r| r.borrow_mut().clear());
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    click(&vdom, seen.element(&header_first_control_id("API-1")));
    settle(&mut vdom, &mut seen).await;
    let asked = HUB_REQUESTS.with(|r| r.borrow().clone());
    assert_eq!(asked, vec![("me/api".to_string(), "API-1".to_string())]);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn option_opens_a_popover_and_change_stages_the_override() {
    WITH_OPTIONS.with(|o| o.set(true));
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    let page = html(&vdom);
    assert!(
        page.contains("Option: URI-versioned endpoints (AI recommended)"),
        "the Option button names the option in force; html=\n{page}"
    );
    assert!(
        !page.contains("queue-opt-pop"),
        "closed to begin with; html=\n{page}"
    );

    click(&vdom, seen.element(&option_button_id("API-1")));
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("queue-opt-pop"),
        "popover open; html=\n{page}"
    );
    assert!(
        page.contains("Evaluated against"),
        "the control line; html=\n{page}"
    );
    assert!(page.contains("Why?"), "html=\n{page}");

    change(
        &vdom,
        seen.element(&header_control_id("change", "API-1")),
        "header",
    );
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("Option: Header-versioned"),
        "the button now names the staged option; html=\n{page}"
    );
    assert!(
        page.contains("Re-run inspection for 1 changed rule"),
        "the staged override waits for a re-run; html=\n{page}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_closes_the_popover_and_returns_focus_to_the_option_button() {
    WITH_OPTIONS.with(|o| o.set(true));
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    click(&vdom, seen.element(&option_button_id("API-1")));
    settle(&mut vdom, &mut seen).await;
    key(
        &vdom,
        seen.element(&header_control_id("pop", "API-1")),
        "Escape",
    );
    settle(&mut vdom, &mut seen).await;
    assert!(
        !html(&vdom).contains("queue-opt-pop"),
        "Esc closed the popover"
    );
    assert_eq!(last_focus(), Some(option_button_id("API-1")));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_click_outside_closes_the_popover() {
    WITH_OPTIONS.with(|o| o.set(true));
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    click(&vdom, seen.element(&option_button_id("API-1")));
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("queue-opt-pop"), "open first");
    // The backdrop covers the page behind the popover: a click there is a click outside.
    click(&vdom, seen.element(&header_control_id("backdrop", "API-1")));
    settle(&mut vdom, &mut seen).await;
    assert!(
        !html(&vdom).contains("queue-opt-pop"),
        "a click outside closed the popover"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_from_a_header_control_returns_the_keyboard_to_the_grid() {
    WITH_OPTIONS.with(|o| o.set(false));
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    key(
        &vdom,
        seen.element(&header_control_id("hdr", "API-1")),
        "Escape",
    );
    settle(&mut vdom, &mut seen).await;
    assert_eq!(
        last_focus(),
        Some("queue-grid".to_string()),
        "Esc from a header control gives the grid the keyboard"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_rule_options_view_lists_a_zero_violation_rule_and_its_change_works() {
    WITH_OPTIONS.with(|o| o.set(true));
    SHOW_RULE_OPTIONS.with(|o| o.set(true));
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    SHOW_RULE_OPTIONS.with(|o| o.set(false));
    let page = html(&vdom);
    assert!(
        page.contains("CLEAN-1") && page.contains("API-1"),
        "both multi-option rules are rows, the one nothing violates included; html=\n{page}"
    );
    assert!(
        page.contains("rule-options-violations"),
        "with a violations cell; html=\n{page}"
    );
    assert!(
        !page.contains("queue-hdr"),
        "it is the rules view of the table, not the Queue; html=\n{page}"
    );
    change(
        &vdom,
        seen.element(&header_control_id("viewchange", "CLEAN-1")),
        "header",
    );
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("Re-run inspection for 1 changed rule"),
        "Change on a rule with no violations stages its override; html=\n{page}"
    );
    assert!(
        page.contains("Pending re-run"),
        "and says so on its row; html=\n{page}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_rule_options_button_counts_the_rules() {
    WITH_OPTIONS.with(|o| o.set(true));
    let (vdom, _seen, _server, _env) = mount(deviations(3), OrderPreset::Curated, "ok").await;
    let page = html(&vdom);
    assert!(
        page.contains("rule-options-tab") && page.contains("(2)"),
        "the view button counts both multi-option rules; html=\n{page}"
    );
}

#[test]
fn g_goes_to_the_header_of_the_cursors_rule() {
    use chorale_core::{set_grouping, ActiveCell, ColumnId};
    let rows = camerata_ui_core::order_preset::order_rows(
        OrderPreset::Curated,
        deviations(2)
            .into_iter()
            .map(|f| (chorale_core::RowId::new(), f))
            .collect(),
    );
    let mut state =
        super::super::scan::finding_table_state(rows, vec!["me/api".to_string()], false);
    state = set_grouping(
        &state,
        super::super::scan::group_columns(OrderPreset::Curated),
    );
    // Row 0 of the grouped view is the rule's header, row 1 its file's header, row 2 a data row.
    for at in [0usize, 1, 2] {
        state.active_cell = Some(ActiveCell::new(at, ColumnId("repo")));
        assert_eq!(
            header_rule_for_cursor(&state, OrderPreset::Curated),
            Some("API-1".to_string()),
            "from row {at}"
        );
    }
    state.active_cell = None;
    assert_eq!(header_rule_for_cursor(&state, OrderPreset::Curated), None);
    assert_eq!(header_first_control_id("API-1"), "queue-hdr-rule-API-1");
}

#[test]
fn the_g_bridge_only_hears_the_grids_own_container() {
    assert!(
        QUEUE_KEYS_JS.contains("chorale-scroll-"),
        "only the grid's container"
    );
    assert!(
        QUEUE_KEYS_JS.contains("e.ctrlKey || e.metaKey || e.altKey"),
        "no chords"
    );
    assert!(QUEUE_KEYS_JS.contains(", true);"), "capture phase");
}
