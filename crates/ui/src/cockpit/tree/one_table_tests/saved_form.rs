//! A form of the detail pane whose Save ends late (review of "Depends on a check", piece 1): what is
//! open by then is left alone, and a refusal names the place it is about.

use super::*;
use crate::cockpit::site_detail::check_form::{CHECK_ADD, CHECK_BUTTON, CHECK_WHAT};
use crate::cockpit::site_detail::row_check::{ANSWER_WHO, RECORD_ANSWER};
use crate::cockpit::site_detail::undo_slot::DETAIL_UNDO;
use crate::cockpit::site_detail::{EDIT_COMMIT, EDIT_REASON, EDIT_TEXT, FORM_CANCEL};
use crate::cockpit::tree::TREE_REGION_ID;
use crate::cockpit::viewer::FOCUS_LOG;
use crate::toast::{ToastKind, ToastLife};
use camerata_ui_core::depends_on_check::half_typed::BACK_AGAIN;

const CHECK_FORM: &str = "site-detail-check-form";
const TYPED: &str = "Can the second row be reached?";

/// Open rows a check can be written on.
fn open_rows(ds: &ReviewDataSet) -> Vec<SiteRow> {
    let open = |r: &&SiteRow| {
        r.decision.is_none()
            && r.place_id.is_empty()
            && r.held.is_none()
            && camerata_ui_core::depends_on_check::refused(r).is_none()
    };
    ds.rows.iter().filter(open).cloned().collect()
}

fn two_rows(ds: &ReviewDataSet) -> [SiteRow; 2] {
    let rows = open_rows(ds);
    [rows[0].clone(), rows[1].clone()]
}

impl Page {
    async fn go_to(&mut self, row: &SiteRow) {
        let mut slot = DOOR_SLOT.with(|d| d.borrow().expect("the page's door"));
        let door = door_to(row);
        self.page
            .vdom
            .in_scope(ScopeId::APP, || slot.set(Some(door)));
        self.page.pump(200 + HANDED_OVER_MS).await;
        assert_eq!(self.row_in_hand().as_ref(), Some(&row.site_key));
    }

    /// Open the check of the row in hand and type its question.
    async fn type_a_check(&mut self, what: &str) {
        self.page.click(CHECK_BUTTON);
        self.page.pump(100).await;
        self.page.type_text(CHECK_WHAT, what);
        self.page.pump(50).await;
    }
}

/// The check on the first row is out, and a check is half written on the second when it ends.
async fn a_save_that_ends_on_the_next_row(refused: bool) -> (Page, SiteRow) {
    let ds = dataset_base();
    let [first, second] = two_rows(&ds);
    let mut on = Page::on(Some(door_to(&first))).await;
    on.type_a_check("Is the first row reached?").await;
    if refused {
        *on.writes.refuse.borrow_mut() = Some("The project is locked.".to_string());
    }
    on.writes.held_back.set(true);
    on.page.click(EDIT_COMMIT);
    on.page.pump(50).await;
    on.go_to(&second).await;
    on.type_a_check(TYPED).await;
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    on.writes.held_back.set(false);
    on.page.pump(400).await;
    (on, first)
}

#[tokio::test(flavor = "current_thread")]
async fn a_save_that_ends_late_leaves_the_form_of_the_next_row_alone() {
    let (on, _) = a_save_that_ends_on_the_next_row(false).await;
    assert!(on.html().contains(TYPED), "what was typed is there");
    let written = on.written();
    assert!(matches!(written[..], [Written::Check(_)]), "{written:?}");
    let focused = FOCUS_LOG.with(|l| l.borrow().clone());
    assert!(focused.is_empty(), "the keyboard stays: {focused:?}");
}

/// Review 2: the refusal is a message over the whole page. A line in the pane was below the edge of
/// the window and went with the next row.
#[tokio::test(flavor = "current_thread")]
async fn a_refusal_that_comes_late_is_said_over_the_page_and_stays_on_a_third_row() {
    let (mut on, first) = a_save_that_ends_on_the_next_row(true).await;
    let said = format!("{}:{}: The project is locked.", first.path, first.line);
    assert!(on.html().contains(TYPED), "what was typed is there");
    assert_eq!(on.toasts(), said);
    let (_, _, toasts, _) = PAGE.with(|p| p.borrow().expect("the page"));
    let stays = on.page.vdom.in_scope(ScopeId::APP, || {
        let toast = &toasts.peek()[0];
        toast.kind == ToastKind::Error && toast.life == ToastLife::UntilDismissed
    });
    assert!(stays);
    let third = open_rows(&dataset_base())[2].clone();
    on.go_to(&third).await;
    assert_eq!(on.toasts(), said);
}

/// A single write has the same way: the reason of an edit on the next row stays.
#[tokio::test(flavor = "current_thread")]
async fn an_edit_that_ends_late_leaves_the_next_edit_alone() {
    let ds = dataset_base();
    let [first, second] = two_rows(&ds);
    let mut on = Page::on(Some(door_to(&first))).await;
    on.page.click("edit-detail");
    on.page.pump(100).await;
    on.page.type_text(EDIT_TEXT, "Another detail");
    on.page.pump(50).await;
    on.page.type_text(EDIT_REASON, "clearer");
    on.page.pump(50).await;
    on.writes.held_back.set(true);
    on.page.click(EDIT_COMMIT);
    on.page.pump(50).await;
    on.go_to(&second).await;
    on.page.click("edit-detail");
    on.page.pump(100).await;
    on.page.type_text(EDIT_REASON, "half a reason");
    on.page.pump(50).await;
    on.writes.held_back.set(false);
    on.page.pump(400).await;
    assert!(on.html().contains("half a reason"));
    assert_eq!(on.written().len(), 1);
}

/// The form that was saved still closes, and the table has the keyboard.
#[tokio::test(flavor = "current_thread")]
async fn a_saved_check_closes_its_own_form() {
    let [first, _] = two_rows(&dataset_base());
    let mut on = Page::on(Some(door_to(&first))).await;
    on.type_a_check(TYPED).await;
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    on.page.click(EDIT_COMMIT);
    on.page.pump(400).await;
    assert!(!on.html().contains("site-detail-check-form"));
    let focused = FOCUS_LOG.with(|l| l.borrow().clone());
    assert!(focused.contains(&TREE_REGION_ID.to_string()), "{focused:?}");
}

#[tokio::test(flavor = "current_thread")]
async fn the_keyboard_goes_to_the_next_answer_after_add_and_remove() {
    let [first, _] = two_rows(&dataset_base());
    let mut on = Page::on(Some(door_to(&first))).await;
    on.type_a_check(TYPED).await;
    for (button, field) in [
        (CHECK_ADD, "check-answer-2"),
        ("check-remove-0", "check-answer-0"),
        (CHECK_ADD, "check-answer-2"),
        ("check-remove-2", "check-answer-1"),
    ] {
        FOCUS_LOG.with(|l| l.borrow_mut().clear());
        on.page.click(button);
        on.page.pump(100).await;
        let focused = FOCUS_LOG.with(|l| l.borrow().clone());
        assert_eq!(focused, [field], "{button}");
        assert!(on.html().contains(&format!("id=\"{field}\"")), "{button}");
    }
}

/// Review 4: an undo can stop half way, and then the row says what is left to undo. So it is read
/// again after a refusal, for the undo bar and for the button beside the check.
#[tokio::test(flavor = "current_thread")]
async fn a_refused_undo_of_a_check_has_the_row_read_again() {
    let ds = dataset_base();
    let [first, _] = two_rows(&ds);
    let mut on = Page::on(Some(door_to(&first))).await;
    on.type_a_check("Is the first row reached?").await;
    on.page.click(EDIT_COMMIT);
    on.page.pump(400).await;
    on.refused_and_read_again(DETAIL_UNDO).await;

    let with_a_check = ds.rows.iter().find(|r| r.check.is_some()).expect("a check");
    let mut on = Page::on(Some(door_to(with_a_check))).await;
    on.refused_and_read_again("check-undo").await;
}

/// Its button is gone with the check, so the keyboard would be on nothing.
#[tokio::test(flavor = "current_thread")]
async fn the_table_has_the_keyboard_after_a_check_is_undone() {
    let ds = dataset_base();
    let with_a_check = ds.rows.iter().find(|r| r.check.is_some()).expect("a check");
    let mut on = Page::on(Some(door_to(with_a_check))).await;
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    on.page.click("check-undo");
    on.page.pump(400).await;
    assert!(matches!(on.written()[..], [Written::UndoChecks(_)]));
    let focused = FOCUS_LOG.with(|l| l.borrow().clone());
    assert!(focused.contains(&TREE_REGION_ID.to_string()), "{focused:?}");
}

/// Half a question and half an answer wait on their rows while another row is read. Cancel ends them.
#[tokio::test(flavor = "current_thread")]
async fn what_is_half_typed_in_a_check_is_there_again_on_its_row() {
    let ds = dataset_base();
    let [first, second] = two_rows(&ds);
    let with_a_check = ds.rows.iter().find(|r| r.check.is_some()).expect("a check");
    for (row, button, field, typed) in [
        (&first, CHECK_BUTTON, CHECK_WHAT, TYPED),
        (with_a_check, RECORD_ANSWER, ANSWER_WHO, "The owner said"),
    ] {
        let mut on = Page::on(Some(door_to(row))).await;
        on.half_type(button, field, typed).await;
        on.go_to(&second).await;
        assert!(!on.html().contains(typed), "{field}: not on another row");
        on.page.click(CHECK_BUTTON);
        on.page.pump(100).await;
        assert!(!on.html().contains(typed), "{field}: nor in its form");
        on.go_to(row).await;
        on.page.click(button);
        on.page.pump(100).await;
        assert!(on.html().contains(typed), "{field}: it is back");
        assert!(on.html().contains(BACK_AGAIN), "{field}");
        // Another form of the same row does not end it either.
        on.page.click("edit-detail");
        on.page.pump(100).await;
        assert!(!on.html().contains(typed), "{field}");
        on.page.click(button);
        on.page.pump(100).await;
        assert!(on.html().contains(typed), "{field}: back again");
        // Nor does `E`, straight away or with the form of the field that its letter opens.
        on.key("e").await;
        assert!(!on.html().contains(CHECK_FORM), "{field}: E asks");
        on.page.click(button);
        on.page.pump(100).await;
        assert!(on.html().contains(typed), "{field}: back after E");
        on.key("e").await;
        on.key("d").await;
        assert!(on.html().contains(EDIT_REASON), "{field}: the detail opens");
        on.page.click(FORM_CANCEL);
        on.page.pump(100).await;
        on.page.click(button);
        on.page.pump(100).await;
        assert!(on.html().contains(typed), "{field}: back after E and D");
        on.page.click(FORM_CANCEL);
        on.page.pump(100).await;
        on.page.click(button);
        on.page.pump(100).await;
        assert!(!on.html().contains(typed), "{field}: cancelled");
        assert!(!on.html().contains(BACK_AGAIN), "{field}");
        assert!(on.written().is_empty());
    }
}

/// A Save that ends after the reviewer left its row: saved, the form is empty of it; refused, the
/// texts are there to be saved again.
#[tokio::test(flavor = "current_thread")]
async fn a_check_whose_save_is_refused_late_can_be_saved_again() {
    const FIRST: &str = "Is the first row reached?";
    for refused in [false, true] {
        let (mut on, first) = a_save_that_ends_on_the_next_row(refused).await;
        on.go_to(&first).await;
        on.page.click(CHECK_BUTTON);
        on.page.pump(100).await;
        assert_eq!(on.html().contains(FIRST), refused);
    }
}

/// The row was left and its form opened again while the Save was on its way: it closes as saved.
#[tokio::test(flavor = "current_thread")]
async fn a_form_opened_again_during_its_save_closes_with_it() {
    let [first, second] = two_rows(&dataset_base());
    let mut on = Page::on(Some(door_to(&first))).await;
    on.type_a_check(TYPED).await;
    on.writes.held_back.set(true);
    on.page.click(EDIT_COMMIT);
    on.page.pump(50).await;
    on.go_to(&second).await;
    on.go_to(&first).await;
    on.page.click(CHECK_BUTTON);
    on.page.pump(100).await;
    assert!(on.html().contains(TYPED));
    on.writes.held_back.set(false);
    on.page.pump(400).await;
    assert!(!on.html().contains(CHECK_FORM));
    assert_eq!(on.written().len(), 1);
}

/// Refused once, sent again, and the form opened again meanwhile: it closes when that Save works,
/// though the one that was sent had the refusal in it.
#[tokio::test(flavor = "current_thread")]
async fn a_form_sent_again_after_a_refusal_closes_too() {
    let [first, second] = two_rows(&dataset_base());
    let mut on = Page::on(Some(door_to(&first))).await;
    on.type_a_check(TYPED).await;
    *on.writes.refuse.borrow_mut() = Some("The project is locked.".to_string());
    on.page.click(EDIT_COMMIT);
    on.page.pump(400).await;
    assert!(on.html().contains("The project is locked."));
    *on.writes.refuse.borrow_mut() = None;
    on.writes.held_back.set(true);
    on.page.click(EDIT_COMMIT);
    on.page.pump(50).await;
    on.go_to(&second).await;
    on.go_to(&first).await;
    on.page.click(CHECK_BUTTON);
    on.page.pump(100).await;
    assert!(on.html().contains(TYPED));
    on.writes.held_back.set(false);
    on.page.pump(400).await;
    assert!(!on.html().contains(CHECK_FORM));
}

impl Page {
    async fn half_type(&mut self, button: &str, field: &str, typed: &str) {
        self.page.click(button);
        self.page.pump(100).await;
        self.page.type_text(field, typed);
        self.page.pump(50).await;
    }

    async fn refused_and_read_again(&mut self, control: &str) {
        let read = self.kept(|k| *k.reads.peek());
        *self.writes.refuse.borrow_mut() = Some("Only a part of this could be undone.".into());
        self.page.click(control);
        for _ in 0..100 {
            if self.kept(|k| *k.reads.peek()) > read {
                assert!(self.html().contains("Only a part of this could be undone."));
                return;
            }
            self.page.pump(50).await;
        }
        panic!("the row was not read again");
    }
}
