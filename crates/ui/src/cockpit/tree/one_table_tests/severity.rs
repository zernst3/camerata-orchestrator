//! One severity for a whole group (`tree::group_severity`): the way to the form by key and by
//! button, what it says before it is saved, the write and its undo.

use camerata_api_types::edits::{EditField, GroupSeverityReq};
use camerata_api_types::review_view::EditView;
use camerata_ui_core::palette::PaletteAction;
use camerata_ui_core::tree::keys::{TreeCommand, GROUP_EDIT_HINT};

use super::super::group_severity::{GROUP_SEVERITY, SEVERITY_BACK, SEVERITY_CHOICE, SEVERITY_OWN};
use super::super::UNDO_CONTROL;
use super::*;

const FORM: &str = "data-control=\"group-severity-form\"";

/// A group whose first two rows are critical and whose third is `medium`, with a severity that a
/// person set when `own`.
fn group(own: bool) -> (ReviewDataSet, String, Vec<SiteRow>) {
    let (mut data, node, _) = group_with_major_rows();
    let at = data.node_rows[&node].clone();
    for i in &at[2..] {
        let row = &mut data.rows[*i];
        row.severity = "medium".into();
        row.needs_own_decision = false;
        (row.held, row.decision, row.stage2) = (None, None, None);
        row.markers.clear();
        row.edits.clear();
    }
    if own {
        data.rows[at[2]].edits = vec![EditView {
            id: "edit-000042".into(),
            field: EditField::Severity,
            old: "low".into(),
            new: "medium".into(),
            reason: "seen it".into(),
            by: "reviewer".into(),
            at: String::new(),
            stale: false,
            current_value: String::new(),
            reapplied_from: None,
        }];
    }
    let rows = at.iter().map(|i| data.rows[*i].clone()).collect();
    (data, node, rows)
}

async fn press(on: &mut Page, key: Key) {
    for region in on.page.keyed_regions().into_iter().take(1) {
        on.page.press_key(region, key.clone());
    }
    on.page.pump(100).await;
}

async fn letter(on: &mut Page, key: &str) {
    press(on, Key::Character(key.to_string())).await;
}

/// The form, just come up.
async fn new_form(on: &mut Page) -> String {
    on.page
        .until("the form with its rows", |h| {
            h.contains(FORM) && h.contains(SEVERITY_CHOICE)
        })
        .await
}

/// The form, there long enough to be read.
async fn form(on: &mut Page) -> String {
    let html = new_form(on).await;
    on.page.pump(HANDED_OVER_MS + 50).await;
    html
}

fn sent(on: &Page) -> GroupSeverityReq {
    match on.written().pop() {
        Some(Written::GroupSeverity(req)) => req,
        other => panic!("one write for the group: {other:?}"),
    }
}

/// `E` then `S`, the severity, the reason, saved with Enter's twin and taken back with one press.
#[tokio::test(flavor = "current_thread")]
async fn a_group_gets_one_severity_by_key_and_one_undo_takes_it_back() {
    let (data, node, rows) = group(false);
    let mut on = Page::over(data, Some(Door::Node { id: node.clone() })).await;
    letter(&mut on, "e").await;
    assert!(on.html().contains(GROUP_EDIT_HINT));
    letter(&mut on, "s").await;
    let html = form(&mut on).await;
    assert!(!html.contains(GROUP_EDIT_HINT));
    for row in &rows {
        assert!(html.contains(&format!("{}:{}", row.path, row.line)));
    }
    assert!(html.contains(&format!("It covers {} rows.", rows.len())));

    on.page.click(PROMPT_COMMIT);
    on.page.pump(100).await;
    assert!(on.html().contains("Choose the severity first."));
    on.page.choose(SEVERITY_CHOICE, "medium");
    on.page.pump(50).await;
    let already = rows.len() - 2;
    let is = if already == 1 { "is" } else { "are" };
    let counts = format!("2 critical to medium, {already} {is} medium already.");
    assert!(on.html().contains(&counts), "{counts}");
    on.page.click(PROMPT_COMMIT);
    on.page.pump(100).await;
    assert!(on.html().contains("A severity needs a reason."));
    assert!(on.written().is_empty());

    on.page.type_text(PROMPT_REASON, "one cause");
    on.page.pump(50).await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    let req = sent(&on);
    assert_eq!(
        (&*req.node, &*req.severity, &*req.reason),
        (&*node, "medium", "one cause")
    );
    let keys: Vec<&str> = req.rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys, [&*rows[0].site_key, &*rows[1].site_key]);
    let html = on.html();
    assert!(!html.contains(FORM), "the form is closed");
    assert!(html.contains("2 rows set to medium."));

    on.page.click(UNDO_CONTROL);
    on.page.pump(200).await;
    let log = on.written();
    assert!(
        matches!(
            &log[..],
            [Written::GroupSeverity(_), Written::DiscardEditGroup(_)]
        ),
        "{log:?}"
    );
}

/// The button opens the same form. A row with a severity of its own is named and stays, until the
/// reviewer says otherwise; its edit is named in the request then.
#[tokio::test(flavor = "current_thread")]
async fn a_severity_of_its_own_is_changed_only_after_one_press_more() {
    for take_it in [false, true] {
        let (data, node, rows) = group(true);
        let mut on = Page::over(data, Some(Door::Node { id: node })).await;
        on.page.click(GROUP_SEVERITY);
        let html = form(&mut on).await;
        let said = "1 row has a severity that a person set. It keeps it.";
        assert!(html.contains(said), "{html}");
        on.page.choose(SEVERITY_CHOICE, "low");
        if take_it {
            on.page.click(SEVERITY_OWN);
        }
        on.page.type_text(PROMPT_REASON, "one cause");
        on.page.pump(50).await;
        on.page.click(PROMPT_COMMIT);
        on.page.pump(200).await;
        let req = sent(&on);
        let own = req.rows.iter().find(|r| r.key == rows[2].site_key);
        assert_eq!(own.map(|r| &*r.edit), take_it.then_some("edit-000042"));
        assert_eq!(req.rows.len(), rows.len() - usize::from(!take_it));
    }
}

/// A refusal stays in the form with everything typed, and the palette leads to the form too.
#[tokio::test(flavor = "current_thread")]
async fn a_refusal_keeps_the_form_with_what_was_typed() {
    let (data, node, _) = group(false);
    let mut on = Page::over(data, Some(Door::Node { id: node })).await;
    let link = LINK.with(|l| l.borrow().expect("the page"));
    let open = PaletteAction::Table(TreeCommand::GroupSeverity);
    let ran = on.page.vdom.in_scope(ScopeId::APP, || {
        let link = link.peek().expect("the table");
        link.run.call(open)
    });
    assert!(ran);
    form(&mut on).await;
    on.page.choose(SEVERITY_CHOICE, "low");
    on.page.type_text(PROMPT_REASON, "one cause");
    on.page.pump(50).await;
    *on.writes.refuse.borrow_mut() = Some("The edits could not be saved.".to_string());
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    let html = on.html();
    assert!(html.contains("The edits could not be saved."), "{html}");
    assert!(html.contains(FORM) && html.contains("one cause"));
    *on.writes.refuse.borrow_mut() = None;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    assert_eq!(sent(&on).reason, "one cause");
}

/// `E` waits for one letter. Any other ends the wait and does nothing: a `C` pressed there must not
/// open a decision the reviewer did not ask for.
#[tokio::test(flavor = "current_thread")]
async fn a_letter_that_names_nothing_ends_the_wait_and_decides_nothing() {
    for key in [Key::Character("c".to_string()), Key::Escape] {
        let (data, node, _) = group(false);
        let mut on = Page::over(data, Some(Door::Node { id: node })).await;
        letter(&mut on, "e").await;
        assert!(on.html().contains(GROUP_EDIT_HINT));
        press(&mut on, key).await;
        on.page.pump(200).await;
        let html = on.html();
        assert!(!html.contains(GROUP_EDIT_HINT));
        assert!(!html.contains("queue-reason-prompt"));
        assert!(on.written().is_empty());
    }
}

/// A press on **Commit** in the first moment of the rows saves nothing, as with a decision on the
/// group: after a refusal they come up anew with the reason still typed.
#[tokio::test(flavor = "current_thread")]
async fn a_press_in_the_first_moment_of_the_rows_saves_nothing() {
    let (data, node, _) = group(false);
    let mut on = Page::over(data, Some(Door::Node { id: node })).await;
    on.page.click(GROUP_SEVERITY);
    new_form(&mut on).await;
    on.page.choose(SEVERITY_CHOICE, "low");
    on.page.type_text(PROMPT_REASON, "one cause");
    on.page.pump(20).await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(20).await;
    assert!(on.written().is_empty(), "{:?}", on.written());
    assert!(on.toasts().contains("has only just come up."));
    on.page.pump(HANDED_OVER_MS + 50).await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    assert_eq!(sent(&on).reason, "one cause");
}

/// The severity was set on the group before: `C` on it covers those rows too and says so. The same
/// rows with a severity from elsewhere stay out, as they did.
#[tokio::test(flavor = "current_thread")]
async fn a_group_whose_severity_was_set_together_is_confirmed_on_top() {
    for here in [true, false] {
        let (mut data, node, rows) = group(false);
        for row in &rows[..2] {
            let at = data.rows.iter_mut().find(|r| r.site_key == row.site_key);
            let row = at.expect("the row");
            row.severity = "medium".into();
            row.needs_own_decision = false;
            row.decided_alone = true;
            row.severity_set_on = Some(match here {
                true => node.clone(),
                false => "sub:OTHER/1".to_string(),
            });
        }
        let mut on = Page::over(data, Some(Door::Node { id: node.clone() })).await;
        letter(&mut on, "c").await;
        let html = on
            .page
            .until("the plan", |h| h.contains("site record"))
            .await;
        let said = "2 rows, their severity was set together: medium.";
        assert_eq!(html.contains(said), here, "{html}");
        on.page.pump(HANDED_OVER_MS + 50).await;
        on.page.click(PROMPT_COMMIT);
        on.page.pump(200).await;
        let Some(Written::Decision(req)) = on.written().pop() else {
            panic!("{:?}", on.written());
        };
        let left_out = |r: &SiteRow| req.except.contains(&r.site_key);
        assert_eq!(rows[..2].iter().any(left_out), !here, "{req:?}");
        let seen = req.seen_members.expect("what the screen showed");
        let one = seen.iter().find(|m| m.key == rows[0].site_key);
        assert_eq!(one.map(|m| &*m.severity), Some("medium"));
    }
}

/// The severity cannot go from under the decision: the screen says what to undo first.
#[tokio::test(flavor = "current_thread")]
async fn an_undo_that_is_refused_says_what_to_undo_first() {
    let (data, node, _) = group(false);
    let mut on = Page::over(data, Some(Door::Node { id: node })).await;
    on.page.click(GROUP_SEVERITY);
    form(&mut on).await;
    on.page.choose(SEVERITY_CHOICE, "medium");
    on.page.type_text(PROMPT_REASON, "one cause");
    on.page.pump(50).await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    let first = "Open the group: press Take the group decision back, then Take the severity back.";
    *on.writes.refuse.borrow_mut() = Some(first.to_string());
    on.page.click(UNDO_CONTROL);
    on.page.pump(200).await;
    assert!(on.toasts().contains(first), "{}", on.toasts());
}

/// The way back that stays: the group's pane says what was set on its rows together and takes it
/// back with one press, long after the bar with the Undo has gone.
#[tokio::test(flavor = "current_thread")]
async fn the_pane_of_the_group_takes_its_severity_back() {
    let (mut data, node, _) = group(false);
    let view = data.tree.nodes.iter_mut().find(|n| n.id == node).unwrap();
    view.severity_together = Some(camerata_api_types::review_view::SeverityTogetherView {
        group: "group-edit-000007".into(),
        severity: "medium".into(),
        rows: 2,
    });
    let mut on = Page::over(data, Some(Door::Node { id: node })).await;
    let said = "2 rows had their severity set together: medium.";
    assert!(on.html().contains(said), "{}", on.html());
    on.page.click(SEVERITY_BACK);
    on.page.pump(200).await;
    let log = on.written();
    assert!(
        matches!(&log[..], [Written::DiscardEditGroup(id)] if id == "group-edit-000007"),
        "{log:?}"
    );
}
