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
pub(crate) mod row_chats;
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

pub(crate) use camerata_api_types::chat_look_up::LookedAt;
use camerata_api_types::row_chat::{ChatRow, RowChatLine};
pub(crate) use row_chats::marks::{
    provide_row_chats, use_chat_door, use_chat_door_view, use_row_chat_marks, use_row_chats_of,
    words, ChatDoor, RowChatMarks,
};
use row_chats::send::{GeneralChat, RowQuestion};
#[cfg(test)]
pub(crate) use row_chats::view::mark;
use row_chats::view::{
    go_to_row, gone_block, Afresh, AfreshQuestion, RowStrip, TalkList, TalkTurns,
};
use row_chats::wire::Wanted;
use row_chats::{AskNo, Desk, Talk, TalkId};

// ── component ─────────────────────────────────────────────────────────────────

/// The `data-test` marks of the compose box, of Send and New chat, and of the way to read a row's
/// conversation again.
pub(crate) const CHAT_INPUT_MARK: &str = "chat-input";
pub(crate) const CHAT_SEND_MARK: &str = "chat-send";
pub(crate) const CHAT_NEW_MARK: &str = "chat-new";
pub(crate) const CHAT_OPEN_AGAIN_MARK: &str = "chat-open-again";

/// An answer as HTML. One that used look-ups read more of the repository, so a web address in it
/// can only be read and not pressed.
fn answer_html(text: &str, looked_at: Option<&LookedAt>) -> String {
    if looked_at.is_some_and(|l| !l.look_ups.is_empty()) {
        md_to_html_without_links(text)
    } else {
        md_to_html(text)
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

    // The general chat, which is about no row, and beside it the conversations about rows.
    let general = GeneralChat {
        turns: use_signal(Vec::new),
        sending: use_signal(|| false),
        generation: use_signal(|| 0u32),
    };
    let mut desk = use_signal(Desk::default);
    let mut draft = use_signal(String::new);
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
    // A place of an answer that the reviewer pressed. The viewer stands beside the panel and not
    // in it, so the panel does not cut it.
    let mut place_open = use_signal(|| Option::<PressedPlace>::None);
    let on_place = use_callback(move |p| place_open.set(Some(p)));
    let marks = use_row_chat_marks();
    let row_door = try_use_context::<ChatDoor>();
    use_effect(move || {
        if let Some(project) = named_id() {
            marks.open(&project);
            let typed = draft.peek().clone();
            let now = desk.write().enter_project(&project, typed.clone());
            if now != typed {
                draft.set(now);
            }
            spawn(async move { marks.read_again(&project).await });
        }
    });
    // The finding the chat is about (Layer 4): the row of the conversation on screen.
    let mut active_finding: Signal<Option<FindingContext>> = use_signal(|| None);
    // The conversation being read from disk, or why it could not be read.
    let mut opening = use_signal(|| Option::<Opening>::None);
    let mut opening_failed = use_signal(|| Option::<String>::None);
    // Counts what is opened, so the answer to an earlier one is never taken for this one.
    let mut opened = use_signal(|| 0u64);
    // The conversation a person asked to start afresh, until they say what becomes of it.
    let mut afresh = use_signal(|| Option::<TalkId>::None);
    let mut go_to = move |project: String, wanted: Wanted, finding: Option<FindingContext>| {
        *opened.write() += 1;
        let serial = *opened.peek();
        let typed = desk.write().park(draft.peek().clone());
        draft.set(typed);
        afresh.set(None);
        opening_failed.set(None);
        active_finding.set(finding.map(|f| FindingContext { serial, ..f }));
        opening.set(Some(Opening {
            serial,
            project,
            wanted,
        }));
    };
    let mut to_general = move || {
        opening.set(None);
        opening_failed.set(None);
        afresh.set(None);
        active_finding.set(None);
        let kept = desk.write().show_general(draft.peek().clone());
        draft.set(kept);
    };
    let deleted = marks.deleted_source();
    use_effect(move || {
        let Some((project, repo)) = deleted.read().clone() else {
            return;
        };
        if desk.peek().shows_repo(&project, &repo) {
            to_general();
        }
        desk.write().drop_repo(&project, &repo);
    });
    // A new ask ("Ask about this finding" on a row, #454) opens the panel on that row's own
    // conversation. The last one is kept by its row and which ask it is, so a re-render is none.
    let mut last_injected_finding = use_signal(|| Option::<String>::None);
    if let Some(ref f) = props.finding {
        if !f.rule_id.is_empty() {
            let key = injection_key(f);
            if last_injected_finding() != Some(key.clone()) {
                last_injected_finding.set(Some(key));
                open.set(true);
                if f.site_key.is_empty() {
                    general.clear();
                    active_finding.set(Some(f.clone()));
                } else {
                    let of_row = Wanted::OfRow(f.site_key.clone());
                    go_to(f.project_id.clone(), of_row, Some(f.clone()));
                }
            }
        }
    }
    let opened_res = use_resource(move || {
        let wanted = opening();
        async move {
            let wanted = wanted?;
            let read = row_chats::wire::open(&wanted.project, &wanted.wanted).await;
            Some((wanted, read))
        }
    });
    use_effect(move || {
        let Some((wanted, read)) = opened_res.read().clone().flatten() else {
            return;
        };
        if opening.peek().as_ref() != Some(&wanted) {
            return;
        }
        let read = match read {
            Ok(read) => read,
            Err(e) => {
                opening_failed.set(Some(e.message));
                return;
            }
        };
        let key = match &wanted.wanted {
            Wanted::OfRow(key) => key.clone(),
            Wanted::Chat(_) => read
                .chat
                .as_ref()
                .map(|c| c.row.key.clone())
                .unwrap_or_default(),
        };
        // A conversation opened from the list: its row is the one the latest inspection has.
        if active_finding.peek().is_none() {
            let row = read.place.row.as_ref();
            active_finding.set(row.map(|row| FindingContext {
                serial: wanted.serial,
                ..FindingContext::of_row(&wanted.project, row)
            }));
        }
        let mut held = desk.write();
        let no = match &wanted.wanted {
            Wanted::OfRow(_) => held.take_in(&wanted.project, &key, read),
            Wanted::Chat(_) => held.take_in_named(&wanted.project, &key, read),
        };
        drop(held);
        let typed = draft.peek().clone();
        let kept = desk.write().show(Some(no), typed);
        draft.set(kept);
        opening.set(None);
    });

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
    let read_on = match focus_res.read().as_ref().and_then(Option::as_ref) {
        Some(FocusFetch {
            result: Ok(read), ..
        }) => read.inspection.clone(),
        _ => String::new(),
    };
    let talk = desk.read().shown().cloned();
    let on_row = talk.is_some() || opening.read().is_some();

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
        let history = match &talk {
            Some(talk) => talk.history(),
            None if on_row => Vec::new(),
            None => turns_to_history(&general.turns.read()),
        };
        let panel_history = scope_history(history, chat_ctx.project_id());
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
            general.clear();
            // The ask stays spent: coming back to the project does not re-open it. An answer on
            // its way about a row is still kept with the row.
            // What was typed and not sent stays with its project.
            to_general();
            let project = marks.now.peek().project.clone();
            desk.write().leave_project(&project, draft.peek().clone());
            draft.set(String::new());
            marks.open("");
            if let Some(mut door) = row_door {
                door.0.set(None);
            }
        }
        was_open.set(props.project_open);
    }
    let ctx_rows = chat_ctx.rows();
    let project_line = chat_ctx.project_line();
    // The focused context comes first: a row whose context is still being read, or could not be
    // read, sends nothing about it.
    let send_block = opening_block(&opening.read(), &opening_failed.read())
        .or_else(|| talk.as_ref().and_then(gone_block))
        .or_else(|| focus_block(&focus))
        .or_else(|| chat_ctx.send_block());
    let focus_failed = focus_failure(&focus);
    // The first three rows are always visible; the rest sit behind "see more".
    const CTX_ALWAYS_ROWS: usize = 3;
    let ctx_extra_rows = ctx_rows.len().saturating_sub(CTX_ALWAYS_ROWS);
    // The models the router may choose between (the registry's), for the question's difficulty.
    let allowed_models: Vec<String> = models
        .as_ref()
        .map(|m| m.models.iter().map(|o| o.id.clone()).collect())
        .unwrap_or_default();
    // The model a turn uses when the router names none (never the picker's router sentinel).
    let fallback_model = default_model
        .clone()
        .unwrap_or_else(|| camerata_api_types::project::DEFAULT_MODEL.to_string());
    let busy = match &talk {
        Some(talk) => talk.waiting(),
        None => (general.sending)(),
    };
    // Both ways to send a question, and asking an unanswered one again. A client engagement on
    // the command line cannot send: the line above the transcript says why.
    let blocked = send_block.is_some();
    let project_open = props.project_open;
    let send = use_callback(move |again: Option<AskNo>| {
        if busy || blocked {
            return;
        }
        let talk = desk.peek().shown().cloned();
        let of_again = again.and_then(|no| talk.as_ref()?.asked.iter().find(|a| a.no == no));
        let text = match of_again {
            Some(a) => a.question.clone(),
            None => draft.peek().trim().to_string(),
        };
        if text.is_empty() {
            return;
        }
        let (header_model, header_override) =
            camerata_ui_core::chat_router::picker_to_choice(&model(), &fallback_model);
        let question = Question {
            text,
            project_open,
            catalog: rules_catalog.clone(),
            choice: ModelChoice {
                header_model,
                header_override,
                allowed_models: allowed_models.clone(),
            },
            finding: finding_now.clone(),
        };
        if again.is_none() {
            draft.set(String::new());
        }
        afresh.set(None);
        let folder = app_folder();
        match talk {
            None => spawn(general.send(folder, question)),
            Some(talk) => {
                let row = RowQuestion {
                    desk,
                    marks,
                    talk: talk.no,
                    again,
                    toasts,
                };
                spawn(row.send(folder, question, read_on.clone()))
            }
        };
    });
    // The row is started afresh: what was asked so far is deleted, or stays in the list.
    let start_afresh = use_callback(move |choice: Afresh| {
        let asked = afresh.take();
        let Some(no) = asked.filter(|_| choice != Afresh::Cancel) else {
            return;
        };
        let mut start = move || {
            let fresh = desk.write().afresh(no);
            desk.write().show(fresh, String::new());
        };
        let of = desk
            .peek()
            .talk(no)
            .map(|t| (t.project.clone(), t.id.clone()));
        match of {
            Some((project, Some(id))) if choice == Afresh::Delete => {
                spawn(async move {
                    match row_chats::wire::delete(&app_folder(), &project, &id).await {
                        Err(e) if !e.is_gone() => crate::toast::push_toast(
                            toasts,
                            crate::toast::ToastKind::Error,
                            format!("The conversation was not deleted. {}", e.message),
                        ),
                        _ => {
                            if desk.peek().shown().is_some_and(|t| t.no == no) {
                                start();
                            }
                            desk.write().drop_talk(no);
                            marks.read_again(&project).await;
                        }
                    }
                });
            }
            Some((_, None)) if choice == Afresh::Delete => {
                start();
                desk.write().drop_talk(no);
            }
            Some(_) => start(),
            None => {}
        }
    });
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

                if props.project_open {
                    TalkList {
                        marks: marks.now.read().clone(),
                        shown: talk.as_ref().and_then(|t| t.id.clone()),
                        on_open: move |line: RowChatLine| {
                            if let Some(row) = &line.place.row {
                                go_to_row(row_door, row, &line.place.node_id);
                            }
                            let project = marks.now.peek().project.clone();
                            go_to(project, Wanted::Chat(line.id), None);
                        },
                        on_general: move |()| to_general(),
                    }
                }
                if let Some(row) = strip_row(talk.as_ref(), active_finding.read().as_ref()).filter(|_| on_row) {
                    RowStrip {
                        row,
                        on_row: talk.as_ref().and_then(|t| Some((t.place.row.clone()?, t.place.node_id.clone()))).map(|(row, node)| {
                            EventHandler::new(move |()| go_to_row(row_door, &row, &node))
                        }),
                        on_general: move |()| to_general(),
                    }
                }

                // ── transcript ──────────────────────────────────────────────
                div {
                    class: "chat-log",
                    if let Some(why) = opening_failed() {
                        div { class: "chat-turn ai",
                            div { class: "chat-turn-text",
                                "The conversation about this row could not be read: {why}"
                            }
                            button {
                                class: "chat-context-toggle",
                                "data-test": CHAT_OPEN_AGAIN_MARK,
                                onclick: move |_| {
                                    let failed = opening.peek().clone();
                                    if let Some(o) = failed {
                                        let finding = active_finding.peek().clone();
                                        go_to(o.project, o.wanted, finding);
                                    }
                                },
                                "Try again"
                            }
                        }
                    }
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
                    if transcript_empty(talk.as_ref(), on_row, &general.turns.read()) {
                        p {
                            class: "chat-empty",
                            if active_finding.read().as_ref().map(|f| !f.rule_id.is_empty()).unwrap_or(false) {
                                "Ask why this finding was flagged, how to fix it, or what the rule means…"
                            } else {
                                "Ask about Camerata's internals, rules, how-to steps, or the state of any tracked story."
                            }
                        }
                    }
                    if let Some(talk) = talk.clone() {
                        TalkTurns {
                            talk,
                            blocked,
                            on_again: move |no| send.call(Some(no)),
                            on_place,
                        }
                    }
                    if !on_row {
                        for (i, t) in general.turns.read().iter().enumerate() {
                            if t.role == "ai" {
                                AiTurn {
                                    key: "{i}",
                                    text: t.text.clone(),
                                    looked_at: t.looked_at.clone(),
                                    on_place,
                                }
                            } else {
                                div { key: "{i}", class: "chat-turn you",
                                    div { class: "chat-turn-text", "{t.text}" }
                                }
                            }
                        }
                        if busy {
                            div { class: "chat-turn ai",
                                div { class: "chat-turn-text dim", "thinking…" }
                            }
                        }
                    }
                }
                if afresh().is_some() && afresh() == talk.as_ref().map(|t| t.no) {
                    AfreshQuestion { on_choice: move |choice| start_afresh.call(choice) }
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
                        onkeydown: move |e: Event<KeyboardData>| {
                            if e.key() == Key::Enter && !e.modifiers().shift() {
                                e.prevent_default();
                                send.call(None);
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
                            disabled: busy || draft().trim().is_empty() || send_block.is_some(),
                            title: send_block.unwrap_or_default(),
                            "data-test": send_mark,
                            onclick: move |_| send.call(None),
                            "Send"
                        }
                        button {
                            class: "chat-clear-btn",
                            title: "Start this conversation afresh",
                            "data-test": CHAT_NEW_MARK,
                            disabled: on_row && talk.as_ref().is_none_or(|t| t.asked.is_empty()),
                            onclick: move |_| {
                                let shown = desk.peek().shown().map(|t| t.no);
                                match shown {
                                    Some(no) => afresh.set(Some(no)),
                                    // The ask stays spent: only the next click on a row focuses
                                    // again.
                                    None => {
                                        general.clear();
                                        active_finding.set(None);
                                    }
                                }
                            },
                            "New chat"
                        }
                    }
                }
            }
        }
    }
}

/// A conversation about a row that is being read from disk.
#[derive(Clone, Debug, PartialEq)]
struct Opening {
    serial: u64,
    project: String,
    wanted: Wanted,
}

/// Why nothing can be sent while a row's conversation is being read, or could not be.
fn opening_block(opening: &Option<Opening>, failed: &Option<String>) -> Option<String> {
    opening.as_ref()?;
    Some(match failed {
        None => "Reading this row's conversation first.".to_string(),
        Some(why) => format!(
            "The conversation about this row could not be read ({why}), so nothing is sent."
        ),
    })
}

/// The row the strip names: the conversation's, or the one asked about while it is being read.
fn strip_row(talk: Option<&Talk>, finding: Option<&FindingContext>) -> Option<ChatRow> {
    if let Some(talk) = talk {
        return Some(talk.row.clone());
    }
    finding.map(|f| ChatRow {
        key: f.site_key.clone(),
        rule_id: f.rule_id.clone(),
        severity: f.severity.clone(),
        repo: f.repo.clone(),
        path: f.path.clone(),
        line: f.line,
        places: None,
    })
}

fn transcript_empty(talk: Option<&Talk>, on_row: bool, general: &[Turn]) -> bool {
    match talk {
        Some(talk) => talk.asked.is_empty(),
        None => !on_row && general.is_empty(),
    }
}

/// An answer, with what was looked at for it and the way to keep it as a learning of the project.
#[component]
pub(crate) fn AiTurn(
    text: String,
    looked_at: Option<LookedAt>,
    on_place: Callback<PressedPlace>,
) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    rsx! {
        div { class: "chat-turn ai",
            div {
                class: "chat-turn-text md chat-ai-md",
                dangerous_inner_html: answer_html(&text, looked_at.as_ref())
            }
            if let Some(at) = &looked_at {
                LookedAtList { at: at.clone(), on_open: on_place }
            }
            button {
                class: "chat-add-learning",
                title: "Add this reply to project memory",
                onclick: move |_| {
                    let text = text.clone();
                    spawn(async move {
                        let ok = add_chat_learning(&text).await;
                        crate::toast::push_toast(
                            toasts,
                            if ok { crate::toast::ToastKind::Info } else { crate::toast::ToastKind::Error },
                            if ok { "Added to project memory." } else { "No active project, or the add failed." },
                        );
                    });
                },
                "+ Add to learnings"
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
