//! What the reviewer hears when an answer comes late, or is a no: nothing that was refused looks
//! stored, and nothing that was typed goes.

use camerata_api_types::review_view::HoldReason;
use camerata_ui_core::triage::TriageState;

use super::*;
use crate::cockpit::tree::{PROMPT_TEXT, UNDO_CONTROL};
use camerata_ui_core::decide_now::HANDED_OVER_MS;

const LOCKED: &str = "The project is locked.";

impl Page {
    fn refuse(&self) {
        *self.writes.refuse.borrow_mut() = Some(LOCKED.to_string());
    }

    /// `control` is pressed, another button of the page while its answer is out, and the answer
    /// is a no. With `another`, the page holds another inspection by then.
    async fn refused_after_the_table_has_gone(&mut self, control: &str, another: bool) {
        self.refuse();
        self.writes.held_back.set(true);
        self.page.click(control);
        self.page.pump(50).await;
        self.press_another_button().await;
        assert!(!self.toasts().contains(LOCKED), "it is out");
        if another {
            let kept = self.kept(|k| *k);
            self.page
                .vdom
                .in_scope(ScopeId::APP, || kept.take_up("p1\0another", None));
        }
        self.writes.held_back.set(false);
        self.page.pump(200).await;
    }
}

/// The Undo of a decision is refused while another list or another inspection is on: the reviewer
/// is told, or they take the row for open.
#[tokio::test(flavor = "current_thread")]
async fn an_undo_refused_after_the_table_has_gone_is_said() {
    let row = open_row(&dataset_base());
    for another in [false, true] {
        let mut on = Page::on(Some(door_to(&row))).await;
        on.page.click(CONFIRM);
        on.page.pump(200).await;
        on.refused_after_the_table_has_gone(UNDO_CONTROL, another)
            .await;
        let said = format!("Undo: The undo was refused: {LOCKED}");
        assert!(on.toasts().contains(&said), "{another}: {}", on.toasts());
    }
}

/// The same for a decision on a group.
#[tokio::test(flavor = "current_thread")]
async fn a_group_decision_refused_after_the_table_has_gone_is_said() {
    for another in [false, true] {
        let (mut on, _) = with_a_group_prompt().await;
        on.refused_after_the_table_has_gone(PROMPT_COMMIT, another)
            .await;
        let said = format!(": {LOCKED}");
        assert!(on.toasts().contains(&said), "{another}: {}", on.toasts());
        assert!(on.undo().is_none(), "nothing to take back");
    }
}

/// The same for the checked cards of the stacked view.
#[tokio::test(flavor = "current_thread")]
async fn a_decision_on_the_checked_rows_refused_after_the_table_has_gone_is_said() {
    let row = open_row(&dataset_base());
    let mut on = Page::on(Some(door_to(&row))).await;
    let stack = STACK.with(|s| s.borrow().expect("the page"));
    let link = on
        .page
        .vdom
        .in_scope(ScopeId::APP, || stack.0.peek().clone())
        .expect("the table's rows for the stacked view");
    on.refuse();
    on.writes.held_back.set(true);
    let rows = vec![camerata_ui_core::edits::bridge::finding_view_of(&row)];
    let press = (rows, TriageState::Confirmed, String::new());
    on.page
        .vdom
        .in_scope(ScopeId::APP, || link.on_dispose.call(press));
    on.page.pump(50).await;
    on.press_another_button().await;
    on.writes.held_back.set(false);
    on.page.pump(200).await;
    let said = format!("The checked rows: {LOCKED}");
    assert!(on.toasts().contains(&said), "{}", on.toasts());
    assert!(on.undo().is_none(), "nothing to take back");
}

/// A held head with other rules at its place is written by name first. When the place is refused
/// then, the head's ruling stands: it is said, Undo takes back that one, and the prompt is gone (a
/// second press would write the head again).
#[tokio::test(flavor = "current_thread")]
async fn when_only_the_heads_ruling_was_written_undo_takes_back_that_one() {
    for away in [false, true] {
        let mut data = dataset_base();
        let head = data
            .rows
            .iter_mut()
            .find(|r| !r.carries.is_empty() && !r.place_id.is_empty() && r.decision.is_none())
            .expect("a row that carries another rule");
        head.held = Some(HoldReason::EvidenceUnverified);
        let head = head.clone();
        let mut on = Page::over(data, Some(door_to(&head))).await;
        on.page.click(CONFIRM);
        on.page
            .until("the prompt", |h| h.contains("batch-sentence"))
            .await;
        on.page.type_text(PROMPT_REASON, "a real finding");
        // A plan commits nothing in its first moment.
        on.page.pump(HANDED_OVER_MS + 50).await;
        *on.writes.refuse_after.borrow_mut() = Some(1);
        on.writes.away_after.set(away);
        let read = on.kept(|k| *k.reads.peek());
        on.page.click(PROMPT_COMMIT);
        on.page.pump(300).await;
        let said = format!("The ruling on {} was written", head.rule_id);
        assert!(on.toasts().contains(&said), "{away}: {}", on.toasts());
        assert!(!on.html().contains("batch-sentence"), "{away}: closed");
        on.read_again_after(read).await;
        let written = on.written();
        let [Written::Decision(req)] = written.as_slice() else {
            panic!("the head's ruling alone: {written:?}");
        };
        assert_eq!(req.key, head.site_key);
        *on.writes.refuse_after.borrow_mut() = None;
        on.page.click(UNDO_CONTROL);
        on.page.pump(200).await;
        assert!(
            matches!(on.written().last(), Some(Written::Revoke(_))),
            "{away}: {:?}",
            on.written()
        );
    }
}

/// A group's text is half typed and a filter hides the group: the form stays with what was typed.
/// With nothing changed in it, it closes.
#[tokio::test(flavor = "current_thread")]
async fn a_text_that_is_half_typed_stays_when_its_group_is_hidden() {
    for typed in [None, Some("Both read the same table.")] {
        let (data, node, _) = group_with_major_rows();
        let area = TreeIndex::new(&data.tree).path_to(&node)[0].clone();
        let mut on = Page::over(data, Some(Door::Node { id: node })).await;
        // The group's texts, not its severity.
        on.key("e").await;
        on.key("e").await;
        assert!(on.html().contains(PROMPT_TEXT), "the form is open");
        if let Some(text) = typed {
            on.page.type_text(PROMPT_TEXT, text);
            on.page.pump(50).await;
        }
        let shown = area.clone();
        let other = on.area_buttons().into_iter().find(|a| *a != shown);
        on.press(&format!("area:{}", other.expect("another area")))
            .await;
        let kept = on.html().contains(PROMPT_TEXT);
        assert_eq!(kept, typed.is_some());
        if let Some(text) = typed {
            assert!(on.html().contains(text), "{}", on.html());
        }
    }
}

/// "Needed me" in the side pane of an escalated row writes its flag on the row's decision, and a
/// refusal is said: the number over the table is worked out from these.
#[tokio::test(flavor = "current_thread")]
async fn the_needed_me_box_writes_on_the_decision_of_its_row() {
    let mut data = dataset_base();
    let own = data.rows.iter().find_map(|r| r.decision.clone());
    let view = data.queue(false, 0, 0);
    let row = view.escalated[0].site.clone();
    let decided = data
        .rows
        .iter_mut()
        .find(|r| r.site_key == row.site_key)
        .expect("the row");
    decided.decision = own.map(|mut own| {
        own.id = "own-1".to_string();
        own.scope = Scope::Site;
        own.inherited_from = None;
        own.needed_me = None;
        own
    });
    let mut on = Page::over(data, Some(door_to(&row))).await;
    on.page.click("chip:escalated");
    let html = on
        .page
        .until("the box", |h| h.contains("Needed me: I needed"))
        .await;
    assert!(html.contains("escalation-why"));
    let last = on.page.listening("change") - 1;
    on.page.send_nth("change", last, "true");
    on.page.pump(200).await;
    let written = on.written();
    let [Written::NeededMe(id, true)] = written.as_slice() else {
        panic!("one flag: {written:?}");
    };
    assert_eq!(id, "own-1");
    on.refuse();
    let last = on.page.listening("change") - 1;
    on.page.send_nth("change", last, "true");
    on.page.pump(200).await;
    assert!(on.toasts().contains(LOCKED), "{}", on.toasts());
}

/// A reason of a group that the client workbook prints is edited in the pane: what is written is
/// the text that was typed, for the field that was opened. The same text again writes nothing and
/// says so.
#[tokio::test(flavor = "current_thread")]
async fn an_edited_reason_of_a_group_is_written_for_its_own_field() {
    use crate::cockpit::tree::TreePrompt;
    use camerata_api_types::edits::EditField;
    for field in [EditField::WhyBusiness, EditField::WhyTechnical] {
        let title = "Why the text was wrong (required)";
        let (data, node, _) = group_with_major_rows();
        let index = TreeIndex::new(&data.tree);
        let view = index.node(&node).expect("the group");
        let was = camerata_ui_core::tree::batch::why_text(view, field).to_string();
        let mut on = Page::over(data, Some(Door::Node { id: node.clone() })).await;
        let mut prompt = on.kept(|k| k.prompt);
        on.page.vdom.in_scope(ScopeId::APP, || {
            prompt.set(Some(TreePrompt::Why {
                node: node.clone(),
                field,
                text: was.clone(),
                reason: String::new(),
                error: None,
            }));
        });
        on.page.pump(100).await;
        on.page.type_text(PROMPT_REASON, "it named another table");
        on.page.pump(50).await;
        on.page.click(PROMPT_COMMIT);
        on.page.pump(200).await;
        assert!(on.written().is_empty(), "nothing was changed");
        assert!(on.html().contains(title), "the form stays");
        // The box for the text is drawn right before the one for the reason.
        let text = on.page.listening("input") - 2;
        on.page
            .send_nth("input", text, "A customer can be charged twice.");
        on.page.pump(50).await;
        on.page.click(PROMPT_COMMIT);
        on.page.pump(200).await;
        let written = on.written();
        let [Written::Edit(edit)] = written.as_slice() else {
            panic!("one edit: {written:?}");
        };
        assert_eq!((&edit.key, edit.field), (&node, field));
        assert_eq!(edit.new, "A customer can be charged twice.");
        assert_eq!(edit.reason, "it named another table");
        assert!(!on.html().contains(title), "and it closes");
    }
}

/// "Now" or "later" on a row of tech debt is refused: it is said, and the table is read again when
/// the row's decision has changed since.
#[tokio::test(flavor = "current_thread")]
async fn a_refused_change_of_when_a_debt_is_done_is_said() {
    use camerata_api_types::decisions::REPLACES_CHANGED_MESSAGE;
    let mut data = dataset_base();
    let own = data.rows.iter().find_map(|r| r.decision.clone());
    let row = open_row(&data);
    let decided = data
        .rows
        .iter_mut()
        .find(|r| r.site_key == row.site_key)
        .expect("the row");
    decided.decision = own.map(|mut own| {
        own.scope = Scope::Site;
        own.inherited_from = None;
        own.state = DecisionState::TechDebtLater;
        own
    });
    for (why, reads_again) in [(LOCKED, false), (REPLACES_CHANGED_MESSAGE, true)] {
        let mut on = Page::over(data.clone(), Some(door_to(&row))).await;
        *on.writes.refuse.borrow_mut() = Some(why.to_string());
        let read = on.kept(|k| *k.reads.peek());
        on.page.click(DEBT_BUCKET);
        on.page.pump(300).await;
        assert!(on.toasts().contains(why), "{}", on.toasts());
        assert!(on.undo().is_none(), "nothing to take back");
        assert_eq!(on.kept(|k| *k.reads.peek()) > read, reads_again, "{why}");
    }
}
