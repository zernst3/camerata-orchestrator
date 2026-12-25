//! Add a repository by its GitHub address (#1186): type the https address, press **Clone from
//! GitHub**, watch the stages, and the repository is in the list like one picked from a folder.
//!
//! What the screen does on each answer is `camerata_ui_core::add_by_address`; this file draws it.
//!
//! - While the clone runs the line under the input names the stage (and how far when git says).
//! - No workspace folder set: the screen offers `<home>/Camerata/repos` with **Use this folder**
//!   and **Choose another folder…**. Nothing is made and nothing is saved until the operator
//!   accepts; accepting saves it as the workspace folder through the existing setting.
//! - Every refusal is the server's own sentence, under the input. A clone that fails leaves no
//!   folder behind (the server's guarantee, `crates/server/src/add_by_url/clone.rs`).
//! - A finished clone joins the list through the same saved-folder rules as **Browse for a local
//!   repo folder…** (a folder another project uses asks first).

use camerata_ui_core::add_by_address::{
    added_toast, fixed_in_settings, read_progress, read_started, Reading, Started, UNREADABLE,
};
use serde_json::{json, Value};

use super::repo_picker::{save_repo_path, PathNotice, PathNoticeView, SaveOutcome};
use super::*;

/// The `data-control` marks of the address row's controls (dynamic, so a click test sees them).
pub(crate) mod mark {
    pub const INPUT: &str = "repo-address-input";
    pub const CLONE: &str = "clone-repo-address";
    pub const PROGRESS: &str = "clone-progress";
    pub const ERROR: &str = "clone-error";
    pub const OFFER: &str = "suggested-folder-offer";
    pub const USE_SUGGESTED: &str = "use-suggested-folder";
    pub const CHOOSE_OTHER: &str = "choose-other-folder";
    pub const OPEN_TOKEN_ROW: &str = "open-github-token-row";
}

/// How long between two reads of a running clone.
const POLL: std::time::Duration = std::time::Duration::from_millis(300);

/// What the row shows under the input.
#[derive(Clone, Debug, PartialEq)]
enum Phase {
    Idle,
    /// A clone runs: the line to show.
    Working(String),
    /// No workspace folder: the server's sentence and the folder it suggests.
    Offer {
        message: String,
        suggested: Option<String>,
    },
    /// Refused or failed, in the server's sentence. `settings` is true when the fix is on the
    /// GitHub Token row in Settings: the sentence then comes with a button that opens Settings.
    Failed {
        message: String,
        settings: bool,
    },
}

async fn send(request: reqwest::RequestBuilder) -> Option<Value> {
    request.send().await.ok()?.json::<Value>().await.ok()
}

async fn start(body: Value) -> Started {
    let client = reqwest::Client::new();
    let answer = send(
        client
            .post(format!("{}/api/git/clone", crate::bff_base()))
            .json(&body),
    )
    .await;
    read_started(answer.as_ref())
}

async fn read(id: &str) -> Reading {
    let client = reqwest::Client::new();
    let answer = send(client.get(format!("{}/api/git/clone/{id}", crate::bff_base()))).await;
    read_progress(answer.as_ref())
}

/// Save the workspace folder through the existing setting (only after the operator accepted it).
async fn save_workspace_folder(app_folder: &AppFolder, folder: &str) -> bool {
    let request = reqwest::Client::new()
        .post(format!("{}/api/settings/workspace", crate::bff_base()))
        .json(&json!({ "path": folder }));
    let saved = sent(app_folder, request).await;
    saved.is_ok_and(|resp| resp.status().is_success())
}

/// Put a finished clone in the list, under the saved-folder rules. `Some(notice)` when the server
/// would not take the folder as it is: the repository is then not added.
async fn adopt_clone(
    app_folder: AppFolder,
    found: String,
    folder: String,
    confirm: bool,
    project: Option<String>,
    mut repo: Signal<String>,
    toasts: Signal<Vec<crate::toast::Toast>>,
) -> Option<PathNotice> {
    if let SaveOutcome::Notice(notice) =
        save_repo_path(&app_folder, &found, &folder, project.as_deref(), confirm).await
    {
        // A fresh clone is never "inside" another repository's picker pick: say what the server
        // said, without the button that would pick a different folder.
        return Some(match notice {
            PathNotice::Inside { message, .. } => PathNotice::Refused(message),
            other => other,
        });
    }
    let mut cur = repo();
    if !cur.split([',', '\n']).any(|s| s.trim() == found) {
        if !cur.trim().is_empty() && !cur.ends_with('\n') {
            cur.push('\n');
        }
        cur.push_str(&found);
        repo.set(cur);
    }
    crate::toast::push_toast(
        toasts,
        crate::toast::ToastKind::Info,
        added_toast(&found, &folder),
    );
    None
}

/// The server's sentence, drawn by the notice the folder picker uses ([`PathNotice`]): the screen
/// has one look for a refusal about a repository.
#[component]
fn Said(message: String) -> Element {
    rsx! {
        PathNoticeView {
            notice: PathNotice::Refused(message),
            on_use: |_| {},
            on_change_all: |_| {},
            on_cancel: |_| {},
        }
    }
}

/// **Clone from GitHub**: the address input, its button, and what is under them. `repo` is the
/// onboarding list the repository joins; `project` is the open project.
#[component]
pub(in crate::cockpit) fn RepoAddress(repo: Signal<String>, project: Option<String>) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let nav = try_consume_context::<Signal<CockpitView>>();
    let credential_focus = try_consume_context::<crate::credentials::CredentialFocus>();
    let mut address = use_signal(String::new);
    let mut phase = use_signal(|| Phase::Idle);
    let mut notice = use_signal(|| Option::<PathNotice>::None);
    let project = use_memo(use_reactive((&project,), |(project,)| project));

    // Start (or retry) a clone. `folder` is a folder the operator chose for this clone;
    // `create_folder` is set only after the operator accepted a folder that is not there yet.
    let mut go = move |folder: Option<String>, create_folder: bool| {
        if matches!(*phase.peek(), Phase::Working(_)) {
            return;
        }
        phase.set(Phase::Working("Contacting GitHub\u{2026}".to_string()));
        notice.set(None);
        let url = address.peek().clone();
        let project = project.peek().clone();
        spawn(async move {
            let mut body = json!({ "url": url, "create_folder": create_folder });
            if let Some(folder) = folder {
                body["folder"] = json!(folder);
            }
            match start(body).await {
                Started::Refused { message } => phase.set(Phase::Failed {
                    message,
                    settings: false,
                }),
                Started::NeedsFolder { suggested, message } => {
                    phase.set(Phase::Offer { message, suggested });
                }
                Started::Running { id } => loop {
                    tokio::time::sleep(POLL).await;
                    match read(&id).await {
                        Reading::Running { line } => phase.set(Phase::Working(line)),
                        Reading::Failed { message, code } => {
                            let settings = fixed_in_settings(code.as_deref());
                            phase.set(Phase::Failed { message, settings });
                            break;
                        }
                        Reading::Done { repo: found, path } => {
                            let next = adopt_clone(
                                app_folder(),
                                found,
                                path,
                                false,
                                project,
                                repo,
                                toasts,
                            )
                            .await;
                            if next.is_none() {
                                address.set(String::new());
                            }
                            notice.set(next);
                            phase.set(Phase::Idle);
                            break;
                        }
                    }
                },
            }
        });
    };

    let working = matches!(phase(), Phase::Working(_));
    let blank = address().trim().is_empty();
    rsx! {
        div { class: "onboard-address",
            div { class: "onboard-address-row",
                input {
                    class: "onboard-address-input",
                    "data-control": mark::INPUT,
                    r#type: "text",
                    placeholder: "https://github.com/owner/repository",
                    "aria-label": "GitHub address of the repository",
                    value: "{address}",
                    disabled: working,
                    oninput: move |e| address.set(e.value()),
                    onkeydown: move |e| {
                        if e.key() == Key::Enter && !address.peek().trim().is_empty() {
                            go(None, false);
                        }
                    },
                }
                button {
                    class: "btn-edit-sm",
                    "data-control": mark::CLONE,
                    disabled: working || blank,
                    onclick: move |_| go(None, false),
                    if working { "Cloning\u{2026}" } else { "Clone from GitHub" }
                }
            }
            match phase() {
                Phase::Idle => rsx! {},
                Phase::Working(line) => rsx! {
                    p { class: "onboard-address-progress", "data-control": mark::PROGRESS, "{line}" }
                },
                Phase::Failed { message, settings } => rsx! {
                    div { "data-control": mark::ERROR, Said { message } }
                    if settings {
                        button {
                            class: "btn-edit-sm",
                            "data-control": mark::OPEN_TOKEN_ROW,
                            onclick: move |_| {
                                if let Some(crate::credentials::CredentialFocus(mut wanted)) = credential_focus {
                                    wanted.set(Some(crate::credentials::GITHUB_TOKEN.to_string()));
                                }
                                if let Some(mut nav) = nav {
                                    nav.set(CockpitView::Credentials);
                                }
                            },
                            "Go to the GitHub Token"
                        }
                    }
                },
                Phase::Offer { message, suggested } => rsx! {
                    div { class: "onboard-address-offer", "data-control": mark::OFFER,
                        Said { message }
                        if let Some(folder) = suggested {
                            {
                                let accepted = folder.clone();
                                rsx! {
                                    p { class: "onboard-address-folder", "{folder}" }
                                    button {
                                        class: "btn-edit-sm",
                                        "data-control": mark::USE_SUGGESTED,
                                        onclick: move |_| {
                                            let accepted = accepted.clone();
                                            phase.set(Phase::Working("Saving the workspace folder\u{2026}".to_string()));
                                            spawn(async move {
                                                if save_workspace_folder(&app_folder(), &accepted).await {
                                                    phase.set(Phase::Idle);
                                                    go(None, true);
                                                } else {
                                                    phase.set(Phase::Failed {
                                                        message: UNREADABLE.to_string(),
                                                        settings: false,
                                                    });
                                                }
                                            });
                                        },
                                        "Use this folder"
                                    }
                                }
                            }
                        }
                        button {
                            class: "btn-edit-sm",
                            "data-control": mark::CHOOSE_OTHER,
                            onclick: move |_| {
                                spawn(async move {
                                    if let Some(folder) = pick_local_folder().await {
                                        phase.set(Phase::Idle);
                                        go(Some(folder), false);
                                    }
                                });
                            },
                            "Choose another folder\u{2026}"
                        }
                    }
                },
            }
            if let Some(current) = notice() {
                {
                    let (found, folder) = match &current {
                        PathNotice::Confirm { repo, folder, .. } => (repo.clone(), folder.clone()),
                        _ => (String::new(), String::new()),
                    };
                    rsx! {
                        PathNoticeView {
                            notice: current,
                            on_use: move |_| {},
                            on_change_all: move |_| {
                                let (found, folder) = (found.clone(), folder.clone());
                                let project = project.peek().clone();
                                spawn(async move {
                                    let next = adopt_clone(app_folder(), found, folder, true, project, repo, toasts).await;
                                    if next.is_none() {
                                        address.set(String::new());
                                    }
                                    notice.set(next);
                                });
                            },
                            on_cancel: move |_| notice.set(None),
                        }
                    }
                }
            }
        }
    }
}
