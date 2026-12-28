//! The **Scheduler entry** row of the Schedule health view (#794): the launchd entry that runs
//! scheduled inspections with the app closed, its state, and the dialogs that install, show and
//! remove it.
//!
//! Nothing is installed, changed or removed without the owner's click in a dialog here: the
//! row's **Install scheduler entry** and **Reinstall** only open the dialog, which shows the
//! file's full path, its label and its complete text before anything is written, and only the
//! dialog's **Install** sends the request, carrying the exact text shown. **Remove** asks first.
//! The words and the shapes are `camerata_api_types::scheduler_entry`, shared with the server.

use camerata_api_types::scheduler_entry::{
    dialog_interval, EntryState, InstallReq, Refused, RemoveReq, RowButton, RowStatus,
    SchedulerEntryView, DIALOG_AFTER_INTERVAL, DIALOG_COMMAND, DIALOG_INTRO, INSTALL_ROUTE,
    REMOVE_QUESTION, REMOVE_ROUTE, ROUTE, ROW_NAME,
};
use camerata_ui::app_folder::{use_app_folder_copy, AppFolder};
use dioxus::prelude::*;

// The `data-control` marks the click tests find controls by. Named here, not written inline: an
// attribute written as a literal is part of the static template and never reaches the mutation
// stream the tests read.
const MARK_ROW: &str = "scheduler-entry-row";
const MARK_STATUS: &str = "scheduler-entry-status";
const MARK_SENTENCE: &str = "scheduler-entry-sentence";
const MARK_CANNOT_BUILD: &str = "scheduler-entry-cannot-build";
const MARK_LAUNCHD_ERROR: &str = "scheduler-entry-launchd-error";
const MARK_LOAD_ERROR: &str = "scheduler-entry-load-error";
const MARK_RETRY: &str = "scheduler-entry-retry";
const MARK_DIALOG: &str = "scheduler-entry-dialog";
const MARK_DIALOG_PATH: &str = "scheduler-entry-dialog-path";
const MARK_DIALOG_LABEL: &str = "scheduler-entry-dialog-label";
const MARK_DIALOG_LOG: &str = "scheduler-entry-dialog-log";
const MARK_DIALOG_TEXT: &str = "scheduler-entry-dialog-text";
const MARK_DIALOG_ERROR: &str = "scheduler-entry-dialog-error";
const MARK_COPY: &str = "scheduler-entry-copy";
const MARK_COPIED: &str = "scheduler-entry-copied";
const MARK_CONFIRM_INSTALL: &str = "scheduler-entry-confirm-install";
const MARK_CANCEL: &str = "scheduler-entry-cancel";
const MARK_CLOSE: &str = "scheduler-entry-close";
const MARK_REMOVE_QUESTION: &str = "scheduler-entry-remove-question";
const MARK_REMOVE_CANCEL: &str = "scheduler-entry-remove-cancel";
const MARK_REMOVE_CONFIRM: &str = "scheduler-entry-remove-confirm";
const MARK_REMOVE_ERROR: &str = "scheduler-entry-remove-error";

/// The sentence when the row could not be read.
const LOAD_ERROR: &str = "Camerata could not read the scheduler entry. Check again.";
/// The sentence when the server did not answer an install or a removal.
const NO_ANSWER: &str = "Camerata's server did not answer";

fn button_mark(button: RowButton) -> &'static str {
    match button {
        RowButton::Install => "scheduler-entry-install",
        RowButton::Show => "scheduler-entry-show",
        RowButton::Reinstall => "scheduler-entry-reinstall",
        RowButton::Remove => "scheduler-entry-remove",
    }
}

fn status_class(status: RowStatus) -> &'static str {
    match status {
        RowStatus::Pass => "ws-health-stat ok",
        RowStatus::Warning => "ws-health-stat warn",
        RowStatus::Blocked => "ws-health-stat bad",
        RowStatus::NotAvailable => "ws-health-stat",
    }
}

fn url(route: &str) -> String {
    format!("{}{route}", crate::bff_base())
}

/// `GET` the row. `None` when it could not be read.
pub(crate) async fn fetch_entry() -> Option<SchedulerEntryView> {
    reqwest::get(url(ROUTE))
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()
}

/// What an install or removal came to: the new row, or the sentence to show and the row as the
/// server sees it after the refusal (`None` when the server did not say).
type Outcome = Result<SchedulerEntryView, (String, Option<SchedulerEntryView>)>;

async fn post(
    folder: &AppFolder,
    route: &str,
    body: &impl serde::Serialize,
    refused: fn(&str) -> String,
) -> Outcome {
    let resp = crate::server_line::sent(folder, reqwest::Client::new().post(url(route)).json(body))
        .await
        .map_err(|_| (refused(NO_ANSWER), None))?;
    if resp.status().is_success() {
        return resp
            .json::<SchedulerEntryView>()
            .await
            .map_err(|_| (refused(NO_ANSWER), None));
    }
    match resp.json::<Refused>().await {
        Ok(r) => Err((r.error, Some(r.view))),
        Err(_) => Err((refused(NO_ANSWER), None)),
    }
}

/// `POST` install with the text the dialog showed.
pub(crate) async fn install_entry(folder: &AppFolder, shown_text: String) -> Outcome {
    post(
        folder,
        INSTALL_ROUTE,
        &InstallReq { shown_text },
        camerata_api_types::scheduler_entry::not_installed_because,
    )
    .await
}

/// `POST` remove, confirmed: the owner clicked **Remove** in the question.
pub(crate) async fn remove_entry(folder: &AppFolder) -> Outcome {
    post(
        folder,
        REMOVE_ROUTE,
        &RemoveReq { confirmed: true },
        camerata_api_types::scheduler_entry::not_removed_because,
    )
    .await
}

/// Which dialog is open.
#[derive(Clone, PartialEq, Debug)]
enum Dialog {
    /// The install dialog, showing the text **Install** sends.
    Install { text: String },
    /// **Show entry**: the file as it is on disk, read-only.
    Show,
    /// **Remove** asks first.
    Remove,
}

/// The Scheduler entry row and its dialogs.
#[component]
pub(crate) fn SchedulerEntryRow() -> Element {
    let app_folder = use_app_folder_copy();
    let mut reload = use_signal(|| 0u32);
    let loaded = use_resource(move || {
        let _ = reload();
        async move { fetch_entry().await }
    });
    let mut view = use_signal(|| Option::<SchedulerEntryView>::None);
    let mut dialog = use_signal(|| Option::<Dialog>::None);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| Option::<String>::None);
    let mut copied = use_signal(|| false);

    // Each read (the first, or one Check again asked for) sets the row once; an install or
    // removal replaces it with the server's answer after, and a stale read never overwrites that.
    let mut seeded = use_signal(|| Option::<u32>::None);
    let answer = loaded.read().clone();
    if let Some(Some(v)) = &answer {
        let generation = *reload.peek();
        if *seeded.peek() != Some(generation) {
            seeded.set(Some(generation));
            view.set(Some(v.clone()));
        }
    }

    let Some(current) = view() else {
        return match answer {
            Some(None) => rsx! {
                div { class: "repo-health-row",
                    span { class: "repo-health-repo", "{ROW_NAME}" }
                    span { class: "repo-health-reason", "data-control": MARK_LOAD_ERROR, "{LOAD_ERROR}" }
                    button {
                        class: "btn-edit-sm",
                        "data-control": MARK_RETRY,
                        onclick: move |_| reload += 1,
                        "Check again"
                    }
                }
            },
            _ => rsx! {
                div { class: "repo-health-row",
                    span { class: "repo-health-repo", "{ROW_NAME}" }
                    span { class: "repo-health-reason", "Checking\u{2026}" }
                }
            },
        };
    };

    let status = current.status();
    let open_install = {
        let text = current.install_text.clone();
        move |_| {
            if let Some(text) = text.clone() {
                error.set(None);
                copied.set(false);
                dialog.set(Some(Dialog::Install { text }));
            }
        }
    };
    let buttons: Vec<RowButton> = current.state.buttons().to_vec();
    let cannot_install = current.install_text.is_none();

    rsx! {
        div { class: "repo-health-row", "data-control": MARK_ROW,
            span { class: "repo-health-repo", "{ROW_NAME}" }
            span { class: status_class(status), "data-control": MARK_STATUS,
                span { class: "ws-health-dot" }
                "{status.label()}"
            }
            span { class: "repo-health-reason", "data-control": MARK_SENTENCE, "{current.sentence}" }
            for button in buttons {
                {
                    let disabled = matches!(button, RowButton::Install | RowButton::Reinstall) && cannot_install;
                    let mut open_install = open_install.clone();
                    rsx! {
                        button {
                            key: "{button.label()}",
                            class: if button == RowButton::Remove { "btn-edit-sm pg-btn-danger" } else { "btn-edit-sm" },
                            "data-control": button_mark(button),
                            disabled,
                            onclick: move |e| {
                                if disabled {
                                    return;
                                }
                                match button {
                                    RowButton::Install | RowButton::Reinstall => open_install(e),
                                    RowButton::Show => {
                                        error.set(None);
                                        copied.set(false);
                                        dialog.set(Some(Dialog::Show));
                                    }
                                    RowButton::Remove => {
                                        error.set(None);
                                        dialog.set(Some(Dialog::Remove));
                                    }
                                }
                            },
                            "{button.label()}"
                        }
                    }
                }
            }
        }
        if let Some(why) = current.cannot_build.clone() {
            if current.state != EntryState::NotMac {
                p { class: "repo-health-path", "data-control": MARK_CANNOT_BUILD, "{why}" }
            }
        }
        if let Some(why) = current.launchd_error.clone() {
            p { class: "repo-health-path", "data-control": MARK_LAUNCHD_ERROR, "{why}" }
        }
        match dialog() {
            Some(Dialog::Install { text }) => rsx! {
                EntryDialog {
                    title: "Install scheduler entry",
                    view: current.clone(),
                    text: text.clone(),
                    installing: true,
                    busy: busy(),
                    error: error(),
                    copied: copied(),
                    on_copy: {
                        let text = text.clone();
                        move |_| {
                            let text = text.clone();
                            spawn(async move {
                                copied.set(camerata_ui::platform::current().copy_text(&text).await);
                            });
                        }
                    },
                    on_close: move |_| {
                        if !busy() {
                            dialog.set(None);
                        }
                    },
                    on_install: {
                        let text = text.clone();
                        move |_| {
                            if busy() {
                                return;
                            }
                            busy.set(true);
                            error.set(None);
                            let text = text.clone();
                            spawn(async move {
                                match install_entry(&app_folder(), text).await {
                                    Ok(v) => {
                                        view.set(Some(v));
                                        dialog.set(None);
                                    }
                                    Err((why, v)) => {
                                        if let Some(v) = v {
                                            view.set(Some(v));
                                        }
                                        error.set(Some(why));
                                    }
                                }
                                busy.set(false);
                            });
                        }
                    },
                }
            },
            Some(Dialog::Show) => rsx! {
                EntryDialog {
                    title: "Scheduler entry",
                    view: current.clone(),
                    text: current.on_disk_text.clone().unwrap_or_default(),
                    installing: false,
                    busy: false,
                    error: current.read_error.clone(),
                    copied: copied(),
                    on_copy: {
                        let text = current.on_disk_text.clone().unwrap_or_default();
                        move |_| {
                            let text = text.clone();
                            spawn(async move {
                                copied.set(camerata_ui::platform::current().copy_text(&text).await);
                            });
                        }
                    },
                    on_close: move |_| dialog.set(None),
                    on_install: move |_| {},
                }
            },
            Some(Dialog::Remove) => rsx! {
                div { class: "rule-modal-overlay",
                    div { class: "rule-modal", onclick: move |e| e.stop_propagation(),
                        crate::cockpit::esc::EscLayer { on_close: move |()| if !busy() { dialog.set(None) } }
                        div { class: "rule-modal-head",
                            span { class: "rule-modal-id", "Remove scheduler entry" }
                        }
                        p { class: "rule-modal-question", "data-control": MARK_REMOVE_QUESTION, "{REMOVE_QUESTION}" }
                        if let Some(why) = error() {
                            p { class: "repo-health-reason", "data-control": MARK_REMOVE_ERROR, "{why}" }
                        }
                        div { class: "onboard-leave-actions",
                            button {
                                class: "btn-edit-sm",
                                "data-control": MARK_REMOVE_CANCEL,
                                disabled: busy(),
                                onclick: move |_| {
                                    if !busy() {
                                        dialog.set(None);
                                    }
                                },
                                "Cancel"
                            }
                            button {
                                class: "btn-edit-sm pg-btn-danger",
                                "data-control": MARK_REMOVE_CONFIRM,
                                disabled: busy(),
                                onclick: move |_| {
                                    if busy() {
                                        return;
                                    }
                                    busy.set(true);
                                    error.set(None);
                                    spawn(async move {
                                        match remove_entry(&app_folder()).await {
                                            Ok(v) => {
                                                view.set(Some(v));
                                                dialog.set(None);
                                            }
                                            Err((why, v)) => {
                                                if let Some(v) = v {
                                                    view.set(Some(v));
                                                }
                                                error.set(Some(why));
                                            }
                                        }
                                        busy.set(false);
                                    });
                                },
                                "Remove"
                            }
                        }
                    }
                }
            },
            None => rsx! {},
        }
    }
}

/// The install dialog (`installing`) or the read-only **Show entry** dialog: the file's path, its
/// label and its complete text in a read-only box with **Copy**.
#[component]
fn EntryDialog(
    title: &'static str,
    view: SchedulerEntryView,
    text: String,
    installing: bool,
    busy: bool,
    error: Option<String>,
    copied: bool,
    on_copy: EventHandler<()>,
    on_close: EventHandler<()>,
    on_install: EventHandler<()>,
) -> Element {
    let path = view.path.clone().unwrap_or_default();
    let log = view.log_path.clone().unwrap_or_default();
    let interval = dialog_interval(view.check_interval_minutes);
    rsx! {
        div { class: "rule-modal-overlay",
            div { class: "rule-modal", "data-control": MARK_DIALOG, onclick: move |e| e.stop_propagation(),
                crate::cockpit::esc::EscLayer { on_close: move |()| if !busy { on_close.call(()) } }
                div { class: "rule-modal-head",
                    span { class: "rule-modal-id", "{title}" }
                }
                if installing {
                    p { class: "rule-modal-question", "{DIALOG_INTRO}" }
                }
                p { class: "rule-modal-label", "File" }
                p { class: "repo-health-path", "data-control": MARK_DIALOG_PATH, "{path}" }
                p { class: "rule-modal-label", "Label" }
                p { class: "repo-health-path", "data-control": MARK_DIALOG_LABEL, "{view.label}" }
                p { class: "rule-modal-label", "Text" }
                textarea {
                    class: "gf-input",
                    "data-control": MARK_DIALOG_TEXT,
                    readonly: true,
                    rows: "16",
                    style: "width: 100%; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px;",
                    value: "{text}",
                }
                div { class: "onboard-leave-actions",
                    button {
                        class: "btn-edit-sm",
                        "data-control": MARK_COPY,
                        onclick: move |_| on_copy.call(()),
                        "Copy"
                    }
                    if copied {
                        span { class: "repo-health-path", "data-control": MARK_COPIED, "Copied." }
                    }
                }
                if installing {
                    p { class: "rule-modal-why",
                        "It runs: "
                        code { "{DIALOG_COMMAND}" }
                        "{interval} {DIALOG_AFTER_INTERVAL}"
                    }
                    p { class: "repo-health-path", "data-control": MARK_DIALOG_LOG, "Log file: {log}" }
                }
                if let Some(why) = error {
                    p { class: "repo-health-reason", "data-control": MARK_DIALOG_ERROR, "{why}" }
                }
                div { class: "onboard-leave-actions",
                    if installing {
                        button {
                            class: "btn-edit-sm",
                            "data-control": MARK_CANCEL,
                            disabled: busy,
                            onclick: move |_| on_close.call(()),
                            "Cancel"
                        }
                        button {
                            class: "btn-edit-sm",
                            "data-control": MARK_CONFIRM_INSTALL,
                            disabled: busy,
                            onclick: move |_| on_install.call(()),
                            if busy { "Installing\u{2026}" } else { "Install" }
                        }
                    } else {
                        button {
                            class: "btn-edit-sm",
                            "data-control": MARK_CLOSE,
                            onclick: move |_| on_close.call(()),
                            "Close"
                        }
                    }
                }
            }
        }
    }
}
