//! `StoryAuthoringPanel`: the story-authoring chat, draft preview, and publish for a draft UoW.

use super::*;

/// The story-authoring panel for a DRAFT (blank/authoring) UoW. A requirements + clarify
/// chat (`POST /api/uow/:id/author`), a live draft preview, a target-repo picker (the
/// project's repos), and a "Push to board & link" button (`POST /api/uow/:id/publish`).
///
/// Story authoring is an LLM text-generation assist — NOT a code-writing agent — so the
/// governed-dev gate is NOT in this path (same class as the chat assistant). On a successful
/// publish the UoW becomes a normal linked UoW and its dev controls take over.
#[component]
pub(in crate::cockpit) fn StoryAuthoringPanel(
    uow_id: String,
    uows_refresh: Signal<u32>,
    sel: Signal<GovDevSel>,
) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();

    // The active project's repos for the target picker.
    let active_proj = use_resource(fetch_active_project);
    let repos = active_proj
        .read()
        .clone()
        .flatten()
        .map(|p| p.repos)
        .unwrap_or_default();

    // The authoring state, re-fetched whenever this tick bumps (after each chat turn).
    let refresh = use_signal(|| 0u32);
    let state_res = {
        let id = uow_id.clone();
        use_resource(move || {
            let id = id.clone();
            let _dep = refresh();
            async move { fetch_authoring_uow(&id).await }
        })
    };
    let full = state_res.read().clone().flatten().unwrap_or_default();
    let st = full.authoring.clone().unwrap_or_default();

    let mut message = use_signal(String::new);
    let mut sending = use_signal(|| false);
    let mut publishing = use_signal(|| false);
    // The delivery notice under the publish button, cleared when it is clicked again (#1097).
    let mut publish_notice = use_signal(|| Option::<String>::None);

    // ── Send model selector (mirrors the investigation control) ─────────────────
    // The model option list (same source the run controls use) and the chosen model for
    // the authoring/clarification send. Seeded from the active project's strongest tier
    // once it loads, before the user touches it; editable per-turn.
    let run_models_res = use_resource(fetch_audit_models);
    let run_models_snap = run_models_res.read().clone().flatten();
    let mut send_model = use_signal(String::new);
    {
        let strongest = active_proj
            .read()
            .clone()
            .flatten()
            .map(|p| p.tier_map.strongest)
            .unwrap_or_default();
        use_effect(use_reactive(&strongest, move |strongest| {
            if send_model.peek().is_empty() && !strongest.is_empty() {
                send_model.set(strongest);
            }
        }));
    }

    // ── Stop handle for the in-flight author send ───────────────────────────────
    // The author send is a single synchronous LLM completion on the server (NOT a tracked,
    // cancellable run), so there is no run-id to POST /cancel. Stop therefore aborts the
    // in-flight request task locally and resets the UI to idle. We keep the spawned task's
    // handle so the Stop button can cancel it.
    let mut send_task = use_signal(|| Option::<dioxus::core::Task>::None);

    // ── Parent issue (moved here from the nav) ──────────────────────────────────
    // Seeded once from the draft's stored parent_id; the architect edits it here and
    // it persists to the draft on change (the publish step creates the sub-issue link).
    let mut parent_id = use_signal(String::new);
    let mut parent_seeded = use_signal(|| false);
    // Seed only once the authoring resource has actually resolved. Seeding from the
    // unresolved default would latch `parent_seeded` before the real parent loads,
    // permanently dropping it (and letting a keystroke overwrite the stored parent).
    if !parent_seeded() && state_res.read().is_some() {
        if let Some(pid) = full.parent_id {
            parent_id.set(pid);
        }
        parent_seeded.set(true);
    }
    let mut saving_parent = use_signal(|| false);
    // The selected target repo (defaults to the first project repo when present).
    let mut target_repo = use_signal(String::new);
    if target_repo().is_empty() {
        if let Some(first) = repos.first() {
            target_repo.set(first.clone());
        }
    }

    let draft_title = st.draft_title.clone();
    let draft_body = st.draft_body.clone();
    let body_html = crate::md::md_to_html(&draft_body);
    let chat = st.chat;
    let has_draft = !draft_title.trim().is_empty();

    // Open structured clarifications for this draft story. These are resumable pause
    // points: when the assistant asks a question with options it is posted as a
    // structured clarification (server-side), surfaced here via the reusable
    // ClarifyQuestion component, and the answer is fed back into the authoring chat.
    let open_clars = {
        let id = uow_id.clone();
        use_resource(move || {
            let id = id.clone();
            let _dep = refresh();
            async move { fetch_open_clarifications_for_story(&id).await }
        })
    };
    let open_clars = open_clars.read().clone().unwrap_or_default();

    rsx! {
        div { class: "uow-dev story-authoring",
            div { class: "uow-dev-head",
                span { class: "uow-dev-repo", "\u{2728} Author a story with AI" }
            }
            p { class: "section-hint",
                "Describe the requirements; the assistant drafts a GitHub-issue-style story and \
                 asks clarifying questions. When the draft looks right, push it to the board."
            }

            // ── Clarification chat ────────────────────────────────────────────
            div { class: "authoring-chat",
                if chat.is_empty() {
                    p { class: "section-hint", "Start by describing what the story should accomplish." }
                }
                for m in chat.iter() {
                    {
                        let who = if m.role == "ai" { "Assistant" } else { "You" };
                        let cls = if m.role == "ai" { "authoring-msg ai" } else { "authoring-msg user" };
                        rsx! {
                            div { class: "{cls}",
                                span { class: "authoring-msg-role", "{who}" }
                                p { class: "authoring-msg-text", "{m.text}" }
                            }
                        }
                    }
                }
            }

            // ── Structured clarification (resumable pause point) ────────────────
            // When the assistant asked a question with options, answer it here via
            // the AskUserQuestion-style component. The answer is fed back into the
            // authoring chat as the next message so the draft refines.
            for clar in open_clars.iter() {
                {
                    let id = uow_id.clone();
                    let summary_q = clar.question.clone();
                    rsx! {
                        div { key: "{clar.id}", class: "authoring-clarify",
                            ClarifyQuestion {
                                clar: clar.clone(),
                                on_answered: move |_| {
                                    // Feed the answer back into the authoring loop. We re-fetch
                                    // the clarification's recorded summary by re-drafting from the
                                    // chat: post the user's choice (summary already saved server-side)
                                    // as the next author message so the assistant refines the draft.
                                    let id = id.clone();
                                    let q = summary_q.clone();
                                    let mut refresh = refresh;
                                    let md = send_model();
                                    spawn(async move {
                                        let _guard = crate::loading::LoadingGuard::new();
                                        // Re-read the now-answered clarification to get its summary,
                                        // then feed it back as the author's reply.
                                        let answer_text = fetch_clarifications_for_story(&id)
                                            .await
                                            .into_iter()
                                            .find(|c| c.question == q)
                                            .and_then(|c| c.answer)
                                            .unwrap_or_default();
                                        if !answer_text.trim().is_empty() {
                                            let _ = post_author_message(&id, &answer_text, &md).await;
                                        }
                                        refresh += 1;
                                    });
                                },
                            }
                        }
                    }
                }
            }

            div { class: "authoring-input-row",
                textarea {
                    class: "authoring-input",
                    rows: 3,
                    placeholder: "Describe the requirements, or answer the assistant's question…",
                    value: "{message}",
                    oninput: move |e| message.set(e.value()),
                }
                button {
                    class: "btn-run",
                    disabled: sending() || message().trim().is_empty(),
                    onclick: {
                        let id = uow_id.clone();
                        move |_| {
                            let id = id.clone();
                            let mut refresh = refresh;
                            let toasts = toasts;
                            let msg = message().trim().to_string();
                            if msg.is_empty() { return; }
                            let md = send_model();
                            sending.set(true);
                            // Track the spawned task so the Stop button can abort it.
                            let task = spawn(async move {
                                let _guard = crate::loading::LoadingGuard::new();
                                match post_author_message(&id, &msg, &md).await {
                                    Some(_) => {
                                        message.set(String::new());
                                        refresh += 1;
                                    }
                                    None => {
                                        crate::toast::push_toast(
                                            toasts,
                                            crate::toast::ToastKind::Warning,
                                            "The authoring assistant did not respond. Try again.".to_string(),
                                        );
                                    }
                                }
                                sending.set(false);
                                send_task.set(None);
                            });
                            send_task.set(Some(task));
                        }
                    },
                    if sending() { "Drafting…" } else { "Send" }
                }
                // Model selector — mirrors the investigation "Begin investigation" control.
                ModelSelect { models: run_models_snap, selected: send_model }
                // In-progress: the background Bombe machine activates via the global
                // loading guard held by the spawn task above — no inline spinner needed.
                // Stop button — shown only while a send is in flight. The author send is not
                // a tracked run, so Stop aborts the in-flight request task and resets to idle.
                if sending() {
                    button {
                        class: "btn-stop",
                        onclick: move |_| {
                            if let Some(task) = send_task.take() {
                                task.cancel();
                            }
                            sending.set(false);
                        },
                        "\u{25a0} Stop"
                    }
                }
            }

            // ── Live draft preview ────────────────────────────────────────────
            div { class: "authoring-preview",
                p { class: "uow-dev-section-h", "Draft preview" }
                if has_draft {
                    p { class: "uow-dev-title", "{draft_title}" }
                    div { class: "chat-md", dangerous_inner_html: "{body_html}" }
                } else {
                    p { class: "section-hint", "No draft yet — send a message to start the draft." }
                }
            }

            // ── Parent issue (optional) ───────────────────────────────────────
            // Moved here from the left nav: set a parent GitHub issue number so the
            // published story is created as a native sub-issue of it. Persists to the
            // draft on change; empty clears the parent.
            div { class: "authoring-parent",
                p { class: "uow-dev-section-h", "Parent issue (optional)" }
                div { class: "govdev-parent-id-row",
                    label {
                        r#for: "authoring-parent-id",
                        class: "govdev-parent-id-label",
                        "Parent ID"
                    }
                    input {
                        id: "authoring-parent-id",
                        class: "govdev-parent-id-input",
                        r#type: "text",
                        placeholder: "e.g. 42 or #42",
                        disabled: saving_parent(),
                        value: "{parent_id}",
                        oninput: move |e| parent_id.set(e.value()),
                        // Persist on blur so the draft carries the parent into publish.
                        onblur: {
                            let id = uow_id;
                            move |_| {
                                let id = id.clone();
                                let val = parent_id();
                                let toasts = toasts;
                                saving_parent.set(true);
                                spawn(async move {
                                    if !set_draft_parent(&id, &val).await {
                                        crate::toast::push_toast(
                                            toasts,
                                            crate::toast::ToastKind::Warning,
                                            "Could not save the parent issue on the draft.".to_string(),
                                        );
                                    }
                                    saving_parent.set(false);
                                });
                            }
                        },
                    }
                }
                p { class: "section-hint",
                    "Sets a parent GitHub issue. On publish, this story is created as a native sub-issue. Leave blank for no parent."
                }
            }

            // ── Push to board & link ──────────────────────────────────────────
            div { class: "authoring-publish",
                p { class: "uow-dev-section-h", "Push to board" }
                if repos.is_empty() {
                    p { class: "section-hint", "No repos on the active project. Add one to publish the story." }
                } else {
                    div { class: "authoring-publish-row",
                        label { class: "authoring-repo-label", "Target repo" }
                        select {
                            class: "authoring-repo-select",
                            value: "{target_repo}",
                            onchange: move |e| target_repo.set(e.value()),
                            for r in repos.iter() {
                                option { value: "{r}", "{r}" }
                            }
                        }
                        div { class: "delivery-control",
                            button {
                                class: "btn-run",
                                "data-control": crate::delivery_notice::CTRL_PUBLISH_UNIT,
                                disabled: publishing() || !has_draft || target_repo().is_empty(),
                                onclick: {
                                    let id = uow_id.clone();
                                    move |_| {
                                        let id = id.clone();
                                        let repo = target_repo();
                                        let mut sel = sel;
                                        let mut uows_refresh = uows_refresh;
                                        let toasts = toasts;
                                        publishing.set(true);
                                        publish_notice.set(None);
                                        spawn(async move {
                                            match post_publish(&id, &repo).await {
                                                crate::delivery_notice::Delivery::Done(PublishOutcome::Ok) => {
                                                    crate::toast::push_toast(
                                                        toasts,
                                                        crate::toast::ToastKind::Info,
                                                        "Story published to the board and linked.".to_string(),
                                                    );
                                                    uows_refresh += 1;
                                                    // Re-select the SAME UoW id: it is now a linked UoW,
                                                    // so the dev controls render in place.
                                                    sel.set(GovDevSel::Uow(id.clone()));
                                                }
                                                crate::delivery_notice::Delivery::Done(PublishOutcome::Rejected(reason)) => {
                                                    crate::toast::push_toast(
                                                        toasts,
                                                        crate::toast::ToastKind::Warning,
                                                        reason,
                                                    );
                                                }
                                                crate::delivery_notice::Delivery::Refused(notice) => {
                                                    publish_notice.set(Some(notice));
                                                }
                                                crate::delivery_notice::Delivery::Failed => {
                                                    crate::toast::push_toast(
                                                        toasts,
                                                        crate::toast::ToastKind::Warning,
                                                        "Could not reach the server to publish.".to_string(),
                                                    );
                                                }
                                            }
                                            publishing.set(false);
                                        });
                                    }
                                },
                                if publishing() { "Publishing…" } else { "Push to board & link" }
                            }
                            if let Some(notice) = publish_notice() {
                                crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_PUBLISH_UNIT.to_string() }
                            }
                        }
                    }
                    p { class: "section-hint", "Creates a GitHub issue from the draft and links this Unit of Work to it." }
                }
            }
        }
    }
}
