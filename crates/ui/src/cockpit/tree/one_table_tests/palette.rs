//! What the command palette can do with the row in hand, and the way to the Rule Hub from the side
//! pane: both were in the old Queue and were lost when the one table replaced it.

use camerata_ui_core::palette::{PaletteAction, TableContext};
use camerata_ui_core::tree::keys::{CursorKind, TreeCommand};
use camerata_ui_core::triage::{FocusMove, PaneCommand, TriageState};

use super::*;
use crate::cockpit::one_table::PANE_RULE_HUB;
use crate::cockpit::viewer::FOCUS_LOG;

impl Page {
    fn link(&self) -> Option<TableLink> {
        let link = LINK.with(|l| l.borrow().expect("the page"));
        self.page.vdom.in_scope(ScopeId::APP, || *link.peek())
    }

    fn on_link<R>(&self, ask: impl FnOnce(TableLink) -> R) -> R {
        let link = self.link().expect("the table is on the page");
        self.page.vdom.in_scope(ScopeId::APP, || ask(link))
    }

    fn context(&self) -> TableContext {
        self.on_link(|l| l.context.call(()))
    }

    /// Run a line of the palette, and answer the elements that were given the keyboard.
    async fn run(&mut self, action: PaletteAction) -> Vec<String> {
        FOCUS_LOG.with(|l| l.borrow_mut().clear());
        assert!(self.on_link(|l| l.run.call(action)), "{action:?} ran");
        self.page.pump(200).await;
        FOCUS_LOG.with(|l| l.borrow().clone())
    }

    fn asking(&self) -> bool {
        self.on_link(|l| l.asking.call(()))
    }
}

/// The page with its cursor on an open row.
async fn on_an_open_row() -> (Page, SiteRow) {
    let data = dataset_base();
    let row = open_row(&data);
    (Page::over(data, Some(door_to(&row))).await, row)
}

fn site(cmd: PaneCommand) -> PaletteAction {
    PaletteAction::Table(TreeCommand::Site(cmd))
}

#[tokio::test(flavor = "current_thread")]
async fn a_line_decides_the_row_in_hand_and_another_takes_it_back() {
    let (mut on, row) = on_an_open_row().await;
    let ctx = on.context();
    assert_eq!(ctx.at, CursorKind::Site);
    assert!(ctx.stackable && ctx.forms && ctx.has_hub && !ctx.can_undo);

    let focused = on
        .run(site(PaneCommand::Dispose(TriageState::Confirmed)))
        .await;
    assert_eq!(
        focused,
        [super::super::TREE_REGION_ID],
        "the table's keys work again"
    );
    let written = on.written();
    assert_eq!(written.len(), 1, "{written:?}");
    match &written[0] {
        Written::Decision(d) => {
            assert_eq!(d.state, DecisionState::Confirmed);
            assert_eq!((&d.scope, &d.key), (&Scope::Site, &row.site_key));
        }
        other => panic!("a decision, not {other:?}"),
    }
    assert!(on.context().can_undo, "Undo is offered with its bar");
    on.run(PaletteAction::Undo).await;
    assert!(
        matches!(on.written().last(), Some(Written::Revoke(_))),
        "{:?}",
        on.written()
    );
    assert!(!on.context().can_undo);
}

#[tokio::test(flavor = "current_thread")]
async fn a_line_that_asks_for_a_reason_opens_its_prompt_and_writes_nothing() {
    let (mut on, _) = on_an_open_row().await;
    assert!(!on.asking());
    let focused = on
        .run(site(PaneCommand::PromptFor(TriageState::Ignored)))
        .await;
    assert!(on.asking(), "no palette over a half written reason");
    assert!(
        !focused.contains(&super::super::TREE_REGION_ID.to_string()),
        "the prompt has the keyboard: {focused:?}"
    );
    assert!(on.written().is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn a_form_of_the_side_pane_counts_as_one_with_text_in_it() {
    let (mut on, _) = on_an_open_row().await;
    let merge = camerata_ui_core::tree::keys::tree_command(
        camerata_ui_core::triage::PaneFocus::Cursor,
        "m",
        camerata_ui_core::triage::KeyMods::none(),
        CursorKind::Site,
    )
    .expect("M opens the merge form");
    on.run(PaletteAction::Table(merge)).await;
    assert!(on.asking());
}

#[tokio::test(flavor = "current_thread")]
async fn next_and_previous_move_the_cursor_and_the_viewer_covers_the_table() {
    let (mut on, _) = on_an_open_row().await;
    let cursor = |on: &Page| on.on_link(|l| l.cursor.call(()));
    let start = cursor(&on);
    let step = |dir| PaletteAction::Table(TreeCommand::Move(dir));
    on.run(step(FocusMove::Down)).await;
    assert_ne!(cursor(&on), start);
    on.run(step(FocusMove::Up)).await;
    assert_eq!(cursor(&on), start);

    let covered = |on: &Page| on.on_link(|l| l.covered.call(()));
    assert!(!covered(&on));
    let focused = on.run(PaletteAction::Table(TreeCommand::OpenCode)).await;
    assert!(covered(&on));
    assert!(
        focused.is_empty(),
        "the viewer takes the keyboard: {focused:?}"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn on_a_group_a_line_decides_the_group() {
    let (data, node, _) = group_with_major_rows();
    let mut on = Page::over(data, Some(Door::Node { id: node })).await;
    let ctx = on.context();
    assert_eq!(ctx.at, CursorKind::Node);
    assert!(ctx.group_allowed && ctx.stackable);
    assert!(!ctx.has_hub, "the hub is one rule's in one repository");
    on.run(PaletteAction::Table(TreeCommand::BatchPrompt(
        TriageState::Ignored,
    )))
    .await;
    on.page
        .until("the group's prompt", |h| h.contains("batch-sentence"))
        .await;
    assert!(on.asking());
    assert!(on.written().is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn the_rule_hub_opens_from_the_side_pane_and_from_the_palette() {
    HUB_ASKED.with(|h| h.borrow_mut().clear());
    let (mut on, row) = on_an_open_row().await;
    on.page.click(PANE_RULE_HUB);
    on.page.pump(50).await;
    on.run(PaletteAction::OpenHub).await;
    let rule = (row.repo, row.rule_id);
    assert_eq!(HUB_ASKED.with(|h| h.borrow().clone()), [rule.clone(), rule]);
}

#[tokio::test(flavor = "current_thread")]
async fn the_table_offers_its_lines_only_while_it_is_on_the_page() {
    let (mut on, _) = on_an_open_row().await;
    assert!(on.link().is_some());
    on.press_another_button().await;
    assert!(on.link().is_none());
    on.press_queue().await;
    assert!(on.link().is_some());
}

/// The prompt of `state` on the group, with nothing typed.
async fn group_prompt(state: TriageState) -> Page {
    let (data, node, _) = group_with_major_rows();
    let mut on = Page::over(data, Some(Door::Node { id: node })).await;
    for _ in 0..2 {
        if !on.html().contains("batch-sentence") {
            let open = PaletteAction::Table(TreeCommand::BatchPrompt(state));
            on.run(open).await;
            on.page.pump(400).await;
        }
    }
    assert!(on.html().contains("batch-sentence"), "{}", on.toasts());
    on
}

/// The owner's decision of 2026-12-28: Confirm on a group is committed with an empty field, and
/// nothing else is.
#[tokio::test(flavor = "current_thread")]
async fn a_group_is_confirmed_with_an_empty_field_and_only_confirmed() {
    let mut on = group_prompt(TriageState::Confirmed).await;
    let html = on.html();
    assert!(html.contains("This writes"), "the plan shows first");
    assert!(html.contains("note for your own record (optional)"));
    on.page.pump(HANDED_OVER_MS + 50).await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    let written = on.written();
    let [Written::Decision(req)] = written.as_slice() else {
        panic!("one decision: {written:?}");
    };
    assert_eq!(req.state, DecisionState::Confirmed);
    assert_eq!(req.reason, "");
    assert!(!on.html().contains("batch-sentence"), "the form is closed");

    for (state, words) in [
        (TriageState::Ignored, "why (the client reads this)"),
        (TriageState::FalsePositive, "why (the client reads this)"),
        (TriageState::TechDebt, "why (for your own record)"),
    ] {
        let mut on = group_prompt(state).await;
        assert!(on.html().contains(words), "{state:?}");
        on.page.pump(HANDED_OVER_MS + 50).await;
        on.page.click(PROMPT_COMMIT);
        on.page.pump(200).await;
        assert!(on.written().is_empty(), "{state:?}: {:?}", on.written());
        let html = on.html();
        assert!(html.contains("This decision needs a reason."), "{state:?}");
        assert!(html.contains("batch-sentence"), "the form stays");
    }
}

/// A press on **Commit** in the plan's first moment confirms nothing: it was meant for what opened
/// the plan.
#[tokio::test(flavor = "current_thread")]
async fn a_quick_second_press_confirms_no_group() {
    let (data, node, _) = group_with_major_rows();
    let mut on = Page::over(data, Some(Door::Node { id: node })).await;
    let open = PaletteAction::Table(TreeCommand::BatchPrompt(TriageState::Confirmed));
    assert!(on.on_link(|l| l.run.call(open)));
    for _ in 0..200 {
        if on.html().contains("batch-sentence") {
            break;
        }
        on.page.pump(5).await;
    }
    on.page.click(PROMPT_COMMIT);
    on.page.pump(20).await;
    assert!(on.written().is_empty(), "{:?}", on.written());
    assert!(on.html().contains("batch-sentence"), "the form stays");
    assert!(on.toasts().contains("The plan has only just come up."));
    on.page.pump(HANDED_OVER_MS + 50).await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    assert_eq!(on.written().len(), 1);
}
