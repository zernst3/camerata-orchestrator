use super::*;
use camerata_ui_core::console_nav::Layer;

// ── The view ─────────────────────────────────────────────────────────────────────────────

/// The stack, props only.
#[component]
#[allow(clippy::too_many_arguments)]
pub(in crate::cockpit) fn StackView(
    /// The group's header line.
    label: String,
    /// "30 cards on screen, 29 checked".
    summary: String,
    /// Said when the group is bigger than a page.
    #[props(default)]
    page_note: Option<String>,
    /// Said when some cards could not get their code.
    #[props(default)]
    code_note: Option<String>,
    /// Whether the group is paged (the page buttons show).
    #[props(default)]
    paged: bool,
    cards: Vec<StackCardView>,
    /// Where keyboard focus is (a reason prompt owns the keyboard while it is open).
    focus: StackFocus,
    /// The reason prompt, when one is raised.
    #[props(default)]
    prompt: Option<ToolbarReasonPrompt>,
    #[props(default)] reason: String,
    undo_entry: Signal<Option<UndoEntry>>,
    now_ms: Signal<u64>,
    /// Every keydown on the panel, as `(key, modifiers)`. The host runs it through
    /// [`stack_command`]; this component never decides what a key means.
    on_key: Callback<(String, KeyMods)>,
    /// A click on a card's checkbox.
    on_toggle: Callback<usize>,
    /// A click on a card, to put the cursor there.
    on_focus_card: Callback<usize>,
    /// "Open in viewer" on a card.
    on_open: Callback<usize>,
    /// A disposition chosen with the MOUSE: the keys are an accelerator, not the only door.
    on_dispose: Callback<TriageState>,
    on_page: Callback<FocusMove>,
    on_close: Callback<()>,
    on_undo: Callback<()>,
    on_reason: Callback<String>,
    on_commit: Callback<()>,
    on_cancel: Callback<()>,
    /// Esc in the reason field: the prompt closes and keeps its text.
    #[props(default)]
    on_prompt_esc: Callback<()>,
) -> Element {
    let strip = key_strip();
    // One derivation for the keys, the claim test above and every mouse door: while a reason
    // prompt owns the keyboard, the controls that act on cards are disabled (and the host's
    // handlers refuse too, since a disabled button is only a hint to the browser).
    let armed = stack_keys_armed(focus);
    rsx! {
        div {
            class: "rule-modal-overlay cv-overlay sk-overlay",
            // A review surface: keys and clicks here are the reviewer's, and count for the timer.
            "data-review-surface": "true",
            div {
                id: "{STACK_ID}",
                class: "cv-panel sk-panel",
                tabindex: "0",
                "data-stack-label": "{label}",
                onkeydown: move |e: KeyboardEvent| {
                    let m = e.modifiers();
                    let mods = KeyMods {
                        ctrl: m.contains(Modifiers::CONTROL),
                        alt: m.contains(Modifiers::ALT),
                        meta: m.contains(Modifiers::META),
                        shift: m.contains(Modifiers::SHIFT),
                    };
                    let key = e.key().to_string();
                    // Swallow only the presses the stack claims, so Tab still tabs and Cmd-C
                    // still copies a snippet. The claim test is `stack_command` itself, the
                    // call the host makes.
                    let command = stack_command(focus, &key, mods);
                    if command.is_some() {
                        e.prevent_default();
                        e.stop_propagation();
                    }
                    if is_held_to_decide(&e, command.is_some_and(|c| c.decides())) {
                        return;
                    }
                    on_key.call((key, mods));
                },
                crate::cockpit::esc::EscLayer { kind: Layer::StackedView, on_close }
                div { class: "cv-head sk-head",
                    span { class: "cv-path sk-label", "{label}" }
                    span { class: "cv-pos sk-summary", "{summary}" }
                    if paged {
                        button {
                            class: "btn-edit-sm sk-page-prev",
                            id: STACK_PREV_ID,
                            disabled: !armed,
                            title: "Previous page of cards (<).",
                            onclick: move |_| on_page.call(FocusMove::Up),
                            "Previous page"
                        }
                        button {
                            class: "btn-edit-sm sk-page-next",
                            id: STACK_NEXT_ID,
                            disabled: !armed,
                            title: "Next page of cards (>).",
                            onclick: move |_| on_page.call(FocusMove::Down),
                            "Next page"
                        }
                    }
                    // The review timer's control (internal), the same component the strip draws.
                    super::super::review::OverlayTimerControl {
                        id: "camerata-review-timer-toggle-stack",
                        return_focus: STACK_ID,
                        focus_back: prompt.is_none(),
                    }
                    button {
                        class: "btn-edit-sm cv-close",
                        title: "Close the stack and go back to where it was opened from (Esc).",
                        onclick: move |_| on_close.call(()),
                        "Close"
                    }
                }
                if let Some(note) = page_note {
                    div { class: "cv-banner cv-banner-amber sk-page-note", "{note}" }
                }
                if let Some(note) = code_note {
                    div { class: "cv-banner cv-banner-muted sk-code-note", "{note}" }
                }
                div { class: "sk-actions",
                    button {
                        class: "btn-run sk-act-confirm",
                        id: STACK_CONFIRM_ID,
                        disabled: !armed,
                        title: "Confirm every checked card (C). No reason required.",
                        onclick: move |_| on_dispose.call(TriageState::Confirmed),
                        "Confirm checked"
                    }
                    button {
                        class: "btn-run sk-act-debt",
                        id: STACK_DEBT_ID,
                        disabled: !armed,
                        title: "Save every checked card as tech debt (T).",
                        onclick: move |_| on_dispose.call(TriageState::TechDebt),
                        "Tech debt"
                    }
                    button {
                        class: "btn-restart sk-act-ignore",
                        id: STACK_IGNORE_ID,
                        disabled: !armed,
                        title: "Ignore every checked card, with one reason for all of them (I).",
                        onclick: move |_| on_dispose.call(TriageState::Ignored),
                        "Ignore with reason"
                    }
                    button {
                        class: "btn-restart sk-act-fp",
                        id: STACK_FP_ID,
                        disabled: !armed,
                        title: "Mark every checked card a false positive, with one reason for all of them (F).",
                        onclick: move |_| on_dispose.call(TriageState::FalsePositive),
                        "False positive with reason"
                    }
                }
                div { class: "sk-list",
                    for (i, c) in cards.iter().enumerate() {
                        div {
                            key: "{c.key}",
                            class: if c.focused { "sk-card sk-card-sel" } else { "sk-card" },
                            "data-finding-key": "{c.key}",
                            "data-checked": "{c.checked}",
                            onclick: move |_| on_focus_card.call(i),
                            div { class: "sk-card-head",
                                span {
                                    class: if c.checked { "sk-check sk-check-on" } else { "sk-check" },
                                    "data-disabled": "{!armed}",
                                    role: "checkbox",
                                    "aria-checked": "{c.checked}",
                                    title: "Check or uncheck this card (Space when it is focused).",
                                    onclick: move |e| {
                                        e.stop_propagation();
                                        on_focus_card.call(i);
                                        on_toggle.call(i);
                                    },
                                }
                                span {
                                    class: "sk-dot cv-sev-{c.severity_class}",
                                    title: "severity {c.severity}",
                                }
                                span { class: "sk-loc", "{c.location}" }
                                span {
                                    class: "rule-modal-tag sk-status",
                                    title: "{c.status_title}",
                                    "{c.status}"
                                }
                                button {
                                    class: "btn-edit-sm sk-open",
                                    disabled: !armed,
                                    title: "Open this finding in the code viewer (Enter on the focused card).",
                                    onclick: move |e| {
                                        e.stop_propagation();
                                        on_focus_card.call(i);
                                        on_open.call(i);
                                    },
                                    "Code"
                                }
                                // #454: ask the chat about this card's row.
                                crate::cockpit::ask::AskButton { target: c.ask.clone() }
                            }
                            if let Some(w) = c.window.clone() {
                                pre { class: "finding-ctx-pre sk-ctx", "data-stack-context": "ok",
                                    {context_rows(&w)}
                                }
                            } else {
                                pre { class: "pane-snippet sk-snippet", "{c.snippet}" }
                            }
                        }
                    }
                }
                if let Some(p) = prompt {
                    QueueReasonPrompt {
                        prompt: p,
                        reason,
                        on_reason,
                        on_commit,
                        on_cancel,
                        on_esc: on_prompt_esc,
                        input_id: STACK_REASON_ID.to_string(),
                    }
                }
                ViewerUndoBar { undo_entry, now_ms, on_undo, button_id: STACK_UNDO_ID.to_string() }
                div { class: if armed { "cv-keys armed" } else { "cv-keys" }, "{strip}" }
            }
        }
    }
}
