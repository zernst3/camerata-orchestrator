//! A decision made in the Tree is still being saved when a client export is refused, and the lane
//! reads its rows again (#559, #1730). The decision is saved once and stays on its row, also when
//! the read the refusal asked for lands after it, and the hold the export found shows.

use camerata_api_types::decisions::{Decision, DecisionRecorded, NewDecisionReq, RevokeResp};
use camerata_api_types::edits::{EditRecorded, NewEditReq};
use camerata_api_types::review_view::{
    EngineCheckVerdict, EngineCheckVerdictReq, EscalationBudgetOutcome, EscalationBudgetReq,
    SampleSizeResp,
};
use tokio::sync::watch;

use super::*;

const HELD: &str = "Held from export: evidence unverified. Decide it to release.";
/// The open row's decision as the detail shows it (what it showed before stays in the page hidden).
const DECIDED: &str =
    "<span class=\"site-detail-decision-now\"><span class=\"dec-decided\">Confirmed";

/// The write side with a decision on its way: it is saved when the test says so.
struct SlowWrites {
    saved: Rc<RecordingWrites>,
    lets_through: watch::Receiver<bool>,
}

impl ReviewWrites for SlowWrites {
    fn post_decision(&self, req: NewDecisionReq) -> SourceFuture<'_, DecisionRecorded> {
        let mut lets_through = self.lets_through.clone();
        Box::pin(async move {
            let _ = lets_through.wait_for(|now| *now).await;
            self.saved.post_decision(req).await
        })
    }
    fn revoke_decision<'a>(&'a self, id: &'a str) -> SourceFuture<'a, RevokeResp> {
        self.saved.revoke_decision(id)
    }
    fn post_edit(&self, req: NewEditReq) -> SourceFuture<'_, EditRecorded> {
        self.saved.post_edit(req)
    }
    fn preview_budget(
        &self,
        req: EscalationBudgetReq,
    ) -> SourceFuture<'_, EscalationBudgetOutcome> {
        self.saved.preview_budget(req)
    }
    fn apply_budget(&self, req: EscalationBudgetReq) -> SourceFuture<'_, EscalationBudgetOutcome> {
        self.saved.apply_budget(req)
    }
    fn set_sample_size(&self, size: usize) -> SourceFuture<'_, SampleSizeResp> {
        self.saved.set_sample_size(size)
    }
    fn set_stage_model<'a>(&'a self, step: &'a str, model: &'a str) -> SourceFuture<'a, ()> {
        self.saved.set_stage_model(step, model)
    }
    fn post_engine_verdict<'a>(
        &'a self,
        key: &'a str,
        req: EngineCheckVerdictReq,
    ) -> SourceFuture<'a, EngineCheckVerdict> {
        self.saved.post_engine_verdict(key, req)
    }
    fn set_needed_me<'a>(&'a self, id: &'a str, needed: bool) -> SourceFuture<'a, Decision> {
        self.saved.set_needed_me(id, needed)
    }
}

/// The export found the row at `at` held: the row and the counts of its group say so.
fn hold_in(data: &mut ReviewDataSet, at: usize) {
    data.rows[at].held = Some(HoldReason::EvidenceUnverified);
    for id in data.rows[at].group_path.clone() {
        for node in data.tree.nodes.iter_mut().filter(|n| n.id == id) {
            node.counts.held += 1;
        }
    }
}

fn saved(writes: &RecordingWrites) -> usize {
    let log = writes.log.borrow();
    log.iter()
        .filter(|w| matches!(w, Written::Decision(_)))
        .count()
}

/// Confirm a row, refuse an export that holds another row (or the same one) and let the save
/// through. The read the refusal asks for lands `after` it was asked for.
async fn a_refused_export_meets_a_decision_on_its_way(on_the_same_row: bool, after: Duration) {
    let mut old = dataset_base();
    let at = a_row_to_confirm(&old);
    let gone = if on_the_same_row {
        at
    } else {
        old.rows
            .iter()
            .position(|r| r.decision.is_some() && r.thrown_out_reason.is_none())
            .expect("a decided row")
    };
    old.rows[at].held = None;
    old.rows[gone].held = None;
    let mut refused = old.clone();
    hold_in(&mut refused, gone);
    let mut stored = refused.clone();
    confirm_in(&mut stored, at);
    let (row, held_row) = (old.rows[at].clone(), old.rows[gone].clone());

    let writes = Rc::new(RecordingWrites::default());
    let (let_through, lets_through) = watch::channel(false);
    let slow = Rc::new(SlowWrites {
        saved: writes.clone(),
        lets_through,
    });
    let answers = vec![
        (old, Duration::ZERO),
        (refused, after),
        (stored, Duration::ZERO),
    ];
    let stage = Rc::new(Cell::new(0));
    let mut vdom = mount_answers(
        Screen::Tree,
        answers,
        Some(stage.clone()),
        slow,
        Some(door_to(&row)),
    );
    until(&mut vdom, "the row's detail", |html| {
        html.contains("stale: was Confirmed") && !html.contains(DECIDED)
    })
    .await;
    // A press in the first moment of a row that a door has brought decides nothing.
    pump(&mut vdom, Duration::from_millis(HANDED_OVER_MS + 50)).await;
    press_confirmed(&vdom);
    pump(&mut vdom, Duration::from_millis(40)).await;

    // The export is refused while the decision is on its way.
    assert!(!dioxus_ssr::render(&vdom).contains(HELD), "no hold yet");
    stage.set(1);
    vdom.in_runtime(|| {
        let mut refresh = REFRESH.with(|r| r.borrow().expect("the counter"));
        refresh += 1;
    });
    if on_the_same_row && after.is_zero() {
        until(&mut vdom, "the hold before the save", |html| {
            html.contains(HELD)
        })
        .await;
    } else {
        pump(&mut vdom, Duration::from_millis(60)).await;
    }
    assert_eq!(saved(&writes), 0, "still on its way");
    // A second press while it is on its way sends nothing more.
    press_confirmed(&vdom);

    stage.set(2);
    let_through.send_replace(true);
    until(&mut vdom, "the decision", |html| html.contains(DECIDED)).await;
    // From here on it never leaves the row, also when the older read lands.
    let until_quiet = tokio::time::Instant::now() + 2 * HELD_BACK;
    while tokio::time::Instant::now() < until_quiet {
        pump(&mut vdom, Duration::from_millis(20)).await;
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains(DECIDED), "the decision is gone: {html}");
    }
    assert!(dioxus_ssr::render(&vdom).contains("Replaces the earlier Confirmed"));
    assert_eq!(saved(&writes), 1, "stored once");

    vdom.in_runtime(|| {
        let mut door = DOOR.with(|d| d.borrow().expect("the door"));
        door.set(Some(door_to(&held_row)));
    });
    until(&mut vdom, "the hold", |html| html.contains(HELD)).await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_decision_on_its_way_stands_and_the_hold_on_another_row_shows() {
    a_refused_export_meets_a_decision_on_its_way(false, Duration::ZERO).await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_read_after_a_refused_export_never_lands_over_a_newer_decision() {
    a_refused_export_meets_a_decision_on_its_way(false, HELD_BACK).await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_row_held_while_its_decision_is_on_its_way_shows_the_hold_and_the_decision() {
    a_refused_export_meets_a_decision_on_its_way(true, Duration::ZERO).await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_same_row_when_the_read_lands_after_the_save() {
    a_refused_export_meets_a_decision_on_its_way(true, HELD_BACK).await;
}
