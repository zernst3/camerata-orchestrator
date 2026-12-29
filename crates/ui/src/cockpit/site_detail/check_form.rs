//! "Depends on a check" and "Use in Detail" on the site detail: the button, the form and what Save
//! writes. What the form holds and says is `camerata_ui_core::depends_on_check`.
//!
//! Save sends one request: the server writes the check, its severity and the Confirmed, or nothing.
//! The form on a rule group is the same one (`cockpit/tree/group_check.rs` draws it).

use camerata_api_types::checks::{until_checked, CheckResult};
use camerata_ui_core::depends_on_check::{
    detail_has_a_check, refused, CheckAction, CheckDraft, ReadyQuestion, PROPOSED, TERM,
    USE_IN_DETAIL,
};
use camerata_ui_core::edits::DetailAction;
use camerata_ui_core::tree::severity_label;
use dioxus::prelude::*;

use camerata_ui::review_source::ReviewSourceError;

use super::{key_in_field, DetailEvent, FormFooter, SiteRow, DETAIL_FORM_ID};

/// The `data-control` marks of the button and of the form's fields.
pub(crate) const CHECK_BUTTON: &str = "site-detail-depends-on-check";
pub(crate) const CHECK_WHAT: &str = "check-what";
pub(crate) const CHECK_ADD: &str = "check-add-answer";
pub(crate) const CHECK_BRING_BACK: &str = "check-bring-back";
/// What stands beside the Undo of a ready question.
const REPLACED: &str = "The ready question took the place of your text.";
pub(crate) const KEEP_OWN: &str = "check-keep-own";
pub(crate) const USE_NOTE: &str = "site-detail-use-note";

/// The button that puts a stored note below the Detail's text, open for editing.
#[component]
pub(super) fn UseNoteButton(note: String, on_event: Callback<DetailEvent>) -> Element {
    rsx! {
        button {
            class: "btn-edit-sm site-detail-use-note",
            "data-control": USE_NOTE,
            title: "Open the Detail with this note below its text. Nothing is saved before you commit it.",
            onclick: move |_| on_event.call(DetailEvent::Form(DetailAction::UseNote(note.clone()))),
            "{USE_IN_DETAIL}"
        }
    }
}

/// The button beside the decisions. On a row a check cannot settle it says why and is off.
#[component]
pub(super) fn CheckButton(row: SiteRow, on_event: Callback<DetailEvent>) -> Element {
    let why_not = refused(&row);
    let title = why_not.clone().unwrap_or_else(|| {
        "Confirm this finding at one severity until somebody has checked what it depends on (D)"
            .to_string()
    });
    rsx! {
        button {
            class: "btn-edit-sm site-detail-check",
            "data-control": CHECK_BUTTON,
            title: "{title}",
            disabled: why_not.is_some(),
            onclick: move |_| on_event.call(DetailEvent::Form(DetailAction::BeginCheck)),
            "{TERM}"
        }
    }
}

/// The element id of an answer's text field.
fn answer_field(at: usize) -> String {
    format!("check-answer-{at}")
}

/// A result's name in a list to pick from.
fn result_label(result: CheckResult) -> String {
    match result.severity() {
        Some(severity) => severity_label(severity),
        None => "No problem".to_string(),
    }
}

fn result_value(result: Option<CheckResult>) -> String {
    result.map_or_else(String::new, |r| r.rank().to_string())
}

fn result_of(value: &str) -> Option<CheckResult> {
    CheckResult::ALL
        .into_iter()
        .find(|r| r.rank().to_string() == value)
}

/// The form on the row `row`, with what is still to do about an earlier check in its Detail.
#[component]
pub(super) fn RowCheckForm(
    draft: CheckDraft,
    row: SiteRow,
    on_event: Callback<DetailEvent>,
) -> Element {
    rsx! {
        CheckForm { draft, note: detail_has_a_check(&row).map(str::to_string), on_event }
    }
}

/// The form. `note` stands at its top.
#[component]
pub(crate) fn CheckForm(
    draft: CheckDraft,
    note: Option<String>,
    on_event: Callback<DetailEvent>,
) -> Element {
    let change =
        move |action: CheckAction| on_event.call(DetailEvent::Form(DetailAction::Check(action)));
    let commit = Callback::new(move |()| on_event.call(DetailEvent::Commit));
    let cancel = Callback::new(move |()| on_event.call(DetailEvent::Cancel));
    let until = draft.until();
    let group = draft.group.clone();
    let keeps_own = draft.keeps_own();
    let picks: Vec<(CheckResult, bool)> = draft
        .until_choices()
        .into_iter()
        .map(|r| (r, Some(r) == until && !keeps_own))
        .collect();
    let what_from = draft.what_from();
    // What is wrong shows while it is typed; the red line under the form is Save's own answer.
    let so_far = draft.check().err().filter(|_| draft.error.is_none());
    let removable = draft.can_remove_answer();
    let count = draft.answers.len();
    // The button that was pressed is gone or drawn again: the keyboard goes to the next field.
    let mut focus_next = use_signal(|| Option::<String>::None);
    use_effect(move || {
        let Some(id) = focus_next() else { return };
        focus_next.set(None);
        crate::cockpit::viewer::focus_element_in_place(&id);
    });
    rsx! {
        div { class: "queue-reason-prompt site-detail-form site-detail-check-form", id: "{DETAIL_FORM_ID}",
            div { class: "site-detail-check-head",
                span { class: "rule-modal-label", "{TERM}" }
                if !draft.saved {
                    span { class: "site-detail-check-proposed", "{PROPOSED}" }
                }
            }
            if let Some(note) = note {
                p { class: "site-detail-check-so-far", "{note}" }
            }
            div { class: "site-detail-check-ready", role: "group", "aria-label": "Ready questions",
                for ready in ReadyQuestion::ALL {
                    button {
                        key: "{ready.question()}",
                        "data-control": "check-ready-{ready.picked_for()}",
                        class: "btn-edit-sm",
                        "aria-pressed": if ready == draft.ready { "true" } else { "false" },
                        title: "Fill the form with this question. It takes the place of the texts below.",
                        onclick: move |_| change(CheckAction::Ready(ready)),
                        "{ready.question()}"
                    }
                }
            }
            if draft.replaced.is_some() {
                p { class: "site-detail-check-so-far", role: "status",
                    "{REPLACED} "
                    button {
                        class: "btn-edit-sm",
                        "data-control": CHECK_BRING_BACK,
                        onclick: move |_| {
                            change(CheckAction::BringBack);
                            focus_next.set(Some(CHECK_WHAT.to_string()));
                        },
                        "Undo"
                    }
                }
            }
            label { class: "rule-modal-label", r#for: CHECK_WHAT, "What to check" }
            textarea {
                id: CHECK_WHAT,
                class: "addressee-input site-detail-input",
                "data-control": CHECK_WHAT,
                rows: "3",
                value: "{draft.what}",
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                oninput: move |e| change(CheckAction::What(e.value())),
                onkeydown: move |e: KeyboardEvent| key_in_field(&e, true, commit, cancel),
                "{draft.what}"
            }
            p { class: "site-detail-check-from", "{what_from}" }
            label { class: "rule-modal-label", r#for: "check-how", "How to check it" }
            textarea {
                id: "check-how",
                class: "addressee-input site-detail-input",
                rows: "2",
                value: "{draft.how}",
                oninput: move |e| change(CheckAction::How(e.value())),
                onkeydown: move |e: KeyboardEvent| key_in_field(&e, true, commit, cancel),
                "{draft.how}"
            }
            span { class: "rule-modal-label", "What each answer means" }
            for (at , answer) in draft.answers.iter().cloned().enumerate() {
                div { key: "{at}", class: "site-detail-check-answer",
                    input {
                        id: answer_field(at),
                        class: "addressee-input",
                        r#type: "text",
                        "aria-label": "Answer {at + 1}",
                        value: "{answer.text}",
                        oninput: move |e| change(CheckAction::Answer(at, e.value())),
                        onkeydown: move |e: KeyboardEvent| key_in_field(&e, true, commit, cancel),
                    }
                    select {
                        class: "addressee-input",
                        "aria-label": "What answer {at + 1} means",
                        value: result_value(answer.result),
                        onchange: move |e| change(CheckAction::Result(at, result_of(&e.value()))),
                        onkeydown: move |e: KeyboardEvent| key_in_field(&e, true, commit, cancel),
                        option { value: "", selected: answer.result.is_none(), "Pick one" }
                        for r in CheckResult::ALL {
                            option { key: "{r.rank()}", value: "{r.rank()}", selected: answer.result == Some(r), "{result_label(r)}" }
                        }
                    }
                    if removable {
                        button {
                            class: "btn-edit-sm",
                            "data-control": "check-remove-{at}",
                            "aria-label": "Remove answer {at + 1}",
                            onclick: move |_| {
                                change(CheckAction::RemoveAnswer(at));
                                // The answer that moved up, or the last one that is left.
                                focus_next.set(Some(answer_field(at.min(count.saturating_sub(2)))));
                            },
                            "Remove"
                        }
                    }
                }
            }
            if draft.can_add_answer() {
                button {
                    class: "btn-edit-sm site-detail-check-add",
                    "data-control": CHECK_ADD,
                    onclick: move |_| {
                        change(CheckAction::AddAnswer);
                        focus_next.set(Some(answer_field(count)));
                    },
                    "Add an answer"
                }
            }
            span { class: "rule-modal-label", "Counts until somebody has checked" }
            if let Some(group) = group.as_ref().filter(|g| g.differ) {
                p { class: "site-detail-check-from", "These rows are rated differently today: {group.severities}." }
            }
            div { class: "site-detail-check-until", role: "group", "aria-label": "Counts until somebody has checked",
                if group.as_ref().is_some_and(|g| g.differ) {
                    button {
                        class: "btn-edit-sm",
                        "data-control": KEEP_OWN,
                        "aria-pressed": if keeps_own { "true" } else { "false" },
                        onclick: move |_| change(CheckAction::KeepOwn),
                        "Keep each row's own severity"
                    }
                }
                for (result , picked) in picks {
                    button {
                        key: "{result.rank()}",
                        class: "btn-edit-sm",
                        "aria-pressed": if picked { "true" } else { "false" },
                        onclick: move |_| change(CheckAction::Until(result)),
                        "{result_label(result)}"
                    }
                }
            }
            if let Some(until) = until.filter(|_| !keeps_own) {
                p { class: "site-detail-check-from", "The client reads: {until_checked(until.word())}" }
            }
            if let Some(why) = so_far {
                p { class: "site-detail-check-so-far", role: "status", "{why}" }
            }
            FormFooter { error: draft.error.clone(), commit_label: "Save", on_event }
        }
    }
}

/// Why a check or its answer was not saved. With no answer from the server nobody knows whether it
/// was: the app reads the row again, and it shows the check it has.
pub(super) fn not_saved(e: ReviewSourceError) -> String {
    match e.outcome_unknown() {
        true => format!("{} {MAY_BE_SAVED}", e.message),
        false => e.message,
    }
}

const MAY_BE_SAVED: &str =
    "It may be saved all the same. Look at the check of this row before you save again.";
