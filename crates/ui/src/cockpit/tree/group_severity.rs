//! One severity for a whole group: the form in the group's pane, and its write. What it covers and
//! what it says is worked out in `camerata_ui_core::tree::group_severity`.

use camerata_api_types::review_view::{SeverityTogetherView, TreeNodeView};
use camerata_ui::review_io::{read_all_sites, ReviewApi, ReviewWrites};
use camerata_ui_core::tree::after_decision::GroupSent;
use camerata_ui_core::tree::batch::{batch_blocked_reason, TreeUndo};
use camerata_ui_core::tree::group_severity::{
    saved_message, set_together_sentence, severities_for, severity_plan, SeverityForm,
    SeverityPlan, SeverityRow,
};
use camerata_ui_core::tree::state::TreeState;
use camerata_ui_core::tree::{severity_badge, severity_label, thousands};
use dioxus::prelude::*;

use super::super::decide_guard::use_commit_once_seen;
use super::writes::{PageWrites, OUTCOME_UNKNOWN};
use super::{revoke_undo, PromptButtons, ReasonField, TreePrompt, UndoFailure};
use crate::toast::ToastKind;

/// The `data-control` marks of the form's choice of a severity, of the press that takes the rows
/// with a severity of their own along, and of the button that opens the form.
pub(crate) const SEVERITY_CHOICE: &str = "group-severity-choice";
pub(crate) const SEVERITY_OWN: &str = "group-severity-own";
pub(crate) const GROUP_SEVERITY: &str = "group-severity";
/// The `data-control` mark of the button that takes back what was set on the group.
pub(crate) const SEVERITY_BACK: &str = "group-severity-back";

/// What the reviewer asks for: the form, or a change in it. Its reason and its Save are the
/// prompt's.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum SeverityAsk {
    Open,
    Choose(String),
    WithOwn(bool),
    /// Take back the severity of this write.
    TakeBack(String),
}

/// What was set on the rows of the group together, with the way back. It stays for as long as the
/// severity counts, unlike the Undo bar.
#[component]
pub(super) fn SetTogether(
    set: Option<SeverityTogetherView>,
    on_severity: Callback<SeverityAsk>,
) -> Element {
    let Some(set) = set else {
        return rsx! {};
    };
    let group = set.group.clone();
    rsx! {
        p { class: "node-kept-own",
            span { "{set_together_sentence(&set)}" }
            button {
                class: "btn-edit-sm",
                "data-control": SEVERITY_BACK,
                title: "Take this severity back: every row has the severity again that it had before. A row you changed since keeps yours.",
                onclick: move |_| on_severity.call(SeverityAsk::TakeBack(group.clone())),
                "Take the severity back"
            }
        }
    }
}

/// The form in the group's pane; without a `form` its rows are still being read.
#[component]
pub(super) fn GroupSeverityForm(
    node_label: String,
    form: Option<SeverityForm>,
    on_severity: Callback<SeverityAsk>,
    on_reason: Callback<String>,
    on_commit: Callback<()>,
    on_cancel: Callback<()>,
) -> Element {
    // After a refusal the rows come up anew with the reason still typed: what is pressed in that
    // moment was meant for the rows before.
    let on_commit = use_commit_once_seen(form.as_ref().map(|f| &f.plan), on_commit);
    let Some(form) = form else {
        return rsx! {
            div { class: "queue-reason-prompt",
                p { class: "batch-read", "Reading the rows of this group." }
                div { class: "queue-prompt-actions",
                    button { class: "btn-edit-sm queue-prompt-cancel", onclick: move |_| on_cancel.call(()), "Cancel" }
                }
            }
        };
    };
    let nothing = !form.severity.is_empty() && form.changing().is_empty();
    let with_own = form.with_own;
    let own = form.own_sentence();
    rsx! {
        div { class: "queue-reason-prompt", "data-control": "group-severity-form",
            label { class: "rule-modal-label", "One severity for \u{201c}{node_label}\u{201d}" }
            select {
                class: "addressee-input site-detail-input",
                "data-control": SEVERITY_CHOICE,
                "aria-label": "Severity",
                value: "{form.severity}",
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                onchange: move |e| on_severity.call(SeverityAsk::Choose(e.value())),
                onkeydown: move |e: KeyboardEvent| {
                    e.stop_propagation();
                    if e.key() == Key::Escape {
                        on_cancel.call(());
                    }
                },
                option { value: "", selected: form.severity.is_empty(), "Choose the severity" }
                for s in severities_for(&form.plan.node) {
                    option { key: "{s}", value: "{s}", selected: form.severity == s, "{severity_label(s)}" }
                }
            }
            p { class: "batch-sentence", role: "status", "{form.counts()}" }
            Rows { rows: form.plan.rows.iter().map(|r| (r.clone(), None)).collect::<Vec<_>>() }
            if let Some(sentence) = own {
                p { class: "batch-sentence",
                    "{sentence} "
                    button {
                        class: "btn-edit-sm",
                        "data-control": SEVERITY_OWN,
                        onclick: move |_| on_severity.call(SeverityAsk::WithOwn(!with_own)),
                        if with_own { "Leave them as they are" } else { "Change them too" }
                    }
                }
                Rows { rows: form.plan.own.iter().map(|r| (r.clone(), None)).collect::<Vec<_>>() }
            }
            if !form.plan.left_out.is_empty() {
                p { class: "batch-sentence", "Not covered: {thousands(form.plan.left_out.len())}" }
                Rows {
                    rows: form.plan.left_out.iter().map(|(r, why)| (r.clone(), Some(why.words()))).collect::<Vec<_>>(),
                }
            }
            label { class: "rule-modal-label", "Why the severity changes (required)" }
            ReasonField {
                reason: form.reason.clone(),
                placeholder: "why (the client reads this beside each row)",
                focus: false,
                on_reason,
                on_commit,
                on_cancel,
            }
            if let Some(error) = form.error.clone() {
                p { class: "batch-error", role: "alert", "{error}" }
            }
            PromptButtons { commit_disabled: nothing, on_commit, on_cancel }
        }
    }
}

/// Every row by severity, file and headline, and why it is left out when it is.
#[component]
fn Rows(rows: Vec<(SeverityRow, Option<String>)>) -> Element {
    if rows.is_empty() {
        return rsx! {};
    }
    rsx! {
        ul { class: "group-severity-rows",
            for (row, why) in rows {
                li { key: "{row.key}", title: "{row.headline}",
                    span { class: "tree-badge tree-badge-{severity_badge(&row.severity)}", "{severity_label(&row.severity)}" }
                    " {row.place}: {row.headline}"
                    if let Some(why) = why {
                        span { class: "group-severity-why", " Left out: {why}." }
                    }
                }
            }
        }
    }
}

/// What the form reads and writes with.
#[derive(Clone)]
pub(super) struct GroupSeverity {
    pub api: ReviewApi,
    pub writes: PageWrites,
    pub state: Signal<TreeState>,
    pub undo: Signal<Option<TreeUndo>>,
    pub epoch: std::time::Instant,
}

impl GroupSeverity {
    /// Open the form of `view`: every row of the group is read first.
    pub fn open(&self, view: &TreeNodeView) {
        if let Some(why) = batch_blocked_reason(view) {
            self.writes.toast(ToastKind::Info, why);
            return;
        }
        let node = view.id.clone();
        let mut prompt = self.writes.kept.prompt;
        prompt.set(Some(TreePrompt::Severity {
            node: node.clone(),
            form: None,
        }));
        let this = self.clone();
        spawn(async move {
            let plan = this.plan(&node).await;
            // The reviewer may have closed it while the rows were coming.
            let waits = matches!(prompt.peek().as_ref(),
                Some(TreePrompt::Severity { node: n, form: None }) if *n == node);
            if waits {
                prompt.set(Some(match plan {
                    Ok(plan) => TreePrompt::Severity {
                        node,
                        form: Some(SeverityForm::new(plan)),
                    },
                    Err(message) => TreePrompt::PlanFailed { node, message },
                }));
            }
        });
    }

    async fn plan(&self, node: &str) -> Result<SeverityPlan, String> {
        let rows = read_all_sites(&*self.api.reads, node, |_, _| {});
        let rows = rows.await.map_err(|e| e.message)?;
        let state = self.state.peek();
        Ok(severity_plan(node, &rows, &state.ticked, &state.view))
    }

    /// A change in the form that is open.
    pub fn change(&self, ask: SeverityAsk) {
        let mut prompt = self.writes.kept.prompt;
        let mut open = prompt.write();
        if let Some(TreePrompt::Severity {
            form: Some(form), ..
        }) = open.as_mut()
        {
            match ask {
                SeverityAsk::Open | SeverityAsk::TakeBack(_) => {}
                SeverityAsk::Choose(severity) => form.severity = severity,
                SeverityAsk::WithOwn(yes) => form.with_own = yes,
            }
            form.error = None;
        }
    }

    /// Take the severity of the write `group` back, from the group's pane.
    pub fn take_back(&self, group: String) {
        let this = self.clone();
        self.writes.run(async move {
            let writes = &this.writes;
            match discard(&*this.api.writes, &group).await {
                Ok(since) => {
                    if writes.here() {
                        if let Some(words) = since {
                            writes.toast(ToastKind::Warning, words);
                        }
                        // A bar that offers the same undo has nothing left to take back.
                        let mut undo = this.undo;
                        let spent = undo.peek().clone();
                        if let Some(mut bar) =
                            spent.filter(|u| u.edit_group.as_deref() == Some(group.as_str()))
                        {
                            bar.spend();
                            bar.mark_undone();
                            undo.set(Some(bar));
                        }
                    }
                    writes.changed();
                }
                Err(failure) if failure.unanswered => {
                    let message = format!("{} {OUTCOME_UNKNOWN}", failure.message);
                    writes.failed(TAKE_BACK, &message);
                    writes.read_when_answered(&*this.api.reads).await;
                }
                Err(failure) => {
                    writes.failed(TAKE_BACK, &failure.message);
                    // Taken back in another window: the pane shows it as it is now.
                    writes.changed();
                }
            }
        });
    }

    /// Save what the form of `node` (called `place`) says.
    pub fn save(&self, node: String, form: &SeverityForm, place: String, run_id: &str) {
        let req = match form.request(run_id) {
            Ok(req) => req,
            Err(why) => return self.writes.prompt_failed(&node, &place, why.message()),
        };
        let sent = GroupSent::Severity(req.severity.clone(), req.reason.clone());
        if !self.writes.begins(&node, sent) {
            return;
        }
        let this = self.clone();
        self.writes.run(async move {
            let writes = &this.writes;
            let severity = req.severity.clone();
            let done = this.api.writes.set_group_severity(req).await;
            if writes.here() {
                let mut saving = writes.kept.saving;
                saving.write().done(&node);
            }
            match done {
                Ok(done) => {
                    if writes.here() {
                        let mut undo = this.undo;
                        undo.set(Some(TreeUndo::for_edits(
                            &done.group,
                            saved_message(done.edits.len(), &severity),
                            crate::cockpit::undo_clock::now_ms(this.epoch),
                        )));
                        writes.close_prompt(&node);
                    }
                    writes.changed();
                }
                Err(e) if e.outcome_unknown() => {
                    let message = format!("{} {OUTCOME_UNKNOWN}", e.message);
                    writes.prompt_failed(&node, &place, &message);
                    writes.read_when_answered(&*this.api.reads).await;
                }
                Err(e) => {
                    writes.prompt_failed(&node, &place, &e.message);
                    if camerata_api_types::edits::is_group_changed(&e.message) {
                        writes.changed();
                        this.look_again(&node).await;
                    }
                }
            }
        });
    }

    /// The rows changed under the form: it shows them as they are now, with what was typed.
    async fn look_again(&self, node: &str) {
        let Ok(plan) = self.plan(node).await else {
            return;
        };
        if !self.writes.here() {
            return;
        }
        let mut prompt = self.writes.kept.prompt;
        let about = |p: &TreePrompt| matches!(p, TreePrompt::Severity { form: Some(f), .. } if f.plan.node == node);
        if !prompt.peek().as_ref().is_some_and(about) {
            return;
        }
        let mut open = prompt.write();
        if let Some(TreePrompt::Severity {
            form: Some(form), ..
        }) = open.as_mut()
        {
            form.plan = plan;
        }
    }
}

/// Take back what the Undo bar stands for: the edits of a group's severity, or its decisions.
/// Answers what the reviewer has to know about rows that something else happened to since.
pub(super) async fn take_back(
    writes: &dyn ReviewWrites,
    entry: &TreeUndo,
) -> Result<Option<String>, UndoFailure> {
    let Some(group) = &entry.edit_group else {
        let since = revoke_undo(writes, entry).await?;
        return Ok(camerata_api_types::decisions::decided_since_words(&since));
    };
    discard(writes, group).await
}

/// What a message about the button names.
const TAKE_BACK: &str = "Take the severity back";

/// Take the edits of one write back. Answers which rows were changed again since.
async fn discard(writes: &dyn ReviewWrites, group: &str) -> Result<Option<String>, UndoFailure> {
    match writes.discard_edit_group(group).await {
        Ok(done) if done.edited_since.is_empty() => Ok(None),
        Ok(done) => Ok(Some(format!(
            "Changed again after the severity you took back: {}. That stands.",
            done.edited_since.join(", ")
        ))),
        Err(e) => Err(UndoFailure {
            unanswered: e.outcome_unknown(),
            message: e.message,
            left: Vec::new(),
        }),
    }
}
