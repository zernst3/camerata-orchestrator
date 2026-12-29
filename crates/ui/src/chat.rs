//! The Camerata AI chat bubble — ONE context-rich assistant.
//!
//! A single floating chat panel that bundles ALL available context into one
//! system prompt, sent to `POST /api/chat`. No mode selector: the user's
//! prompt determines which part of the grounding the assistant draws from.
//!
//! ## What the assistant can see
//!
//! Since #1136 the prompt no longer carries whole docs. Every source registers once in
//! `registry_build` (the one registry); a small router model reads the question and the directory
//! and picks the pieces to fetch; only those pieces ride with the question. The panel is generated
//! from the same registry. The older description below names the sources, not what is sent.
//!
//! The sources are, in this order:
//!
//! 1. **Technical reference** (`docs/TECHNICAL.md`, static, baked in at compile
//!    time). How Camerata works: crates, modules, structs, algorithms.
//!
//! 2. **Project rules + config** (live corpus catalog from
//!    `GET /api/corpus-rules`, fetched once per session). Every governance rule
//!    the corpus knows about, with domain, scope, and alternatives.
//!
//! 3. **Development state** (live UoW snapshot from `GET /api/uow`, refreshed
//!    per turn). Per-story id, lifecycle stage, gate status, sign-off state,
//!    and last activity — so "what is story CAM-42 blocked on?" gets a real
//!    answer.
//!
//! 4. **Active finding** (optional, injected when the architect clicks
//!    "Ask about this finding"). Adds a focused `=== FOCUSED FINDING ===`
//!    section so the assistant answers "why was this flagged / how do I fix it?"
//!    from the actual gate detail. Does NOT change the assistant's persona or
//!    replace the other context; it is additive.
//!
//! ## Prompt-cache strategy
//!
//! Each request leads with the text the next one repeats byte for byte. The router's is its
//! instructions and the directory. The answer's is its instructions and the names of the sources,
//! then the row asked about with the pieces sent with it; what belongs to one question (the
//! earlier turns, further pieces, the question) comes last. The app tells the server where each
//! part ends, and the server decides by price what is written to the cache (`chat_cache.rs`
//! there).
//!
//! ## Honesty guardrail
//!
//! [`UNIFIED_NOT_COVERED_PHRASE`] is the exact string the assistant must say
//! when none of the four layers cover the question. It is tested: changing the
//! wording requires updating both the prompt builder and the tests.

use dioxus::prelude::*;

use crate::md::{md_to_html, md_to_html_without_links};

// The operator docs are baked in at compile time and registered in `registry_build::CHAT_DOCS`.

// The model selector's data shapes + option-group building now live in the framework-agnostic core
// (RUST-HEADLESS-CORE-1); this crate is the Dioxus adapter that renders them.
use camerata_ui_core::models::{chat_picker_groups, ModelOption, ModelsResp};

mod context_layers;
mod look_up;
mod prompt;
mod registry_build;
mod routed_turn;
mod settings_fields;
pub(crate) mod turn_summary;
mod wire;
pub use context_layers::*;
pub(crate) use look_up::*;
pub(crate) use prompt::*;
pub(crate) use registry_build::*;
pub(crate) use routed_turn::*;
pub(crate) use settings_fields::ChatRouterSettings;
pub(crate) use turn_summary::*;
pub(crate) use wire::*;

// ── component ─────────────────────────────────────────────────────────────────

/// The `data-test` marks of the compose box and the Send button.
pub(crate) const CHAT_INPUT_MARK: &str = "chat-input";
pub(crate) const CHAT_SEND_MARK: &str = "chat-send";

/// An answer as HTML. One that used look-ups read more of the repository, so a web address in it
/// can only be read and not pressed.
fn answer_html(t: &Turn) -> String {
    let looked_up = t.looked_at.as_ref().is_some_and(|l| !l.look_ups.is_empty());
    if looked_up {
        md_to_html_without_links(&t.text)
    } else {
        md_to_html(&t.text)
    }
}

/// Props for `ChatBubble`. The optional `finding` prop wires the
/// "Ask about this finding" path: when present the assistant receives an
/// additive focused-finding section in the system prompt and the panel
/// opens automatically.
#[derive(Props, Clone, PartialEq)]
pub struct ChatBubbleProps {
    /// When set, the chat opens focused on this specific finding (Layer 4).
    /// The panel opens automatically when this prop changes to a non-empty
    /// finding.
    #[props(default)]
    pub finding: Option<FindingContext>,
    /// Whether a project is open on screen (the cockpit is inside a project, not on the projects
    /// home). With `false` the chat sends NO project layer and names no project, whatever the
    /// server's last active project is.
    #[props(default)]
    pub project_open: bool,
    /// Mount with the panel already open (tests drive the open panel without a click).
    #[props(default)]
    pub start_open: bool,
}

#[component]
pub fn ChatBubble(props: ChatBubbleProps) -> Element {
    let app_folder = camerata_ui::app_folder::use_app_folder_copy();
    let start_open = props.start_open;
    let mut open = use_signal(move || start_open);
    let models_res = use_resource(fetch_models);
    let models = models_res.read().clone().flatten();

    // The chat assistant is GLOBAL: its model is an APP-LEVEL (cross-project) setting, fetched
    // from `GET /api/settings`. The selector seeds from it (falling back to the registry default
    // when unset) and persists changes back via `POST /api/settings/chat-model`. The per-request
    // `model` sent in the chat body remains the explicit, highest-precedence override server-side.
    let app_chat_model_res = use_resource(fetch_app_chat_model);
    // The registry default, used only as a placeholder while the app-level model loads.
    let default_model = models
        .as_ref()
        .map(|m| m.default.clone())
        .filter(|d| !d.is_empty());

    let mut model = use_signal(|| camerata_ui_core::chat_router::ROUTER_CHOICE.to_string());
    // True once the user picks a model in this chat session, so the seeding effect below
    // stops overriding their choice.
    let mut user_override = use_signal(|| false);
    // Seed via an effect (NOT during render) so it runs AFTER the app-level `chat_model`
    // resource resolves. The previous render-body seed raced the resource: it set the
    // registry default on the first paint (while the fetch was pending), then skipped
    // re-seeding because `model` was no longer empty — so the SAVED app-level model was
    // never adopted and the in-box selector appeared not to reflect / apply the chosen model.
    // Now: adopt the app-level model whenever it is known (unless the user has picked since),
    // falling back to the registry default only as a placeholder while the fetch is pending.
    // While a project is open, its Chat model role (#454) comes first: the select shows it and a
    // pick saves it back to the project (see the select's `onchange`).
    let mut project_open_sig = use_signal(|| props.project_open);
    if project_open_sig() != props.project_open {
        project_open_sig.set(props.project_open);
    }
    let mut ctx_res = use_resource(move || {
        let open_project = project_open_sig();
        async move {
            if open_project {
                fetch_project_context().await
            } else {
                None
            }
        }
    });
    {
        use_effect(move || {
            let project_role = if project_open_sig() {
                ctx_res
                    .read()
                    .clone()
                    .flatten()
                    .map(|c| c.project.chat_model)
                    .filter(|m| !m.trim().is_empty())
            } else {
                None
            };
            let app = app_chat_model_res
                .read()
                .clone()
                .flatten()
                .filter(|m| !m.trim().is_empty());
            // The router unless a pick is saved (#1558): a new chat never starts on a model.
            if !user_override() {
                model.set(camerata_ui_core::chat_router::initial_picker_value(
                    project_role.as_deref(),
                    app.as_deref(),
                ));
            }
        });
    }
    let backend = models
        .as_ref()
        .map(|m| m.backend.clone())
        .unwrap_or_default();

    let mut turns = use_signal(Vec::<Turn>::new);
    let mut draft = use_signal(String::new);
    let mut sending = use_signal(|| false);
    // Toast surface, for the "Add to learnings" affordance on AI replies (#112).
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    // Collapsed by default: the "what this assistant can see" strip shows the top few items + a
    // see-more/less toggle so it doesn't eat a chunk of the transcript's vertical space.
    let mut ctx_expanded = use_signal(|| false);

    // Layer 2: rules catalog — fetched once per session, fed into the static
    // prefix of the unified system prompt.
    // The rules catalog is fetched once at app scope (main.rs) and shared via context, so it is
    // available here regardless of how often this bubble mounts. See the provider in App.
    let rules_res = use_context::<Resource<Option<String>>>();
    let rules_catalog = rules_res.read().clone().flatten().unwrap_or_default();

    // Layer 3: UoW snapshot — fetched per turn (when the panel is open and a
    // message is sent). Also pre-fetched when the panel opens so the "what this
    // assistant can see" strip can show a story count without the user needing
    // to send a message first.
    // A periodic tick drives a LIVE refresh of the status strip below while the
    // chat panel is open, so it reflects current server state (selections / scan /
    // stories change as the user works) instead of a frozen session-start snapshot.
    // Gated on `open` so it does not poll localhost in the background when closed.
    let mut refresh_tick = use_signal(|| 0u32);
    use_future(move || async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
            if open() {
                *refresh_tick.write() += 1;
            }
        }
    });

    // Startup race: the bubble mounts at app start, possibly before the embedded server answers,
    // so the first registry / app-model / rules-catalog fetches can fail and (being one-shot
    // resources) would stay failed. Re-fetch when the panel opens and then on every tick while
    // it is open and still not loaded, so the select and the catalog row heal on their own.
    // Reads are untracked (peek) so a failing fetch cannot spin: only `open` and the tick re-run it.
    {
        let mut models_res = models_res;
        let mut app_chat_model_res = app_chat_model_res;
        let mut rules_res_heal = use_context::<Resource<Option<String>>>();
        use_effect(move || {
            let _ = refresh_tick();
            if !open() {
                return;
            }
            if matches!(&*models_res.peek(), Some(None)) {
                models_res.restart();
                app_chat_model_res.restart();
            }
            if matches!(&*rules_res_heal.peek(), Some(None)) {
                rules_res_heal.restart();
            }
        });
    }

    // `project_open_sig` mirrors whether a project is open on screen, so the resources re-run when
    // the operator opens or leaves a project (props are not reactive inside a resource).
    //
    // `ctx_res` holds the project layers for the PANEL: fetched only while a project is open,
    // re-fetched on each tick so the strip stays live. The send paths refetch fresh and build their
    // prompt through the very same `ChatContext::assemble`, so the panel and the prompt cannot
    // disagree. It depends on `project_open` only. The tick re-fetches it through the effect below,
    // and only when the previous fetch has FINISHED: a tick must never cancel an in-flight (slow)
    // fetch, or a context slower than the tick would never arrive.
    use_effect(move || {
        let _ = refresh_tick();
        if project_open_sig.peek().to_owned()
            && matches!(*ctx_res.state().peek(), UseResourceState::Ready)
        {
            ctx_res.restart();
        }
    });
    // The project the chat context names (#1168). A memo, so the development-state read below
    // depends on the id alone: the tick restarts `ctx_res` every 2.5 s, and a restart that names the
    // same project changes nothing here (a memo notifies its readers only when its value changes).
    let named_id = use_memo(move || ctx_res.read().clone().flatten().map(|c| c.project.id));
    let uow_res = use_resource(move || {
        let _ = refresh_tick();
        let open_project = project_open_sig();
        let named = named_id();
        async move {
            match (open_project, named) {
                (true, Some(id)) => fetch_uow_snapshot(&id).await,
                _ => None,
            }
        }
    });
    // Layer 4: track the last-injected finding by a stable key (its row and which ask it is) to
    // avoid re-opening/re-clearing on unrelated re-renders. A new ask ("Ask about this finding"
    // on a row, #454) opens the panel on a fresh conversation focused on that row.
    let mut last_injected_finding = use_signal(|| Option::<String>::None);
    // Bumped whenever the conversation is cleared (a new ask, New chat, leaving the project), so
    // a reply still in flight when it happens is dropped instead of landing in the new (cleared)
    // transcript, where it would also ride as history on the next question.
    let mut generation = use_signal(|| 0u32);
    // A place of an answer that the reviewer pressed. The viewer stands beside the panel and not
    // in it, so the panel does not cut it.
    let mut place_open = use_signal(|| Option::<PressedPlace>::None);
    // The finding in scope for the current chat session. Set when a new finding is injected via
    // props; cleared when the user explicitly starts a new chat (which does not re-apply the
    // same ask: only the next click does).
    let mut active_finding: Signal<Option<FindingContext>> = use_signal(|| None);
    if let Some(ref f) = props.finding {
        if !f.rule_id.is_empty() {
            let key = injection_key(f);
            if last_injected_finding() != Some(key.clone()) {
                last_injected_finding.set(Some(key));
                open.set(true);
                turns.write().clear();
                *generation.write() += 1;
                active_finding.set(Some(f.clone()));
            }
        }
    }

    // The row's focused context (#454), read from the server by its site key whenever a new row
    // is asked about. Until it is read, nothing about the row is sent; a failed read says so.
    let focus_res = use_resource(move || {
        let asked = active_finding();
        async move {
            match asked {
                Some(f) if !f.site_key.is_empty() => Some(FocusFetch {
                    result: fetch_focused_finding(&f.project_id, &f.site_key).await,
                    site_key: f.site_key,
                    serial: f.serial,
                }),
                _ => None,
            }
        }
    });
    let focus = focus_read(
        active_finding.read().as_ref(),
        focus_res.read().as_ref().and_then(Option::as_ref),
    );
    let finding_now = with_focus(active_finding.read().clone(), &focus);

    // The ONE context the panel shows and the next message is built from (see `ChatContext`).
    let fetched_ctx = ctx_res.read().clone().flatten();
    let pulled_now = pulled_for(&fetched_ctx);
    let chat_ctx = ChatContext::assemble(
        props.project_open,
        rules_catalog.clone(),
        fetched_ctx,
        uow_res.read().clone().flatten(),
        pulled_now,
        finding_now.clone(),
    )
    .with_context_resolved(ctx_res.read().is_some());
    // The panel lists the same sources as the directory, the earlier-turns source included: the
    // turns that would ride a send now, filtered the same way (#1136).
    let chat_ctx = {
        let panel_history = scope_history(turns_to_history(&turns.read()), chat_ctx.project_id());
        let records = history_to_records(&panel_history);
        chat_ctx.with_turns(records)
    };
    // Leaving the open project (back to the projects home) ends its conversation: clear the
    // transcript and the focused finding, whatever the state of the context fetch (every switch
    // from one project to another passes through the projects home). A failed or slow fetch
    // while the project stays open clears nothing.
    let mut was_open = use_signal(|| props.project_open);
    if was_open() != props.project_open {
        if was_open() && !props.project_open {
            turns.write().clear();
            *generation.write() += 1;
            // The ask stays spent: coming back to the project does not re-open it.
            active_finding.set(None);
        }
        was_open.set(props.project_open);
    }
    let ctx_rows = chat_ctx.rows();
    let project_line = chat_ctx.project_line();
    // The focused context comes first: a row whose context is still being read, or could not be
    // read, sends nothing about it.
    let send_block = focus_block(&focus).or_else(|| chat_ctx.send_block());
    let focus_failed = focus_failure(&focus);
    // The first three rows are always visible; the rest sit behind "see more".
    const CTX_ALWAYS_ROWS: usize = 3;
    let ctx_extra_rows = ctx_rows.len().saturating_sub(CTX_ALWAYS_ROWS);
    let catalog_kd = rules_catalog.clone();
    let catalog_btn = rules_catalog;
    let project_open_kd = props.project_open;
    let project_open_btn = props.project_open;
    // The models the router may choose between (the registry's), for the question's difficulty.
    let allowed_kd: Vec<String> = models
        .as_ref()
        .map(|m| m.models.iter().map(|o| o.id.clone()).collect())
        .unwrap_or_default();
    let allowed_btn = allowed_kd.clone();
    // The model a turn uses when the router names none (never the picker's router sentinel).
    let fallback_model = default_model
        .clone()
        .unwrap_or_else(|| camerata_api_types::project::DEFAULT_MODEL.to_string());
    let block_kd = send_block.clone();
    let block_btn = send_block.clone();
    // Marks for the mounted tests that drive the panel from another screen (#454).
    let input_mark = CHAT_INPUT_MARK;
    let send_mark = CHAT_SEND_MARK;

    rsx! {
        // Floating launcher — reuses the same amber square FAB as the rest of the app.
        button {
            class: "chat-fab",
            title: "Camerata assistant (AI)",
            onclick: move |_| open.toggle(),
            if open() { "✕" } else { "💬" }
        }
        if let Some(p) = place_open() {
            crate::cockpit::CodePlaceViewer {
                repo: p.repo,
                path: p.place.path,
                line: p.place.from,
                sha: p.commit,
                project_id: p.project_id,
                on_close: move |()| place_open.set(None),
            }
        }

        if open() {
            div {
                // .chat-panel already carries position/size/dark-surface (var(--surface))/
                // border/shadow — the fixed height (not just max-height) means .chat-log's
                // flex:1 below resolves against a definite height, so it scrolls reliably
                // with no inline max-height/!important hack needed.
                class: "chat-panel",

                // ── header ──────────────────────────────────────────────────
                div {
                    class: "chat-head",
                    span { class: "chat-title", "Camerata assistant" }
                    select {
                        class: "chat-model",
                        value: "{model}",
                        onchange: move |e| {
                            let chosen = e.value();
                            // The loading placeholder (no id) is not a choice: ignore it.
                            if chosen.trim().is_empty() {
                                return;
                            }
                            model.set(chosen.clone());
                            // Mark a manual choice so the seeding effect stops re-applying
                            // the app-level value over the user's selection this session.
                            user_override.set(true);
                            // Persist the choice: while a project is open, as that project's
                            // Chat model role (#454); otherwise as the app-level chat model. Only
                            // a real registry model (never a placeholder).
                            let registry = models.clone();
                            let project = if project_open_sig() {
                                ctx_res.read().clone().flatten().map(|c| c.project.id)
                            } else {
                                None
                            };
                            spawn(async move {
                                persist_chat_choice(&app_folder(), &registry, &chosen, project.as_deref()).await;
                            });
                        },
                        // Resilient: chat_model_groups ALWAYS yields at least the current
                        // model, so this selector can never render empty/invisible (the
                        // recurring "model selector disappeared" bug). Guarded by the
                        // chat_model_groups_* unit tests.
                        for (group_label , opts) in chat_picker_groups(&models, &model()).into_iter() {
                            optgroup { label: "{group_label}",
                                for opt in opts.into_iter() {
                                    option { key: "{opt.id}", value: "{opt.id}", "{opt.label}" }
                                }
                            }
                        }
                    }
                    if !backend.is_empty() {
                        span { class: "chat-backend", "{backend}" }
                    }
                }

                // ── OpenRouter provider sub-selector (Pass 2 §5) ──────────
                // Renders nothing when the selected model isn't an OpenRouter model (the
                // component's own short-circuit). This is the PRIMARY wiring of the
                // reusable `ProviderPicker`; see its module docs for why routines.rs /
                // cockpit/scan.rs aren't wired in this pass.
                crate::provider_safety::ProviderPicker { model, models: models.clone() }

                // ── "what this assistant can see" affordance ─────────────
                // Built from the same `ChatContext` the next message is built from: it lists
                // the layers that will be sent, and says plainly when no project is open.
                div {
                    class: "chat-context",
                    div { class: "chat-context-title", "What this assistant can see:" }
                    div { class: "chat-context-project", "{project_line}" }
                    div { class: "chat-context-list",
                        for (i , row) in ctx_rows.iter().enumerate() {
                            if i < CTX_ALWAYS_ROWS || ctx_expanded() {
                                div { key: "{i}", class: "chat-context-row",
                                    span {
                                        class: if row.lit { "chat-context-dot on" } else { "chat-context-dot" },
                                        "\u{25cf}"
                                    }
                                    span { "{row.label}" }
                                }
                            }
                        }
                    }
                    if ctx_extra_rows > 0 {
                        button {
                            class: "chat-context-toggle",
                            "data-test": "chat-context-toggle",
                            aria_expanded: "{ctx_expanded()}",
                            onclick: move |_| ctx_expanded.toggle(),
                            if ctx_expanded() { "see less" } else { "see more ({ctx_extra_rows} more)" }
                        }
                    }
                    if let Some(why) = send_block.as_deref() {
                        div { class: "chat-context-blocked", "{why}" }
                    }
                }

                // ── transcript ──────────────────────────────────────────────
                div {
                    class: "chat-log",
                    if let Some(why) = focus_failed {
                        div { class: "chat-turn ai chat-focus-failed",
                            div { class: "chat-turn-text", "{why}" }
                        }
                    }
                    if focus == FocusRead::Reading {
                        div { class: "chat-turn ai",
                            div { class: "chat-turn-text dim", "{FOCUS_READING}" }
                        }
                    }
                    if turns().is_empty() {
                        p {
                            class: "chat-empty",
                            if active_finding.read().as_ref().map(|f| !f.rule_id.is_empty()).unwrap_or(false) {
                                "Ask why this finding was flagged, how to fix it, or what the rule means…"
                            } else {
                                "Ask about Camerata's internals, rules, how-to steps, or the state of any tracked story."
                            }
                        }
                    }
                    for (i, t) in turns().iter().enumerate() {
                        div {
                            key: "{i}",
                            class: if t.role == "you" { "chat-turn you" } else { "chat-turn ai" },
                            if t.role == "ai" {
                                div {
                                    class: "chat-turn-text md chat-ai-md",
                                    dangerous_inner_html: answer_html(t)
                                }
                                if let Some(at) = t.looked_at.clone() {
                                    LookedAtList { at, on_open: move |p| place_open.set(Some(p)) }
                                }
                                button {
                                    class: "chat-add-learning",
                                    title: "Add this reply to project memory",
                                    onclick: {
                                        let txt = t.text.clone();
                                        move |_| {
                                            let txt = txt.clone();
                                            spawn(async move {
                                                let ok = add_chat_learning(&txt).await;
                                                crate::toast::push_toast(
                                                    toasts,
                                                    if ok { crate::toast::ToastKind::Info } else { crate::toast::ToastKind::Error },
                                                    if ok { "Added to project memory." } else { "No active project, or the add failed." },
                                                );
                                            });
                                        }
                                    },
                                    "+ Add to learnings"
                                }
                            } else {
                                div { class: "chat-turn-text", "{t.text}" }
                            }
                        }
                    }
                    if sending() {
                        div { class: "chat-turn ai",
                            div { class: "chat-turn-text dim", "thinking…" }
                        }
                    }
                }

                // ── compose bar ─────────────────────────────────────────────
                div {
                    class: "chat-compose",
                    textarea {
                        class: "chat-input",
                        "data-test": input_mark,
                        rows: "2",
                        placeholder: "Ask anything about Camerata… (Enter to send, Shift+Enter for newline)",
                        value: "{draft}",
                        onkeydown: {
                            let catalog_kd2 = catalog_kd;
                            let allowed_kd2 = allowed_kd;
                            let fallback_kd = fallback_model.clone();
                            let finding_kd = finding_now.clone();
                            move |e: Event<KeyboardData>| {
                                if e.key() == Key::Enter && !e.modifiers().shift() {
                                    e.prevent_default();
                                    let prompt = draft().trim().to_string();
                                    // A client engagement on the CLI cannot send: the line above says why.
                                    if prompt.is_empty() || sending() || block_kd.is_some() {
                                        return;
                                    }
                                    let (mdl, picked_in_header) = camerata_ui_core::chat_router::picker_to_choice(
                                        &model(),
                                        &fallback_kd,
                                    );
                                    let allowed_send = allowed_kd2.clone();
                                    // Snapshot prior turns BEFORE appending the new user message —
                                    // the server renders history + the new prompt separately.
                                    let history = turns_to_history(&turns.read());
                                    turns.write().push(Turn { role: "you", text: prompt.clone(), summary: None, project: None, sent: Vec::new(), looked_at: None });
                                    draft.set(String::new());
                                    sending.set(true);
                                    let sent_generation = generation();
                                    let catalog_send = catalog_kd2.clone();
                                    let finding_send = finding_kd.clone();
                                    spawn(async move {
                                        // The Bombe is reserved for AI work: hold a loading guard
                                        // for the whole chat turn so the machine runs while the
                                        // assistant is thinking and stops when the reply returns.
                                        let _guard = crate::loading::LoadingGuard::new();
                                        let run = run_turn(
                                            app_folder(),
                                            project_open_kd,
                                            catalog_send,
                                            finding_send,
                                            &prompt,
                                            ModelChoice {
                                                header_model: mdl,
                                                header_override: picked_in_header,
                                                allowed_models: allowed_send,
                                            },
                                            history,
                                        )
                                        .await;
                                        sending.set(false);
                                        // Drop the reply if the conversation was cleared meanwhile.
                                        if generation() != sent_generation {
                                            return;
                                        }
                                        let reply_text = chat_reply_text(run.reply.clone());
                                        let ai_index = turns.read().len();
                                        turns.write().push(Turn { role: "ai", text: reply_text.clone(), summary: None, project: run.project(), sent: run.sent(), looked_at: run.looked_at() });
                                        // The finished turn is summarized once and the summary is
                                        // stored with it (#1136).
                                        let summary = run.summary(&prompt, &reply_text).await;
                                        if generation() == sent_generation {
                                            store_summary(&mut turns.write(), ai_index, summary);
                                        }
                                    });
                                }
                            }
                        },
                        oninput: move |e| draft.set(e.value()),
                    }
                    div {
                        class: "chat-send-col",
                        button {
                            // .chat-send:disabled already dims (opacity .5) + sets cursor:not-allowed —
                            // the old inline `opacity: if sending() {"0.5"}...` baked the literal Rust
                            // `if {} else {}` text into the CSS string (no `{}` interpolation), so it
                            // was never valid CSS and the button never visibly dimmed.
                            class: "chat-send",
                            disabled: sending() || draft().trim().is_empty() || send_block.is_some(),
                            title: send_block.unwrap_or_default(),
                            "data-test": send_mark,
                            onclick: {
                                let catalog_btn2 = catalog_btn;
                                let allowed_btn2 = allowed_btn;
                                let finding_btn = finding_now;
                                move |_| {
                                    let prompt = draft().trim().to_string();
                                    if prompt.is_empty() || sending() || block_btn.is_some() {
                                        return;
                                    }
                                    let (mdl, picked_in_header) = camerata_ui_core::chat_router::picker_to_choice(
                                        &model(),
                                        &fallback_model,
                                    );
                                    let allowed_send = allowed_btn2.clone();
                                    // Snapshot prior turns BEFORE appending the new user message —
                                    // the server renders history + the new prompt separately.
                                    let history = turns_to_history(&turns.read());
                                    turns.write().push(Turn { role: "you", text: prompt.clone(), summary: None, project: None, sent: Vec::new(), looked_at: None });
                                    draft.set(String::new());
                                    sending.set(true);
                                    let sent_generation = generation();
                                    let catalog_send = catalog_btn2.clone();
                                    let finding_send = finding_btn.clone();
                                    spawn(async move {
                                        let _guard = crate::loading::LoadingGuard::new();
                                        let run = run_turn(
                                            app_folder(),
                                            project_open_btn,
                                            catalog_send,
                                            finding_send,
                                            &prompt,
                                            ModelChoice {
                                                header_model: mdl,
                                                header_override: picked_in_header,
                                                allowed_models: allowed_send,
                                            },
                                            history,
                                        )
                                        .await;
                                        sending.set(false);
                                        // Drop the reply if the conversation was cleared meanwhile.
                                        if generation() != sent_generation {
                                            return;
                                        }
                                        let reply_text = chat_reply_text(run.reply.clone());
                                        let ai_index = turns.read().len();
                                        turns.write().push(Turn { role: "ai", text: reply_text.clone(), summary: None, project: run.project(), sent: run.sent(), looked_at: run.looked_at() });
                                        // The finished turn is summarized once and the summary is
                                        // stored with it (#1136).
                                        let summary = run.summary(&prompt, &reply_text).await;
                                        if generation() == sent_generation {
                                            store_summary(&mut turns.write(), ai_index, summary);
                                        }
                                    });
                                }
                            },
                            "Send"
                        }
                        button {
                            class: "chat-clear-btn",
                            title: "Clear conversation",
                            onclick: move |_| {
                                turns.write().clear();
                                *generation.write() += 1;
                                // The ask stays spent: only the next click on a row focuses again.
                                active_finding.set(None);
                            },
                            "New chat"
                        }
                    }
                }
            }
        }
    }
}

/// Whether the rules catalog has been loaded (non-empty).
fn rules_catalog_loaded(catalog: &str) -> bool {
    !catalog.trim().is_empty()
}

// ── unit tests — prompt assembly + grounding ─────────────────────────────────
//
// These tests cover the STATIC side of the unified prompt (text construction)
// and do NOT make live model calls. `include_str!` bakes the docs in at
// compile time, so these tests also guard that the doc files are present and
// non-empty.

#[cfg(test)]
#[path = "chat_focus_tests.rs"]
mod focus_tests;
#[cfg(test)]
mod tests_context;
#[cfg(test)]
mod tests_history_budget;
#[cfg(test)]
mod tests_learnings;
#[cfg(test)]
mod tests_look_up;
#[cfg(test)]
mod tests_prompt;
#[cfg(test)]
mod tests_refusal;
#[cfg(test)]
mod tests_removed_intents;
#[cfg(test)]
mod tests_round2;
#[cfg(test)]
pub(crate) mod tests_router;
#[cfg(test)]
mod tests_settings_fields;
#[cfg(test)]
mod tests_token_use;
#[cfg(test)]
mod tests_turn_scope;
#[cfg(test)]
mod tests_turn_summary;
