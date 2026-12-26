//! `OversightMode` and the Intake phase view.

use super::*;
use crate::delivery_notice::Delivery;

/// Oversight mode for phase components — controls where clarification dialogs
/// and escalations are routed (per §8).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(in crate::cockpit) enum OversightMode {
    /// Dialogs block inline; answered now (the dev console default).
    #[default]
    Interactive,
    /// Dialogs are emitted to a triage backlog; answered later (routines).
    // dead_code: the routines follow-on (the UoW three-phase redesign notes section 8)
    // is not built yet; phases already take an `OversightMode` so it can be wired in.
    #[allow(dead_code)]
    Batched,
}

/// Intake phase view.
///
/// Contains:
/// - AI-assisted "Update branch" control
/// - Story body + comments inline
/// - Free-text context for the investigation agent
/// - Repo/branch scoping
/// - "Add comment to issue" section
/// - Finish / Reopen controls
#[component]
pub(in crate::cockpit) fn IntakePhaseView(
    story_id: String,
    uow_refresh: Signal<u32>,
    item: Signal<WorkItem>,
    mut intake_finished: Signal<bool>,
    models: Option<AuditModelsResp>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();

    // @-mention autocomplete state
    let assignees_res = {
        let wid = item.read().id.clone();
        use_resource(move || {
            let wid = wid.clone();
            async move { fetch_work_item_assignees(&wid).await }
        })
    };
    let assignees = assignees_res.read().clone().unwrap_or_default();
    let mut comment_body = use_signal(String::new);
    let mut commenting = use_signal(|| false);
    // The delivery notice under the issue's Post comment (#814), cleared on the next click.
    let mut comment_notice = use_signal(|| Option::<String>::None);
    let mut mention_open = use_signal(|| false);

    // Fetch comments for the story inline display. `comments_refresh` (BUG A) is bumped
    // after a successful "Post comment" below so a newly-added comment (and, on first
    // pull, any comments already on the issue) actually shows up here instead of only
    // appearing after an unrelated refresh.
    let mut comments_refresh = use_signal(|| 0u32);
    let comments_res = {
        let wid = item.read().id.clone();
        use_resource(move || {
            let wid = wid.clone();
            let _dep = comments_refresh();
            async move { fetch_work_item_comments(&wid).await }
        })
    };

    // Repo/branch scoping — R6.
    let project_res = use_resource(fetch_active_project);
    let project_repos = project_res
        .read()
        .clone()
        .flatten()
        .map(|p| p.repos.clone())
        .unwrap_or_default();

    let mut selected_repos: Signal<Vec<String>> = use_signal(Vec::new);
    let mut repo_branch_modes: Signal<std::collections::HashMap<String, RepoBranchScope>> =
        use_signal(std::collections::HashMap::new);

    // Free-text context for the investigation agent.
    let mut intake_context = use_signal(String::new);

    // ── Hydrate intake state from the persisted UoW (#105) ────────────────────────
    // Fetch the UoW once and seed the signals from its `intake` state before the user
    // has touched them. A one-shot flag prevents a refresh from clobbering edits.
    let intake_uow_res = {
        let sid = story_id.clone();
        use_resource(move || {
            let sid = sid.clone();
            let _dep = uow_refresh();
            async move { fetch_uow(&sid).await }
        })
    };
    let mut intake_hydrated = use_signal(|| false);
    {
        let loaded = intake_uow_res.read().clone().flatten();
        use_effect(use_reactive(&loaded, move |loaded| {
            if intake_hydrated() {
                return;
            }
            if let Some(uow) = loaded {
                intake_context.set(uow.intake.context.clone());
                let mut sel = Vec::new();
                let mut modes = std::collections::HashMap::new();
                for rs in uow.intake.repos.iter() {
                    sel.push(rs.repo.clone());
                    modes.insert(rs.repo.clone(), repo_scope_from_view(&rs.branch));
                }
                selected_repos.set(sel);
                repo_branch_modes.set(modes);
                intake_hydrated.set(true);
            }
        }));
    }

    // Persist the current repo/branch scope to the backend (R6). Called after any scope
    // edit. Fire-and-forget so a transient failure never blocks the UI.
    let persist_repos = {
        let sid = story_id.clone();
        move || {
            let sid = sid.clone();
            let payload = repo_scope_payload(&selected_repos(), &repo_branch_modes());
            spawn(async move {
                // A refused scope (invalid branch name, repository outside the project) is
                // shown to the user, never dropped silently.
                if let Err(message) = save_intake_repos(&app_folder(), &sid, payload).await {
                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, message);
                }
            });
        }
    };

    // Edit/delete state for the investigation context (#fix3).
    // `editing_context` — whether the edit textarea is open.
    // `context_draft`   — the in-progress value while editing.
    let mut editing_context = use_signal(|| false);
    let mut context_draft = use_signal(String::new);

    // Early return kept BELOW all hook registrations above: an early return before those
    // `use_resource`/`use_signal`/`use_effect` calls would change the hook count between the
    // finished and active renders and corrupt Dioxus hook state.
    if intake_finished() {
        return rsx! {
            div { class: "uow-phase-body uow-phase-finished",
                div { class: "uow-phase-finished-header",
                    span { class: "uow-phase-finished-label", "Intake (finished)" }
                    button {
                        class: "btn-secondary",
                        onclick: move |_| intake_finished.set(false),
                        "Reopen Intake"
                    }
                }
                p { class: "section-hint", "(Intake finished, reopen to edit)" }
            }
        };
    }

    rsx! {
        div { class: "uow-phase-body",
            // "Update branch" controls — one per in-scope repo (populated from Intake
            // scoping below). Falls back to a hint when no repos are in scope yet.
            if selected_repos().is_empty() {
                div { class: "uow-step-control uow-update-branch",
                    p { class: "uow-step-h", "Update branch" }
                    p { class: "section-hint",
                        "Select the in-scope repos below to enable per-repo Update branch controls."
                    }
                }
            } else {
                for repo in selected_repos() {
                    UowUpdateBranchControl {
                        key: "{repo}",
                        story_id: story_id.clone(),
                        uow_refresh,
                        models: models.clone(),
                        repo_label: repo,
                    }
                }
            }

            // ── Repos in scope ────────────────────────────────────────────────────
            // (Placed directly under the Update branch notice, which references it.)
            div { class: "uow-dev-section",
                p { class: "uow-dev-section-h", "Repos in scope" }
                p { class: "section-hint",
                    "Select which repos this story touches. Out-of-scope repos are not grounded into the investigation agent."
                }
                for repo in project_repos.iter() {
                    {
                        let repo = repo.clone();
                        let is_selected = selected_repos().contains(&repo);
                        rsx! {
                            div { key: "{repo}", class: "intake-repo-row",
                                label {
                                    input {
                                        class: "intake-repo-check",
                                        r#type: "checkbox",
                                        checked: is_selected,
                                        onchange: {
                                            let repo = repo.clone();
                                            let persist_repos = persist_repos.clone();
                                            move |_| {
                                                let mut cur = selected_repos();
                                                if let Some(pos) = cur.iter().position(|r| r == &repo) {
                                                    cur.remove(pos);
                                                } else {
                                                    cur.push(repo.clone());
                                                }
                                                selected_repos.set(cur);
                                                persist_repos.clone()();
                                            }
                                        },
                                    }
                                    " {repo}"
                                }
                                if is_selected {
                                    {
                                        let scope = repo_branch_modes().get(&repo).cloned().unwrap_or_default();
                                        let is_existing = scope.mode == BranchModeChoice::Existing;
                                        rsx! {
                                            div { class: "intake-branch-mode",
                                                label {
                                                    input {
                                                        r#type: "radio",
                                                        name: "branch-mode-{repo}",
                                                        checked: !is_existing,
                                                        onchange: {
                                                            let repo = repo.clone();
                                                            let persist_repos = persist_repos.clone();
                                                            move |_| {
                                                                let mut map = repo_branch_modes();
                                                                let entry = map.entry(repo.clone()).or_default();
                                                                entry.mode = BranchModeChoice::NewFromBase;
                                                                repo_branch_modes.set(map);
                                                                persist_repos.clone()();
                                                            }
                                                        },
                                                    }
                                                    " New branch from base"
                                                }
                                                label {
                                                    input {
                                                        r#type: "radio",
                                                        name: "branch-mode-{repo}",
                                                        checked: is_existing,
                                                        onchange: {
                                                            let repo = repo.clone();
                                                            let persist_repos = persist_repos.clone();
                                                            move |_| {
                                                                let mut map = repo_branch_modes();
                                                                let entry = map.entry(repo.clone()).or_default();
                                                                entry.mode = BranchModeChoice::Existing;
                                                                repo_branch_modes.set(map);
                                                                persist_repos.clone()();
                                                            }
                                                        },
                                                    }
                                                    " Existing branch"
                                                }
                                                if is_existing {
                                                    input {
                                                        r#type: "text",
                                                        placeholder: "Branch name",
                                                        value: "{scope.existing_branch}",
                                                        oninput: {
                                                            let repo = repo.clone();
                                                            move |e| {
                                                                let mut map = repo_branch_modes();
                                                                let entry = map.entry(repo.clone()).or_default();
                                                                entry.existing_branch = e.value();
                                                                repo_branch_modes.set(map);
                                                            }
                                                        },
                                                        // Persist the branch name when the field loses focus (#105).
                                                        onblur: {
                                                            let persist_repos = persist_repos.clone();
                                                            move |_| persist_repos.clone()()
                                                        },
                                                    }
                                                } else {
                                                    input {
                                                        r#type: "text",
                                                        placeholder: "Base branch (e.g. main)",
                                                        value: "{scope.base_branch}",
                                                        oninput: {
                                                            let repo = repo.clone();
                                                            move |e| {
                                                                let mut map = repo_branch_modes();
                                                                let entry = map.entry(repo.clone()).or_default();
                                                                entry.base_branch = e.value();
                                                                repo_branch_modes.set(map);
                                                            }
                                                        },
                                                        // Persist the base branch when the field loses focus (#105).
                                                        onblur: {
                                                            let persist_repos = persist_repos.clone();
                                                            move |_| persist_repos.clone()()
                                                        },
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // ── Story + comments inline ───────────────────────────────────────────
            div { class: "uow-dev-section",
                p { class: "uow-dev-section-h", "{item.read().title}" }
                {
                    let body = item.read().body.clone();
                    if body.is_empty() {
                        rsx! { p { class: "wi-detail-body empty", "(no description)" } }
                    } else {
                        rsx! {
                            div {
                                class: "wi-detail-body md chat-turn-text",
                                dangerous_inner_html: crate::md::md_to_html(&body),
                            }
                        }
                    }
                }
                div { class: "wi-comments",
                    p { class: "wi-comments-h", "Comments" }
                    {
                        let comments = comments_res.read().clone();
                        match comments {
                            None => rsx! { p { class: "section-hint", "Loading comments…" } },
                            Some(list) if list.is_empty() => rsx! {
                                p { class: "wi-comments-empty section-hint", "No comments." }
                            },
                            Some(list) => rsx! {
                                for (i , c) in list.into_iter().enumerate() {
                                    div { key: "{i}", class: "wi-comment",
                                        div { class: "wi-comment-meta",
                                            span { class: "wi-comment-author", "{c.author}" }
                                            if !c.created_at.is_empty() {
                                                span { class: "wi-comment-date", "{c.created_at}" }
                                            }
                                        }
                                        if c.body.is_empty() {
                                            p { class: "wi-comment-body empty", "(empty comment)" }
                                        } else {
                                            div {
                                                class: "wi-comment-body md chat-turn-text",
                                                dangerous_inner_html: crate::md::md_to_html(&c.body),
                                            }
                                        }
                                    }
                                }
                            },
                        }
                    }
                }
            }

            // ── Free-text context for investigation agent ─────────────────────────
            // Supports inline edit and delete after initial save (#fix3).
            div { class: "uow-dev-section",
                p { class: "uow-dev-section-h", "Context for the investigation agent" }
                if editing_context() {
                    // Edit mode — large textarea (same class as "Add comment" box) + Save/Cancel row.
                    textarea {
                        class: "clarify-q",
                        rows: "6",
                        placeholder: "Add extra context for the investigation agent — anything the story doesn't capture…",
                        value: "{context_draft}",
                        oninput: move |e| context_draft.set(e.value()),
                    }
                    div { class: "uow-phase-finish-row",
                        button {
                            class: "btn-run",
                            onclick: {
                                let sid = story_id.clone();
                                move |_| {
                                    let sid = sid.clone();
                                    let ctx = context_draft();
                                    intake_context.set(ctx.clone());
                                    editing_context.set(false);
                                    spawn(async move {
                                        let _ = save_intake_context(&app_folder(), &sid, &ctx).await;
                                    });
                                }
                            },
                            "Save context"
                        }
                        button {
                            class: "btn-secondary",
                            onclick: move |_| editing_context.set(false),
                            "Cancel"
                        }
                    }
                } else if is_context_empty(&intake_context()) {
                    // No context saved yet — show add button.
                    button {
                        class: "btn-secondary",
                        onclick: move |_| {
                            context_draft.set(String::new());
                            editing_context.set(true);
                        },
                        "Add context"
                    }
                } else {
                    // Context is saved — show it with Edit and Delete controls.
                    div { class: "wi-detail-body md chat-turn-text",
                        dangerous_inner_html: crate::md::md_to_html(&intake_context()),
                    }
                    div { class: "uow-phase-finish-row",
                        button {
                            class: "btn-edit-sm",
                            onclick: move |_| {
                                context_draft.set(intake_context());
                                editing_context.set(true);
                            },
                            "Edit"
                        }
                        button {
                            class: "btn-edit-sm",
                            onclick: {
                                let sid = story_id.clone();
                                move |_| {
                                    let sid = sid.clone();
                                    intake_context.set(String::new());
                                    spawn(async move {
                                        let _ = save_intake_context(&app_folder(), &sid, "").await;
                                    });
                                }
                            },
                            "Delete"
                        }
                    }
                }
            }

            // Add comment to the source issue (with @-mention autocomplete)
            div { class: "uow-comment",
                p { class: "clarify-h", "Add comment to issue" }
                p { class: "section-hint",
                    "Posts a comment back onto the source issue via the tracker adapter. Type @ to mention an assignable teammate (GitHub resolves @handle)."
                }
                div { class: "uow-comment-box",
                    textarea {
                        class: "clarify-q",
                        "data-control": crate::delivery_notice::CTRL_INTAKE_COMMENT_TEXT,
                        value: "{comment_body}",
                        rows: "3",
                        placeholder: "Write a comment to post on the issue… (type @ to mention)",
                        oninput: move |e| {
                            let v = e.value();
                            let show = match active_mention_partial(&v) {
                                Some(p) => !filter_mention_candidates(&assignees, p).is_empty(),
                                None => false,
                            };
                            comment_body.set(v);
                            mention_open.set(show);
                        },
                    }
                    if mention_open() {
                        {
                            let partial = active_mention_partial(&comment_body()).unwrap_or("").to_string();
                            let candidates = filter_mention_candidates(&assignees, &partial);
                            rsx! {
                                div { class: "uow-mention-dropdown",
                                    for login in candidates {
                                        button {
                                            key: "{login}",
                                            class: "uow-mention-option",
                                            onclick: {
                                                let login = login.clone();
                                                move |_| {
                                                    let next = apply_mention_selection(&comment_body(), &login);
                                                    comment_body.set(next);
                                                    mention_open.set(false);
                                                }
                                            },
                                            "@{login}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "delivery-control",
                button {
                    class: "btn-run",
                    "data-control": crate::delivery_notice::CTRL_INTAKE_POST_COMMENT,
                    disabled: commenting(),
                    onclick: move |_| {
                        let wid = item.read().id.clone();
                        let body = comment_body();
                        if body.trim().is_empty() {
                            return;
                        }
                        let toasts = toasts;
                        commenting.set(true);
                        comment_notice.set(None);
                        spawn(async move {
                            match comment_on_work_item(&wid, &body).await {
                                Delivery::Done(_url) => {
                                    comment_body.set(String::new());
                                    crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Info,
                                        "Comment posted to the issue.".to_string(),
                                    );
                                    // BUG A: re-fetch so the new comment shows immediately.
                                    comments_refresh += 1;
                                }
                                // Refused on a client engagement: the notice under the button,
                                // and the typed comment stays (#814).
                                Delivery::Refused(notice) => comment_notice.set(Some(notice)),
                                Delivery::Failed => {
                                    crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Warning,
                                        "Could not post the comment.".to_string(),
                                    );
                                }
                            }
                            commenting.set(false);
                        });
                    },
                    if commenting() { "Posting…" } else { "Post comment" }
                }
                if let Some(notice) = comment_notice() {
                    crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_INTAKE_POST_COMMENT.to_string() }
                }
                }
            }

            // Finish Intake
            div { class: "uow-phase-finish-row",
                button {
                    class: "btn-secondary",
                    onclick: move |_| intake_finished.set(true),
                    "Finish Intake"
                }
            }
        }
    }
}
