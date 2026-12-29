use super::*;
use crate::cockpit::long_text::LongText;

pub(super) fn key_mods(e: &KeyboardEvent) -> KeyMods {
    let m = e.modifiers();
    KeyMods {
        ctrl: m.contains(Modifiers::CONTROL),
        alt: m.contains(Modifiers::ALT),
        meta: m.contains(Modifiers::META),
        shift: m.contains(Modifiers::SHIFT),
    }
}

/// The class suffix for a known token class; anything the server sends that this build does not
/// style renders as plain text (the class name never reaches the DOM unchecked).
fn tok_class(view: &SourceFileView, index: usize) -> Option<&'static str> {
    const KNOWN: [&str; 10] = [
        "keyword",
        "string",
        "comment",
        "number",
        "function",
        "type",
        "variable",
        "property",
        "punctuation",
        "operator",
    ];
    let name = view.classes.get(index)?;
    KNOWN.iter().find(|k| **k == name).copied()
}

/// The highlighted text of one line, cut at [`MAX_LINE_CHARS`], with the search matches on it
/// (`ranges` are `(char column, chars)`; `current` is the column of the current match).
fn line_spans(
    view: &SourceFileView,
    segments: &[camerata_ui_core::viewer::Segment],
    ranges: &[(usize, usize)],
    current: Option<usize>,
) -> Element {
    let cut = cut_line(segments, MAX_LINE_CHARS);
    let (shown, more): (&[_], Option<usize>) = match &cut {
        Some((segs, more)) => (segs.as_slice(), Some(*more)),
        None => (segments, None),
    };
    if ranges.is_empty() {
        return rsx! {
            for (i, (class, text)) in shown.iter().enumerate() {
                if let Some(c) = class.and_then(|c| tok_class(view, c)) {
                    span { key: "{i}", class: "tok-{c}", "{text}" }
                } else {
                    span { key: "{i}", "{text}" }
                }
            }
            if let Some(n) = more {
                span { class: "cv-more", "{more_chars_label(n)}" }
            }
        };
    }
    let pieces = mark_matches(shown, ranges, current);
    rsx! {
        for (i, piece) in pieces.iter().enumerate() {
            span {
                key: "{i}",
                class: "{piece_class(view, piece.class, piece.mark)}",
                "{piece.text}"
            }
        }
        if let Some(n) = more {
            span { class: "cv-more", "{more_chars_label(n)}" }
        }
    }
}

/// The CSS classes of a run of a line: its syntax class and its search mark.
fn piece_class(view: &SourceFileView, class: Option<usize>, mark: Mark) -> String {
    let mut out = String::new();
    if let Some(c) = class.and_then(|c| tok_class(view, c)) {
        out.push_str("tok-");
        out.push_str(c);
    }
    match mark {
        Mark::None => {}
        Mark::Match => out.push_str(" cv-match"),
        Mark::Current => out.push_str(" cv-match cv-match-cur"),
    }
    out.trim().to_string()
}

/// The matches on line `n`: `(char column, chars)`, from the file-ordered match list.
pub(super) fn ranges_on_line(search: Option<&SearchProps>, n: usize) -> Vec<(usize, usize)> {
    let Some(s) = search else {
        return Vec::new();
    };
    if s.needle_chars == 0 {
        return Vec::new();
    }
    let first = s.matches.partition_point(|(line, _)| *line < n);
    s.matches[first..]
        .iter()
        .take_while(|(line, _)| *line == n)
        .map(|(_, col)| (*col, s.needle_chars))
        .collect()
}

/// The code area: gutter, lines, band, highlight, minimap. Only the lines in
/// [`virtual_range`] are in the DOM.
#[allow(clippy::too_many_arguments)]
pub(super) fn code_body(
    view: &SourceFileView,
    path_key: &str,
    severity: &str,
    hit: Option<usize>,
    block: Option<&BlockView>,
    marks: &[GutterMark],
    scroll_top: f64,
    viewport_px: f64,
    line_cursor: Option<usize>,
    search: Option<&SearchProps>,
    on_scroll: Callback<(f64, f64)>,
    on_scroll_ready: Callback<()>,
    on_mark: Callback<String>,
    on_line: Callback<usize>,
    on_hover: Callback<Option<usize>>,
) -> Element {
    let total = view.total();
    if total == 0 {
        return rsx! { div { class: "cv-note", "This file is empty." } };
    }
    let w = view.window_or_default();
    let range = virtual_range(
        total,
        scroll_top,
        viewport_px,
        CODE_LINE_H_PX,
        OVERSCAN_LINES,
    )
    .within(w.from, w.to);
    let (pad_top, pad_bottom) = spacers(total, range, CODE_LINE_H_PX);
    let mark_at: HashMap<usize, &GutterMark> = marks.iter().map(|m| (m.line, m)).collect();
    let sev = severity_class(severity);
    let current_at = search.and_then(|s| s.current.and_then(|i| s.matches.get(i).copied()));
    rsx! {
        div { class: "cv-body", key: "{path_key}",
            div {
                class: "cv-scroll",
                id: SCROLL_ID,
                onmounted: move |_| on_scroll_ready.call(()),
                onscroll: move |e: Event<ScrollData>| {
                    on_scroll.call((e.scroll_top(), f64::from(e.client_height())));
                },
                div {
                    class: "cv-lines",
                    style: "padding-top:{pad_top}px;padding-bottom:{pad_bottom}px;",
                    for n in range.first..=range.last {
                        {
                            let is_hit = hit == Some(n);
                            let in_band = block
                                .is_some_and(|b| n >= b.start_line && n <= b.end_line);
                            let class = line_class(is_hit, in_band, line_cursor == Some(n), sev);
                            let mark = mark_at.get(&n).copied();
                            let has_mark = mark.is_some();
                            let segments = view.line(n);
                            let ranges = ranges_on_line(search, n);
                            let current_col = current_at.filter(|(l, _)| *l == n).map(|(_, c)| c);
                            rsx! {
                                div {
                                    key: "{n}",
                                    class: "{class}",
                                    onmouseenter: move |_| {
                                        if is_hit {
                                            on_hover.call(Some(n));
                                        }
                                    },
                                    onmouseleave: move |_| {
                                        if is_hit {
                                            on_hover.call(None);
                                        }
                                    },
                                    // The whole gutter cell is the hover target, not the 10px dot: a
                                    // decided dot is a disabled button, which some webviews do not
                                    // send mouse events for.
                                    span {
                                        class: "cv-gutter",
                                        onmouseenter: move |_| {
                                            if has_mark {
                                                on_hover.call(Some(n));
                                            }
                                        },
                                        onmouseleave: move |_| {
                                            if has_mark {
                                                on_hover.call(None);
                                            }
                                        },
                                        if let Some(m) = mark {
                                            {
                                                let target = m.target.clone();
                                                let cls = mark_class(m);
                                                rsx! {
                                                    button {
                                                        class: "{cls}",
                                                        title: "{m.title}",
                                                        disabled: target.is_none(),
                                                        onclick: move |e: MouseEvent| {
                                                            e.stop_propagation();
                                                            if let Some(t) = target.clone() {
                                                                on_mark.call(t);
                                                            }
                                                        },
                                                        if m.count > 1 {
                                                            span { class: "cv-count", "{m.count}" }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    span {
                                        class: "cv-num",
                                        onclick: move |_| on_line.call(n),
                                        "{n}"
                                    }
                                    span { class: "cv-code",
                                        if let Some(segs) = segments {
                                            {line_spans(view, segs, &ranges, current_col)}
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // The minimap: every marker at file scale, plus the current finding's line.
            div { class: "cv-minimap",
                for m in marks.iter() {
                    span {
                        key: "{m.line}",
                        class: "{minimap_class(m)}",
                        style: "top:{minimap_top(m.line, total)}%;",
                        title: "{m.title}",
                    }
                }
                if let Some(hit) = hit {
                    span {
                        class: "cv-mini-cur",
                        style: "top:{minimap_top(hit, total)}%;",
                    }
                }
            }
        }
    }
}

/// The CSS classes of a code line.
pub(in crate::cockpit) fn line_class(
    is_hit: bool,
    in_band: bool,
    is_cursor: bool,
    sev: &str,
) -> String {
    let mut c = String::from("cv-line");
    if in_band {
        c.push_str(" cv-line-band");
    }
    if is_hit {
        c.push_str(" cv-line-hit cv-sev-");
        c.push_str(sev);
    }
    if is_cursor {
        c.push_str(" cv-line-cursor");
    }
    c
}

/// A solid dot for an open finding, a hollow one once every finding on the line is decided.
pub(in crate::cockpit) fn mark_class(m: &GutterMark) -> String {
    format!(
        "cv-mark cv-sev-{}{}",
        severity_class(&m.severity),
        if m.decided { " cv-mark-hollow" } else { "" }
    )
}

fn minimap_class(m: &GutterMark) -> String {
    format!(
        "cv-mini cv-sev-{}{}",
        severity_class(&m.severity),
        if m.decided { " cv-mark-hollow" } else { "" }
    )
}

fn minimap_top(line: usize, total: usize) -> String {
    let pct = if total == 0 {
        0.0
    } else {
        (line.saturating_sub(1)) as f64 / total as f64 * 100.0
    };
    format!("{pct:.2}")
}

/// A note in place of code: the reason, the stored evidence as the floor, and (for a file too
/// large to view) the way to the modal's enclosing-block section.
pub(super) fn note_body(
    text: &str,
    snippet: Option<&str>,
    offer_block: bool,
    on_open_modal: Callback<()>,
) -> Element {
    rsx! {
        div { class: "cv-note",
            p { class: "cv-note-text", "{text}" }
            if offer_block {
                button {
                    class: "btn-edit-sm cv-note-btn",
                    onclick: move |_| on_open_modal.call(()),
                    "Show the enclosing block"
                }
            }
            if let Some(s) = snippet.filter(|s| !s.trim().is_empty()) {
                p { class: "rule-modal-label", "Evidence" }
                pre { class: "pane-snippet", "{s}" }
            }
        }
    }
}

/// The finding popover (A.5): at most eight lines, no fix text.
pub(super) fn popover_card(
    p: &PopoverView,
    pinned: bool,
    line: Option<usize>,
    on_hover: Callback<Option<usize>>,
    on_hub: Callback<String>,
    on_goto: Callback<String>,
) -> Element {
    let (kind_class, kind_label, kind_tip) = kind_chip_parts(p.kind_tag);
    let rule = p.rule_id.clone();
    let class = if pinned {
        "cv-popover cv-popover-pinned"
    } else {
        "cv-popover"
    };
    rsx! {
        div {
            class: "{class}",
            title: if pinned { "Pinned. Space unpins it." } else { "Space pins it." },
            // The pointer may move from the line onto the card to click in it.
            onmouseenter: move |_| {
                if line.is_some() {
                    on_hover.call(line);
                }
            },
            onmouseleave: move |_| on_hover.call(None),
            div { class: "cv-pop-line cv-pop-head",
                button {
                    class: "cv-pop-rule",
                    title: "Open the Rule Hub (H)",
                    onclick: move |_| on_hub.call(rule.clone()),
                    "{p.rule_id}"
                }
                span { class: "{kind_class}", title: "{kind_tip}", "{kind_label}" }
                span { class: "cv-pop-auth", "{p.authority.label()}" }
            }
            if let Some(h) = p.headline.clone() {
                div { class: "cv-pop-line cv-pop-headline", "{h}" }
            }
            if let Some(d) = p.directive.clone() {
                div { class: "cv-pop-line cv-pop-directive", "{d}" }
            }
            div { class: "cv-pop-line",
                span { class: "cv-pop-sev {severity_class(&p.severity)}", "{p.severity}" }
                span { class: "cv-sep", "\u{b7}" }
                span { "{p.confidence}" }
                if let Some(e) = p.effort.clone() {
                    span { class: "cv-sep", "\u{b7}" }
                    span { "effort {e}" }
                }
            }
            if let Some(r) = p.needs_review.clone() {
                div { class: "cv-pop-line cv-pop-review", strong { "Needs review: " LongText { text: r } } }
            }
            div { class: "cv-pop-line",
                span { "{p.disposition}" }
                if let Some(prev) = p.previously.clone() {
                    span { class: "cv-sep", "\u{b7}" }
                    span { class: "cv-pop-prev", "{prev}" }
                }
            }
            if !p.related.is_empty() {
                div { class: "cv-pop-line cv-pop-related",
                    span { "{p.related.len() + p.related_more} more in this file: " }
                    for r in p.related.iter() {
                        {
                            let key = r.key.clone();
                            let navigable = r.navigable;
                            rsx! {
                                if navigable {
                                    button {
                                        key: "{r.key}",
                                        class: "cv-pop-link",
                                        onclick: move |_| on_goto.call(key.clone()),
                                        "L{r.line} {r.rule_id}"
                                    }
                                } else {
                                    span { key: "{r.key}", class: "cv-pop-dim", "L{r.line} {r.rule_id}" }
                                }
                            }
                        }
                    }
                    if p.related_more > 0 {
                        span { class: "cv-pop-dim", "and {p.related_more} more" }
                    }
                }
            }
            if !p.also_matches.is_empty() {
                div { class: "cv-pop-line",
                    "Also violates here: "
                    LongText { text: p.also_matches.join(", ") }
                }
            }
        }
    }
}

/// The symbol references list (A.6), at the right of the code.
pub(super) fn refs_panel(r: &RefsProps, on_pick: Callback<usize>) -> Element {
    rsx! {
        aside { class: "cv-refs", "data-selected": "{r.selected}",
            match &r.load {
                RefsLoad::Loading => rsx! {
                    div { class: "cv-refs-head", "Searching for {r.symbol}\u{2026}" }
                },
                RefsLoad::Failed => rsx! {
                    div { class: "cv-refs-head", "The server did not answer. Esc goes back." }
                },
                RefsLoad::Loaded(v) => rsx! {
                    div { class: "cv-refs-head", "{v.summary()}" }
                    if let Some(b) = v.banner() {
                        div { class: "cv-banner cv-banner-amber", "{b}" }
                    }
                    match v.outcome() {
                        RefsOutcome::Note(text) => rsx! {
                            div { class: "cv-refs-note", "{text}" }
                        },
                        RefsOutcome::List => rsx! {
                            div { class: "cv-refs-list",
                                for (i, hit) in v.hits.iter().enumerate() {
                                    div {
                                        key: "{i}",
                                        class: if i == r.selected { "cv-ref cv-ref-sel" } else { "cv-ref" },
                                        onclick: move |_| on_pick.call(i),
                                        div { class: "cv-ref-loc", "{hit.path}:{hit.line}" }
                                        div { class: "cv-ref-text", "{hit.text}" }
                                    }
                                }
                            }
                        },
                    }
                },
            }
            div { class: "cv-refs-keys", "Up Down move \u{b7} Enter open \u{b7} Esc back" }
        }
    }
}
