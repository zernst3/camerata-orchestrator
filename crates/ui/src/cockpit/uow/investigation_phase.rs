//! The Investigation & Refinement phase view.

use super::*;
use crate::delivery_notice::Delivery;

/// Investigation & Refinement phase view.
///
/// Contains:
/// - Lifecycle strip + Begin investigation control (via `UowStepRunControls`)
/// - Decisions review panel when stage is Investigating / DecisionsApproved, including
///   the **Approve decisions** transition button while stage is Investigating
/// - Agent activity for the active run
/// - Clarification dialogs
/// - Agent chat (investigation scope)
/// - Board-visible story comments + add-comment control
/// - Interface contract section
/// - Finish / Reopen controls
#[component]
pub(in crate::cockpit) fn InvestigationPhaseView(
    story_id: String,
    /// The work item id for board-visible comment posting and comments fetch.
    story_work_item_id: String,
    uow_refresh: Signal<u32>,
    /// BUG C: the left-nav UoW list's refresh tick — bumped alongside `uow_refresh` after
    /// "Begin investigation" so the sidebar's status badge updates immediately too.
    uows_refresh: Signal<u32>,
    active_run: Signal<Option<RunView>>,
    models: Option<AuditModelsResp>,
    invest_model: Signal<String>,
    mut investigation_finished: Signal<bool>,
    stage: Option<UowStage>,
    /// Whether this phase is embedded in an Interactive (inline) or Batched (routine triage)
    /// context. Controls where clarification dialogs route their answers.
    #[props(default = OversightMode::Interactive)]
    oversight: OversightMode,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts_inv = use_context::<Signal<Vec<crate::toast::Toast>>>();

    // Clarification refresh counter, shared with the NEEDS-YOU queue via context so an answer
    // given in either surface refreshes both. Bumped on each answer.
    let mut clarify_refresh = clarify_refresh_signal();

    // Fetch open clarifications for this story.
    let open_clars_res = {
        let id = story_id.clone();
        use_resource(move || {
            let id = id.clone();
            let _dep = clarify_refresh();
            async move { fetch_open_clarifications_for_story(&id).await }
        })
    };

    // Agent chat — persisted to the UoW investigation transcript (#105). User turns and
    // the (stubbed) agent reply are both appended via the backend so the refinement
    // session survives sessions.
    let mut chat_messages: Signal<Vec<(String, String)>> = use_signal(Vec::new);
    let mut chat_input = use_signal(String::new);
    let mut chat_sending = use_signal(|| false);

    // Hydrate the chat transcript + contract from the persisted UoW (#105). One-shot so a
    // refresh doesn't clobber in-progress edits.
    let invest_uow_res = {
        let sid = story_id.clone();
        use_resource(move || {
            let sid = sid.clone();
            let _dep = uow_refresh();
            async move { fetch_uow(&sid).await }
        })
    };
    let mut invest_hydrated = use_signal(|| false);

    // Board-visible story comments — assignees + comment state.
    let invest_assignees_res = {
        let wid = story_work_item_id.clone();
        use_resource(move || {
            let wid = wid.clone();
            async move { fetch_work_item_assignees(&wid).await }
        })
    };
    let invest_assignees = invest_assignees_res.read().clone().unwrap_or_default();
    let mut invest_comment_body = use_signal(String::new);
    let mut invest_commenting = use_signal(|| false);
    // The delivery notice under the work item's Post comment (#814), cleared on the next click.
    let mut invest_comment_notice = use_signal(|| Option::<String>::None);
    let mut invest_mention_open = use_signal(|| false);

    // BUG A: the Investigation & Refinement phase had NO comments section at all — only
    // the composer above existed. Fetch + display the work item's comments here (same
    // `fetch_work_item_comments` + `wi-comments` markup `IntakePhaseView`/`WorkItemDetail`
    // already use), keyed on the work-item id so it's fetched on mount/pull, and bumped by
    // `invest_comments_refresh` after a successful post so a NEW comment (and a pulled
    // story's EXISTING comments) actually show up without a manual page reload.
    let invest_comments_refresh = use_signal(|| 0u32);
    let invest_comments_res = {
        let wid = story_work_item_id.clone();
        use_resource(move || {
            let wid = wid.clone();
            let _dep = invest_comments_refresh();
            async move { fetch_work_item_comments(&wid).await }
        })
    };

    // Contract section.
    let mut show_contract = use_signal(|| false);
    let mut contract_text = use_signal(String::new);
    let mut contract_crosses_boundary = use_signal(|| false);

    // Hydrate chat + contract from the persisted UoW investigation state (#105).
    {
        let loaded = invest_uow_res.read().clone().flatten();
        use_effect(use_reactive(&loaded, move |loaded| {
            if invest_hydrated() {
                return;
            }
            if let Some(uow) = loaded {
                let msgs: Vec<(String, String)> = uow
                    .investigation
                    .chat
                    .iter()
                    .map(|t| {
                        // Normalize the persisted "agent" role to the UI's "assistant" class.
                        let role = if t.role == "user" {
                            "user"
                        } else {
                            "assistant"
                        };
                        (role.to_string(), t.text.clone())
                    })
                    .collect();
                chat_messages.set(msgs);
                contract_text.set(uow.investigation.contract.clone());
                contract_crosses_boundary.set(uow.investigation.crosses_boundary);
                if !uow.investigation.contract.trim().is_empty() {
                    show_contract.set(true);
                }
                invest_hydrated.set(true);
            }
        }));
    }

    let _ = oversight; // used for routing in a future PR; field is established here

    if investigation_finished() {
        return rsx! {
            div { class: "uow-phase-body uow-phase-finished",
                div { class: "uow-phase-finished-header",
                    span { class: "uow-phase-finished-label", "Investigation & Refinement (finished)" }
                    button {
                        class: "btn-secondary",
                        onclick: move |_| investigation_finished.set(false),
                        "Reopen Investigation"
                    }
                }
                p { class: "section-hint", "(Investigation finished — reopen to edit)" }
            }
        };
    }

    rsx! {
        div { class: "uow-phase-body",
            // Begin investigation run control (Investigation & Refinement phase only — §4.1)
            UowStepRunControls {
                story_id: story_id.clone(),
                stage,
                uow_refresh,
                uows_refresh,
                active_run,
                models: models.clone(),
                invest_model,
            }

            // Agent activity for the active run
            {
                let rid = match active_run() {
                    Some(ref r) => r.id.clone(),
                    None => String::new(),
                };
                rsx! { crate::agent_activity::AgentActivity { run_id: rid } }
            }

            // Decisions-review surface (Investigating stage)
            if stage == Some(UowStage::Investigating) || stage == Some(UowStage::DecisionsApproved) {
                DecisionsReviewPanel {
                    story_id: story_id.clone(),
                    stage,
                    uow_refresh,
                    uows_refresh,
                    active_run,
                    models: models.clone(),
                    invest_model,
                }
            }

            // ── Clarifications ────────────────────────────────────────────────────
            {
                let clars = open_clars_res.read().clone().unwrap_or_default();
                if clars.is_empty() {
                    rsx! {}
                } else {
                    rsx! {
                        div { class: "uow-dev-section",
                            p { class: "uow-dev-section-h", "Clarifications" }
                            for clar in clars.iter() {
                                {
                                    rsx! {
                                        div { key: "{clar.id}", class: "authoring-clarify",
                                            ClarifyQuestion {
                                                clar: clar.clone(),
                                                on_answered: move |_| {
                                                    clarify_refresh += 1;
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

            // ── Agent chat (investigation scope) ──────────────────────────────────
            div { class: "uow-agent-chat",
                p { class: "uow-dev-section-h", "Agent chat (investigation scope)" }
                for (i , (role , text)) in chat_messages().into_iter().enumerate() {
                    {
                        let role_cls = if role == "user" { "user" } else { "assistant" };
                        rsx! {
                            div { key: "{i}", class: "uow-agent-chat-turn {role_cls}",
                                span { class: "uow-agent-chat-role", "{role}" }
                                p { class: "uow-agent-chat-text", "{text}" }
                            }
                        }
                    }
                }
                div { class: "uow-agent-chat-input-row",
                    textarea {
                        rows: "3",
                        placeholder: "Message the investigation agent…",
                        value: "{chat_input}",
                        disabled: chat_sending(),
                        oninput: move |e| chat_input.set(e.value()),
                    }
                    button {
                        class: "btn-run",
                        disabled: chat_sending() || chat_input().trim().is_empty(),
                        onclick: {
                            let sid = story_id.clone();
                            move |_| {
                            let sid = sid.clone();
                            let msg = chat_input().trim().to_string();
                            if msg.is_empty() { return; }
                            let model = invest_model();
                            let toasts = toasts_inv;
                            // History = the transcript BEFORE this new message (the prompt).
                            let history = phase_history_from_messages(&chat_messages());
                            chat_sending.set(true);
                            let mut msgs = chat_messages();
                            msgs.push(("user".to_string(), msg.clone()));
                            chat_messages.set(msgs);
                            spawn(async move {
                                // Hold the global loading indicator for the whole async span
                                // (Bombe invariant): a real LLM call is in flight.
                                let _guard = crate::loading::LoadingGuard::new();
                                // Persist the user turn to the UoW investigation transcript (#105).
                                let _ = append_investigation_chat(&sid, "user", &msg).await;
                                // Ground the investigation agent in the story's note + approved
                                // decisions (fetched fresh so the chat reflects the latest state).
                                let review = fetch_investigation_review(&sid).await;
                                let note = review
                                    .as_ref()
                                    .and_then(|r| r.note.as_ref())
                                    .map(|n| n.note.clone());
                                let decisions = review
                                    .as_ref()
                                    .map(approved_decision_lines)
                                    .unwrap_or_default();
                                let system = investigation_chat_system_prompt(
                                    &sid,
                                    note.as_deref(),
                                    &decisions,
                                );
                                match phase_chat_turn(&app_folder(), &msg, &model, &system, history).await {
                                    Ok(reply) => {
                                        // Persist the REAL AI turn (role "agent") so the
                                        // transcript round-trips on reload.
                                        let _ = append_investigation_chat(&sid, "agent", &reply).await;
                                        let mut msgs = chat_messages();
                                        msgs.push(("assistant".to_string(), reply));
                                        chat_messages.set(msgs);
                                        // Clear the input only on success.
                                        chat_input.set(String::new());
                                    }
                                    Err(e) => {
                                        // Roll the user turn back out of the local view (it stays in
                                        // the persisted transcript) and surface the failure.
                                        let mut msgs = chat_messages();
                                        msgs.pop();
                                        chat_messages.set(msgs);
                                        crate::toast::push_toast(
                                            toasts,
                                            crate::toast::ToastKind::Error,
                                            format!("Investigation chat failed: {e}"),
                                        );
                                    }
                                }
                                chat_sending.set(false);
                            });
                            }
                        },
                        if chat_sending() { "Sending…" } else { "Send" }
                    }
                }
            }

            // ── Comments thread (BUG A) ─────────────────────────────────────────────
            // Same fetch + markup as `IntakePhaseView`/`WorkItemDetail` (`wi-comments`),
            // so a comment added from Intake OR from here — and a comment already on a
            // pulled issue — actually shows up in this UoW surface.
            div { class: "wi-comments",
                p { class: "wi-comments-h", "Comments" }
                {
                    let comments = invest_comments_res.read().clone();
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

            // ── Board-visible story comments ───────────────────────────────────────
            div { class: "uow-comment",
                p { class: "clarify-h", "Add comment to issue" }
                p { class: "section-hint",
                    "Posts a comment back onto the source issue via the tracker adapter. Type @ to mention an assignable teammate (GitHub resolves @handle)."
                }
                div { class: "uow-comment-box",
                    textarea {
                        class: "clarify-q",
                        "data-control": crate::delivery_notice::CTRL_INVEST_COMMENT_TEXT,
                        value: "{invest_comment_body}",
                        rows: "3",
                        placeholder: "Write a comment to post on the issue… (type @ to mention)",
                        oninput: move |e| {
                            let v = e.value();
                            let show = match active_mention_partial(&v) {
                                Some(p) => !filter_mention_candidates(&invest_assignees, p).is_empty(),
                                None => false,
                            };
                            invest_comment_body.set(v);
                            invest_mention_open.set(show);
                        },
                    }
                    if invest_mention_open() {
                        {
                            let partial = active_mention_partial(&invest_comment_body()).unwrap_or("").to_string();
                            let candidates = filter_mention_candidates(&invest_assignees, &partial);
                            rsx! {
                                div { class: "uow-mention-dropdown",
                                    for login in candidates {
                                        button {
                                            key: "{login}",
                                            class: "uow-mention-option",
                                            onclick: {
                                                let login = login.clone();
                                                move |_| {
                                                    let next = apply_mention_selection(&invest_comment_body(), &login);
                                                    invest_comment_body.set(next);
                                                    invest_mention_open.set(false);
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
                    "data-control": crate::delivery_notice::CTRL_INVEST_POST_COMMENT,
                    disabled: invest_commenting(),
                    onclick: {
                        let wid = story_work_item_id.clone();
                        move |_| {
                            let wid = wid.clone();
                            let body = invest_comment_body();
                            if body.trim().is_empty() { return; }
                            let toasts = toasts_inv;
                            let mut invest_comments_refresh = invest_comments_refresh;
                            invest_commenting.set(true);
                            invest_comment_notice.set(None);
                            spawn(async move {
                                match comment_on_work_item(&wid, &body).await {
                                    Delivery::Done(_url) => {
                                        invest_comment_body.set(String::new());
                                        crate::toast::push_toast(
                                            toasts,
                                            crate::toast::ToastKind::Info,
                                            "Comment posted to the issue.".to_string(),
                                        );
                                        // BUG A: re-fetch so the new comment shows immediately
                                        // instead of only appearing after an unrelated refresh.
                                        invest_comments_refresh += 1;
                                    }
                                    // Refused on a client engagement: the notice under the
                                    // button, and the typed comment stays (#814).
                                    Delivery::Refused(notice) => invest_comment_notice.set(Some(notice)),
                                    Delivery::Failed => {
                                        crate::toast::push_toast(
                                            toasts,
                                            crate::toast::ToastKind::Warning,
                                            "Could not post the comment.".to_string(),
                                        );
                                    }
                                }
                                invest_commenting.set(false);
                            });
                        }
                    },
                    if invest_commenting() { "Posting…" } else { "Post comment" }
                }
                if let Some(notice) = invest_comment_notice() {
                    crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_INVEST_POST_COMMENT.to_string() }
                }
                }
            }

            // ── Interface contract (R3.g / §4.6) ─────────────────────────────────
            div { class: "uow-contract-section",
                p { class: "uow-dev-section-h", "Interface contract (R3.g)" }
                p { class: "section-hint",
                    "Required only when the story's work crosses a shared interface boundary (API + caller, service + consumer, shared schema + users). Leave blank for single-side changes."
                }
                button {
                    class: "btn-secondary",
                    onclick: move |_| show_contract.set(!show_contract()),
                    if show_contract() { "Hide contract" } else { "Settle interface contract" }
                }
                if show_contract() {
                    textarea {
                        class: "intake-context-input",
                        rows: "6",
                        placeholder: "Describe the interface contract — API shapes, shared types, service interfaces the cross-repo work must satisfy…",
                        value: "{contract_text}",
                        oninput: move |e| contract_text.set(e.value()),
                    }
                    label { class: "uow-contract-boundary",
                        input {
                            r#type: "checkbox",
                            checked: contract_crosses_boundary(),
                            onchange: move |_| {
                                let v = !contract_crosses_boundary();
                                contract_crosses_boundary.set(v);
                            },
                        }
                        " Work crosses a contract boundary (a contract is required before Development)"
                    }
                    div { class: "uow-contract-actions",
                        button {
                            class: "btn-run",
                            onclick: {
                                let sid = story_id.clone();
                                move |_| {
                                    let sid = sid.clone();
                                    let contract = contract_text();
                                    let crosses = contract_crosses_boundary();
                                    let toasts = toasts_inv;
                                    spawn(async move {
                                        // Persist the prose contract + boundary flag (#105 / R3.g).
                                        let ok = save_contract(&app_folder(), &sid, &contract, crosses).await;
                                        crate::toast::push_toast(
                                            toasts,
                                            if ok { crate::toast::ToastKind::Info } else { crate::toast::ToastKind::Warning },
                                            if ok { "Contract saved.".to_string() } else { "Could not save the contract.".to_string() },
                                        );
                                    });
                                }
                            },
                            "Save contract"
                        }
                        button {
                            class: "btn-secondary",
                            disabled: true,
                            title: "Coming soon — requires fan-out agent (TODO #105)",
                            "Draft with agent"
                        }
                    }
                }
            }

            // Finish Investigation
            div { class: "uow-phase-finish-row",
                button {
                    class: "btn-secondary",
                    onclick: move |_| investigation_finished.set(true),
                    "Finish Investigation"
                }
            }
        }
    }
}
