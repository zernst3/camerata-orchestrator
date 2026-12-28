use super::*;

// ── The host ─────────────────────────────────────────────────────────────────────────────

/// The stack's host at the results root. Renders nothing until the Queue has registered a link
/// and opened a stack; then it mounts [`StackHost`] on that opening, keyed by its id.
#[component]
pub(in crate::cockpit) fn StackRoot() -> Element {
    let slot = try_use_context::<StackSlot>();
    let Some(link) = slot.and_then(|s| s.0.read().clone()) else {
        return rsx! {};
    };
    let Some(open) = link.open.read().clone() else {
        return rsx! {};
    };
    rsx! { StackHost { key: "{open.id}", link, open } }
}

/// The signals and the I/O. It makes no judgment: every key and every checkbox is a function of
/// `camerata_ui_core::stack`, and every decision is the Queue's `on_dispose`.
#[component]
fn StackHost(link: StackLink, open: StackOpen) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let cache = try_use_context::<Signal<ViewerCache>>();
    // The link's Copy parts, taken out so the closures below can each own them.
    let dispositions_sig = link.dispositions;
    // A signal only so the closures below stay `Copy` (an `Arc` captured by value would not be).
    let all_findings = use_signal(|| link.all_findings.clone());
    let on_dispose_cb = link.on_dispose;
    let on_open_viewer = link.on_open_viewer;
    let on_close_cb = link.on_close;
    let mut state = use_signal({
        let open = open;
        move || {
            StackState::new(
                open.label.clone(),
                open.rows.clone(),
                open.anchor.as_deref(),
            )
        }
    });
    let mut prompt = use_signal(|| Option::<ToolbarReasonPrompt>::None);
    let mut reason = use_signal(String::new);
    // One reason for all the checked cards: it stays for exactly those when the prompt, the stack
    // or the page goes.
    let texts = crate::cockpit::kept_texts::use_texts(&link.project_id);
    let mut windows = use_signal(HashMap::<String, PaneContext>::new);
    // The pages whose code has been asked for, so a page visited twice is asked once.
    let mut asked = use_signal(HashSet::<usize>::new);
    // Where the code for the page on screen stands.
    let mut loaded = use_signal(|| CodeLoad::Pending);
    // THE GATE for every mouse door: the same focus the key handler reads. While the reason
    // prompt is open its row set is a snapshot the heading has promised; a click that moved the
    // cursor, turned the page or decided other rows would make it a lie.
    let armed = move || stack_keys_armed(stack_focus(prompt.peek().is_some()));

    // The keyboard starts in the stack, and the anchor card is brought into view.
    use_effect(move || {
        focus_element(STACK_ID);
        if state.peek().cursor() > 0 {
            follow_selected(SELECTED_CARD);
        }
    });

    // ONE batch request per page the stack shows (at most STACK_PAGE items, the endpoint's cap).
    // A memo, so the request re-runs when the page changes and not on every checkbox.
    let page = use_memo(move || state.read().page());
    let project = Some(link.project_id.clone()).filter(|p| !p.is_empty());
    let shas = link.shas.clone();
    let _fetch = use_resource(move || {
        let page = page();
        let project = project.clone();
        let shas = shas.clone();
        async move {
            let targets: Vec<ContextTarget> = state
                .peek()
                .page_rows()
                .iter()
                .filter_map(|f| {
                    ContextTarget::for_finding(f, shas.get(&f.repo).map(String::as_str))
                })
                .collect();
            let total = state.peek().page_rows().len();
            // Marked AFTER the request, and only when the server answered: a page left before
            // its answer came (which cancels this resource), or one the server never answered,
            // is asked for again when the curator returns to it.
            let mut unanswered = false;
            if !asked.peek().contains(&page) {
                let got =
                    super::super::pane_context::load_windows(cache, &targets, project.as_deref())
                        .await;
                windows.write().extend(got.found);
                if got.answered {
                    asked.write().insert(page);
                } else {
                    unanswered = true;
                }
            }
            let have = {
                let w = windows.peek();
                state
                    .peek()
                    .page_rows()
                    .iter()
                    .filter(|f| w.contains_key(&finding_key(f)))
                    .count()
            };
            loaded.set(if unanswered {
                CodeLoad::Failed
            } else {
                CodeLoad::Done { shown: have, total }
            });
        }
    });

    let decide = move |decided: TriageState, why: String| -> bool {
        if !armed() {
            return false;
        }
        let rows = state.peek().checked_rows(&dispositions_sig.peek());
        if rows.is_empty() {
            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, NONE_CHECKED_NOTE);
            return false;
        }
        on_dispose_cb.call((rows, decided, why))
    };
    let mut begin_prompt = move |decided: TriageState| {
        if !armed() {
            return;
        }
        let rows = state.peek().checked_rows(&dispositions_sig.peek());
        if rows.is_empty() {
            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, NONE_CHECKED_NOTE);
            return;
        }
        // The row set is snapshotted when the prompt opens, never re-read at commit time: the
        // heading promises a number, and the commit moves those rows.
        //
        // Decision memory (B.5): the field opens holding the reason this draft already gave for
        // these cards' shapes, but only when EVERY checked card is offered the same one; any
        // card without a prior, or with a different one, leaves it empty. It is a starting text:
        // nothing is decided until the reviewer presses Enter, and what is stored is what the
        // field holds then.
        let filled_in = shared_prefill(
            &rows,
            &all_findings.peek(),
            &dispositions_sig.peek(),
            decided,
        );
        let asked = ToolbarReasonPrompt {
            state: decided,
            rows,
        };
        reason.set(texts.reason_or(&text_of(&asked), filled_in));
        prompt.set(Some(asked));
    };
    let mut toggle_cursor = move || {
        if !armed() {
            return;
        }
        let d = dispositions_sig.peek().clone();
        state.write().toggle_cursor(&d);
    };
    let open_cursor = move || {
        if !armed() {
            return;
        }
        if let Some(key) = state.peek().cursor_key() {
            on_open_viewer.call(key);
        }
    };
    let mut turn_page = move |dir: FocusMove| {
        if !armed() {
            return;
        }
        if state.write().turn_page(dir) {
            loaded.set(CodeLoad::Pending);
            dioxus::document::eval("var l=document.querySelector('.sk-list');if(l)l.scrollTop=0;");
        }
    };
    let close = move || on_close_cb.call(state.peek().cursor_key());

    let on_key = Callback::new(move |(key, mods): (String, KeyMods)| {
        let focus = stack_focus(prompt.peek().is_some());
        use camerata_ui_core::stack::StackCommand as C;
        match stack_command(focus, &key, mods) {
            Some(C::Close) => close(),
            Some(C::Move(dir)) => {
                state.write().move_cursor(dir);
                follow_selected(SELECTED_CARD);
            }
            Some(C::Toggle) => toggle_cursor(),
            Some(C::Open) => open_cursor(),
            Some(C::Dispose(s)) => {
                decide(s, String::new());
            }
            Some(C::PromptFor(s)) => begin_prompt(s),
            Some(C::Page(dir)) => turn_page(dir),
            None => {}
        }
    });
    let on_commit = Callback::new(move |()| {
        let Some(p) = prompt.peek().clone() else {
            return;
        };
        let landed = on_dispose_cb.call((p.rows, p.state, reason.peek().clone()));
        // A refusal (a blank reason) leaves the prompt OPEN with what was typed, and the Queue's
        // own refusal toast has said why.
        if landed {
            prompt.set(None);
            reason.set(String::new());
            focus_element(STACK_ID);
        }
    });
    let close_prompt = Callback::new(move |how: Closed| {
        let of = prompt.peek().as_ref().map(text_of);
        texts.closed(how, of);
        prompt.set(None);
        reason.set(String::new());
        focus_element(STACK_ID);
    });

    let dispositions = dispositions_sig.read().clone();
    let cards = card_views(&state.read(), &dispositions, &windows.read());
    let (label, summary, page_note, paged) = {
        let s = state.read();
        (
            s.label().to_string(),
            s.summary(&dispositions),
            s.page_note(),
            s.is_paged(),
        )
    };
    let focus = stack_focus(prompt.read().is_some());
    rsx! {
        StackView {
            label,
            summary,
            page_note,
            code_note: context_note(loaded()),
            paged,
            cards,
            focus,
            prompt: prompt(),
            reason: reason(),
            undo_entry: link.undo_entry,
            now_ms: link.now_ms,
            on_key,
            on_toggle: Callback::new(move |i: usize| {
                if !armed() {
                    return;
                }
                let key = state.peek().page_rows().get(i).map(finding_key);
                if let Some(key) = key {
                    state.write().focus_key(&key);
                    toggle_cursor();
                }
            }),
            on_focus_card: Callback::new(move |i: usize| {
                // Also keeps the reason field's focus: this call would take it.
                if !armed() {
                    return;
                }
                let key = state.peek().page_rows().get(i).map(finding_key);
                if let Some(key) = key {
                    state.write().focus_key(&key);
                }
                focus_element(STACK_ID);
            }),
            on_open: Callback::new(move |_: usize| open_cursor()),
            on_dispose: Callback::new(move |s: TriageState| {
                if s.requires_reason() {
                    begin_prompt(s);
                } else {
                    decide(s, String::new());
                }
            }),
            on_page: Callback::new(move |dir: FocusMove| turn_page(dir)),
            on_close: Callback::new(move |()| close()),
            on_undo: link.on_undo,
            on_reason: Callback::new(move |r: String| {
                if let Some(p) = prompt.peek().as_ref() {
                    texts.note(text_of(p), HalfTyped::reason(r.clone()), &place_of(p));
                }
                reason.set(r);
            }),
            on_commit,
            on_cancel: move |()| close_prompt.call(Closed::ByCancel),
            on_prompt_esc: move |()| close_prompt.call(Closed::ByEsc),
        }
    }
}

/// What the reason of `prompt` is for: its cards, and the decision.
fn text_of(prompt: &ToolbarReasonPrompt) -> TextOf {
    TextOf::decisions(prompt.rows.iter().map(finding_key), prompt.state, false)
}

/// Where that is, in words.
fn place_of(prompt: &ToolbarReasonPrompt) -> String {
    let first = prompt.rows.first();
    let first = first.map_or_else(String::new, |f| format!("{}:{}", f.path, f.line));
    match prompt.rows.len() {
        0 | 1 => first,
        n => format!("{first} and {} more", n - 1),
    }
}
