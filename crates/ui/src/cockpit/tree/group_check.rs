//! "Depends on a check" on a rule group (`D` with the group in hand): one question for every row
//! the group's decision covers. The form is the site detail's; what it holds and sends is
//! `camerata_ui_core::depends_on_check::group`.

use camerata_api_types::review_view::SiteRow;
use camerata_ui_core::depends_on_check::group::{can_cover, group_write, NEEDS_A_RULE_GROUP};
use camerata_ui_core::depends_on_check::{CheckDraft, TERM};
use camerata_ui_core::edits::DetailAction;
use camerata_ui_core::tree::after_decision::GroupSent;
use camerata_ui_core::tree::batch::{plan_sentence, BatchPlan, TreeUndo};
use camerata_ui_core::triage::TriageState;
use dioxus::prelude::*;

use super::writes::{PageWrites, OUTCOME_UNKNOWN};
use super::{timing, TreePrompt};
use crate::cockpit::site_detail::check_form::CheckForm;
use crate::cockpit::site_detail::DetailEvent;
use camerata_ui::review_io::ReviewApi;

/// The `data-control` mark of the button on a group.
pub(crate) const GROUP_CHECK: &str = "node-depends-on-check";

/// What a press on a group is for: they all read its rows and work out the plan first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GroupPress {
    Decide(TriageState),
    /// Tech debt to resolve now.
    DebtNow,
    Check,
}

impl GroupPress {
    pub(super) fn state(self) -> TriageState {
        match self {
            Self::Decide(state) => state,
            Self::DebtNow => TriageState::TechDebt,
            Self::Check => TriageState::Confirmed,
        }
    }

    /// The prompt that opens once the plan is in.
    pub(super) fn prompt(self, node: String, plan: BatchPlan, rows: &[SiteRow]) -> TreePrompt {
        if self != Self::Check {
            return TreePrompt::Batch {
                node,
                state: self.state(),
                plan,
                reason: String::new(),
                error: None,
                ruling: None,
            };
        }
        match CheckDraft::for_group(&plan, rows) {
            Ok(draft) => TreePrompt::Check {
                node,
                plan: Box::new(plan),
                opened: Box::new(draft.clone()),
                draft: Box::new(draft),
            },
            Err(message) => TreePrompt::PlanFailed { node, message },
        }
    }

    /// Why the press does nothing on `node`, in words.
    pub(super) fn refused_on(self, node: &str) -> Option<&'static str> {
        (self == Self::Check && !can_cover(node)).then_some(NEEDS_A_RULE_GROUP)
    }
}

/// The button beside the group's decisions.
#[component]
pub(super) fn GroupCheckButton(
    node: String,
    allowed: bool,
    blocked: String,
    on_event: Callback<DetailEvent>,
) -> Element {
    let why_not = match GroupPress::Check.refused_on(&node) {
        Some(why) => Some(why.to_string()),
        None => (!allowed).then_some(blocked),
    };
    let title = why_not.clone().unwrap_or_else(|| {
        "Confirm every site here that the batch covers until somebody has checked what they depend on (D)"
            .to_string()
    });
    rsx! {
        button {
            class: "btn-edit-sm site-detail-check",
            "data-control": GROUP_CHECK,
            disabled: why_not.is_some(),
            title: "{title}",
            onclick: move |_| {
                on_event.call(DetailEvent::OfGroup(Box::new(DetailEvent::Form(DetailAction::BeginCheck))));
            },
            "{TERM}"
        }
    }
}

/// The open form of a group, with what its plan covers and leaves out.
#[component]
pub(super) fn GroupCheckForm(
    draft: CheckDraft,
    plan: BatchPlan,
    on_event: Callback<DetailEvent>,
) -> Element {
    rsx! {
        CheckForm {
            draft,
            note: plan_sentence(&plan),
            on_event: move |event| on_event.call(DetailEvent::OfGroup(Box::new(event))),
        }
    }
}

/// An event of the group's form. `true` when it is Save, which the lane sends.
pub(super) fn handle(event: &DetailEvent, mut prompt: Signal<Option<TreePrompt>>) -> bool {
    match event {
        DetailEvent::Form(DetailAction::Check(change)) => {
            if let Some(TreePrompt::Check { draft, .. }) = prompt.write().as_mut() {
                **draft = draft.clone().apply(change);
            }
        }
        DetailEvent::Cancel => prompt.set(None),
        DetailEvent::Commit => return true,
        _ => {}
    }
    false
}

/// Send the open form: the check of every covered row with its severity and the group's Confirmed,
/// in one request. `epoch` is the start of the page's undo clock.
pub(super) fn save(
    api: &ReviewApi,
    writes: &PageWrites,
    place: String,
    run_id: &str,
    epoch: std::time::Instant,
) {
    let Some(TreePrompt::Check {
        node, plan, draft, ..
    }) = writes.kept.prompt.peek().clone()
    else {
        return;
    };
    let write = match group_write(&draft, &plan, run_id) {
        Ok(write) => write,
        Err(why) => return writes.prompt_failed(&node, &place, &why),
    };
    let sent = GroupSent::Text(format!("{:?}", write.req));
    if !writes.begins(&node, sent) {
        return;
    }
    let (api, page) = (api.clone(), writes.clone());
    writes.run(async move {
        let done = api.writes.post_check(write.req.clone()).await;
        if page.here() {
            let mut saving = page.kept.saving;
            saving.write().done(&node);
        }
        match done {
            Ok(done) => {
                if page.here() {
                    let decision = &done.recorded.decision;
                    let rows = timing::record_keys(&plan, &decision.kept_own);
                    page.timed(&timing::rows_of_keys(&plan, &rows));
                    let now = crate::cockpit::undo_clock::now_ms(epoch);
                    let bar = TreeUndo::for_checks(&decision.id, done.checks, &write.done, now)
                        .with_timed_rows(rows, Vec::new());
                    let (mut undo, mut kept_offer) = (page.kept.undo, page.kept.kept_offer);
                    undo.set(Some(bar));
                    kept_offer.set(None);
                    let mut state = page.kept.state;
                    state.write().ticked.retain(|k| !plan.keys.contains(k));
                    page.close_prompt(&node);
                }
                page.changed();
            }
            Err(e) if e.outcome_unknown() => {
                let why = format!("{} {OUTCOME_UNKNOWN}", e.message);
                page.prompt_failed(&node, &place, &why);
                page.read_when_answered(&*api.reads).await;
            }
            Err(e) => {
                page.prompt_failed(&node, &place, &e.message);
                // The form keeps what is typed; the plan under it may be out of date.
                page.changed();
            }
        }
    });
}

#[cfg(test)]
mod tests;
