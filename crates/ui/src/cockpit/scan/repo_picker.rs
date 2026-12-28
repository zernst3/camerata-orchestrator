//! Picking a repository's local folder under the repo path rule (#788, PO ruling of 2026-12-05).
//!
//! - A folder inside a repository is refused, with a notice under the picker naming the enclosing
//!   repository and its root, and one button, **Use <name> instead**, that picks the root through
//!   the normal rules ("already onboarded" still applies).
//! - A pick that would change the local folder saved for a repository another project uses asks
//!   first, naming those projects: **Change for all** or **Cancel**. Cancel changes nothing.
//! - The row shows what was picked: a refused pick adds nothing.
//!
//! The server enforces both rules (`crates/server/src/repo_path_rule.rs`); this module shows what
//! it answered and offers the next step.

use super::*;

/// Why a repository that is already onboarded is not onboarded again, and where to go instead.
pub(super) fn already_onboarded_sentence(
    repo: &str,
    project: &str,
    governed_development: bool,
) -> String {
    let next = if governed_development {
        "Onboarding is one-time, so add it to your workspace to work on it, instead of \
         re-onboarding."
    } else {
        "To inspect it from the start again, use Reset onboarding for that project on the \
         Projects screen."
    };
    format!("{repo} is already onboarded (project \u{201c}{project}\u{201d}). {next}")
}

/// The `data-control` marks of the picker's controls (dynamic, so a click test sees them).
pub(crate) mod mark {
    pub const BROWSE: &str = "browse-repo-folder";
    pub const NOTICE: &str = "repo-path-notice";
    pub const USE_ENCLOSING: &str = "use-enclosing-repository";
    pub const CONFIRM: &str = "repo-path-confirm";
    pub const CHANGE_FOR_ALL: &str = "change-for-all";
    pub const CANCEL: &str = "cancel-change";
    pub const REFUSED: &str = "repo-path-refused";
    /// **Resolve…** on the repo health panel.
    pub const RESOLVE: &str = "resolve-repo-folder";
    /// **Select existing clone…** in the readiness gate's modal.
    pub const SELECT_EXISTING: &str = "select-existing-clone";
    /// **Link to this folder…** on a Workspace repo card.
    pub const LINK_FOLDER: &str = "link-repo-folder";
}

/// What the server said about a picked folder it would not take as it is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PathNotice {
    /// The folder is inside the repository `name`, whose own folder is `root`.
    Inside {
        name: String,
        root: String,
        message: String,
    },
    /// Saving `folder` for `repo` changes the folder other projects use: confirm first.
    Confirm {
        repo: String,
        folder: String,
        message: String,
    },
    /// Any other refusal, in the server's words.
    Refused(String),
}

/// What saving a repository's local folder came to.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::cockpit) enum SaveOutcome {
    Saved,
    Notice(PathNotice),
}

fn text(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(|s| s.as_str())
        .unwrap_or_default()
        .to_string()
}

/// The notice for a refusal the server answered with, for `folder` picked for `repo`.
pub(in crate::cockpit) fn notice_of(v: &serde_json::Value, repo: &str, folder: &str) -> PathNotice {
    let message = text(v, "message");
    match v.get("code").and_then(|c| c.as_str()) {
        Some("inside_repository") => PathNotice::Inside {
            name: text(v, "repo"),
            root: text(v, "root"),
            message,
        },
        Some("confirm_change") => PathNotice::Confirm {
            repo: repo.to_string(),
            folder: folder.to_string(),
            message,
        },
        _ if message.is_empty() => {
            PathNotice::Refused("The local server refused that folder.".to_string())
        }
        _ => PathNotice::Refused(message),
    }
}

/// Save `path` as `repo`'s local folder. `project` is the project the pick is for (it is not
/// "another project"); `confirm` is the operator's **Change for all**.
pub(in crate::cockpit) async fn save_repo_path(
    folder: &AppFolder,
    repo: &str,
    path: &str,
    project: Option<&str>,
    confirm: bool,
) -> SaveOutcome {
    let mut body = serde_json::json!({ "repo": repo, "path": path });
    if let Some(project) = project {
        body["project"] = serde_json::json!(project);
    }
    if confirm {
        body["confirm"] = serde_json::json!(true);
    }
    let resp = match sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/repo-path", crate::bff_base()))
            .json(&body),
    )
    .await
    {
        Ok(r) => r,
        Err(e) => {
            return SaveOutcome::Notice(PathNotice::Refused(format!(
                "Couldn't reach the local server ({e}), so the folder was not saved."
            )))
        }
    };
    match resp.json::<serde_json::Value>().await {
        Ok(v) if v.get("ok").and_then(|b| b.as_bool()) == Some(true) => {
            crate::readiness_gate::project_changed();
            SaveOutcome::Saved
        }
        Ok(v) => SaveOutcome::Notice(notice_of(&v, repo, path)),
        Err(_) => SaveOutcome::Notice(PathNotice::Refused(
            "The local server's answer could not be read, so the folder may not be saved."
                .to_string(),
        )),
    }
}

/// The notice under a picker, with its buttons. Each button carries a `data-control` mark.
/// `busy` while a pick's round trip runs: the buttons are off, so a double click sends one save.
/// The readiness gate's modal shows its confirm through this too.
#[component]
pub(crate) fn PathNoticeView(
    notice: PathNotice,
    on_use: EventHandler<String>,
    on_change_all: EventHandler<()>,
    on_cancel: EventHandler<()>,
    #[props(default)] busy: bool,
) -> Element {
    match notice {
        PathNotice::Inside {
            name,
            root,
            message,
        } => rsx! {
            div { class: "repo-path-notice", "data-control": mark::NOTICE,
                p { class: "src-refusal", "{message}" }
                button {
                    class: "btn-edit-sm",
                    "data-control": mark::USE_ENCLOSING,
                    disabled: busy,
                    onclick: move |_| on_use.call(root.clone()),
                    "Use {name} instead"
                }
            }
        },
        PathNotice::Confirm { message, .. } => rsx! {
            div { class: "repo-path-notice", "data-control": mark::CONFIRM,
                p { class: "src-refusal", "{message}" }
                button {
                    class: "btn-delete-sm",
                    "data-control": mark::CHANGE_FOR_ALL,
                    disabled: busy,
                    onclick: move |_| on_change_all.call(()),
                    "Change for all"
                }
                button {
                    class: "btn-edit-sm",
                    "data-control": mark::CANCEL,
                    disabled: busy,
                    onclick: move |_| on_cancel.call(()),
                    "Cancel"
                }
            }
        },
        PathNotice::Refused(message) => rsx! {
            div { class: "repo-path-notice", "data-control": mark::REFUSED,
                p { class: "src-refusal", "{message}" }
            }
        },
    }
}

/// Add the repository at `folder` to the onboarding list `repo`, under the repo path rule.
/// `project` is the open project (it is not "another project" for the confirm). `Some(notice)`
/// when the server would not take the folder as it is; nothing is added then.
async fn add_folder(
    app_folder: AppFolder,
    folder: String,
    confirm: bool,
    project: Option<String>,
    mut repo: Signal<String>,
    toasts: Signal<Vec<crate::toast::Toast>>,
) -> Option<PathNotice> {
    match detect_repo_at(&folder).await {
        RepoDetect::Inside {
            name,
            root,
            message,
        } => Some(PathNotice::Inside {
            name,
            root,
            message,
        }),
        // The rule could not be checked on the folder: refused under the picker, in the server's
        // own sentence.
        RepoDetect::Refused(message) => Some(PathNotice::Refused(message)),
        // #50: block re-onboarding a repo that's already onboarded.
        RepoDetect::Found {
            repo: found,
            onboarded_in: Some(project),
            ..
        } => {
            crate::toast::push_toast(
                toasts,
                crate::toast::ToastKind::Error,
                already_onboarded_sentence(
                    &found,
                    &project,
                    crate::features::on(crate::features::Feature::GovernedDevelopment),
                ),
            );
            None
        }
        RepoDetect::Found {
            repo: found,
            path: folder,
            note,
            ..
        } => {
            if let SaveOutcome::Notice(notice) =
                save_repo_path(&app_folder, &found, &folder, project.as_deref(), confirm).await
            {
                return Some(notice);
            }
            let mut cur = repo();
            if cur.split([',', '\n']).any(|s| s.trim() == found) {
                crate::toast::push_toast(
                    toasts,
                    crate::toast::ToastKind::Info,
                    format!("{found} is already in the list."),
                );
            } else {
                if !cur.trim().is_empty() && !cur.ends_with('\n') {
                    cur.push('\n');
                }
                cur.push_str(&found);
                repo.set(cur);
                let limit = note.map(|n| format!(" {n}")).unwrap_or_default();
                crate::toast::push_toast(
                    toasts,
                    crate::toast::ToastKind::Info,
                    format!("Added {found} ({folder}).{limit}"),
                );
            }
            None
        }
        RepoDetect::Failed(msg) => {
            crate::toast::push_toast(
                toasts,
                crate::toast::ToastKind::Error,
                format!(
                    "Couldn't read that folder: {}. It must be a local git repository.",
                    msg.trim_end_matches('.')
                ),
            );
            None
        }
    }
}

/// The onboarding picker: **Browse for a local repo folder…** and, under it, the notice for a
/// folder the server would not take as it is. `project` is the open project the repositories are
/// onboarded into: the confirm names only the other projects that use a repository.
#[component]
pub(in crate::cockpit) fn RepoPicker(repo: Signal<String>, project: Option<String>) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut notice = use_signal(|| Option::<PathNotice>::None);
    // A pick's detect and save round trip is running: one at a time (a double click sends one).
    let mut busy = use_signal(|| false);
    // The open project as a copyable handle, so every button's handler can read it.
    let project = use_memo(use_reactive((&project,), |(project,)| project));
    // A confirm shown for one project is never sent for another: switching the open project
    // drops any notice (it would otherwise be re-sent with the new project's id).
    use_effect(move || {
        let _open = project();
        notice.set(None);
    });
    let mut adopt = move |folder: String, confirm: bool| {
        if *busy.peek() {
            return;
        }
        busy.set(true);
        notice.set(None);
        let project = project.peek().clone();
        spawn(async move {
            let next = add_folder(app_folder(), folder, confirm, project, repo, toasts).await;
            notice.set(next);
            busy.set(false);
        });
    };
    rsx! {
        button {
            class: "btn-edit-sm onboard-browse",
            "data-tour": camerata_ui_core::walkthrough::target::REPO_ADD,
            "data-control": mark::BROWSE,
            disabled: busy(),
            onclick: move |_| {
                spawn(async move {
                    if let Some(folder) = pick_local_folder().await {
                        adopt(folder, false);
                    }
                });
            },
            "Browse for a local repo folder\u{2026}"
        }
        if let Some(current) = notice() {
            {
                let folder = match &current {
                    PathNotice::Confirm { folder, .. } => folder.clone(),
                    _ => String::new(),
                };
                rsx! {
                    PathNoticeView {
                        notice: current,
                        busy: busy(),
                        on_use: move |root: String| adopt(root, false),
                        on_change_all: move |_| adopt(folder.clone(), true),
                        on_cancel: move |_| notice.set(None),
                    }
                }
            }
        }
    }
}
