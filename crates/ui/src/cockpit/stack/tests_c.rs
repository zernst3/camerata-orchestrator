use super::*;

use super::tests_a::*;
use super::tests_b::*;

use std::any::Any;
use std::rc::Rc;

use camerata_ui_core::order_preset::OrderPreset;
use dioxus::dioxus_core::ElementId;
use dioxus::html::{Code, Key, Location, Modifiers, SerializedKeyboardData};

use super::super::palette::{
    option_id, route_chord, PALETTE_BUTTON_ID, PALETTE_INPUT_ID, RESTORE_LOG_MARK,
};
use super::super::scan::{RuleHubRequest, PANE_REASON_ID};
use super::super::viewer::{FOCUS_LOG, VIEWER_ID};

// ── Fix round: undo under an open prompt (M2) and the toolbar's pre-fill (L2) ─────────

/// Decide the first row with `fixture`, so an undo is armed and the cursor sits on its twin.
async fn decide_first_then_stand_on_the_twin(vdom: &mut VirtualDom, seen: &mut Seen) {
    let pane = arm_pane(vdom, seen).await;
    let mark = seen.mark();
    key(vdom, pane, "i");
    settle(vdom, seen).await;
    typed(vdom, seen.first_after(mark, "input"), "fixture");
    settle(vdom, seen).await;
    key(vdom, seen.first_after(mark, "keydown"), "Enter");
    settle(vdom, seen).await;
    assert_eq!(state_count(TriageState::Ignored), 1);
}

/// M2: an undo while the pane's prompt is open (pre-filled by memory) closes the prompt before
/// the cursor moves to the restored row, so no Enter can write the reason onto it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_undo_closes_the_panes_open_prompt_so_nothing_is_written_to_the_restored_row() {
    let rows = vec![
        shaped(7, "same line"),
        shaped(8, "same line"),
        shaped(9, "another line"),
    ];
    let (mut vdom, mut seen, _server, _env) =
        mount(rows.clone(), OrderPreset::CriticalFirst, "ok").await;
    decide_first_then_stand_on_the_twin(&mut vdom, &mut seen).await;

    // On the twin, I opens the prompt holding the remembered reason.
    let pane = arm_pane(&mut vdom, &mut seen).await;
    let mark = seen.mark();
    key(&vdom, pane, "i");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(field_text(&html(&vdom), "pane-reason-input"), "fixture");
    let field_keys = seen.first_after(mark, "keydown");

    // Undo while it is open: the decision is reverted AND the prompt is gone.
    click(&vdom, seen.element(super::super::scan::PANE_UNDO_ID));
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        !page.contains("pane-reason-input"),
        "the prompt closed: {page}"
    );
    assert!(page.contains("1 of 3"), "the cursor is on the restored row");
    // A late Enter at the old field reaches nothing.
    key(&vdom, field_keys, "Enter");
    settle(&mut vdom, &mut seen).await;
    assert!(
        probe().dispositions.peek().is_empty(),
        "nothing was written: {:?}",
        probe().dispositions.peek().keys().collect::<Vec<_>>()
    );
}

/// M2, viewer side: the viewer's own prompt closes on an undo too.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_undo_closes_the_viewers_open_prompt() {
    let rows = vec![shaped(7, "same line"), shaped(8, "same line")];
    let (mut vdom, mut seen, _server, _env) = mount(rows, OrderPreset::CriticalFirst, "ok").await;
    decide_first_then_stand_on_the_twin(&mut vdom, &mut seen).await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    key(&vdom, pane, "o");
    settle(&mut vdom, &mut seen).await;
    key(&vdom, seen.element(VIEWER_ID), "i");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(field_text(&html(&vdom), "pane-reason-input"), "fixture");

    click(&vdom, seen.element(super::super::viewer::VIEWER_UNDO_ID));
    settle(&mut vdom, &mut seen).await;
    assert!(
        !html(&vdom).contains("pane-reason-input"),
        "the prompt closed: {}",
        html(&vdom)
    );
    assert!(probe().dispositions.peek().is_empty(), "the undo landed");
}

/// L2: the toolbar's Ignore and False positive prompts start with a remembered reason by the
/// stack's rule: only when every selected row is offered the same one.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_toolbar_prompt_prefills_by_the_stacks_rule() {
    let prior = shaped(1, "same line");
    let rows = vec![
        prior.clone(),
        shaped(8, "same line"),
        shaped(9, "same line"),
        shaped(10, "a shape nobody decided"),
    ];
    let initial = seeded(&[&prior], TriageState::Ignored, "test fixture");
    let (mut vdom, mut seen, _server, _env) = mount_in(
        rows,
        OrderPreset::CriticalFirst,
        "ok",
        TriageState::Unresolved,
        initial,
    )
    .await;
    // The two twins (table rows 0 and 1): both offered the reason.
    let mark = seen.mark();
    select_and_press(&mut vdom, &mut seen, &[0, 1], TriageState::Ignored).await;
    let page = html(&vdom);
    assert!(page.contains("2 findings (required)"), "{page}");
    assert_eq!(field_text(&page, "queue-reason-input"), "test fixture");
    assert_eq!(state_count(TriageState::Ignored), 1, "nothing applied yet");

    // Add the row with no prior: the prompt is raised again for all three and starts empty.
    key(&vdom, seen.first_after(mark, "keydown"), "Escape");
    settle(&mut vdom, &mut seen).await;
    select_and_press(&mut vdom, &mut seen, &[2], TriageState::Ignored).await;
    let page = html(&vdom);
    assert!(page.contains("3 findings (required)"), "{page}");
    assert_eq!(field_text(&page, "queue-reason-input"), "", "{page}");
}

// ── The command palette (work order B.8, step 7d) ───────────────────────────────────
//
// These live here because they drive the Queue through the harness above. The palette's own
// rules are unit-tested in `camerata_ui_core::palette`; what is pinned here is that each
// entry reaches the function its button or key reaches, and the gate, the focus and the
// timer behaviour that only a mounted Queue can show.

/// A Ctrl or Cmd chord as the review bridge reports it, routed the way the bridge routes it:
/// `route_chord` through the palette slot the Queue registered. `dom_modal` is what the page
/// says about dialogs at the press (any `.rule-modal-overlay`).
async fn press_chord(
    vdom: &mut VirtualDom,
    seen: &mut Seen,
    pressed: &str,
    mods: KeyMods,
    dom_modal: bool,
) {
    let slot = probe().palette;
    vdom.in_runtime(|| route_chord(Some(slot), pressed, mods, dom_modal));
    settle(vdom, seen).await;
}

fn ctrl() -> KeyMods {
    KeyMods {
        ctrl: true,
        ..KeyMods::none()
    }
}

/// Ctrl+K, anywhere on the results screen (the focused element does not matter, so `_at` is
/// only kept so the call sites read as before).
async fn ctrl_k(vdom: &mut VirtualDom, seen: &mut Seen, _at: ElementId) {
    press_chord(vdom, seen, "k", ctrl(), false).await;
}

/// Whether the app prevented the default action of a keydown in the palette's field.
fn default_prevented(vdom: &VirtualDom, id: ElementId, named: Key, shift: bool) -> bool {
    let mods = if shift {
        Modifiers::SHIFT
    } else {
        Modifiers::empty()
    };
    let data = SerializedKeyboardData::new(
        named,
        Code::Unidentified,
        Location::Standard,
        false,
        mods,
        false,
    );
    let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(data)));
    let event = dioxus::dioxus_core::Event::new(platform, true);
    vdom.runtime().handle_event("keydown", event.clone(), id);
    !event.default_action_enabled()
}

/// Type `text` into the palette's field.
async fn type_in_palette(vdom: &mut VirtualDom, seen: &mut Seen, text: &str) {
    typed(vdom, seen.element(PALETTE_INPUT_ID), text);
    settle(vdom, seen).await;
}

/// Press `pressed` in the palette's field.
async fn press_in_palette(vdom: &mut VirtualDom, seen: &mut Seen, pressed: &str) {
    key(vdom, seen.element(PALETTE_INPUT_ID), pressed);
    settle(vdom, seen).await;
}

/// Open the palette over the focused pane, type `query` and press Enter.
async fn run_entry(vdom: &mut VirtualDom, seen: &mut Seen, pane: ElementId, query: &str) {
    ctrl_k(vdom, seen, pane).await;
    assert!(html(vdom).contains("pal-panel"), "the palette opened");
    type_in_palette(vdom, seen, query).await;
    press_in_palette(vdom, seen, "Enter").await;
}

fn toast_said(needle: &str) -> bool {
    probe()
        .toasts
        .peek()
        .iter()
        .any(|t| t.message.contains(needle))
}

/// The pane's "N of M" text.
fn pane_position(page: &str) -> String {
    let at = page.find("pane-pos").expect("the pane's position");
    let tail = &page[at..];
    let from = tail.find('>').unwrap() + 1;
    let to = tail.find("</span>").unwrap();
    tail[from..to].to_string()
}

/// How many lines the open palette lists.
fn palette_lines(page: &str) -> usize {
    page.matches("role=\"option\"").count()
}

fn dispositions_of(probe: Probe) -> Vec<(TriageState, String)> {
    let mut out: Vec<_> = probe
        .dispositions
        .peek()
        .values()
        .map(|d| (d.state, d.reason.clone()))
        .collect();
    out.sort_by_key(|(s, _)| s.label());
    out
}

/// Ctrl+K opens it with the review's entries listed, and the toolbar button and Cmd+K open
/// it too.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ctrl_k_and_the_toolbar_button_open_the_palette() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    assert!(!html(&vdom).contains("pal-panel"), "closed until asked for");
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    let page = html(&vdom);
    assert!(page.contains("pal-panel"), "{page}");
    assert!(page.contains("Confirm this finding"));
    assert!(page.contains("Mark this finding a false positive"));
    assert!(page.contains("Next finding"));
    assert!(page.contains("Open in the code viewer"));
    assert!(page.contains("Pause the review timer"));
    assert!(page.contains("Show the review time"));
    assert!(
        !page.contains("Undo the last decision"),
        "no undo is live, so no such line"
    );

    press_in_palette(&mut vdom, &mut seen, "Escape").await;
    assert!(!html(&vdom).contains("pal-panel"));
    click(&vdom, seen.element(PALETTE_BUTTON_ID));
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("pal-panel"), "the Commands button");
    press_in_palette(&mut vdom, &mut seen, "Escape").await;
    let cmd = KeyMods {
        meta: true,
        ..KeyMods::none()
    };
    press_chord(&mut vdom, &mut seen, "k", cmd, false).await;
    assert!(html(&vdom).contains("pal-panel"), "Cmd+K");
    // Only the palette's chord: Ctrl+J is nothing.
    press_in_palette(&mut vdom, &mut seen, "Escape").await;
    press_chord(&mut vdom, &mut seen, "j", ctrl(), false).await;
    assert!(!html(&vdom).contains("pal-panel"));
}

/// Typing narrows the list as it goes, and a query nothing matches says so.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn typing_filters_the_list_as_you_go() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    let all = palette_lines(&html(&vdom));
    type_in_palette(&mut vdom, &mut seen, "false").await;
    let page = html(&vdom);
    assert!(page.contains("false positive"));
    assert!(!page.contains("Confirm this finding"), "narrowed: {page}");
    let some = palette_lines(&page);
    assert!(some < all && some >= 1, "{some} of {all}");
    type_in_palette(&mut vdom, &mut seen, "zzzz").await;
    let page = html(&vdom);
    assert!(page.contains("No command matches"), "{page}");
    assert_eq!(palette_lines(&page), 0, "{page}");
    // Enter with nothing shown runs nothing and the palette stays.
    press_in_palette(&mut vdom, &mut seen, "Enter").await;
    assert!(html(&vdom).contains("pal-panel"));
    assert!(probe().dispositions.peek().is_empty());
}

/// Letters typed into the field are text. They are never the pane's hotkeys.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn letters_typed_in_the_palette_are_not_dispositions() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    for letter in ["c", "i", "t", "f", "o", "b"] {
        press_in_palette(&mut vdom, &mut seen, letter).await;
    }
    assert!(probe().dispositions.peek().is_empty());
    assert!(!html(&vdom).contains("sk-panel"));
    assert!(html(&vdom).contains("pal-panel"));
}

/// `Confirm` from the palette is `C`: the same write, the same five-second undo. `Tech debt`
/// applies at once too.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_confirm_and_tech_debt_entries_do_what_their_keys_do() {
    // By the key first, for the reference result.
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    key(&vdom, pane, "c");
    settle(&mut vdom, &mut seen).await;
    let by_key = dispositions_of(probe());
    assert!(html(&vdom).contains("Confirmed 1 finding."));
    drop((vdom, seen, _server, _env));

    // Then by the palette, on a fresh Queue.
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    run_entry(&mut vdom, &mut seen, pane, "confirm").await;
    assert_eq!(dispositions_of(probe()), by_key, "the same write");
    assert!(
        html(&vdom).contains("Confirmed 1 finding."),
        "the same undo"
    );
    assert!(!html(&vdom).contains("pal-panel"), "and it closed");

    run_entry(&mut vdom, &mut seen, pane, "tech debt").await;
    assert_eq!(state_count(TriageState::TechDebt), 1);
}

/// `Ignore` and `False positive` from the palette raise the reason prompt, as `I` and `F`
/// do, and write nothing yet.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_reasoned_entries_prompt_like_their_keys() {
    for (query, hotkey, heading) in [
        ("ignore", "i", "Reason for \u{201c}Ignored\u{201d}"),
        (
            "false positive",
            "f",
            "Reason for \u{201c}False positive\u{201d}",
        ),
    ] {
        let (mut vdom, mut seen, _server, _env) =
            mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
        let pane = arm_pane(&mut vdom, &mut seen).await;
        key(&vdom, pane, hotkey);
        settle(&mut vdom, &mut seen).await;
        assert!(html(&vdom).contains(heading), "the key: {}", html(&vdom));
        drop((vdom, seen, _server, _env));

        let (mut vdom, mut seen, _server, _env) =
            mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
        let pane = arm_pane(&mut vdom, &mut seen).await;
        run_entry(&mut vdom, &mut seen, pane, query).await;
        let page = html(&vdom);
        assert!(page.contains(heading), "the palette: {page}");
        assert!(
            probe().dispositions.peek().is_empty(),
            "nothing written yet"
        );
        assert!(!page.contains("pal-panel"));
    }
}

/// `Next finding` is the Down arrow, `Review this group stacked` is `B`, and `Open in the
/// code viewer` is `O`.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_move_stack_and_open_entries_do_what_their_keys_do() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    assert!(pane_position(&html(&vdom)).starts_with("1 of"));
    run_entry(&mut vdom, &mut seen, pane, "next").await;
    assert!(pane_position(&html(&vdom)).starts_with("2 of"));
    run_entry(&mut vdom, &mut seen, pane, "previous").await;
    assert!(pane_position(&html(&vdom)).starts_with("1 of"));

    run_entry(&mut vdom, &mut seen, pane, "stacked").await;
    let page = html(&vdom);
    assert!(page.contains("sk-panel"), "B's stacked view: {page}");
    assert!(page.contains("data-stack-label=\"SQL-1\""));
    // Close it, and open the viewer the same way.
    let panel = seen.element(STACK_ID);
    key(&vdom, panel, "Escape");
    settle(&mut vdom, &mut seen).await;
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    run_entry(&mut vdom, &mut seen, pane, "code viewer").await;
    assert!(html(&vdom).contains(VIEWER_ID), "O's viewer");
    assert!(
        !FOCUS_LOG.with(|l| l.borrow().contains(&RESTORE_LOG_MARK.to_string())),
        "the viewer has the keyboard and the palette did not take it back"
    );
}

/// The order entries set the cut the Order select sets; the current cut is not listed.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_order_entry_sets_the_queues_cut() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::Curated, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    assert!(!html(&vdom).contains("Order the Queue: Curated"));
    type_in_palette(&mut vdom, &mut seen, "by file").await;
    press_in_palette(&mut vdom, &mut seen, "Enter").await;
    let page = html(&vdom);
    let at = page.find("queue-order-select").expect("the select");
    assert!(
        page[at..].contains("aria-label=\"Order the Queue\" value=\"by_file\""),
        "the select now shows the By file cut: {}",
        &page[at..at + 400]
    );
    // Reopened, the cut it left is listed and the one it is in is not.
    ctrl_k(&mut vdom, &mut seen, pane).await;
    let page = html(&vdom);
    assert!(page.contains("Order the Queue: Curated"), "{page}");
    assert!(!page.contains("Order the Queue: By file"));
}

/// `Undo` appears only while the undo is live, and it is the pane's undo.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_undo_entry_is_the_panes_undo() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    key(&vdom, pane, "c");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 1);
    run_entry(&mut vdom, &mut seen, pane, "undo").await;
    assert_eq!(state_count(TriageState::Confirmed), 0, "reverted");
    assert!(toast_said("Undone: 1 finding(s) put back."));
}

/// The timer entry is the strip's Pause / Resume button, and the stats entry is the strip's
/// Review time button.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_timer_and_stats_entries_are_the_strips_controls() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    assert!(
        html(&vdom).contains(">Pause<"),
        "the strip's button says Pause"
    );
    run_entry(&mut vdom, &mut seen, pane, "pause").await;
    let page = html(&vdom);
    assert!(
        page.contains(">Resume<"),
        "the strip's button now says Resume: {page}"
    );
    ctrl_k(&mut vdom, &mut seen, pane).await;
    assert!(
        html(&vdom).contains("Resume the review timer"),
        "and the palette says it too"
    );
    press_in_palette(&mut vdom, &mut seen, "Escape").await;

    let before = STATS_OPENED.with(std::cell::Cell::get);
    run_entry(&mut vdom, &mut seen, pane, "show the review time").await;
    assert_eq!(STATS_OPENED.with(std::cell::Cell::get), before + 1);
}

/// The pane's rule and detail buttons have palette lines. (The hub and the modal are hosted at
/// the results root, outside this harness, so what is pinned here is that the lines exist for
/// a focused row and run without writing.)
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_hub_and_detail_entries_exist_for_a_focused_row_and_write_nothing() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    let page = html(&vdom);
    assert!(
        page.contains("Show the full detail of this finding"),
        "{page}"
    );
    assert!(page.contains("Open the Rule Hub for this finding"));
    press_in_palette(&mut vdom, &mut seen, "Escape").await;
    assert!(probe().detail.peek().is_none());
    run_entry(&mut vdom, &mut seen, pane, "full detail").await;
    assert_eq!(
        probe()
            .detail
            .peek()
            .as_ref()
            .map(|f| (f.rule_id.clone(), f.line)),
        Some(("SQL-1".to_string(), 7)),
        "the pane's Full detail callback was called with the focused finding"
    );
    // The dialog is up now, so the palette is (rightly) refused until it is closed.
    let mut detail = probe().detail;
    vdom.in_runtime(|| detail.set(None));
    settle(&mut vdom, &mut seen).await;
    let before = HUB_REQUESTS.with(|r| r.borrow().len());
    run_entry(&mut vdom, &mut seen, pane, "rule hub").await;
    assert_eq!(
        HUB_REQUESTS.with(|r| r.borrow()[before..].to_vec()),
        vec![("me/api".to_string(), "SQL-1".to_string())],
        "the pane's rule button callback was called for the focused rule"
    );
    assert!(probe().dispositions.peek().is_empty());
}

/// A line of the list can be clicked, and runs that entry.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn clicking_a_line_runs_it() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    // Line 0 is the first decision entry: Confirm.
    click(&vdom, seen.element(&option_id(0)));
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 1);
    assert!(!html(&vdom).contains("pal-panel"));
}

/// Down moves the highlight, and Enter runs the highlighted line.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_arrows_move_the_highlight_and_enter_runs_it() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    // Down once: the second decision line (Ignore) is highlighted; Enter raises its prompt.
    press_in_palette(&mut vdom, &mut seen, "ArrowDown").await;
    press_in_palette(&mut vdom, &mut seen, "Enter").await;
    assert!(html(&vdom).contains("pane-reason-prompt"));
    assert!(probe().dispositions.peek().is_empty());
}

/// REFUSED while the pane's reason prompt is open, by both doors, with the reason said.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_palette_is_refused_under_the_panes_reason_prompt() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    key(&vdom, pane, "i");
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("pane-reason-prompt"));

    ctrl_k(&mut vdom, &mut seen, pane).await;
    assert!(!html(&vdom).contains("pal-panel"), "Ctrl+K refused");
    assert!(toast_said("Finish or cancel the reason first"));

    probe().toasts.clone().write().clear();
    click(&vdom, seen.element(PALETTE_BUTTON_ID));
    settle(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains("pal-panel"), "the button refused");
    assert!(toast_said("Finish or cancel the reason first"));
    assert!(
        html(&vdom).contains("pane-reason-prompt"),
        "and the prompt is still open"
    );
}

/// REFUSED while the toolbar's reason prompt is open too (it is a reason prompt as well).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_palette_is_refused_under_the_toolbars_reason_prompt() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    select_and_press(&mut vdom, &mut seen, &[0], TriageState::Ignored).await;
    assert!(html(&vdom).contains("queue-reason-prompt"));
    ctrl_k(&mut vdom, &mut seen, pane).await;
    assert!(!html(&vdom).contains("pal-panel"));
    assert!(toast_said("Finish or cancel the reason first"));
}

/// REFUSED while the stacked view is up over the Queue.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_palette_is_refused_over_the_stacked_view() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    let pane = seen.element(super::super::scan::DETAIL_PANE_ID);
    open_from_bar(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("sk-panel"));
    ctrl_k(&mut vdom, &mut seen, pane).await;
    assert!(!html(&vdom).contains("pal-panel"));
    assert!(toast_said(
        "Close the code viewer or the stacked view first"
    ));
}

/// REFUSED under every kind of dialog, with the reason said and nothing decided. The full
/// detail view and the Rule Hub are known by their state; the review-time view (and any dialog
/// not listed anywhere) is known by what the page reports from the DOM at the press.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_palette_is_refused_under_the_detail_the_hub_and_any_other_dialog() {
    for dialog in ["detail", "hub", "dom"] {
        let (mut vdom, mut seen, _server, _env) =
            mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
        let pane = arm_pane(&mut vdom, &mut seen).await;
        let (mut detail, mut hub) = (probe().detail, probe().hub);
        let dom_modal = dialog == "dom";
        match dialog {
            "detail" => vdom.in_runtime(|| detail.set(Some(defect(7)))),
            "hub" => vdom.in_runtime(|| {
                hub.set(Some(RuleHubRequest {
                    repo: "me/api".to_string(),
                    rule_id: "SQL-1".to_string(),
                }))
            }),
            _ => {}
        }
        settle(&mut vdom, &mut seen).await;
        press_chord(&mut vdom, &mut seen, "k", ctrl(), dom_modal).await;
        assert!(!html(&vdom).contains("pal-panel"), "{dialog}: refused");
        assert!(
            toast_said("Close the open dialog first"),
            "{dialog}: and says why"
        );
        // Enter would have been Confirm, the first line. Nothing can have run.
        key(&vdom, pane, "Enter");
        settle(&mut vdom, &mut seen).await;
        assert!(probe().dispositions.peek().is_empty(), "{dialog}");

        // Closed again, it opens.
        vdom.in_runtime(|| {
            detail.set(None);
            hub.set(None);
        });
        settle(&mut vdom, &mut seen).await;
        ctrl_k(&mut vdom, &mut seen, pane).await;
        assert!(
            html(&vdom).contains("pal-panel"),
            "{dialog}: open once closed"
        );
    }
}

/// The gate is checked again when an entry runs, not only when the palette opens: a reason
/// prompt that opens under an open palette (here by the pane's own key) stops the entry, and
/// the keyboard goes to that prompt, not to the pane (whose next key would drop the reason).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_entry_is_refused_if_a_reason_prompt_opened_under_the_palette() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    key(&vdom, pane, "i");
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("pane-reason-prompt"));
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    press_in_palette(&mut vdom, &mut seen, "Enter").await;
    assert!(
        probe().dispositions.peek().is_empty(),
        "Confirm did not run"
    );
    assert!(toast_said("Finish or cancel the reason first"));
    assert!(html(&vdom).contains("pane-reason-prompt"));
    assert!(!html(&vdom).contains("pal-panel"), "the palette closed");
    assert_eq!(
        last_focus(),
        Some(PANE_REASON_ID.to_string()),
        "the keyboard is in the open prompt"
    );
    assert!(
        !FOCUS_LOG.with(|l| l.borrow().contains(&RESTORE_LOG_MARK.to_string())),
        "and was not handed to the pane"
    );
}

/// Tab and Shift+Tab stay in the palette (their default is prevented), and ordinary typing
/// is left alone.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn tab_and_shift_tab_are_trapped_in_the_palette() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    let field = seen.element(PALETTE_INPUT_ID);
    assert!(default_prevented(&vdom, field, Key::Tab, false), "Tab");
    assert!(default_prevented(&vdom, field, Key::Tab, true), "Shift+Tab");
    assert!(
        !default_prevented(&vdom, field, Key::Character("a".to_string()), false),
        "a letter is still typed"
    );
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("pal-panel"), "and it is still open");
    assert!(probe().dispositions.peek().is_empty());
}

/// A line is checked again when it runs. Here the focused row is decided from under the open
/// palette: "Confirm this finding" has nothing to act on, so it says so and runs nothing.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_line_whose_row_is_gone_says_so_and_runs_nothing() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    // The one row is decided by its key; the table is empty and the palette still lists Confirm.
    key(&vdom, pane, "c");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 1);
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    press_in_palette(&mut vdom, &mut seen, "Enter").await;
    assert_eq!(
        state_count(TriageState::Confirmed),
        1,
        "nothing further was decided"
    );
    assert!(
        toast_said("is no longer available"),
        "{:?}",
        probe()
            .toasts
            .peek()
            .iter()
            .map(|t| t.message.clone())
            .collect::<Vec<_>>()
    );
    assert!(!html(&vdom).contains("pal-panel"));
    assert_eq!(
        last_focus(),
        Some(RESTORE_LOG_MARK.to_string()),
        "the keyboard goes back to where it was"
    );
}

/// The Pause line is not run as Resume. The timer is paused from under the open palette (as
/// the idle rule would), so the line saying "Pause" is stale: it says what it became.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_pause_line_is_not_run_as_resume_when_the_timer_flipped() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    assert!(html(&vdom).contains("Pause the review timer"));
    let handle = review();
    vdom.in_runtime(|| handle.toggle());
    settle(&mut vdom, &mut seen).await;
    assert!(
        html(&vdom).contains(">Resume<"),
        "the strip says Resume now"
    );
    type_in_palette(&mut vdom, &mut seen, "pause").await;
    press_in_palette(&mut vdom, &mut seen, "Enter").await;
    assert!(toast_said("changed while the palette was open"));
    assert!(
        html(&vdom).contains(">Resume<"),
        "the timer was not resumed by the stale line"
    );
    // Reopened, the line says what is true.
    ctrl_k(&mut vdom, &mut seen, pane).await;
    assert!(html(&vdom).contains("Resume the review timer"));
}

/// Esc closes it, changes nothing, and gives the keyboard back.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn escape_closes_the_palette_and_restores_focus() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    ctrl_k(&mut vdom, &mut seen, pane).await;
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    press_in_palette(&mut vdom, &mut seen, "Escape").await;
    assert!(!html(&vdom).contains("pal-panel"));
    assert!(probe().dispositions.peek().is_empty());
    assert_eq!(
        last_focus(),
        Some(RESTORE_LOG_MARK.to_string()),
        "the keyboard was given back"
    );
    // The chord closes it too, and a second Ctrl+K opens a fresh one.
    ctrl_k(&mut vdom, &mut seen, pane).await;
    type_in_palette(&mut vdom, &mut seen, "false").await;
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    ctrl_k(&mut vdom, &mut seen, pane).await;
    assert!(!html(&vdom).contains("pal-panel"), "the chord closes it");
    assert_eq!(
        last_focus(),
        Some(RESTORE_LOG_MARK.to_string()),
        "and gives the keyboard back"
    );
    ctrl_k(&mut vdom, &mut seen, pane).await;
    assert!(
        html(&vdom).contains("Confirm this finding"),
        "a clean field"
    );
}

/// An action that opens something with its own keyboard (the viewer, the stack, a prompt)
/// does not hand focus back over it; one that does not, does.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn focus_goes_back_after_a_plain_action_and_not_after_an_opening_one() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    run_entry(&mut vdom, &mut seen, pane, "next").await;
    assert_eq!(last_focus(), Some(RESTORE_LOG_MARK.to_string()));
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    run_entry(&mut vdom, &mut seen, pane, "ignore").await;
    assert!(
        !FOCUS_LOG.with(|l| l.borrow().contains(&RESTORE_LOG_MARK.to_string())),
        "the reason prompt keeps the keyboard it took"
    );
}

/// Palette activity is review activity: the overlay is a `data-review-surface`, which is what
/// the timer's bridge counts keys and clicks inside.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_palette_counts_as_a_review_surface_for_the_timer() {
    let (mut vdom, mut seen, _server, _env) =
        mount(vec![defect(7), defect(8)], OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    let closed = html(&vdom).matches("data-review-surface").count();
    ctrl_k(&mut vdom, &mut seen, pane).await;
    assert_eq!(
        html(&vdom).matches("data-review-surface").count(),
        closed + 1,
        "the open palette is one more review surface"
    );
    let open = html(&vdom);
    let at = open.find("pal-overlay").unwrap();
    assert!(
        open[at..(at + 60).min(open.len())].contains("data-review-surface"),
        "on the palette's own overlay: {open}"
    );
    press_in_palette(&mut vdom, &mut seen, "Escape").await;
    assert_eq!(html(&vdom).matches("data-review-surface").count(), closed);
}
