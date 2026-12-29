use super::*;
use camerata_ui_core::console_nav::Layer;

/// THE CODE VIEWER, props-only. See the module docs.
#[component]
#[allow(clippy::too_many_arguments)]
pub(in crate::cockpit) fn CodeViewer(
    /// The finding the cursor is on.
    finding: ViewerFinding,
    /// Its key, for the `data-finding-key` attribute the one-cursor test reads.
    finding_key: String,
    file: FileStateView,
    /// The finding's own enclosing block, which the band marks. It is NOT read from `file`: a
    /// cached or paged answer carries the block of some other line.
    #[props(default)]
    block: Option<BlockView>,
    /// One marker per cited line in this file.
    #[props(default)]
    marks: Vec<GutterMark>,
    /// "finding K of M in this file".
    #[props(default)]
    position: (usize, usize),
    #[props(default)] scroll_top: f64,
    #[props(default = DEFAULT_VIEWPORT_PX)] viewport_px: f64,
    #[props(default)] line_cursor: Option<usize>,
    /// The path of a reference being shown, when it is not the finding's own file. The finding's
    /// line and band are then not drawn: they belong to another file.
    #[props(default)]
    viewing: Option<String>,
    /// The go-to-line field, when open.
    #[props(default)]
    goto: Option<String>,
    #[props(default)] goto_error: Option<String>,
    /// The in-file search: the field while it is open, the highlights after it closes.
    #[props(default)]
    search: Option<SearchProps>,
    /// The symbol prompt, when open.
    #[props(default)]
    symbol_prompt: Option<SymbolPromptProps>,
    /// The references list, when open.
    #[props(default)]
    refs: Option<RefsProps>,
    /// The popover, when it is showing (hovered or pinned).
    #[props(default)]
    popover: Option<PopoverView>,
    /// The line the hovered popover is about, so the card can hold itself open.
    #[props(default)]
    popover_line: Option<usize>,
    #[props(default)] pinned: bool,
    /// The Rule Hub is open above the viewer: the viewer's keys are off.
    #[props(default)]
    hub_open: bool,
    /// The disposition whose reason is being collected.
    #[props(default)]
    prompt: Option<TriageState>,
    #[props(default)] prompt_reason: String,
    /// The one-line message in the status strip.
    #[props(default)]
    status: Option<String>,
    #[props(default)] help: bool,
    #[props(default)] on_key: Callback<(String, KeyMods)>,
    #[props(default)] on_close: Callback<()>,
    /// `(scrollTop, clientHeight)` from the scroll container.
    #[props(default)]
    on_scroll: Callback<(f64, f64)>,
    #[props(default)] on_scroll_ready: Callback<()>,
    #[props(default)] on_goto_input: Callback<String>,
    #[props(default)] on_goto_commit: Callback<()>,
    #[props(default)] on_goto_cancel: Callback<()>,
    #[props(default)] on_search_input: Callback<String>,
    #[props(default)] on_search_key: Callback<SearchKey>,
    #[props(default)] on_symbol_input: Callback<String>,
    #[props(default)] on_symbol_commit: Callback<()>,
    #[props(default)] on_symbol_cancel: Callback<()>,
    #[props(default)] on_ref_pick: Callback<usize>,
    /// The mouse is over the finding's line or a gutter dot (`Some(line)`), or left it.
    #[props(default)]
    on_hover: Callback<Option<usize>>,
    /// A rule id in the popover was clicked: open the Rule Hub on it.
    #[props(default)]
    on_popover_hub: Callback<String>,
    /// A related finding in the popover was clicked.
    #[props(default)]
    on_popover_goto: Callback<String>,
    #[props(default)] on_prompt_reason: Callback<String>,
    #[props(default)] on_prompt_commit: Callback<()>,
    #[props(default)] on_prompt_cancel: Callback<()>,
    /// Esc in the reason prompt: it closes and keeps its text.
    #[props(default)]
    on_prompt_esc: Callback<()>,
    #[props(default)] on_mark: Callback<String>,
    #[props(default)] on_line: Callback<usize>,
    #[props(default)] on_open_modal: Callback<()>,
    /// The live undo bar, supplied by a component that owns the 250 ms ticker, so the ticker
    /// re-renders that bar and not the viewer.
    children: Element,
) -> Element {
    let focus = viewer_focus(OpenSurfaces {
        reason_prompt: prompt.is_some(),
        goto: goto.is_some(),
        search: search.as_ref().is_some_and(|s| s.field_open),
        symbol_prompt: symbol_prompt.is_some(),
        refs_list: refs.is_some(),
        rule_hub: hub_open,
    });
    let armed = viewer_keys_armed(focus);
    let code_keys = viewer_code_keys_armed(focus);
    let dom_finding_key = dom_key(&finding_key);
    let shown_path = viewing.clone().unwrap_or_else(|| finding.path.clone());
    let own_file = viewing.is_none();

    let loaded = match &file {
        FileStateView::Loaded(v) => Some(Arc::clone(v)),
        _ => None,
    };
    let outcome = loaded.as_ref().map(|v| v.outcome());
    let banner = loaded.as_ref().and_then(|v| v.banner());
    let total = loaded.as_ref().map_or(0, |v| v.total());
    let revision = match loaded.as_deref() {
        Some(v) if v.source == "working_tree" => "working tree".to_string(),
        Some(v) => v
            .short_commit()
            .map_or_else(|| finding.sha7.clone(), str::to_string),
        None => finding.sha7.clone(),
    };
    let shows_code = matches!(outcome, Some(SourceOutcome::Code));
    let here = line_cursor.unwrap_or(finding.line);
    let hit = own_file.then_some(finding.line);
    // The stored evidence line and the way to the finding's enclosing block belong to the
    // finding's own file; under a reference to another file they would describe the wrong code.
    let floor = own_file.then_some(finding.snippet.as_str());
    let search_open = search.as_ref().filter(|s| s.field_open).cloned();
    let highlights = search.filter(|s| !s.needle.is_empty());

    // Esc with the focus outside the viewer does what it does inside.
    let esc = Callback::new(move |()| on_key.call(("Escape".to_string(), KeyMods::none())));

    rsx! {
        div {
            class: "rule-modal-overlay cv-overlay",
            // A review surface: keys and clicks here are the reviewer's, and count for the timer.
            "data-review-surface": "true",
            onclick: move |_| on_close.call(()),
            div {
                class: "cv-panel",
                id: VIEWER_ID,
                tabindex: "0",
                "data-finding-key": "{dom_finding_key}",
                style: "--code-line-h:{CODE_LINE_H_PX}px;",
                onclick: move |e: MouseEvent| e.stop_propagation(),
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                onkeydown: move |e: KeyboardEvent| {
                    let mods = key_mods(&e);
                    let key = e.key().to_string();
                    // Swallow only the presses the viewer claims, so Tab still tabs and
                    // Cmd-C still copies code. The claim test is `viewer_command` itself.
                    let command = viewer_command(focus, &key, mods);
                    if command.is_some() {
                        e.prevent_default();
                        e.stop_propagation();
                    }
                    if is_held_to_decide(&e, command.is_some_and(|c| c.decides())) {
                        return;
                    }
                    on_key.call((key, mods));
                },
                crate::cockpit::esc::EscLayer { kind: Layer::CodeViewer, on_close: esc }
                div { class: "cv-head",
                    span { class: "cv-repo", "{finding.repo}" }
                    if !revision.is_empty() {
                        span { class: "cv-rev", "@ {revision}" }
                    }
                    span { class: "cv-path", "{shown_path}" }
                    if !own_file {
                        span {
                            class: "cv-refchip",
                            title: "This is a reference, not a finding. Backspace goes back.",
                            "reference"
                        }
                    }
                    if shows_code {
                        span { class: "cv-sep", "\u{b7}" }
                        span { class: "cv-pos", "{line_label(here, total)}" }
                    }
                    if own_file && position.1 > 0 && position.0 > 0 {
                        span { class: "cv-sep", "\u{b7}" }
                        span { class: "cv-pos", "finding {position.0} of {position.1} in this file" }
                    }
                    span { class: "cv-rule {severity_class(&finding.severity)}", "{finding.rule_id}" }
                    // The review timer's control (internal), the same component the strip draws.
                    super::super::review::OverlayTimerControl {
                        id: "camerata-review-timer-toggle-viewer",
                        return_focus: VIEWER_ID,
                        focus_back: prompt.is_none(),
                    }
                    button {
                        class: "rule-modal-close cv-close",
                        title: "Close (Esc)",
                        onclick: move |_| on_close.call(()),
                        "\u{2715}"
                    }
                }
                if let Some(b) = banner {
                    div {
                        class: if b.kind == BannerKind::Amber { "cv-banner cv-banner-amber" } else { "cv-banner cv-banner-muted" },
                        "{b.text}"
                    }
                }
                if finding.sha_conflict && shows_code {
                    div { class: "cv-banner cv-banner-amber", "{SHA_CONFLICT_NOTE}" }
                }
                if let Some(s) = status {
                    div { class: "cv-status", "{s}" }
                }
                if let Some(s) = search_open {
                    div { class: "cv-search",
                        crate::cockpit::esc::EscLayer { on_close: move |()| on_search_key.call(SearchKey::Close) }
                        label { class: "rule-modal-label", "Find" }
                        input {
                            class: "input cv-search-input",
                            r#type: "text",
                            placeholder: "search this file",
                            value: "{s.needle}",
                            onmounted: move |e| {
                                spawn(async move {
                                    let _ = e.set_focus(true).await;
                                });
                            },
                            oninput: move |e| on_search_input.call(e.value()),
                            onkeydown: move |e: KeyboardEvent| {
                                // The field owns its keys; only Enter, Shift+Enter and Esc mean
                                // anything, and nothing typed here reaches the viewer.
                                e.stop_propagation();
                                let shift = e.modifiers().contains(Modifiers::SHIFT);
                                if let Some(k) = search_key(&e.key().to_string(), shift) {
                                    e.prevent_default();
                                    on_search_key.call(k);
                                }
                            },
                        }
                        span { class: "cv-search-status", "{s.status}" }
                    }
                }
                div { class: "cv-main",
                    match (&file, &outcome) {
                        (FileStateView::Loading, _) => rsx! {
                            div { class: "cv-note", "Loading {shown_path}\u{2026}" }
                        },
                        (FileStateView::Failed, _) => rsx! {
                            {note_body("The server did not answer. The file could not be loaded.", floor, false, on_open_modal)}
                        },
                        (FileStateView::Loaded(v), Some(SourceOutcome::Code)) => rsx! {
                            {code_body(v, &shown_path, &finding.severity, hit, block.as_ref(), &marks, scroll_top, viewport_px, line_cursor, highlights.as_ref(), on_scroll, on_scroll_ready, on_mark, on_line, on_hover)}
                        },
                        // Deleted source: the message and NO code, not even the stored line.
                        (_, Some(SourceOutcome::SourceDeleted(text))) => rsx! {
                            {note_body(text, None, false, on_open_modal)}
                        },
                        (_, Some(SourceOutcome::TooLarge(text))) => rsx! {
                            {note_body(text, floor, own_file, on_open_modal)}
                        },
                        (_, Some(SourceOutcome::NotUtf8(text)))
                        | (_, Some(SourceOutcome::FileMissing(text)))
                        | (_, Some(SourceOutcome::RepoUnlinked(text)))
                        | (_, Some(SourceOutcome::Unavailable(text))) => rsx! {
                            {note_body(text, floor, false, on_open_modal)}
                        },
                        _ => rsx! {},
                    }
                    if let Some(r) = refs {
                        crate::cockpit::esc::EscLayer { on_close: esc }
                        {refs_panel(&r, on_ref_pick)}
                    }
                    if let Some(p) = popover {
                        {popover_card(&p, pinned, popover_line, on_hover, on_popover_hub, on_popover_goto)}
                    }
                }
                if help {
                    div { class: "cv-help",
                        crate::cockpit::esc::EscLayer { on_close: esc }
                        p { class: "rule-modal-label", "Keys" }
                        table {
                            for row in KEY_ROWS.iter() {
                                tr { key: "{row.label}",
                                    td { class: "cv-help-keys", "{row.label}" }
                                    td { "{row.action}" }
                                }
                            }
                        }
                    }
                }
                {children}
                if let Some(state) = prompt {
                    div { class: "pane-reason-prompt cv-prompt",
                        crate::cockpit::esc::EscLayer { kind: Layer::Prompt, on_close: on_prompt_esc }
                        label { class: "rule-modal-label",
                            "Reason for \u{201c}{state.label()}\u{201d} (required)"
                        }
                        textarea {
                            "data-control": PROMPT_REASON,
                            class: "addressee-input pane-reason-input",
                            rows: "2",
                            placeholder: "why (the export reads this)",
                            value: "{prompt_reason}",
                            onmounted: move |e| {
                                spawn(async move {
                                    let _ = e.set_focus(true).await;
                                });
                            },
                            oninput: move |e| on_prompt_reason.call(e.value()),
                            onkeydown: move |e: KeyboardEvent| {
                                // The prompt owns its keys. Nothing typed here reaches the
                                // viewer's handler, and `viewer_command` refuses them anyway.
                                e.stop_propagation();
                                match e.key() {
                                    Key::Escape => on_prompt_esc.call(()),
                                    Key::Enter if !e.modifiers().contains(Modifiers::SHIFT) => {
                                        e.prevent_default();
                                        on_prompt_commit.call(());
                                    }
                                    _ => {}
                                }
                            },
                        }
                        div { class: "pane-prompt-actions",
                            button {
                                "data-control": PROMPT_COMMIT,
                                class: "btn-run",
                                onclick: move |_| on_prompt_commit.call(()),
                                "Commit \u{2192}"
                            }
                            button {
                                class: "btn-edit-sm",
                                onclick: move |_| on_prompt_cancel.call(()),
                                "Cancel"
                            }
                        }
                    }
                }
                if let Some(p) = symbol_prompt {
                    div { class: "cv-goto cv-symbol",
                        crate::cockpit::esc::EscLayer { on_close: on_symbol_cancel }
                        label { class: "rule-modal-label", "Where is this symbol used?" }
                        input {
                            class: "input cv-goto-input cv-symbol-input",
                            r#type: "text",
                            placeholder: "symbol",
                            value: "{p.text}",
                            onmounted: move |e| {
                                spawn(async move {
                                    let _ = e.set_focus(true).await;
                                });
                            },
                            oninput: move |e| on_symbol_input.call(e.value()),
                            onkeydown: move |e: KeyboardEvent| {
                                e.stop_propagation();
                                match e.key() {
                                    Key::Escape => on_symbol_cancel.call(()),
                                    Key::Enter => {
                                        e.prevent_default();
                                        on_symbol_commit.call(());
                                    }
                                    _ => {}
                                }
                            },
                        }
                        if let Some(err) = p.error.clone() {
                            span { class: "cv-goto-error", "{err}" }
                        }
                    }
                }
                if let Some(text) = goto {
                    div { class: "cv-goto",
                        crate::cockpit::esc::EscLayer { on_close: on_goto_cancel }
                        label { class: "rule-modal-label", "Go to line" }
                        input {
                            class: "input cv-goto-input",
                            r#type: "text",
                            placeholder: "line number",
                            value: "{text}",
                            onmounted: move |e| {
                                spawn(async move {
                                    let _ = e.set_focus(true).await;
                                });
                            },
                            oninput: move |e| on_goto_input.call(e.value()),
                            onkeydown: move |e: KeyboardEvent| {
                                e.stop_propagation();
                                match e.key() {
                                    Key::Escape => on_goto_cancel.call(()),
                                    Key::Enter => {
                                        e.prevent_default();
                                        on_goto_commit.call(());
                                    }
                                    _ => {}
                                }
                            },
                        }
                        if let Some(err) = goto_error {
                            span { class: "cv-goto-error", "{err}" }
                        }
                    }
                }
                div { class: if armed { "cv-keys armed" } else { "cv-keys off" },
                    if code_keys {
                        "C confirm \u{b7} T tech debt \u{b7} I ignore \u{b7} F false positive \u{b7} ] [ finding \u{b7} }} {{ file \u{b7} / find \u{b7} S symbol \u{b7} Y link \u{b7} H rule \u{b7} G line \u{b7} . this finding \u{b7} ? all keys \u{b7} Esc close"
                    } else if armed {
                        "Up Down choose a reference \u{b7} Enter open it \u{b7} Esc back to the code"
                    } else if focus == ViewerFocus::RuleHub {
                        "The Rule Hub is open. Esc closes it and returns here."
                    } else {
                        "Keys are off while you type. Enter commits, Esc closes."
                    }
                }
            }
        }
    }
}
