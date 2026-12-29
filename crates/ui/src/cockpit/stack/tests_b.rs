use super::*;

use super::tests_a::*;

use camerata_ui_core::order_preset::OrderPreset;
use camerata_ui_core::triage::{TechDebtBucket, TriageModel};
use dioxus::dioxus_core::ElementId;
use dioxus::html::{SerializedFocusData, SerializedFormData};

use super::super::viewer::VIEWER_ID;

// ── M1: a decision made elsewhere ───────────────────────────────────────────────────

/// Check a card on purpose, decide it in the viewer, come back: it is decided and unchecked,
/// and Confirm checked does not touch it again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_card_decided_in_the_viewer_comes_back_decided_and_unchecked() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    // Uncheck then check the first card: two explicit choices made while it is Unresolved.
    key(&vdom, panel, " ");
    key(&vdom, panel, " ");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(checked_cards(&html(&vdom)), 3);

    key(&vdom, panel, "Enter");
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("file line"), "the viewer opened");
    // Confirm the finding in the viewer.
    key(&vdom, seen.element(VIEWER_ID), "c");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 1);
    key(&vdom, seen.element(VIEWER_ID), "Escape");
    settle(&mut vdom, &mut seen).await;

    let page = html(&vdom);
    assert!(page.contains("sk-panel") && !page.contains("file line"));
    assert_eq!(
        page.matches("sk-status\" title=\"\">Confirmed<").count(),
        1,
        "{page}"
    );
    assert_eq!(
        checked_cards(&page),
        2,
        "the decided card is unchecked: its old choice was about the Unresolved card"
    );
    // And Confirm checked acts on the two that are checked, not on the decided one.
    key(&vdom, panel, "c");
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("Confirmed 2 findings."));
    assert_eq!(state_count(TriageState::Confirmed), 3);
}

// ── L3: a server that never answered ────────────────────────────────────────────────

/// A request nobody answered is not "could not be read at the inspected commit", and the
/// page is not counted as asked: coming back to it asks again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_unanswered_request_says_so_and_the_page_is_asked_again_on_return() {
    let (mut vdom, mut seen, server, _env) =
        mount(deviations(212), OrderPreset::Curated, "garbage").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("did not answer"), "{page}");
    assert!(
        !page.contains("could not be read at the inspected commit"),
        "{page}"
    );
    assert!(page.contains("sk-snippet"), "the stored lines are there");
    assert_eq!(batches(&server).await.len(), 1);

    key(&vdom, panel, ">");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(batches(&server).await.len(), 2, "page two is asked for");
    key(&vdom, panel, "<");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(
        batches(&server).await.len(),
        3,
        "page one was never answered, so it is asked again"
    );
}

// ── L5: the whole chain ─────────────────────────────────────────────────────────────

/// pane `B` -> stack -> `Enter` -> viewer -> `Esc` -> stack -> `Esc` -> pane, in one run, with
/// the keyboard going where each step says.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_whole_chain_pane_stack_viewer_stack_pane_returns_the_keyboard_each_step() {
    let rows = vec![defect(7), defect(8)];
    let (mut vdom, mut seen, _server, _env) = mount(rows, OrderPreset::CriticalFirst, "ok").await;
    let pane = seen.element(super::super::scan::DETAIL_PANE_ID);
    send(
        &vdom,
        "focusin",
        pane,
        Box::new(SerializedFocusData::default()),
    );
    settle(&mut vdom, &mut seen).await;

    let before = seen.mark();
    key(&vdom, pane, "b");
    settle(&mut vdom, &mut seen).await;
    let panel = seen.first_after(before, "keydown");
    assert!(html(&vdom).contains("sk-panel"));
    key(&vdom, panel, "j");

    key(&vdom, panel, "Enter");
    settle(&mut vdom, &mut seen).await;
    assert!(
        html(&vdom).contains("file line 8"),
        "the viewer is on the second card"
    );
    key(&vdom, seen.element(VIEWER_ID), "Escape");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(last_focus(), Some(STACK_ID.to_string()), "viewer to stack");
    assert!(html(&vdom).contains("sk-panel"));

    key(&vdom, panel, "Escape");
    settle(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains("sk-panel"));
    assert_eq!(
        last_focus(),
        Some(super::super::scan::DETAIL_PANE_ID.to_string()),
        "stack to pane"
    );
}

// ── The view, props only: the disabled state ────────────────────────────────────────

#[test]
fn under_the_prompt_the_acting_controls_render_disabled_and_otherwise_do_not() {
    let rows = deviations(2);
    let prompt = ToolbarReasonPrompt {
        state: TriageState::FalsePositive,
        rows,
    };
    let under = render_view(vec![card(10, true, None)], Some(prompt), None, None, true);
    // Four decision buttons, two page buttons and the card's Code button.
    assert_eq!(under.matches("disabled=true").count(), 7, "{under}");
    let idle = render_view(vec![card(10, true, None)], None, None, None, true);
    assert!(!idle.contains("disabled=true"), "{idle}");
}

// ── Every Queue decision button is `apply_rows` ─────────────────────────────────────

fn change(vdom: &VirtualDom, id: ElementId) {
    send(
        vdom,
        "change",
        id,
        Box::new(SerializedFormData::new("true".to_string(), Vec::new())),
    );
}

/// Tick the selection checkbox of each of `rows` (of `total`), then press the toolbar button
/// that moves them to `target`.
pub(super) async fn select_and_press(
    vdom: &mut VirtualDom,
    seen: &mut Seen,
    rows: &[usize],
    target: TriageState,
) {
    for r in rows {
        change(vdom, seen.row_box(*r));
    }
    settle(vdom, seen).await;
    click(
        vdom,
        seen.element(&super::super::scan::toolbar_button_id(target)),
    );
    settle(vdom, seen).await;
}

fn table_rows(vdom: &VirtualDom) -> usize {
    html(vdom).matches("data-chorale-index=\"").count()
}

fn preloaded(rows: &[FindingView], state: TriageState) -> HashMap<String, Disposition> {
    rows.iter()
        .map(|f| {
            (
                finding_key(f),
                Disposition {
                    state,
                    reason: if state.requires_reason() {
                        "earlier".into()
                    } else {
                        String::new()
                    },
                    bucket: TechDebtBucket::Later,
                },
            )
        })
        .collect()
}

/// "Confirm" and "Save as tech debt" write through `apply_rows`: the pane's undo names the
/// count, one click on it puts the rows back in the map AND in the table.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn confirm_and_tech_debt_buttons_go_through_apply_rows_with_an_undo() {
    for (target, expect, said) in [
        (
            TriageState::Confirmed,
            TriageState::Confirmed,
            "Confirmed 2 findings.",
        ),
        (
            TriageState::TechDebt,
            TriageState::TechDebt,
            "Marked 2 findings as Tech debt.",
        ),
    ] {
        let rows: Vec<FindingView> = (1..=3).map(defect).collect();
        let (mut vdom, mut seen, _server, _env) =
            mount(rows, OrderPreset::CriticalFirst, "ok").await;
        assert_eq!(table_rows(&vdom), 3);
        select_and_press(&mut vdom, &mut seen, &[0, 1], target).await;
        assert_eq!(state_count(expect), 2, "{target:?}");
        assert!(html(&vdom).contains(said), "{target:?}: {}", html(&vdom));
        assert_eq!(table_rows(&vdom), 1, "the two rows left the table");

        click(&vdom, seen.element(super::super::scan::PANE_UNDO_ID));
        settle(&mut vdom, &mut seen).await;
        assert!(probe().dispositions.peek().is_empty(), "{target:?}: undone");
        assert_eq!(table_rows(&vdom), 3, "{target:?}: and back on screen");
    }
}

/// "Ignore with reason" and "Mark false positive": the button raises the prompt (nothing is
/// written), a blank reason is refused in the one wording and the prompt stays, a reason
/// decides the selected rows with an undo.
async fn prompted_toolbar_case(target: TriageState, said: &str) {
    let rows: Vec<FindingView> = (1..=3).map(defect).collect();
    let (mut vdom, mut seen, _server, _env) = mount(rows, OrderPreset::CriticalFirst, "ok").await;
    let mark = seen.mark();
    select_and_press(&mut vdom, &mut seen, &[0, 1], target).await;
    let page = html(&vdom);
    assert!(page.contains("2 findings (required)"), "{target:?}: {page}");
    assert!(
        probe().dispositions.peek().is_empty(),
        "the button wrote nothing"
    );

    let field = seen.first_after(mark, "keydown");
    key(&vdom, field, "Enter");
    settle(&mut vdom, &mut seen).await;
    assert!(
        probe().dispositions.peek().is_empty(),
        "a blank reason is refused"
    );
    assert!(
        html(&vdom).contains("queue-reason-prompt"),
        "and the prompt stays"
    );
    assert!(probe().toasts.peek().iter().any(|t| t
        .message
        .contains("A reason is required to move 2 findings")));

    typed(&vdom, seen.first_after(mark, "input"), "a real reason");
    settle(&mut vdom, &mut seen).await;
    key(&vdom, field, "Enter");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(target), 2);
    assert!(probe()
        .dispositions
        .peek()
        .values()
        .all(|d| d.reason == "a real reason"));
    assert!(html(&vdom).contains(said), "{target:?}: {}", html(&vdom));
    click(&vdom, seen.element(super::super::scan::PANE_UNDO_ID));
    settle(&mut vdom, &mut seen).await;
    assert!(probe().dispositions.peek().is_empty(), "{target:?}: undone");
    assert_eq!(table_rows(&vdom), 3);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ignore_with_reason_goes_through_apply_rows() {
    prompted_toolbar_case(TriageState::Ignored, "Marked 2 findings as Ignored.").await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn mark_false_positive_goes_through_apply_rows() {
    prompted_toolbar_case(
        TriageState::FalsePositive,
        "Marked 2 findings as False positive.",
    )
    .await;
}

/// The "Move to ..." buttons of the other four tables, each from a table that holds three
/// rows already in that state. A target that needs a reason (Ignored) raises the prompt.
async fn move_case(from: TriageState, to: TriageState, said: &str, reason: Option<&str>) {
    let rows: Vec<FindingView> = (1..=3).map(defect).collect();
    let initial = preloaded(&rows, from);
    let (mut vdom, mut seen, _server, _env) =
        mount_in(rows, OrderPreset::CriticalFirst, "ok", from, initial).await;
    assert_eq!(table_rows(&vdom), 3, "{from:?}: the table holds its rows");
    let mark = seen.mark();
    select_and_press(&mut vdom, &mut seen, &[0, 1], to).await;
    if let Some(reason) = reason {
        assert_eq!(
            state_count(from),
            3,
            "{from:?} -> {to:?}: the button only asked"
        );
        let field = seen.first_after(mark, "keydown");
        key(&vdom, field, "Enter");
        settle(&mut vdom, &mut seen).await;
        assert_eq!(state_count(from), 3, "a blank reason is refused");
        typed(&vdom, seen.first_after(mark, "input"), reason);
        settle(&mut vdom, &mut seen).await;
        key(&vdom, field, "Enter");
        settle(&mut vdom, &mut seen).await;
    }
    assert_eq!(state_count(to), 2, "{from:?} -> {to:?}");
    assert_eq!(state_count(from), 1);
    assert!(
        html(&vdom).contains(said),
        "{from:?} -> {to:?}: {}",
        html(&vdom)
    );
    assert_eq!(table_rows(&vdom), 1);
    click(&vdom, seen.element(super::super::scan::PANE_UNDO_ID));
    settle(&mut vdom, &mut seen).await;
    assert_eq!(
        state_count(from),
        3,
        "{from:?} -> {to:?}: undo restores the earlier state"
    );
    assert_eq!(table_rows(&vdom), 3);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_move_to_buttons_go_through_apply_rows() {
    move_case(
        TriageState::Confirmed,
        TriageState::Unresolved,
        "Moved 2 findings back to Unresolved.",
        None,
    )
    .await;
    move_case(
        TriageState::Ignored,
        TriageState::TechDebt,
        "Marked 2 findings as Tech debt.",
        None,
    )
    .await;
    move_case(
        TriageState::FalsePositive,
        TriageState::Unresolved,
        "Moved 2 findings back to Unresolved.",
        None,
    )
    .await;
    move_case(
        TriageState::TechDebt,
        TriageState::Unresolved,
        "Moved 2 findings back to Unresolved.",
        None,
    )
    .await;
    // Tech debt -> Ignored needs a reason now; it used to move the rows with none.
    move_case(
        TriageState::TechDebt,
        TriageState::Ignored,
        "Marked 2 findings as Ignored.",
        Some("accepted risk"),
    )
    .await;
}

// ── The pane's prompt is bound to the row it was opened for ─────────────────────────

/// Open the I prompt on row A, click row B, type a reason, Enter: only A is decided. The
/// click is refused (as the stack's mouse doors are under its prompt), so the reason typed
/// for A cannot land on B.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_row_click_under_the_panes_prompt_does_not_retarget_the_reason() {
    let rows = vec![defect(7), defect(8)];
    let (mut vdom, mut seen, _server, _env) = mount(rows, OrderPreset::CriticalFirst, "ok").await;
    let pane = seen.element(super::super::scan::DETAIL_PANE_ID);
    send(
        &vdom,
        "focusin",
        pane,
        Box::new(SerializedFocusData::default()),
    );
    settle(&mut vdom, &mut seen).await;

    let mark = seen.mark();
    key(&vdom, pane, "i");
    settle(&mut vdom, &mut seen).await;
    assert!(
        html(&vdom).contains("pane-reason-prompt"),
        "the prompt is open"
    );

    // Row B (index 1) is clicked while the prompt is open.
    click(&vdom, seen.row_cell(1));
    settle(&mut vdom, &mut seen).await;
    assert!(
        probe()
            .toasts
            .peek()
            .iter()
            .any(|t| t.message.contains("Finish or cancel the reason first")),
        "the click is refused out loud"
    );
    assert!(
        html(&vdom).contains("pane-reason-prompt"),
        "and the prompt is still open"
    );

    typed(
        &vdom,
        seen.first_after(mark, "input"),
        "test fixture, not shipped",
    );
    settle(&mut vdom, &mut seen).await;
    key(&vdom, seen.first_after(mark, "keydown"), "Enter");
    settle(&mut vdom, &mut seen).await;

    let decided = probe().dispositions.peek().clone();
    assert_eq!(decided.len(), 1, "exactly one row was decided");
    assert_eq!(
        decided
            .get(&finding_key(&defect(7)))
            .map(|d| (d.state, d.reason.clone())),
        Some((
            TriageState::Ignored,
            "test fixture, not shipped".to_string()
        )),
        "row A, with the reason typed for it"
    );
    assert!(
        !decided.contains_key(&finding_key(&defect(8))),
        "row B is untouched"
    );
}

/// Once the prompt is gone a row click moves the cursor again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn after_the_prompt_closes_a_row_click_moves_the_cursor() {
    let rows = vec![defect(7), defect(8)];
    let (mut vdom, mut seen, _server, _env) = mount(rows, OrderPreset::CriticalFirst, "ok").await;
    let pane = seen.element(super::super::scan::DETAIL_PANE_ID);
    send(
        &vdom,
        "focusin",
        pane,
        Box::new(SerializedFocusData::default()),
    );
    let mark = seen.mark();
    key(&vdom, pane, "i");
    settle(&mut vdom, &mut seen).await;
    key(&vdom, seen.first_after(mark, "keydown"), "Escape");
    settle(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains("pane-reason-prompt"));
    click(&vdom, seen.row_cell(1));
    settle(&mut vdom, &mut seen).await;
    assert!(
        html(&vdom).contains("2 of 2"),
        "the pane is on the second row: {}",
        html(&vdom)
    );
}

// ── Decision memory (B.5) and the progress strip (B.7), mounted ──────────────────────

const CHIP: &str = "Previously on this shape";

/// Give a fixture row the site key the server would give it if its line were the ordinal.
/// Rows that differ only by line must stay distinct rows, as the server's ordinal keeps
/// repeats of one snippet apart. Call it after setting the row's fields.
fn keyed_by_line(mut f: FindingView) -> FindingView {
    f.site_key =
        camerata_api_types::site_key::site_key(&f.repo, &f.path, &f.rule_id, &f.snippet, f.line);
    f
}

/// A defect on `line` whose offending snippet is `snippet`, under one rule.
pub(super) fn shaped(line: usize, snippet: &str) -> FindingView {
    let mut f = defect(line);
    f.snippet = snippet.to_string();
    keyed_by_line(f)
}

/// The same, as a deviation (so a bulk-bar group and a stack exist for it).
fn shaped_deviation(line: usize, snippet: &str) -> FindingView {
    let mut f = deviation(line);
    f.snippet = snippet.to_string();
    keyed_by_line(f)
}

pub(super) fn seeded(
    rows: &[&FindingView],
    state: TriageState,
    reason: &str,
) -> HashMap<String, Disposition> {
    rows.iter()
        .map(|f| {
            (
                finding_key(f),
                Disposition {
                    state,
                    reason: reason.into(),
                    bucket: TechDebtBucket::Later,
                },
            )
        })
        .collect()
}

/// The page with the HTML entities SSR writes for `'`, `<`, `>` and `&` undone, so a chip
/// reads as written.
fn plain(page: &str) -> String {
    page.replace("&#39;", "'")
        .replace("&#60;", "<")
        .replace("&#62;", ">")
        .replace("&#38;", "&")
}

/// What the reason field holds, read off the page: the `value` of the textarea whose class
/// is `class`.
pub(super) fn field_text(page: &str, class: &str) -> String {
    let at = page
        .find(&format!("{class}\""))
        .unwrap_or_else(|| panic!("no {class} in the page"));
    let rest = &page[at..];
    let tag_end = rest.find('>').expect("the tag closes");
    let tag = &rest[..tag_end];
    let Some(v) = tag.find("value=\"") else {
        return String::new();
    };
    let v = v + "value=\"".len();
    plain(&tag[v..v + tag[v..].find('"').expect("the value closes")])
}

pub(super) async fn arm_pane(vdom: &mut VirtualDom, seen: &mut Seen) -> ElementId {
    let pane = seen.element(super::super::scan::DETAIL_PANE_ID);
    send(
        vdom,
        "focusin",
        pane,
        Box::new(SerializedFocusData::default()),
    );
    settle(vdom, seen).await;
    pane
}

/// B.5 check 1: two rows with the same rule and fingerprint. Deciding the first puts the
/// chip on the second, whose own disposition stays Unresolved until a key is pressed; `I`
/// pre-fills the reason; editing it before Enter stores the edited text; a row with a
/// different fingerprint has no chip.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decided_row_shows_the_chip_on_its_twin_and_i_prefills_but_never_decides() {
    let rows = vec![
        shaped(7, "same line"),
        shaped(8, "same line"),
        shaped(9, "a different line"),
    ];
    let (mut vdom, mut seen, _server, _env) =
        mount(rows.clone(), OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains(CHIP), "nothing is decided yet");

    // Decide the first row: I, a reason, Enter.
    let mark = seen.mark();
    key(&vdom, pane, "i");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(
        field_text(&html(&vdom), "pane-reason-input"),
        "",
        "no memory yet, so the field starts empty"
    );
    typed(
        &vdom,
        seen.first_after(mark, "input"),
        "test fixture, not shipped",
    );
    settle(&mut vdom, &mut seen).await;
    key(&vdom, seen.first_after(mark, "keydown"), "Enter");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Ignored), 1);

    // The pane is now on the twin (line 8): the chip is there, and the twin is NOT decided.
    let page = plain(&html(&vdom));
    assert!(
        page.contains("Previously on this shape: Ignored, 'test fixture, not shipped' (1 row)"),
        "{page}"
    );
    assert!(page.contains("1 of 2"), "{page}");
    assert!(
        !probe()
            .dispositions
            .peek()
            .contains_key(&finding_key(&rows[1])),
        "the chip decided nothing"
    );
    assert_eq!(probe().dispositions.peek().len(), 1);

    // I opens the prompt with the remembered reason in it. Still nothing decided.
    let pane = arm_pane(&mut vdom, &mut seen).await;
    let mark = seen.mark();
    key(&vdom, pane, "i");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert_eq!(
        field_text(&page, "pane-reason-input"),
        "test fixture, not shipped",
        "{page}"
    );
    assert_eq!(
        probe().dispositions.peek().len(),
        1,
        "pre-filled, not applied"
    );

    // Edit before Enter: the edited text is what is stored.
    typed(
        &vdom,
        seen.first_after(mark, "input"),
        "test fixture, not shipped in the demo either",
    );
    settle(&mut vdom, &mut seen).await;
    key(&vdom, seen.first_after(mark, "keydown"), "Enter");
    settle(&mut vdom, &mut seen).await;
    let stored = probe()
        .dispositions
        .peek()
        .get(&finding_key(&rows[1]))
        .cloned();
    assert_eq!(
        stored.map(|d| (d.state, d.reason)),
        Some((
            TriageState::Ignored,
            "test fixture, not shipped in the demo either".to_string()
        ))
    );

    // The last row has another fingerprint: no chip, though two rows of its rule are decided.
    let page = html(&vdom);
    assert!(page.contains("1 of 1"), "{page}");
    assert!(
        !page.contains(CHIP),
        "a different fingerprint has no chip: {page}"
    );
}

/// Enter on a pre-filled prompt with no edit stores the remembered text as the reviewer's own
/// act, and Esc stores nothing.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_prefilled_prompt_decides_only_on_enter_and_escape_decides_nothing() {
    let a = shaped(7, "same line");
    let b = shaped(8, "same line");
    let initial = seeded(&[&a], TriageState::FalsePositive, "parser misread");
    let (mut vdom, mut seen, _server, _env) = mount_in(
        vec![a.clone(), b.clone()],
        OrderPreset::CriticalFirst,
        "ok",
        TriageState::Unresolved,
        initial,
    )
    .await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    assert!(plain(&html(&vdom))
        .contains("Previously on this shape: False positive, 'parser misread' (1 row)"));

    // F with the memory: the field holds it. Esc: nothing decided, nothing stored.
    let mark = seen.mark();
    key(&vdom, pane, "f");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(
        field_text(&html(&vdom), "pane-reason-input"),
        "parser misread"
    );
    key(&vdom, seen.first_after(mark, "keydown"), "Escape");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(probe().dispositions.peek().len(), 1, "Esc decided nothing");

    // I on a shape that was only ever marked false positive: the chip still says so, but a
    // "tool was wrong" reason is not offered as an "accepted risk" one, so the field is empty.
    let pane = arm_pane(&mut vdom, &mut seen).await;
    let mark = seen.mark();
    key(&vdom, pane, "i");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(field_text(&html(&vdom), "pane-reason-input"), "");
    assert!(plain(&html(&vdom)).contains("Previously on this shape: False positive"));
    key(&vdom, seen.first_after(mark, "keydown"), "Escape");
    settle(&mut vdom, &mut seen).await;

    // F again, and Enter with no edit: the reviewer's Enter stores exactly the remembered text.
    let pane = arm_pane(&mut vdom, &mut seen).await;
    let mark = seen.mark();
    key(&vdom, pane, "f");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(
        field_text(&html(&vdom), "pane-reason-input"),
        "parser misread"
    );
    key(&vdom, seen.first_after(mark, "keydown"), "Enter");
    settle(&mut vdom, &mut seen).await;
    let stored = probe().dispositions.peek().get(&finding_key(&b)).cloned();
    assert_eq!(
        stored.map(|d| (d.state, d.reason)),
        Some((TriageState::FalsePositive, "parser misread".to_string()))
    );
}

/// The chip never appears for a shape that was only Confirmed or saved as Tech debt.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn confirmed_and_tech_debt_twins_show_no_chip() {
    for state in [TriageState::Confirmed, TriageState::TechDebt] {
        let a = shaped(7, "same line");
        let b = shaped(8, "same line");
        let initial = seeded(&[&a], state, "");
        let (mut vdom, mut seen, _server, _env) = mount_in(
            vec![a, b],
            OrderPreset::CriticalFirst,
            "ok",
            TriageState::Unresolved,
            initial,
        )
        .await;
        let pane = arm_pane(&mut vdom, &mut seen).await;
        assert!(
            !html(&vdom).contains(CHIP),
            "{state:?} gives no chip: {}",
            html(&vdom)
        );
        let mark = seen.mark();
        key(&vdom, pane, "i");
        settle(&mut vdom, &mut seen).await;
        assert_eq!(field_text(&html(&vdom), "pane-reason-input"), "");
        key(&vdom, seen.first_after(mark, "keydown"), "Escape");
        settle(&mut vdom, &mut seen).await;
    }
}

/// An undo removes the memory with the decision it came from.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_undo_takes_the_chip_back_off_the_twin() {
    let rows = vec![shaped(7, "same line"), shaped(8, "same line")];
    let (mut vdom, mut seen, _server, _env) = mount(rows, OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    let mark = seen.mark();
    key(&vdom, pane, "i");
    settle(&mut vdom, &mut seen).await;
    typed(&vdom, seen.first_after(mark, "input"), "fixture");
    settle(&mut vdom, &mut seen).await;
    key(&vdom, seen.first_after(mark, "keydown"), "Enter");
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains(CHIP), "the twin shows it");

    click(&vdom, seen.element(super::super::scan::PANE_UNDO_ID));
    settle(&mut vdom, &mut seen).await;
    assert!(
        probe().dispositions.peek().is_empty(),
        "the decision is undone"
    );
    // Both rows are back, the cursor on the first; walk to the twin: no chip.
    let pane = arm_pane(&mut vdom, &mut seen).await;
    key(&vdom, pane, "ArrowDown");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("2 of 2"), "{page}");
    assert!(
        !page.contains(CHIP),
        "the undone decision is not remembered: {page}"
    );
}

/// The chip's reason is text, not markup.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_chip_renders_the_reason_as_text() {
    let a = shaped(7, "same line");
    let b = shaped(8, "same line");
    let initial = seeded(&[&a], TriageState::Ignored, "<b>bold</b> & more");
    let (mut vdom, mut seen, _server, _env) = mount_in(
        vec![a, b],
        OrderPreset::CriticalFirst,
        "ok",
        TriageState::Unresolved,
        initial,
    )
    .await;
    let _ = arm_pane(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("&#60;b&#62;bold&#60;/b&#62; &#38; more"),
        "escaped: {page}"
    );
    assert!(!page.contains("<b>bold</b>"), "{page}");
}

/// The viewer's `I` starts its prompt with the remembered reason too, and decides nothing.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_viewers_prompt_starts_with_the_remembered_reason() {
    let a = shaped(7, "same line");
    let b = shaped(8, "same line");
    let initial = seeded(&[&a], TriageState::Ignored, "test fixture");
    let (mut vdom, mut seen, _server, _env) = mount_in(
        vec![a, b],
        OrderPreset::CriticalFirst,
        "ok",
        TriageState::Unresolved,
        initial,
    )
    .await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    key(&vdom, pane, "o");
    settle(&mut vdom, &mut seen).await;
    let viewer = seen.element(VIEWER_ID);
    let mark = seen.mark();
    key(&vdom, viewer, "i");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert_eq!(
        field_text(&page, "pane-reason-input"),
        "test fixture",
        "{page}"
    );
    assert_eq!(probe().dispositions.peek().len(), 1, "nothing was applied");
    key(&vdom, seen.first_after(mark, "keydown"), "Escape");
    settle(&mut vdom, &mut seen).await;
}

/// The stack's prompt pre-fills only when every checked card is offered the same reason.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_stack_prompt_prefills_only_when_every_checked_card_shares_the_reason() {
    // Two rows already ignored on the shape "alpha"; three undecided in the stack: two on
    // "alpha" and one on a shape nobody has decided.
    let p1 = shaped_deviation(1, "alpha");
    let p2 = shaped_deviation(2, "alpha");
    let rows = vec![
        p1.clone(),
        p2.clone(),
        shaped_deviation(3, "alpha"),
        shaped_deviation(4, "alpha"),
        shaped_deviation(5, "beta"),
    ];
    let initial = seeded(&[&p1, &p2], TriageState::Ignored, "test fixture");
    let (mut vdom, mut seen, _server, _env) = mount_in(
        rows,
        OrderPreset::Curated,
        "ok",
        TriageState::Unresolved,
        initial,
    )
    .await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    assert_eq!(checked_cards(&html(&vdom)), 3);

    // All three checked, one of them with no prior: the field starts empty.
    let mark = seen.mark();
    key(&vdom, panel, "i");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("3 findings (required)"), "{page}");
    assert_eq!(field_text(&page, "queue-reason-input"), "", "{page}");
    key(&vdom, seen.first_after(mark, "keydown"), "Escape");
    settle(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains("queue-reason-prompt"));

    // Uncheck the "beta" card (the third): the two left share the prior reason.
    key(&vdom, panel, "j");
    key(&vdom, panel, "j");
    key(&vdom, panel, " ");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(checked_cards(&html(&vdom)), 2);
    let mark = seen.mark();
    key(&vdom, panel, "i");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("2 findings (required)"), "{page}");
    assert_eq!(
        field_text(&page, "queue-reason-input"),
        "test fixture",
        "{page}"
    );
    assert_eq!(
        state_count(TriageState::Ignored),
        2,
        "pre-filled, not applied"
    );

    // Enter is the reviewer's: both cards get the text the field holds.
    key(&vdom, seen.first_after(mark, "keydown"), "Enter");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Ignored), 4);
}

/// Two checked cards whose priors differ get an empty field, not a guess.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_stack_prompt_stays_empty_when_the_priors_differ() {
    let pa = shaped_deviation(1, "alpha");
    let pb = shaped_deviation(2, "beta");
    let rows = vec![
        pa.clone(),
        pb.clone(),
        shaped_deviation(3, "alpha"),
        shaped_deviation(4, "beta"),
    ];
    let mut initial = seeded(&[&pa], TriageState::Ignored, "test fixture");
    initial.extend(seeded(&[&pb], TriageState::Ignored, "legacy path"));
    let (mut vdom, mut seen, _server, _env) = mount_in(
        rows,
        OrderPreset::Curated,
        "ok",
        TriageState::Unresolved,
        initial,
    )
    .await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    key(&vdom, panel, "f");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("2 findings (required)"), "{page}");
    assert_eq!(field_text(&page, "queue-reason-input"), "", "{page}");
}

// ── The review timer (step 7a, INTERNAL): it observes, it never decides ──────────────

/// A decision made through `apply_rows` (the pane's key) is recorded as reviewed by the
/// operator, in a group the cursor opened; the timer wrote no disposition of its own (the
/// map holds exactly the one the key wrote); and the undo takes the reviewed record away.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_pane_decision_is_recorded_as_reviewed_and_an_undo_unrecords_it() {
    let rows: Vec<FindingView> = (1..=3).map(defect).collect();
    let (mut vdom, mut seen, _server, _env) =
        mount(rows.clone(), OrderPreset::CriticalFirst, "ok").await;
    let pane = arm_pane(&mut vdom, &mut seen).await;
    // The cursor landed on a row: its rule group is open and the timer is running.
    let group = camerata_ui_core::review_timer::group_key("me/api", "SQL-1");
    assert!(
        review().log().review_groups.contains_key(&group),
        "opening a group is the cursor entering it: {:?}",
        review().log()
    );
    assert!(review().log().review_rows.is_empty(), "no decision yet");

    key(&vdom, pane, "c");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 1, "one key, one write");
    let log = review().log();
    assert_eq!(log.review_rows.len(), 1);
    let (row_key, record) = log.review_rows.iter().next().unwrap();
    assert!(
        rows.iter().any(|f| &finding_key(f) == row_key),
        "the record is keyed by the decided finding"
    );
    assert_eq!(
        record.reviewed_by,
        camerata_ui_core::review_timer::LOCAL_OPERATOR
    );
    assert!(record.reviewed_at_ms > 0);

    click(&vdom, seen.element(super::super::scan::PANE_UNDO_ID));
    settle(&mut vdom, &mut seen).await;
    assert!(probe().dispositions.peek().is_empty());
    assert!(
        review().log().review_rows.is_empty(),
        "an undone row is not reviewed"
    );
}

/// Every toolbar door is `apply_rows`, so the batch is recorded too, split across its rows.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_toolbar_batch_is_recorded_row_by_row() {
    let rows: Vec<FindingView> = (1..=3).map(defect).collect();
    let (mut vdom, mut seen, _server, _env) = mount(rows, OrderPreset::CriticalFirst, "ok").await;
    select_and_press(&mut vdom, &mut seen, &[0, 1], TriageState::Confirmed).await;
    assert_eq!(state_count(TriageState::Confirmed), 2);
    assert_eq!(review().log().review_rows.len(), 2);
}

// ── a group action never decides a row that needs its own decision (#615) ───────────────────

/// The gate says the second row needs its own decision (a rule raises it to critical at export,
/// so its stored severity says nothing): the toolbar's Confirm over all three decides two. The
/// row left out stays in the table and is not logged as reviewed.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_toolbar_confirm_leaves_a_row_the_gate_lists_in_the_table_and_unreviewed() {
    let rows: Vec<FindingView> = (1..=3).map(medium).collect();
    let left = finding_key(&rows[1]);
    let gate = gate_needing(&[&rows[1]]);
    let (mut vdom, mut seen, _server, _env) = mount_gated(rows, GateMode::Loaded, gate).await;
    select_and_press(&mut vdom, &mut seen, &[0, 1, 2], TriageState::Confirmed).await;
    assert_eq!(state_count(TriageState::Confirmed), 2);
    assert!(!probe().dispositions.peek().contains_key(&left));
    assert_eq!(table_rows(&vdom), 1, "the row left out stays in the table");
    assert!(html(&vdom).contains("code at 2"));
    assert_eq!(
        review().log().review_rows.len(),
        2,
        "only decided rows are reviewed"
    );
}

/// The same three-row toolbar batch over CRITICAL rows (the `defect` rows' original severity,
/// beside the medium rows the other tests use; a high row is refused the same way, #1133): nothing is decided, every row stays in the
/// table, and the refusal says why.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_toolbar_batch_over_critical_rows_decides_none_and_says_why() {
    let rows: Vec<FindingView> = (1..=3)
        .map(|n| {
            let mut f = defect(n);
            f.severity = "critical".to_string();
            f
        })
        .collect();
    let (mut vdom, mut seen, _server, _env) =
        mount_gated(rows, GateMode::Loaded, Default::default()).await;
    select_and_press(&mut vdom, &mut seen, &[0, 1, 2], TriageState::Confirmed).await;
    assert_eq!(state_count(TriageState::Confirmed), 0);
    assert_eq!(table_rows(&vdom), 3);
    assert!(review().log().review_rows.is_empty());
    assert!(probe()
        .toasts
        .peek()
        .iter()
        .any(|t| t.message.contains("needs a decision of its own")));
}

/// A group action over ONE critical row is still a group action: it writes nothing.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_toolbar_confirm_over_one_critical_row_decides_nothing() {
    let mut one = defect(1);
    one.severity = "critical".to_string();
    let (mut vdom, mut seen, _server, _env) =
        mount_gated(vec![one], GateMode::Loaded, Default::default()).await;
    select_and_press(&mut vdom, &mut seen, &[0], TriageState::Confirmed).await;
    assert!(probe().dispositions.peek().is_empty());
    assert_eq!(table_rows(&vdom), 1);
    assert!(review().log().review_rows.is_empty());
}

/// With no gate read (no provider, a provider not loaded, or a failed read) a group action
/// waits: it decides nothing and says why.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_group_action_without_a_read_gate_decides_nothing() {
    for mode in [GateMode::Absent, GateMode::NotLoaded] {
        let rows: Vec<FindingView> = (1..=2).map(medium).collect();
        let (mut vdom, mut seen, _server, _env) = mount_gated(rows, mode, Default::default()).await;
        select_and_press(&mut vdom, &mut seen, &[0, 1], TriageState::Confirmed).await;
        assert!(
            probe().dispositions.peek().is_empty(),
            "{}",
            mode == GateMode::Absent
        );
        assert_eq!(table_rows(&vdom), 2);
        assert!(
            probe()
                .toasts
                .peek()
                .iter()
                .any(|t| t.message.contains("release gate")),
            "the refusal says why"
        );
    }
}

/// A gate read on a rule corpus that did not read in full may lack the rows a rule raises to
/// critical at export, so a group action waits instead of writing on them.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_group_action_waits_when_the_gate_says_its_corpus_was_short() {
    let rows: Vec<FindingView> = (1..=2).map(medium).collect();
    let gate = camerata_api_types::review_view::ExportGateView {
        corpus_problem: Some("The rule corpus could not be found.".to_string()),
        ..Default::default()
    };
    let (mut vdom, mut seen, _server, _env) = mount_gated(rows, GateMode::Loaded, gate).await;
    select_and_press(&mut vdom, &mut seen, &[0, 1], TriageState::Confirmed).await;
    assert!(probe().dispositions.peek().is_empty());
    assert_eq!(table_rows(&vdom), 2);
    assert!(probe()
        .toasts
        .peek()
        .iter()
        .any(|t| t.message.contains("The rule corpus could not be found.")));
}

/// The shared gate signal is what the table reads: when the screen's gate read lands a row as
/// held for a decision of its own, the next group action leaves it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_row_the_gate_read_lists_after_mount_is_left_by_the_next_group_action() {
    let rows: Vec<FindingView> = (1..=2).map(medium).collect();
    let left = finding_key(&rows[0]);
    let (mut vdom, mut seen, _server, _env) =
        mount_gated(rows, GateMode::Loaded, Default::default()).await;
    let mut gate = probe().held.expect("the harness provides the gate").gate;
    let mut update = gate.peek().clone();
    update.held.push(camerata_api_types::review_view::HeldRow {
        key: left.clone(),
        path: "src/a.rs".to_string(),
        line: 1,
        rule_id: "SQL-1".to_string(),
        reason: camerata_api_types::review_view::HoldReason::CriticalWithoutDecision,
        detail: String::new(),
        node_id: String::new(),
        stopped: None,
    });
    vdom.in_runtime(|| gate.set(update));
    settle(&mut vdom, &mut seen).await;
    select_and_press(&mut vdom, &mut seen, &[0, 1], TriageState::Confirmed).await;
    assert_eq!(state_count(TriageState::Confirmed), 1);
    assert!(!probe().dispositions.peek().contains_key(&left));
}

/// Opening a group's stacked view is opening the group.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn opening_the_stacked_view_opens_the_group_for_the_timer() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(4), OrderPreset::Curated, "ok").await;
    // Nothing is open yet: all groups start collapsed and the cursor has no visible row.
    assert!(review().log().review_groups.is_empty());
    open_from_bar(&mut vdom, &mut seen).await;
    let log = review().log();
    assert_eq!(log.review_groups.len(), 1, "{log:?}");
    assert!(log.review_groups.keys().next().unwrap().ends_with("API-1"));
}

/// The strip draws the timer's state and an always-present button; pressing it pauses, and the
/// button then offers Resume. The pane gets the keyboard back.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_strip_button_pauses_and_resumes_and_hands_the_keys_back_to_the_pane() {
    let rows: Vec<FindingView> = (1..=2).map(defect).collect();
    let (mut vdom, mut seen, _server, _env) = mount(rows, OrderPreset::CriticalFirst, "ok").await;
    let _pane = arm_pane(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("Review timer running"), "{page}");
    assert!(page.contains("camerata-review-timer-toggle"), "{page}");
    assert!(page.contains("data-review-no-activity"), "{page}");

    let button = seen.element(super::super::review::REVIEW_TIMER_BUTTON_ID);
    click(&vdom, button);
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("Review timer paused"), "{page}");
    assert!(!page.contains("Review timer running"), "{page}");
    assert_eq!(
        last_focus(),
        Some(super::super::scan::DETAIL_PANE_ID.to_string()),
        "the pane's keys stay armed"
    );
    // A decision while manually paused is still recorded, and does not resume the timer.
    let pane = seen.element(super::super::scan::DETAIL_PANE_ID);
    key(&vdom, pane, "c");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(review().log().review_rows.len(), 1);
    assert!(html(&vdom).contains("Review timer paused"));

    click(&vdom, button);
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("Review timer running"));
}

/// The timer's control is always on screen: the stacked view and the code viewer cover the
/// strip, so each draws the same control. Pressing any of them toggles the ONE timer (the
/// strip's text moves with it), hands the keyboard back to the overlay it was pressed in, and
/// takes only the Enter and Space that activate it: Esc still reaches the overlay.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_timer_control_is_in_the_stack_and_the_viewer_and_toggles_the_one_timer() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(5), OrderPreset::Curated, "ok").await;
    let page = html(&vdom);
    assert!(!page.contains("camerata-review-timer-toggle-stack"));
    let panel = open_from_bar(&mut vdom, &mut seen).await;

    // The stack draws it, as the one shared component (same label, same button).
    let page = html(&vdom);
    assert!(
        page.contains("id=\"camerata-review-timer-toggle-stack\""),
        "{page}"
    );
    assert_eq!(
        page.matches("data-review-no-activity").count(),
        2,
        "strip and stack"
    );
    assert_eq!(page.matches("Review timer running").count(), 2, "{page}");
    let stack_button = seen.element("camerata-review-timer-toggle-stack");
    click(&vdom, stack_button);
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert_eq!(
        page.matches("Review timer paused").count(),
        2,
        "one timer: the strip behind it moved too: {page}"
    );
    assert_eq!(page.matches(">Resume<").count(), 2);
    assert_eq!(
        last_focus(),
        Some(STACK_ID.to_string()),
        "back to the stack"
    );
    click(&vdom, stack_button);
    settle(&mut vdom, &mut seen).await;
    assert_eq!(html(&vdom).matches("Review timer running").count(), 2);

    // Enter on the focused button does not reach the stack (where Enter opens the viewer);
    // Escape on it does (and closes the stack).
    key(&vdom, stack_button, "Enter");
    settle(&mut vdom, &mut seen).await;
    assert!(
        !html(&vdom).contains("camerata-code-viewer"),
        "Enter on the button must not open the viewer under it"
    );

    // The viewer, opened on a card, draws it too.
    key(&vdom, panel, "Enter");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("id=\"camerata-review-timer-toggle-viewer\""),
        "{page}"
    );
    assert_eq!(
        page.matches("data-review-no-activity").count(),
        3,
        "strip, stack, viewer"
    );
    let viewer_button = seen.element("camerata-review-timer-toggle-viewer");
    click(&vdom, viewer_button);
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert_eq!(page.matches("Review timer paused").count(), 3, "{page}");
    assert_eq!(
        last_focus(),
        Some(VIEWER_ID.to_string()),
        "back to the viewer"
    );
    // Esc on the focused button still closes the viewer.
    key(&vdom, viewer_button, "Escape");
    settle(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains("camerata-code-viewer"));
    assert!(html(&vdom).contains("sk-panel"), "back on the stack");
}

/// Key and click activity counts for the timer only inside a review surface: the Queue table
/// with its strip and pane, the viewer and the stack each carry the marker the bridge looks
/// for, and the panels outside the Queue do not.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_review_surfaces_carry_the_marker_the_bridge_counts() {
    let rows: Vec<FindingView> = (1..=2).map(deviation).collect();
    let (mut vdom, mut seen, _server, _env) = mount(rows, OrderPreset::Curated, "ok").await;
    let page = html(&vdom);
    assert_eq!(
        page.matches("data-review-surface").count(),
        1,
        "the Queue: {page}"
    );
    let queue_at = page.find("data-review-surface").unwrap();
    assert!(
        page.find("progress-strip").unwrap() > queue_at
            && page.find("camerata-finding-pane").unwrap() > queue_at,
        "the strip and the pane are inside it"
    );
    open_from_bar(&mut vdom, &mut seen).await;
    assert_eq!(
        html(&vdom).matches("data-review-surface").count(),
        2,
        "plus the stack"
    );
    let panel = seen.element(STACK_ID);
    key(&vdom, panel, "Enter");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(
        html(&vdom).matches("data-review-surface").count(),
        3,
        "plus the viewer"
    );
}

/// B.7: the strip is above the table, equals `TriageCounts` for every table, and moves with a
/// decision and an undo.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_strip_equals_triage_counts_for_every_table_and_moves_with_decisions_and_undo() {
    use camerata_ui_core::progress::progress_text;
    let rows: Vec<FindingView> = (1..=6).map(|n| shaped(n, &format!("line {n}"))).collect();
    let mut initial = seeded(&[&rows[0]], TriageState::Confirmed, "");
    initial.extend(seeded(
        &[&rows[1], &rows[2]],
        TriageState::Ignored,
        "fixture",
    ));
    initial.extend(seeded(&[&rows[3]], TriageState::FalsePositive, "misread"));

    let expected = |dispositions: &HashMap<String, Disposition>, view: TriageState| {
        let model = TriageModel {
            dispositions: dispositions.clone(),
            triage_view: view,
        };
        progress_text(model.counts(&rows))
    };

    for view in TriageState::all() {
        let (vdom, _seen, _server, _env) = mount_in(
            rows.clone(),
            OrderPreset::CriticalFirst,
            "ok",
            view,
            initial.clone(),
        )
        .await;
        let page = html(&vdom);
        let want = expected(&initial, view);
        assert!(page.contains(&want), "{view:?}: wanted {want} in {page}");
        assert_eq!(
            want,
            "Undecided 2 of 6 \u{b7} Confirmed 1 \u{b7} Ignored 2 \u{b7} FP 1 \u{b7} Tech debt 0"
        );
        // Above the table, a labelled group of plain text; not a live region.
        let strip = page.find("progress-strip").expect("the strip");
        assert!(strip < page.find("findings-toolbar").unwrap());
        assert!(page.contains("aria-label=\"Review progress\""));
        assert!(
            !page.contains("aria-live"),
            "the strip does not announce itself"
        );
        // Fewer than 20 measured decisions: no time-left estimate is drawn.
        assert!(!page.contains("progress-eta"), "{page}");
    }

    // Live: decide the focused row, then undo.
    let (mut vdom, mut seen, _server, _env) =
        mount(rows.clone(), OrderPreset::CriticalFirst, "ok").await;
    let none = HashMap::new();
    assert!(html(&vdom).contains(&expected(&none, TriageState::Unresolved)));
    let pane = arm_pane(&mut vdom, &mut seen).await;
    key(&vdom, pane, "c");
    settle(&mut vdom, &mut seen).await;
    let after = probe().dispositions.peek().clone();
    let page = html(&vdom);
    assert!(
        page.contains(&expected(&after, TriageState::Unresolved)),
        "{page}"
    );
    assert!(
        page.contains("Undecided 5 of 6 \u{b7} Confirmed 1"),
        "{page}"
    );
    click(&vdom, seen.element(super::super::scan::PANE_UNDO_ID));
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("Undecided 6 of 6 \u{b7} Confirmed 0"),
        "{page}"
    );
}
