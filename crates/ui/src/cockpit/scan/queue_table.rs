//! The findings queue table: its columns, ordering, group headers, the progress strip and the rule hub.

use super::*;

/// The "Ask about this finding" column (#454). Its cell is a button drawn by the table's row
/// renderer; the value is empty, so it is neither sorted nor filtered.
pub(in crate::cockpit) const ASK_COLUMN: ColumnId = ColumnId("ask");

/// THE RED FULL-ROW HIGHLIGHT, as a named predicate (design §9.5 — "the red full-row critical
/// highlight stays").
///
/// It reads `severity` and nothing else. The legend §9.5 removed glossed this highlight as
/// "Security findings (deterministic, stop-the-line)", which it never was: a critical
/// AI-ADVISORY finding is highlighted and is neither deterministic nor security, and a
/// deterministic floor hit below `critical` is both and is NOT highlighted. The per-row
/// Severity and Authority badges now carry those two facts separately and correctly.
///
/// Reads the CALIBRATED `FindingView::severity`, never the Severity column's cell value — that
/// one carries a rank prefix (`1 critical`) purely so chorale's lexicographic column sort
/// orders the ladder, and comparing against it here would silently stop matching.
pub(in crate::cockpit) fn finding_row_class(f: &FindingView) -> Option<String> {
    (f.severity == "critical").then(|| "finding-row-critical".to_string())
}

pub(in crate::cockpit) fn finding_columns(
    repos: Vec<String>,
    show_bucket: bool,
) -> Vec<ColumnDef<FindingView>> {
    // chorale's palette has a native orange, so each severity gets a distinct color
    // straight from RenderKind::Badge — no custom cell renderer needed (Critical = red,
    // High = orange, Medium = yellow, Low = gray).
    //
    // The MAP KEYS are `severity_sort_value`s, not bare severities, because that is what the
    // accessor emits (the cell value doubles as the column's sort key — see below). The LABELS
    // are unchanged, so the rendered badge still reads "Critical" / "High" / "Medium" / "Low".
    let sev = BadgeVariantMap::new()
        .with(
            severity_sort_value("critical"),
            BadgeVariant::new("Critical", "red"),
        )
        .with(
            severity_sort_value("high"),
            BadgeVariant::new("High", "orange"),
        )
        .with(
            severity_sort_value("medium"),
            BadgeVariant::new("Medium", "yellow"),
        )
        .with(severity_sort_value("low"), BadgeVariant::new("Low", "gray"));
    let multi_repo = repos.len() > 1;
    let mut cols = vec![
        ColumnDef::new(ColumnId("repo"), "Repo", |f: &FindingView| {
            CellValue::Text(f.repo.clone())
        })
        .sortable()
        .filter(FilterKind::MultiSelect { options: repos })
        .initial_width(180.0),
        // KIND — the most load-bearing new pixel on the row (design §4). Says what the row IS:
        // an objective fault (DEFECT), an inconsistency against the codebase's own observed
        // convention (DEVIATION), or an UNMAPPED row whose producer never assigned a kind.
        //
        // The cell VALUE is the stable wire tag straight from api-types (never re-derived, never
        // parsed from prose), so the multi-select filter is exactly the wire vocabulary. The
        // visible chip is drawn by the row renderer below, which gives `unspecified` the red
        // outline it needs as an ALARM and keeps it visually out of the Defect family.
        //
        // Only the Queue's three tags appear here; the informational kinds never reach this
        // table (they route to their own panels), so listing them as filter options would be a
        // dead affordance.
        ColumnDef::new(ColumnId("kind"), "Kind", |f: &FindingView| {
            CellValue::Text(kind_tag(f).to_string())
        })
        .sortable()
        .filter(FilterKind::MultiSelect {
            options: vec![
                "defect".to_string(),
                "deviation".to_string(),
                "unspecified".to_string(),
            ],
        })
        .initial_width(130.0),
        // SEVERITY. The cell value is the authored severity PREFIXED BY ITS CALIBRATED LADDER
        // POSITION (`severity_sort_value`), because a sortable chorale column is ordered by
        // exactly the value its accessor returns and `chorale-core` has no separate
        // sort-key hook. Severity is the one Queue column whose words do not sort into their
        // own meaning — alphabetically `low` sits above `medium` — so without the prefix a
        // header click reads "critical, high, low, medium" in one direction and the same
        // nonsense reversed in the other.
        //
        // This re-derives nothing: the prefix is `severity_rank`, the identical ordering of the
        // identical authored string that `queue_sort_key` applies for the default order, and
        // kind is not an input. The authored word is still what the badge label, the row
        // highlight (`row_class`, which reads `f.severity`), the CSV export (`findings_csv`,
        // hand-rolled off `FindingView`) and the report all read.
        ColumnDef::new(ColumnId("severity"), "Severity", |f: &FindingView| {
            CellValue::Text(severity_sort_value(&f.severity))
        })
        .sortable()
        // Options come from the same function as the accessor, so the filter vocabulary cannot
        // drift from the cell it filters (a stale option list would filter every row out and
        // read as "no findings"). The list is in ladder order, as it was before.
        .filter(FilterKind::MultiSelect {
            options: severity_sort_values(),
        })
        .render_kind(RenderKind::Badge(sev))
        .initial_width(110.0),
        // AUTHORITY, not just provenance: a DETERMINISTIC-FLOOR hit is ENFORCED (regex/logic,
        // repeatable, gateable, stable id); EVERY other finding is ADVISORY (model-inferred,
        // review-only, id/severity may drift run-to-run, never auto-blocks). This is the
        // enforcement-vs-convention split rendered as a column. NOTE: advisory covers BOTH
        // `AI-*` invented ids AND the AI judging code against a corpus rule (e.g. RUST-DIOXUS-11)
        // — the old `AI-` prefix check mislabeled the latter as enforced. Keyed on the floor set.
        // PREVIEW is a THIRD authority tier between enforced and advisory: a scan-time
        // deterministic-tool finding (stable rule-id, no model in the trust path) that is NOT
        // yet wired into the repo's gate. It must read DISTINCTLY from an enforced floor hit
        // ("preview — not enforced until wired") AND from an AI-advisory finding (deterministic,
        // not model-inferred). The CI story still has to wire it for the gate to block on it.
        ColumnDef::new(ColumnId("authority"), "Authority", |f: &FindingView| {
            let tier = match Authority::of(f, is_enforced_floor(&f.rule_id)) {
                Authority::Preview => "preview",
                Authority::Enforced => "enforced",
                Authority::Advisory => "advisory",
            };
            CellValue::Text(tier.to_string())
        })
        .sortable()
        .filter(FilterKind::MultiSelect {
            options: vec![
                "enforced".to_string(),
                "preview".to_string(),
                "advisory".to_string(),
            ],
        })
        .render_kind(RenderKind::Badge(
            BadgeVariantMap::new()
                // chorale's palette has blue/purple, so the authorities
                // read as distinct colors (no more gray fallback collision).
                .with("enforced", BadgeVariant::new("Rule · enforced", "green"))
                .with(
                    "preview",
                    BadgeVariant::new("Preview · not enforced until wired", "purple"),
                )
                .with("advisory", BadgeVariant::new("AI · advisory", "blue")),
        ))
        .initial_width(220.0),
        ColumnDef::new(ColumnId("type"), "Finding type", |f: &FindingView| {
            CellValue::Text(f.rule_id.clone())
        })
        .sortable()
        // String lookup, not multi-select: rule ids are many and the architect typically
        // wants "show me everything matching ARCH-" or a specific id, not a checkbox list.
        .filter(FilterKind::Text)
        .initial_width(250.0),
        // CONFIDENCE (design §4, §9.3) — REPLACES the 300px "Needs review" column.
        //
        // > the structured `confidence` field ("high" / "needs-review") as a narrow chip; the
        // > verbose inline reason moves to the detail pane. Recovers ~300px.
        //
        // The column it replaces computed its cell value as
        // `in_test || needs_review || split_needs_review(detail).1.is_some()` — two structured
        // flags OR'd with a REGEX OVER THE MODEL'S OWN ENGLISH — and then drew the matched
        // sentence inline, at 300px, on every row. `confidence_tag` reads structured fields
        // only; see its docs in core for why the prose term was redundant as well as
        // undesirable (the server sets `needs_review` unconditionally two lines above writing
        // the `[needs review: …]` tag, so the regex was reading a shadow of the field beside
        // it) and for why `unrated` is deliberately NOT folded into `high`.
        //
        // THE REASON TEXT IS NOT LOST, it moves: `DetailPaneRow::needs_review` carries it into
        // the docked pane for the focused row, and the finding modal bolds it inline. §9.3's
        // own sentence is "the reason text lives in the detail pane".
        //
        // THE COLUMN ID STAYS `needs_review` on purpose. It is an internal key, never rendered
        // — the header below is what the curator reads, and the order bar resolves its
        // sentence from that header. Renaming it would buy nothing and would break
        // `req_pass2_8_every_meaningful_queue_column_header_is_sortable`, which pins this
        // column as re-cuttable by id; that test asserts a behaviour this change keeps, so
        // editing it to accommodate a cosmetic rename would be loosening a guard for no gain.
        //
        // No custom row-cell renderer any more: the whole point of the removal is that the
        // cell is a CHIP, and chorale's own `RenderKind::Badge` draws chips. The four variants
        // are the exact closed set `confidence_tags()` offers as filter options, which is the
        // same anti-drift discipline the Severity column uses.
        ColumnDef::new(ColumnId("needs_review"), "Confidence", |f: &FindingView| {
            CellValue::Text(confidence_tag(f).to_string())
        })
        .sortable()
        .filter(FilterKind::MultiSelect {
            options: confidence_tags(),
        })
        .render_kind(RenderKind::Badge(
            BadgeVariantMap::new()
                .with("test", BadgeVariant::new("Test", "yellow"))
                .with("needs-review", BadgeVariant::new("Needs review", "orange"))
                .with("high", BadgeVariant::new("High", "green"))
                // "Calibration never looked at this row" is a different statement from "it
                // looked and was confident", and the chip says so rather than leaving a blank
                // the curator would read as the latter.
                .with("unrated", BadgeVariant::new("Unrated", "gray")),
        ))
        .initial_width(130.0),
        // The ratchet: enforced (active = new/changed) vs suppressed (baseline debt or
        // an inline waiver). Report shows all; the gate blocks only the enforced ones.
        ColumnDef::new(ColumnId("status"), "Enforcement", |f: &FindingView| {
            CellValue::Text(match f.status.as_str() {
                // A tool in preview is not enforced; the row's `preview` field says so.
                "active" if f.preview => "preview".to_string(),
                "suppressed-baseline" | "carried-baseline" => "baseline".to_string(),
                "suppressed-inline" | "waived-inline" => "waived".to_string(),
                "suppressed-self-reference" => "self-ref".to_string(),
                _ => "enforced".to_string(),
            })
        })
        .sortable()
        .render_kind(RenderKind::Badge(
            BadgeVariantMap::new()
                .with("enforced", BadgeVariant::new("Enforced", "red"))
                .with("preview", BadgeVariant::new("Preview", "gray"))
                .with("baseline", BadgeVariant::new("Baseline debt", "gray"))
                .with("waived", BadgeVariant::new("Waived", "yellow"))
                .with("self-ref", BadgeVariant::new("Self-referential", "gray")),
        ))
        .initial_width(150.0),
        // Second grouping level: the FILE (path only). The findings table groups by
        // rule → file, so a rule violated 4× across one file collapses under a
        // "handlers.rs (4)" sub-header instead of 4 loose rows. Path-only (not path:line)
        // so all sites in a file share one group; the line lives in the Line column.
        // Several repos: the value leads with the repo, because `src/index.ts` exists in every
        // service and a bare path would merge them into one group (and one filter match).
        ColumnDef::new(ColumnId("file"), "File", move |f: &FindingView| {
            CellValue::Text(camerata_ui_core::triage::file_group_label(f, multi_repo))
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(260.0),
        ColumnDef::new(ColumnId("loc"), "Line", |f: &FindingView| {
            CellValue::Text(f.line.to_string())
        })
        .sortable()
        .initial_width(80.0),
        ColumnDef::new(ColumnId("snippet"), "Snippet", |f: &FindingView| {
            CellValue::Text(f.code_shown().to_string())
        })
        .initial_width(380.0),
        // #454: ask the chat about this row. The button is the row renderer's (`FindingsTable`).
        ColumnDef::new(ASK_COLUMN, "Ask", |_f: &FindingView| {
            CellValue::Text(String::new())
        })
        .initial_width(70.0),
    ];
    // The tech-debt bucket flag (resolve later / now). Drawn by a row renderer that reads the
    // live disposition map; the accessor is a placeholder. Only present in the tech-debt view.
    if show_bucket {
        cols.push(
            ColumnDef::new(ColumnId("bucket"), "Bucket", |_f: &FindingView| {
                CellValue::Text(String::new())
            })
            .initial_width(120.0),
        );
    }
    cols
}

/// The Queue's `TableState` exactly as `FindingsTable` mounts it: the real column set.
///
/// One function rather than an inline construction so the render path and the tests mount the
/// SAME state.
pub(in crate::cockpit) fn finding_table_state(
    rows: Vec<(RowId, FindingView)>,
    repos: Vec<String>,
    show_bucket: bool,
) -> TableState<FindingView> {
    TableState::new(rows, finding_columns(repos, show_bucket))
}

/// The rule id column, which the Queue groups by.
pub(in crate::cockpit) const RULE_COLUMN: ColumnId = ColumnId("type");

/// The columns the Queue is grouped by under `preset`, outermost first. The one place a preset's
/// grouping (`OrderPreset::grouping`) is mapped onto chorale's columns; the rule is always the
/// `type` column (the rule id), and the group header draws the rule's sentence and controls.
pub(in crate::cockpit) fn group_columns(preset: OrderPreset) -> Vec<ColumnId> {
    match preset.grouping() {
        Grouping::RuleThenFile => vec![RULE_COLUMN, ColumnId("file")],
        Grouping::FileThenRule => vec![ColumnId("file"), RULE_COLUMN],
        Grouping::Flat => Vec::new(),
    }
}

/// Re-cut the mounted Queue table by `preset`: reorder the rows it holds (the same ids, so
/// nothing about a row's identity changes), drop any manual column sort that would hide the new
/// order, regroup, and open the groups that hold `focused` (the cursor's finding key) so the
/// cursor stays on it. The selection survives: `set_rows` clears it, so it is put back.
pub(in crate::cockpit) fn recut_table(
    handle: chorale_dioxus::UseTableHandle<FindingView>,
    preset: OrderPreset,
    focused: Option<&str>,
) {
    let selected = handle.selected_ids();
    let rows: Vec<(RowId, FindingView)> = handle.signal().peek().rows.as_ref().clone();
    handle.set_rows(order_rows(preset, rows));
    for id in selected {
        handle.set_selection(id, true);
    }
    handle.clear_sort();
    super::table::apply_grouping(handle, &group_columns(preset), true);
    if let Some(key) = focused {
        // A row the table no longer holds (just decided) has nothing to open; the cursor then
        // clamps to its neighbour as it always does.
        let _ = super::viewer::reach_finding(handle, key);
        // `set_rows` and `clear_sort` put the scroll back at the top; bring the cursor's row
        // back into view.
        if let Some(top) = cursor_scroll_top(&handle.signal().peek(), key) {
            dioxus::document::eval(&scroll_table_js(top));
        }
    }
}

/// How far to scroll the Queue's table so the row of finding `key` sits in the upper third of
/// the viewport, from the table's own row height and viewport (the same arithmetic the code
/// viewer uses for a line: `viewer::scroll_top_for_line`). `None` when the row is not on screen
/// (a collapsed group or a filter hides it).
pub(in crate::cockpit) fn cursor_scroll_top(
    state: &TableState<FindingView>,
    key: &str,
) -> Option<f64> {
    /// What the table's viewport is taken to be until it has measured itself.
    const UNMEASURED_VIEWPORT_PX: f64 = 600.0;
    let view = chorale_core::visible_grouped_view(state);
    let index = view.iter().position(|row| match row {
        chorale_core::GroupedRow::Data(_, f) => finding_key(f) == key,
        _ => false,
    })?;
    let row_h = if state.row_height > 0.0 {
        state.row_height
    } else {
        36.0
    };
    let viewport = if state.viewport_height > 0.0 {
        state.viewport_height
    } else {
        UNMEASURED_VIEWPORT_PX
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(camerata_ui_core::viewer::scroll_top_for_line(
        index + 1,
        row_h.round() as u32,
        viewport,
        view.len(),
    ))
}

/// Script that sets the Queue table's scroll container to `top`. Two animation frames, like the
/// viewer's reference follow: the first lets Dioxus lay out the re-grouped rows, the second runs
/// after the browser has sized the container for them. chorale's own scroll handler then moves
/// its row window to match.
pub(in crate::cockpit) fn scroll_table_js(top: f64) -> String {
    format!(
        "requestAnimationFrame(function(){{requestAnimationFrame(function(){{\
var e=document.querySelector('.queue-split-table [id^=\"chorale-scroll-\"]');\
if(e){{e.scrollTop={top};}}}});}});"
    )
}

/// Human name of a findings column, for the order indicator. Resolved from the live column
/// set (never a second hand-written table), so a renamed or new column can't leave the
/// indicator naming a header that no longer exists; an unknown id degrades to the raw id
/// rather than vanishing.
pub(super) fn finding_column_header(cols: &[ColumnDef<FindingView>], id: ColumnId) -> String {
    cols.iter()
        .find(|c| c.id == id)
        .map_or_else(|| id.as_str().to_string(), |c| c.header.clone())
}

/// The sentence the Queue's order indicator shows for `sort` (chorale's own sort state).
///
/// Empty sort = the order `preset` gave the rows (the curated default, design §5, unless the
/// curator picked another cut), which is also what `clear_sort` restores: chorale's
/// `filtered_sorted_pairs` only reorders when `state.sort` is non-empty, so an empty sort
/// hands back `state.rows` exactly as they were ordered. It is NAMED rather than implied: the
/// default order is a JUDGEMENT (the `unspecified` alarm floated to the top of its severity
/// band, Defect before Deviation, cheapest deviations first), and a curator 300 rows in has to
/// be able to tell at a glance whether he is looking at that judgement or at his own re-cut.
///
/// A manual cut names its column(s) and direction, and says the default is still underneath —
/// which is literally true, because chorale's sort is STABLE: ties in the manual key keep the
/// curated order, so e.g. a cut by Kind still lists the deviations cheapest-ratio-first within
/// the Deviation block. Multi-column (shift+click) cuts are listed in priority order.
pub(in crate::cockpit) fn order_indicator_text(
    preset: OrderPreset,
    sort: &[chorale_core::SortState],
    cols: &[ColumnDef<FindingView>],
) -> String {
    if sort.is_empty() {
        return preset.sentence();
    }
    let cuts: Vec<String> = sort
        .iter()
        .map(|s| {
            let arrow = match s.direction {
                chorale_core::SortDirection::Asc => "\u{2191}",
                chorale_core::SortDirection::Desc => "\u{2193}",
            };
            format!("{} {arrow}", finding_column_header(cols, s.column))
        })
        .collect();
    format!(
        "Your sort: {}; {} underneath",
        cuts.join(", then "),
        preset.underneath()
    )
}

/// The order the Queue is showing, resolved for display: the sentence, plus whether it is the
/// curator's own cut (so the way back has to be offered).
///
/// One struct from one function ([`queue_order`]) rather than two props, so the sentence and
/// the "is this a manual cut" flag cannot disagree — a bar that said "Camerata default order"
/// while offering a reset button, or named a cut while hiding the way back, would be worse
/// than no indicator.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct QueueOrder {
    /// The sentence shown to the curator.
    pub text: String,
    /// True when a manual column cut is active.
    pub manual: bool,
}

/// Resolve chorale's sort state into what the order bar shows.
pub(in crate::cockpit) fn queue_order(
    preset: OrderPreset,
    sort: &[chorale_core::SortState],
    cols: &[ColumnDef<FindingView>],
) -> QueueOrder {
    QueueOrder {
        text: order_indicator_text(preset, sort, cols),
        manual: !sort.is_empty(),
    }
}

/// The Queue's ORDER BAR: which order is on screen, and one click back to the curated default.
///
/// Rendered immediately above the table's header row so the sentence and chorale's own ↑/↓
/// arrow read in one glance. Its own component (rather than inline in `FindingsTable`) because
/// both of its states need to be verifiable under render: SSR cannot click a column header, so
/// a bar buried inside the table component could only ever be checked in its default state.
///
/// `Default order` is shown ONLY while a manual sort is active. On the default it would be a
/// no-op control, and its absence is itself part of the indicator: no button means you are
/// looking at the curated order.
#[component]
pub(in crate::cockpit) fn QueueOrderBar(
    /// The resolved order (see [`queue_order`]).
    order: QueueOrder,
    /// Invoked by `Default order`. The call site clears chorale's whole sort list.
    on_reset: Callback<()>,
    /// How the Queue is cut (work order B.4), shown in the select.
    #[props(default)]
    preset: OrderPreset,
    /// Invoked with the preset the curator picked.
    #[props(default)]
    on_preset: Callback<OrderPreset>,
) -> Element {
    let QueueOrder { text, manual } = order;
    rsx! {
        div { class: "queue-order",
            span { class: "queue-order-eyebrow", "Order" }
            label { class: "queue-order-preset",
                select {
                    class: "queue-order-select",
                    title: "{preset.title()}",
                    "aria-label": "Order the Queue",
                    value: "{preset.key()}",
                    onchange: move |e| {
                        if let Some(p) = OrderPreset::from_key(&e.value()) {
                            on_preset.call(p);
                            // The select took the keyboard when it was used; the pane's keys
                            // (and the cursor keys) work from the pane, so give it back.
                            focus_detail_pane();
                        }
                    },
                    for p in OrderPreset::ALL {
                        option {
                            key: "{p.key()}",
                            value: "{p.key()}",
                            selected: p == preset,
                            title: "{p.title()}",
                            "{p.label()}"
                        }
                    }
                }
            }
            span {
                class: if manual { "queue-order-value manual" } else { "queue-order-value" },
                title: "Click any column header to re-cut the list; click it again to reverse. The curated default is severity, then kind (the unspecified alarm first, then defects, then deviations), then the cheapest deviations first.",
                "{text}"
            }
            if manual {
                button {
                    class: "btn-edit-sm queue-order-reset",
                    title: "Drop every manual column sort and restore Camerata's curated default order.",
                    onclick: move |_| on_reset.call(()),
                    "Default order"
                }
            }
        }
    }
}

/// What a rule's group header needs to draw and act on, derived from the Queue's own rows
/// (chorale exposes a group's label and row count, not its member rows, so the bulk decision is
/// recomputed from Camerata's data).
///
/// Flat, owned, `PartialEq` data, so the header is a props-only component that renders (and is
/// therefore testable) without a chorale table.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct RuleHeaderInfo {
    /// The rule id, the hub link's text.
    pub rule_id: String,
    /// The deviation sentence (see `DeviationHeadline::sentence`), or empty for a defect group,
    /// which is N independent accusations with no group-level claim to state.
    pub sentence: String,
    /// The deviation group behind the bulk buttons: its index in the table's deviation groups
    /// (the stacked view's return door) and how many rows an act moves. `None` for a defect
    /// group, which has no rule-level decision.
    pub bulk: Option<(usize, usize)>,
}

impl RuleHeaderInfo {
    /// The header information for `rule_id`. `groups` are the deviation groups of the view (their
    /// sentences ride the header in every table); `bulk_groups` are the ones with decisions to
    /// offer (the Unresolved table only), and a rule's index in them is its stacked-view door.
    /// A defect rule (no deviation group) has a plain header.
    pub(in crate::cockpit) fn for_rule(
        rule_id: &str,
        groups: &[DeviationGroup],
        bulk_groups: &[DeviationGroup],
    ) -> Self {
        Self {
            rule_id: rule_id.to_string(),
            sentence: groups
                .iter()
                .find(|g| g.rule_id == rule_id)
                .map(|g| g.headline.sentence())
                .unwrap_or_default(),
            bulk: bulk_groups
                .iter()
                .enumerate()
                .find(|(_, g)| g.rule_id == rule_id)
                .map(|(i, g)| (i, g.row_count())),
        }
    }
}

// ── THE KEYBOARD PATH INTO AND OUT OF A GROUP HEADER (#800) ────────────────────────────────
//
// chorale's Tab never enters a header from a grid cell: reaching group N's controls would mean
// Shift+Tab back through every later header. So **G** goes straight to the header of the row the
// cursor is on, and **Esc** from a header control comes straight back to the group's first row.
// chorale's own grid handler stops every key that reaches it, so G is heard by a listener at the
// document (capture phase), the same way the review bridge hears Ctrl+K.

/// The bridge script that hears **G**. It reports a plain "g" only when the grid's own keyboard
/// container has the focus (never a text field, a select, a button or a header control), with no
/// Ctrl, Meta or Alt held. Installed once per page; each run re-points it at the live channel.
pub(in crate::cockpit) const QUEUE_KEYS_JS: &str = r#"
    window.__camerataQueueSend = function (payload) {
        try { dioxus.send(payload); } catch (err) { /* channel mid-reinstall */ }
    };
    if (!window.__camerataQueueKeysInstalled) {
        window.__camerataQueueKeysInstalled = true;
        document.addEventListener("keydown", function (e) {
            if (e.key !== "g" && e.key !== "G") return;
            if (e.ctrlKey || e.metaKey || e.altKey) return;
            var t = e.target;
            if (!t || !t.closest || !t.closest(".queue-split-table")) return;
            if (!t.id || !/^chorale-scroll-[0-9]+-kb$/.test(t.id)) return;
            e.preventDefault();
            e.stopPropagation();
            window.__camerataQueueSend({ k: "g" });
        }, true);
    }
    await new Promise(function () {});
"#;

/// The group key of the rule header **G** should reach from the cursor's row: the nearest header
/// at the rule's depth at or above the cursor (the rule's own header when the cursor is on a
/// data row or a deeper file header), the header itself when the cursor is on it, or, from an
/// outer file header (By file), the first rule header under it. Keyed by group, not by rule, so
/// under By file the second file's header is reached from the second file's rows.
pub(in crate::cockpit) fn header_key_for_cursor(
    state: &chorale_core::TableState<FindingView>,
    preset: OrderPreset,
) -> Option<chorale_core::GroupKey> {
    use chorale_core::{visible_grouped_view, GroupedRow};
    let at = state.active_cell?.row_idx;
    let view = visible_grouped_view(state);
    let columns = group_columns(preset);
    let rule_depth = columns.iter().position(|c| *c == RULE_COLUMN)?;
    let is_rule_header = |r: &GroupedRow<FindingView>| match r {
        GroupedRow::Header { depth, key, .. } if *depth == rule_depth => Some(key.clone()),
        _ => None,
    };
    view.get(at)?;
    // Back from the cursor to the nearest rule-depth header.
    if let Some(key) = view[..=at].iter().rev().find_map(is_rule_header) {
        return Some(key);
    }
    // The cursor is on an outer header above any rule header: the first one under it.
    view.iter().skip(at + 1).find_map(is_rule_header)
}

/// **G**: move the focus to the first control of the header of the cursor's rule group.
pub(in crate::cockpit) fn go_to_group_header(
    handle: chorale_dioxus::UseTableHandle<FindingView>,
    preset: OrderPreset,
) {
    let key = header_key_for_cursor(&handle.signal().peek(), preset);
    if let Some(key) = key {
        super::viewer::focus_element(&super::rule_options::header_first_control_id(
            &super::rule_options::group_slug(&key),
        ));
    }
}

/// **Esc** from a header control: put the grid's cursor on the first row under the header
/// `key` names and give the keyboard back to the grid.
pub(in crate::cockpit) fn leave_group_header(
    handle: chorale_dioxus::UseTableHandle<FindingView>,
    key: &chorale_core::GroupKey,
) {
    use chorale_core::{visible_grouped_view, ActiveCell, GroupedRow};
    {
        let mut sig = handle.signal();
        let mut state = sig.write();
        let view = visible_grouped_view(&state);
        let header = view.iter().enumerate().find_map(|(i, r)| match r {
            GroupedRow::Header { key: k, depth, .. } if k == key => Some((i, *depth)),
            _ => None,
        });
        let column = state
            .columns
            .iter()
            .map(|c| c.id)
            .find(|id| state.column_visibility.get(id).copied().unwrap_or(true));
        if let (Some((at, depth)), Some(column)) = (header, column) {
            // The row under the header: a data row or a deeper header. A collapsed group has
            // none (the next row is a sibling or an outer header), so the cursor stays on the
            // header itself.
            let target = match view.get(at + 1) {
                Some(GroupedRow::Data(..)) => at + 1,
                Some(GroupedRow::Header { depth: d, .. }) if *d > depth => at + 1,
                _ => at,
            };
            state.active_cell = Some(ActiveCell::new(target, column));
        }
    }
    focus_queue_grid();
}

/// What the focus log records when the Queue's grid container is focused. chorale generates the
/// container's id, so the focus script finds it by its shape.
#[cfg(test)]
pub(in crate::cockpit) const QUEUE_GRID_FOCUS_MARK: &str = "queue-grid";

/// Give the keyboard to the Queue's grid container.
pub(in crate::cockpit) fn focus_queue_grid() {
    #[cfg(test)]
    super::viewer::FOCUS_LOG.with(|l| l.borrow_mut().push(QUEUE_GRID_FOCUS_MARK.to_string()));
    dioxus::document::eval(
        "var e=document.querySelector('.queue-split-table [id^=\"chorale-scroll-\"][id$=\"-kb\"]');if(e)e.focus();",
    );
}

/// What the header's count says. A column filter narrows the rows chorale shows in the group
/// but not what **Confirm all N** acts on (a bulk decision covers the whole rule, as TECHNICAL
/// documents), so when the two differ the header names both: "2 of 3 rows shown".
pub(in crate::cockpit) fn header_count_text(shown: usize, bulk: Option<usize>) -> String {
    match bulk {
        Some(n) if n != shown => format!("{shown} of {n} rows shown"),
        _ => rows_label(shown),
    }
}

/// "12 rows" / "1 row": the group's row count, as the header says it.
pub(in crate::cockpit) fn rows_label(n: usize) -> String {
    if n == 1 {
        "1 row".to_string()
    } else {
        format!("{n} rows")
    }
}

/// **Confirm all**'s `data-control` mark on a rule's header, for a test to press it.
pub(in crate::cockpit) const CONFIRM_ALL_CONTROL: &str = "queue-hdr-confirm-all";

/// What the header's group decisions say while the release gate has not answered yet.
pub(in crate::cockpit) const GATE_READING_TITLE: &str =
    "Waiting for the release gate, which says which findings need a decision of their own.";

/// What they say when there is no open project, so no answer is on its way.
pub(in crate::cockpit) const NO_PROJECT_TITLE: &str =
    "No open project, so there is no release gate to say which findings need a decision of their \
     own. Open the project first.";

/// Why a group decision is off, from how the release gate's read went; `None` when it is on. A
/// read that failed leaves it on: the press says so and has the gate read again.
pub(in crate::cockpit) fn gate_wait_title(
    read: crate::cockpit::export_gate::GateRead,
) -> Option<&'static str> {
    use crate::cockpit::export_gate::GateRead;
    match read {
        GateRead::Reading => Some(GATE_READING_TITLE),
        GateRead::NoProject => Some(NO_PROJECT_TITLE),
        GateRead::Read | GateRead::Failed => None,
    }
}

/// THE GROUP HEADER OF A RULE, on ONE line (#800; design §2/§4, Pass 2 step 2).
///
/// Left to right: the rule id as the hub link, the deviation sentence (truncated with an
/// ellipsis, its full text the tooltip), the row count, then, right-aligned, the rule-level
/// decisions of a deviation group (**Review stacked**, **Confirm all N**, **False positive all
/// N**) and, for a multi-option rule, the **Option** button with its popover. chorale draws the
/// collapse chevron and the group checkbox in front of this content.
///
/// "The natural unit of a deviation decision is the rule, not the site: if the curator believes
/// the convention is real, all N sites are confirmed together far more often than not." So the
/// deviation decision is one gesture on the rule's own header; the per-site gestures in the
/// toolbar stay for the minority case where one of the N exceptions is itself a false positive.
///
/// Confirm comes first of the two decisions and is the primary action because it is the
/// overwhelmingly more common answer: a deviation group exists precisely because the codebase
/// itself established the convention.
///
/// Nothing wraps. When the line is too narrow the sentence truncates first; the buttons never
/// hide. A header is not a place for hooks (chorale draws it from a plain renderer), so the one
/// stateful piece, the Option popover, is its own component.
#[component]
pub(in crate::cockpit) fn QueueRuleHeader(
    info: RuleHeaderInfo,
    /// This header's id slug (its group key), so the ids of a rule's two headers under By file
    /// differ.
    group_slug: String,
    /// The rows of THIS group, as chorale counts them.
    row_count: usize,
    /// Open the RULE HUB on this rule (design §8).
    on_open_hub: Callback<()>,
    /// Open the STACKED GROUP VIEW on this rule (work order B.2).
    #[props(default)]
    on_review_stacked: Callback<()>,
    /// Confirm every row of the rule in one act. Takes no reason, because confirming needs none.
    #[props(default)]
    on_confirm_all: Callback<()>,
    /// Mark every row of the rule a false positive. The call site owns the reason prompt, the
    /// require-reason invariant and the disposition write.
    #[props(default)]
    on_false_positive_all: Callback<()>,
    /// Return the keyboard to the first row of this group (Esc from a header control).
    #[props(default)]
    on_leave: Callback<()>,
) -> Element {
    let rule = info.rule_id.clone();
    let sentence = info.sentence.clone();
    let first_id = super::rule_options::header_first_control_id(&group_slug);
    let count_text = header_count_text(row_count, info.bulk.map(|(_, n)| n));
    // A group decision needs the release gate's answer (which rows need a decision of their own),
    // so until the first one lands the two buttons are off and say so (PROC-HIDE-DEAD-END-1).
    let gate_wait = try_use_context::<crate::cockpit::export_gate::HeldRows>()
        .and_then(|h| gate_wait_title(*h.read.read()));
    let bulk_title = |title: String| gate_wait.map_or(title, str::to_string);
    rsx! {
        div {
            id: "{super::rule_options::header_control_id(\"hdr\", &group_slug)}",
            class: "queue-hdr",
            "data-rule": "{rule}",
            "data-control": "queue-hdr",
            "data-esc": crate::cockpit::esc::KEEPS_ESC,
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape {
                    e.stop_propagation();
                    on_leave.call(());
                }
            },
            // The rule id is the hub's door, as it is on every surface that shows one (design
            // §8), and the first control of the header: the target of the G shortcut.
            button {
                id: "{first_id}",
                class: "rule-hub-link queue-hdr-rule",
                "data-control": "queue-hdr-rule",
                title: "Everything this inspection knows about {rule}.",
                onclick: move |_| on_open_hub.call(()),
                "{rule}"
            }
            if !sentence.is_empty() {
                span {
                    class: "queue-hdr-sentence",
                    title: "{sentence}",
                    "{sentence}"
                }
            } else {
                span { class: "queue-hdr-sentence" }
            }
            span { class: "queue-hdr-count", "{count_text}" }
            span { class: "queue-hdr-actions",
                if let Some((index, n)) = info.bulk {
                    button {
                        class: "btn-edit-sm deviation-bulk-stack",
                        id: "{super::stack::bar_door_id(index)}",
                        "data-control": "queue-hdr-stack",
                        title: "Read all {n} row(s) of this rule stacked, each with the code around it, then confirm or reject the checked ones together.",
                        onclick: move |_| on_review_stacked.call(()),
                        "Review stacked"
                    }
                    button {
                        id: "{super::rule_options::header_control_id(\"confirm\", &group_slug)}",
                        class: "btn-run deviation-bulk-confirm",
                        "data-control": CONFIRM_ALL_CONTROL,
                        disabled: gate_wait.is_some(),
                        title: bulk_title(format!("Confirm every one of this rule's {n} row(s) in this table in one act: the convention is real and these are genuine exceptions. Identical to selecting them and confirming each. No reason required.")),
                        onclick: move |_| on_confirm_all.call(()),
                        "Confirm all {n}"
                    }
                    button {
                        id: "{super::rule_options::header_control_id(\"fp\", &group_slug)}",
                        class: "btn-restart deviation-bulk-fp",
                        "data-control": "queue-hdr-false-positive-all",
                        // The button RAISES the on-demand reason prompt, which names this
                        // group's own count. The reason is still required and still enforced
                        // in `TriageModel::dispose_with_undo`.
                        disabled: gate_wait.is_some(),
                        title: bulk_title(format!("Mark every one of this rule's {n} row(s) in this table as a false positive, in one act. Identical to selecting them and marking each. Asks for the required reason first.")),
                        onclick: move |_| on_false_positive_all.call(()),
                        "False positive all {n}"
                    }
                }
                super::rule_options::OptionPopover { rule_id: rule.clone(), group_slug: group_slug.clone() }
            }
        }
    }
}

/// The header of a FILE group: the path, truncated with an ellipsis, and the row count.
#[component]
pub(in crate::cockpit) fn QueueLabelHeader(label: String, row_count: usize) -> Element {
    rsx! {
        div { class: "queue-hdr queue-hdr-plain",
            span { class: "queue-hdr-sentence queue-hdr-label", title: "{label}", "{label}" }
            span { class: "queue-hdr-count", "{rows_label(row_count)}" }
        }
    }
}

/// The refusal the curator sees when a required reason is blank.
///
/// One function for every refusal path (the per-selection prompt, the bulk-bar prompt, and
/// the detail pane's own), because the require-reason invariant is ONE rule and a curator who
/// meets it worded three ways will reasonably wonder whether it is three rules. It names the
/// count for the same reason [`bulk_reason_heading`] does: a refusal that says "a finding"
/// while twelve rows wait is quietly wrong about the stakes.
pub(in crate::cockpit) fn reason_required_message(state: TriageState, count: usize) -> String {
    let noun = if count == 1 { "finding" } else { "findings" };
    format!(
        "A reason is required to move {count} {noun} to \u{201c}{}\u{201d}. It is recorded in \
         the draft and read by the report export.",
        state.label()
    )
}

/// WHAT a raised toolbar reason prompt will commit when the curator finishes typing.
///
/// The row set is SNAPSHOTTED at the moment the prompt opens, never re-read at commit time.
/// That is the whole reason this is a struct rather than two loose signals: the heading says
/// "3 findings", and the commit has to move those three. Re-reading `handle.selected_ids()`
/// after the curator has typed a sentence would let a stray click between the two change the
/// row set under a heading that already promised a number.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct ToolbarReasonPrompt {
    /// The disposition the reason is for. Only the two that require one ever appear here.
    pub state: TriageState,
    /// The findings the commit will move, carried by value on purpose.
    ///
    /// SELF-CONTAINED: not a `Vec<RowId>` resolved against `id_map`, nor a group INDEX resolved
    /// against `bulk_groups`. Both of those lists are rebuilt every render from the current
    /// visible row set, so between raising the prompt and committing it (as long as the curator
    /// takes to type a sentence) a re-sort, a column filter or a group collapse can change what
    /// the handle points at, after the heading has already promised a number. Carrying the rows
    /// makes "the count the curator read" and "the rows the commit moves" the same list by
    /// construction rather than by timing. Every raiser (the toolbar's selection buttons, the
    /// bar's "False positive all N", the stacked view's checked cards) passes its rows here.
    pub rows: Vec<FindingView>,
}

impl ToolbarReasonPrompt {
    /// How many findings this prompt's commit will move. Drives the heading, so the number the
    /// curator reads is the number the commit uses: the same `Vec`, counted once here and
    /// disposed once there.
    pub(in crate::cockpit) fn count(&self) -> usize {
        self.rows.len()
    }
}

/// THE QUEUE TOOLBAR'S ON-DEMAND REASON PROMPT (design §3, §9.2).
///
/// > The two always-visible reason textareas in the Queue toolbar. Replaced by on-demand
/// > prompts. An empty textarea the curator is not using is noise 95% of the time.
///
/// Props-only, for the reason `ProcessGate` and `QueueRuleHeader` are: SSR cannot click, so
/// the only way to render-test "the prompt the Ignore button raises" is to make the prompt a
/// component that can be handed its open state directly.
///
/// It is NOT the detail pane's prompt and must not be confused with it. The pane's prompt is
/// scoped to the pane's focus and disarms the `C`/`I`/`T`/`F` keys while it is open; this one
/// lives outside the pane entirely, so focusing it fires the pane's own `focusout` and the
/// keys disarm through the existing path rather than through a second rule. The two never
/// render at once in practice (the pane's opens from a pane gesture, this one from a toolbar
/// or bulk-bar gesture) and, critically, neither can commit the other's rows.
///
/// The heading comes from `camerata_ui_core::triage::bulk_reason_heading`, which NAMES THE
/// COUNT. The textareas this replaces never could: a box sitting beside a selection cannot
/// say how many rows the button next to it will move, and a bulk disposition is exactly where
/// "I thought that was three rows" is expensive.
#[component]
pub(in crate::cockpit) fn QueueReasonPrompt(
    /// The raised prompt. The parent mounts this component only when one is open.
    prompt: ToolbarReasonPrompt,
    /// The reason typed so far.
    reason: String,
    on_reason: Callback<String>,
    on_commit: Callback<()>,
    on_cancel: Callback<()>,
    /// Esc in the field, where it does something else than **Cancel**.
    #[props(default)]
    on_esc: Option<Callback<()>>,
    /// The DOM id of the reason field, so a refused command can put the keyboard back in it. Each
    /// place that mounts the prompt gives its own, because the stacked view's prompt can be up
    /// while the Queue's is.
    #[props(default = QUEUE_REASON_ID.to_string())]
    input_id: String,
) -> Element {
    let heading = bulk_reason_heading(prompt.state, prompt.count());
    rsx! {
        div { class: "queue-reason-prompt",
            crate::cockpit::esc::EscLayer { kind: camerata_ui_core::console_nav::Layer::Prompt, on_close: move |()| on_esc.unwrap_or(on_cancel).call(()) }
            label { class: "rule-modal-label", "{heading}" }
            textarea {
                id: "{input_id}",
                class: "addressee-input queue-reason-input",
                rows: "2",
                autofocus: true,
                placeholder: "why (the export reads this)",
                value: "{reason}",
                // Pre-focused for the same reason the pane's prompt is: a prompt that appears
                // on a re-render and takes no focus is a surface the curator has to go find
                // after asking for it.
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                oninput: move |e| on_reason.call(e.value()),
                onkeydown: move |e: KeyboardEvent| {
                    // Stop propagation even though this prompt sits outside the detail pane
                    // and the pane's keydown handler is on the pane element: the guarantee
                    // "a letter typed into a reason box is never read as a disposition" should
                    // not depend on where in the tree this happens to be mounted today.
                    e.stop_propagation();
                    match e.key() {
                        Key::Escape => on_esc.unwrap_or(on_cancel).call(()),
                        Key::Enter if !e.modifiers().contains(Modifiers::SHIFT) => {
                            e.prevent_default();
                            on_commit.call(());
                        }
                        _ => {}
                    }
                },
            }
            div { class: "queue-prompt-actions",
                button {
                    class: "btn-run queue-prompt-commit",
                    onclick: move |_| on_commit.call(()),
                    "Commit \u{2192}"
                }
                button {
                    class: "btn-edit-sm queue-prompt-cancel",
                    onclick: move |_| on_cancel.call(()),
                    "Cancel"
                }
            }
        }
    }
}

/// THE PROGRESS STRIP (work order B.7): one line of text above the Queue's table saying where the
/// review stands, `Undecided 187 of 612 · Confirmed 310 · Ignored 71 · FP 29 · Tech debt 15`.
///
/// Props-only. The words are `camerata_ui_core::progress::progress_text` and the numbers are the
/// `TriageCounts` the caller took from `TriageModel::counts`; nothing is counted here. It is the
/// same tally for every triage table (it counts the whole Queue), and it re-renders whenever the
/// disposition map changes, so a decision and an undo both move it.
///
/// *The review timer's part (INTERNAL, step 7a).* `eta` is the time-left text ("about 3h 10m left
/// at your pace"), drawn after the counts; the caller passes `None` until 20 decisions carry
/// measured time, and this strip never invents a number. `timer` is the timer's state text and
/// its Pause / Resume button (always visible, a native button so Tab reaches it), and
/// `on_open_stats` the door to the internal stats view. The button binds no key of its own, so
/// the pane keeps all of its keys, and it is marked so that pressing it is not itself counted as
/// the activity that resumes an idle timer.
///
/// *Accessibility.* It is plain text in a labelled group, readable in reading order. It is
/// deliberately NOT an `aria-live` region: the reviewer's way of working is a run of single key
/// presses, and every press changes two of these numbers, so a polite live region would queue a
/// re-reading of the whole line after each one over the top of the reader's own pace. The undo
/// bar already announces each decision; the strip is there to be read when asked for.
#[component]
pub(in crate::cockpit) fn ProgressStrip(
    /// The live tally over the Queue's rows.
    counts: TriageCounts,
    /// THE ESTIMATED TIME LEFT, as text ("about 3h 10m left at your pace"), drawn after the
    /// counts. `None` draws nothing: the estimate needs 20 measured decisions and this strip does
    /// not invent a number.
    #[props(default)]
    eta: Option<String>,
    /// The review timer's state text and button. `None` draws no timer.
    #[props(default)]
    timer: Option<camerata_ui_core::review_timer::TimerStripView>,
    /// The Pause / Resume button was pressed.
    #[props(default)]
    on_toggle_timer: Callback<()>,
    /// Open the internal stats view. `None` draws no door to it.
    #[props(default)]
    on_open_stats: Option<Callback<()>>,
) -> Element {
    let text = progress_text(counts);
    rsx! {
        div {
            class: "progress-strip",
            role: "group",
            "aria-label": "Review progress",
            title: "{FP_MEANING}",
            span { class: "progress-counts", "{text}" }
            if let Some(eta) = eta {
                span { class: "progress-eta", " \u{b7} {eta}" }
            }
            if let Some(timer) = timer {
                span { " \u{b7} " }
                // The one timer control, the same component the viewer and the stack draw.
                super::review::TimerControl { timer, on_toggle: on_toggle_timer }
            }
            if let Some(open) = on_open_stats {
                button {
                    class: "btn-edit-sm progress-stats-btn",
                    "data-tour": camerata_ui_core::walkthrough::target::REVIEW_TIME,
                    title: "Internal review-time stats. Never part of an export.",
                    onclick: move |_| open.call(()),
                    "Review time"
                }
            }
        }
    }
}

/// Whether **Process** is offered: it commits a baseline and files stories, so it needs both parts.
pub(super) fn processes_buckets() -> bool {
    crate::features::on(crate::features::Feature::RepoGitWrites)
        && crate::features::on(crate::features::Feature::GovernedDevelopment)
}

/// THE PROCESS GATE: the hint that says what is still outstanding, and the button that commits
/// the ignored and tech-debt buckets.
///
/// Its own props-only component (Pass 2 step 3) for the reason `QueueOrderBar` and
/// `QueueRuleHeader` are: SSR cannot click, and this gate lives inside `ScanResults`, which
/// sits behind `use_resource` network resources and is not SSR-testable at all. Step 1's build
/// note recorded exactly that as a coverage caveat — the gate's live bug (informational rows
/// blocking it forever) was fixed with only the pure derivation under test. As props-only data
/// the gate can now be rendered in any tally state, including the one this step introduces: a
/// Queue where everything is CONFIRMED, nothing is outstanding, and there is still nothing to
/// commit.
///
/// Every judgment it renders comes from [`TriageCounts`], which is unit-tested in core. This
/// component chooses words, not rules. It renders nothing unless [`processes_buckets`].
#[component]
pub(in crate::cockpit) fn ProcessGate(
    /// The live tally over the QUEUE rows (never the raw finding set — see
    /// `TriageModel::counts`).
    counts: TriageCounts,
    /// Whether a Process run is already in flight.
    processing: bool,
    /// Invoked when the button is clicked. The caller owns the commit itself.
    on_process: Callback<()>,
    /// The delivery notice to show under the button when the server refused an Ignore or a
    /// Tech debt on a client engagement (#814).
    #[props(default)]
    notice: Option<String>,
) -> Element {
    if !processes_buckets() {
        return rsx! {};
    }
    let outstanding = counts.outstanding();
    rsx! {
        div { class: "triage-process",
            if outstanding > 0 {
                // The exits are named in full. Before step 3 this sentence offered only
                // "Ignore or save as Tech debt", which was already incomplete (False positive
                // also resolves a row) and would now omit the one the curator reaches for
                // most.
                p { class: "section-hint",
                    "Resolve the {outstanding} remaining Unresolved finding(s) \u{2014} Confirm, \
                     Ignore, save as Tech debt, or mark a false positive \u{2014} before Processing."
                }
            } else if !counts.has_committable_work() {
                // The common end state once Confirm exists: every row decided, and nothing
                // for the server to do. Saying so beats a disabled button with no
                // explanation, which is the dead affordance the standing rule is about.
                p { class: "section-hint",
                    "Nothing to process: no findings were ignored or saved as tech debt. \
                     Confirmed and False positive are recorded in this draft and read by the \
                     report export; neither commits anything to a repository."
                }
            }
            div { class: "delivery-control",
                button {
                    class: "btn-run",
                    "data-control": crate::delivery_notice::CTRL_PROCESS_TRIAGE,
                    disabled: processing || !counts.can_process(),
                    onclick: move |_| on_process.call(()),
                    if processing { "Processing\u{2026}" } else { "Process ignored + tech-debt buckets" }
                }
                if let Some(notice) = notice {
                    crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_PROCESS_TRIAGE.to_string() }
                }
            }
        }
    }
}

/// The Kind chip's `(class, label, tooltip)` for a wire kind tag.
///
/// One function, THREE renderers: the Queue's Kind column cell, the docked detail pane's
/// header, and the rule hub strip all call it, so the badge a curator sees in the row, the
/// badge he sees in the pane describing that same row, and the badge in the hub joining them
/// can never say different things. The states are not colours of one thing — `unspecified` is
/// an ALARM about the pipeline and gets a red OUTLINE and its own label, which is why this is
/// hand-rolled rather than a chorale `RenderKind::Badge`.
///
/// The three INFORMATIONAL tags are listed here even though the Queue never shows one, because
/// the hub does: it is reachable from the Conventions, No convention and Not assessed panels,
/// and a convention row falling into the catch-all would be labelled "Unspecified" — an alarm
/// raised about a perfectly healthy row. Listing them also narrows the catch-all to what it
/// should always have been: a tag this UI does not recognise.
pub(in crate::cockpit) fn kind_chip_parts(tag: &str) -> (&'static str, &'static str, &'static str) {
    match tag {
        "convention_observed" => (
            "kind-chip kind-informational",
            "Convention observed",
            "The codebase follows this convention and no place departs from it. \
             Informational: there is nothing here to decide.",
        ),
        "no_convention" => (
            "kind-chip kind-informational",
            "No convention",
            "The codebase is split with no clear majority. One informational row per rule.",
        ),
        "not_assessed" => (
            "kind-chip kind-informational",
            "Not assessed",
            "The rule was armed but could not be evaluated. An honesty row: the scan cannot \
             vouch for it either way.",
        ),
        "defect" => ("kind-chip kind-defect", "Defect", "An objective fault."),
        "deviation" => (
            "kind-chip kind-deviation",
            "Deviation",
            "A consistency violation against the convention this codebase itself \
             predominantly follows. Same severity words as a defect, a different claim.",
        ),
        _ => (
            "kind-chip kind-unspecified",
            "Unspecified",
            "PIPELINE BUG: this row reached the UI with no kind, which means an unmapped \
             emission path. It is NOT a defect — it is a gap to fix upstream.",
        ),
    }
}

// ── THE RULE HUB (design §8) ─────────────────────────────────────────────────────────────

/// WHICH RULE the hub is open on, scoped exactly as `camerata_ui_core::triage::rule_hub` is.
///
/// Carries the repo as well as the rule id because the hub is a per-`(repo, rule)` view: in a
/// multi-repo scan one repo can honestly follow a convention while another deviates from it,
/// and a hub keyed on the rule id alone would merge two different assessments into one strip
/// that states a contradiction as a fact.
#[derive(Clone, PartialEq, Debug)]
pub(in crate::cockpit) struct RuleHubRequest {
    pub repo: String,
    pub rule_id: String,
}

/// THE "THIS RULE IN THIS SCAN" STRIP (design §8) — the one join the workbench builds.
///
/// > Rule -> everything about that rule. This is THE join, and it gets the investment.
///
/// Props-only over `camerata_ui_core::triage::RuleHubView`, which is already the flat owned
/// shape (the same discipline as `RuleHeaderInfo` and `DetailPaneRow`): every judgement —
/// which surface the rule is on, what its outcome sentence is, how many sites it touches,
/// whether the invariant is violated — is made in core and unit-tested there. This component
/// chooses words and pixels. SSR can therefore render it in every state, including the two
/// that matter most and are hardest to reach by clicking: a conflicting rule, and a deviation
/// whose denominator the producer could not establish.
///
/// ## The one honesty constraint, rendered
///
/// §8: "conforming sites are not in the data (only counts), so there is no 'show me the 45
/// conforming endpoints' link to offer. Do not fabricate one." The conforming count is
/// therefore rendered as TEXT that says so in the same breath, and the strip offers exactly
/// ONE navigation control: `hub.jump`, the single surface this rule lives on.
#[component]
pub(in crate::cockpit) fn RuleHubStrip(
    hub: RuleHubView,
    /// "Take me to this rule." Invoked with `hub.jump` — never with a surface the caller
    /// chose, so the button and the derivation cannot disagree about where the rule is.
    on_jump: Callback<KindSurface>,
    /// THE ALTERNATIVES CONTEXT (design §9.1), for a multi-option rule the audit evaluated.
    /// `None` for a single-option rule, and for any rule the audit recorded no recommendation
    /// for — which is the majority, so this must render nothing at all rather than an empty
    /// "Evaluated against: (none)" line.
    ///
    /// Read-only here, and deliberately so. The Change select and the staged-override re-run
    /// flow live on the rule's group header (the Option popover) and in the Rule options view,
    /// both over one source. This strip carries the FACT and its justification, on the surface
    /// every rule id already opens.
    ///
    /// Defaulted so the strip's existing render tests — which assert, among other things,
    /// that the hub offers exactly ONE control — keep compiling and asserting unchanged.
    #[props(default)]
    alternatives: Option<AlternativeControlsRow>,
    /// A ruling on the standard of this rule (convention model, design section 8): accept an
    /// option, leave it to the client, or withdraw the ruling. `None` renders the model's lists
    /// with no controls.
    #[props(default)]
    on_ruling: Option<Callback<RulingAction>>,
    /// Open the code viewer on a place (a finding row's key, when the place is one).
    #[props(default)]
    on_open_place: Option<Callback<PlaceOpen>>,
) -> Element {
    let (kind_class, kind_label, kind_tip) = kind_chip_parts(hub.kind_tag);
    let model = hub
        .convention
        .as_ref()
        .map(camerata_ui_core::convention_view::convention_view);
    let jump = hub.jump;
    let jump_label = match jump {
        KindSurface::Queue => "Show in the Queue, filtered to this rule".to_string(),
        other => format!("Show in \u{201c}{}\u{201d}", other.label()),
    };
    rsx! {
        div { class: "rule-hub",
            p { class: "rule-hub-eyebrow", "This rule in this scan" }
            div { class: "rule-hub-head",
                span { class: "rule-hub-id", "{hub.rule_id}" }
                span { class: "{kind_class}", title: "{kind_tip}", "{kind_label}" }
                if !hub.repo.is_empty() {
                    span { class: "rule-modal-tag", "{hub.repo}" }
                }
            }
            p { class: "rule-hub-outcome", "{hub.outcome}" }
            div { class: "rule-hub-meta",
                span { class: "rule-modal-tag", "{hub.row_count} row(s)" }
                // Sites, not rows. A merged finding touches several places and is still ONE
                // decision; conflating the two is the shape C5 shipped.
                span { class: "rule-modal-tag", "{hub.site_count} site(s)" }
                if let Some(label) = hub.convention_label.clone() {
                    span { class: "rule-modal-tag rule-hub-convention", "convention \u{b7} {label}" }
                }
                // The Evaluated-against fact, shared with the rule options
                // (design §9.1) to the surface that is reachable from every rule id.
                //
                // The raw OPTION ID, and only when the richer line below is absent. When the
                // audit recorded a recommendation for this rule, that line carries the
                // authored LABEL instead — which is what the curator reads everywhere else,
                // and the id is an internal key he has no reason to decode. Rendering both
                // would state one fact twice in two vocabularies.
                if alternatives.is_none() {
                    if let Some(opt) = hub.evaluated_option_id.clone() {
                        span { class: "rule-modal-tag rule-hub-evaluated", "evaluated against \u{b7} {opt}" }
                    }
                }
            }
            // THE ALTERNATIVES CONTEXT (design §9.1): what option this rule was judged
            // against, who chose it, the evidence behind the choice, and WHY — the answer the
            // panel's "Why?" button reveals, rendered directly.
            //
            // Directly, rather than behind a Why? button of its own, for two reasons. The hub
            // is an overlay the curator opened deliberately on ONE rule, so three sentences
            // about that rule are what he came for, not something to hide behind a second
            // click; and a modal raised from inside a modal is a worse surface than the text
            // it would reveal. The panel keeps its button because it lists many rules at once
            // and inline reasoning for all of them would be a wall.
            //
            // It also adds NO control, which is load-bearing: §8's "the hub offers exactly one
            // navigation and no link graph" is pinned by a test that counts the rendered
            // buttons, and this line is read-only precisely so that invariant survives it.
            if let Some(alt) = alternatives.clone() {
                div { class: "rule-hub-alt",
                    p { class: "rule-hub-alt-line",
                        "Evaluated against: "
                        strong { "{alt.evaluated_label}" }
                        span { class: "{alt.badge_class}", "{alt.badge_text}" }
                        if alt.accepted {
                            span { class: "rec-badge rec-badge-accepted", "Accepted" }
                        }
                        if !alt.applicable {
                            span { class: "rec-not-applicable", "Not applicable to this repo" }
                        }
                    }
                    if let Some(ev) = alt.evidence.clone() {
                        span { class: "rec-evidence", "Evidence: {ev}" }
                    }
                    p { class: "rule-hub-alt-why",
                        if alt.reasoning.trim().is_empty() {
                            "No reasoning was recorded for this recommendation."
                        } else {
                            "{alt.reasoning}"
                        }
                    }
                    if alt.hallucinated {
                        span { class: "rec-hallucinated-note",
                            "The model did not return a valid choice for this rule; this is the selected or default option shown instead."
                        }
                    }
                    // Where the DECISION lives, named rather than implied. §9.1 wanted the
                    // Change select here too; it lives on the rule's group header and in the
                    // Rule options view, and a curator reading "Override, pending re-run"
                    // with no way to act on it here needs to be told where the control is.
                    p { class: "rule-hub-alt-where",
                        if hub.convention.is_some() {
                            "Rule on this with the controls below, or in the \u{201c}Rule options\u{201d} view of the Queue."
                        } else {
                            "Change this, or re-run a staged override, on the rule\u{2019}s group header or in the \u{201c}Rule options\u{201d} view of the Queue."
                        }
                    }
                }
            }
            // COUNTS ONLY, and the sentence says why. Offering a link here would be inventing
            // a data set: the pipeline reports deviating sites and a total, never the
            // conforming set.
            // The convention model: what the engine found, where the standard came from, the places
            // by status (each opens the viewer) and the controls that rule on it.
            if let Some(m) = model.clone() {
                div { class: "rule-hub-model",
                    p { class: "rule-hub-model-found", "{m.engine_line}" }
                    p { class: "rule-hub-model-origin", "Standard: {m.origin}" }
                    if let Some(d) = m.differs_line.clone() {
                        p { class: "rule-hub-model-differs", "{d}" }
                    }
                    for g in m.groups.iter() {
                        div { class: "rule-hub-places",
                            p { class: "rule-hub-places-h", "{g.title}" }
                            ul {
                                for (at, pl) in g.places.iter().enumerate() {
                                    {
                                        let open = PlaceOpen {
                                            repo: pl.repo.clone(),
                                            path: pl.path.clone(),
                                            line: pl.line,
                                        };
                                        rsx! {
                                            li { key: "{at}:{pl.path}:{pl.line}",
                                                button {
                                                    class: "rule-hub-link rule-hub-place",
                                                    "data-place": "{pl.path}:{pl.line}",
                                                    onclick: move |_| {
                                                        if let Some(cb) = on_open_place {
                                                            cb.call(open.clone());
                                                        }
                                                    },
                                                    "{pl.path}:{pl.line}"
                                                }
                                                if !pl.note.is_empty() {
                                                    span { class: "rule-hub-place-note", " {pl.note}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(msg) = m.not_recorded {
                        p { class: "rule-hub-not-recorded", "{msg}" }
                    }
                    if on_ruling.is_some() {
                        div { class: "rule-hub-rulings",
                            if let Some(a) = m.accept.clone() {
                                {
                                    let id = a.option_id.clone().unwrap_or_default();
                                    rsx! {
                                        button {
                                            class: "btn-edit-sm rule-hub-accept",
                                            "data-control": CTRL_ACCEPT,
                                            onclick: move |_| {
                                                if let Some(cb) = on_ruling {
                                                    cb.call(RulingAction::Accept(id.clone()));
                                                }
                                            },
                                            "{a.label}"
                                        }
                                        p { class: "rule-hub-effect", "{a.effect}" }
                                    }
                                }
                            }
                            if !m.others.is_empty() {
                                select {
                                    class: "rule-hub-other-option",
                                    "data-control": CTRL_OTHER_OPTION,
                                    onchange: move |e| {
                                        let v = e.value();
                                        if !v.is_empty() {
                                            if let Some(cb) = on_ruling {
                                                cb.call(RulingAction::Accept(v));
                                            }
                                        }
                                    },
                                    option { value: "", "Choose another option" }
                                    for o in m.others.iter() {
                                        option { value: "{o.option_id.clone().unwrap_or_default()}", "{o.label}" }
                                    }
                                }
                                p { class: "rule-hub-effect", "{m.others[0].effect}" }
                            }
                            button {
                                class: "btn-ghost rule-hub-leave",
                                "data-control": CTRL_LEAVE,
                                onclick: move |_| {
                                    if let Some(cb) = on_ruling {
                                        cb.call(RulingAction::Leave);
                                    }
                                },
                                "{m.leave.label}"
                            }
                            p { class: "rule-hub-effect", "{m.leave.effect}" }
                            if let Some(id) = m.withdraw.clone() {
                                button {
                                    class: "btn-ghost rule-hub-withdraw",
                                    "data-control": CTRL_WITHDRAW,
                                    onclick: move |_| {
                                        if let Some(cb) = on_ruling {
                                            cb.call(RulingAction::Withdraw(id.clone()));
                                        }
                                    },
                                    "Withdraw"
                                }
                            }
                        }
                    }
                }
            }
            if let Some(c) = hub.conforming.filter(|_| hub.convention.is_none()) {
                p { class: "rule-hub-conforming",
                    "{c.conforming} of {c.assessed} assessed sites conform. The conforming sites are not in the scan data \u{2014} only the counts \u{2014} so there is nothing here to open."
                }
            }
            // The invariant, surfaced rather than re-decided. `conflict_surfaces` is
            // `rules_on_multiple_surfaces`' own verdict for this (repo, rule).
            if !hub.conflict_surfaces.is_empty() {
                {
                    let names: Vec<&'static str> =
                        hub.conflict_surfaces.iter().map(|s| s.label()).collect();
                    rsx! {
                        p { class: "rule-hub-conflict",
                            "This rule is listed on more than one tab: {names.join(\", \")}. {SURFACE_CONFLICT_MEANING}"
                        }
                    }
                }
            }
            div { class: "rule-hub-actions",
                button {
                    class: "btn-edit-sm rule-hub-jump",
                    onclick: move |_| on_jump.call(jump),
                    "{jump_label}"
                }
            }
        }
    }
}

/// What the reviewer asked of the standard of a rule with options.
#[derive(Clone, PartialEq, Debug)]
pub(in crate::cockpit) enum RulingAction {
    /// Set this option as the convention.
    Accept(String),
    /// No recommendation, leave it to the client.
    Leave,
    /// Withdraw the ruling with this id.
    Withdraw(String),
}

/// The inspection's convention records with the server's active rulings shown on them. The records
/// are the inspection's own and never hold a ruling (rulings are stored beside the decisions), so
/// the standard of a ruled rule is what the ruling says: the reviewer's option, or left to the
/// client, with the ruling's id so it can be withdrawn.
pub(in crate::cockpit) fn with_rulings(
    conventions: &[camerata_api_types::audit::RuleConvention],
    rulings: &[camerata_api_types::decisions::StandardRuling],
) -> Vec<camerata_api_types::audit::RuleConvention> {
    use camerata_api_types::audit::{StandardSource, StandardState};
    use camerata_api_types::decisions::StandardChoice;
    conventions
        .iter()
        .map(|c| {
            let mut c = c.clone();
            let ruling = rulings.iter().rev().find(|r| {
                r.is_active() && r.repo == c.repo && r.rule_id.eq_ignore_ascii_case(&c.rule_id)
            });
            if let Some(r) = ruling {
                c.standard = match &r.choice {
                    StandardChoice::Accept { option_id } => StandardState {
                        option_id: Some(option_id.clone()),
                        source: StandardSource::Reviewer,
                        ruling_id: Some(r.id.clone()),
                        ..StandardState::default()
                    },
                    StandardChoice::LeaveToClient => StandardState {
                        left_to_client: true,
                        ruling_id: Some(r.id.clone()),
                        ..StandardState::default()
                    },
                };
            }
            c
        })
        .collect()
}

/// A place the reviewer asked to open in the code viewer.
#[derive(Clone, PartialEq, Debug)]
pub(in crate::cockpit) struct PlaceOpen {
    pub repo: String,
    pub path: String,
    pub line: usize,
}

/// What each ruling control of the hub is called in its `data-control` attribute. The tests find
/// the controls by these, and a value that is not a literal reaches the DOM as an attribute they
/// can read.
pub(in crate::cockpit) const CTRL_ACCEPT: &str = "accept";
pub(in crate::cockpit) const CTRL_OTHER_OPTION: &str = "other-option";
pub(in crate::cockpit) const CTRL_LEAVE: &str = "leave";
pub(in crate::cockpit) const CTRL_WITHDRAW: &str = "withdraw";

/// THE RULE HUB MODAL: the strip in an overlay, reachable from every surface that shows a
/// rule id.
///
/// ## Why this is not a strip bolted onto `RuleDetailModal`
///
/// Design §8 says "the existing rule detail modal gains a 'this rule in this scan' strip".
/// The existing modal is [`crate::cockpit::rules::RuleDetailModal`], and it is driven by a
/// `ProposedRuleView` — the corpus row for a rule the scan PROPOSED. A scan's findings include
/// rule ids with no proposed-rule row at all (the deterministic content-rule floor, external
/// tool previews, the model's advisory ids), so hanging the hub off that modal would make the
/// hub unreachable for exactly the rules whose provenance a curator is most likely to question.
/// The hub is therefore its own overlay over core's `rule_hub` derivation, which needs nothing
/// but the scan's own rows; where a `ProposedRuleView` does exist, the full rule detail stays
/// one further click away, the same relationship the detail pane has with the finding modal.
/// The DOM id of the Rule Hub modal, which takes keyboard focus when it opens.
pub(in crate::cockpit) const RULE_HUB_ID: &str = "camerata-rule-hub";

#[component]
pub(in crate::cockpit) fn RuleHubModal(
    hub: RuleHubView,
    on_jump: Callback<KindSurface>,
    on_close: Callback<()>,
    /// See [`RuleHubStrip`]'s `alternatives`. Passed straight through.
    #[props(default)]
    alternatives: Option<AlternativeControlsRow>,
    #[props(default)] on_ruling: Option<Callback<RulingAction>>,
    #[props(default)] on_open_place: Option<Callback<PlaceOpen>>,
) -> Element {
    rsx! {
        div { class: "rule-modal-overlay", onclick: move |_| on_close.call(()),
            // Focusable, and focused on open, so Esc closes it: while it was the only overlay
            // without a key handler, a click inside it left Esc with nowhere to go. The tab stop
            // also means a click on any text inside keeps focus here rather than dropping to the
            // page.
            div {
                class: "rule-modal rule-hub-modal",
                id: RULE_HUB_ID,
                tabindex: "0",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                onkeydown: move |e: KeyboardEvent| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        on_close.call(());
                    }
                },
                crate::cockpit::esc::EscLayer { on_close: move |()| on_close.call(()) }
                div { class: "rule-modal-head",
                    span { class: "rule-modal-id", "{hub.rule_id}" }
                    button {
                        class: "rule-modal-close",
                        onclick: move |_| on_close.call(()),
                        "\u{2715}"
                    }
                }
                crate::cockpit::framework_refs::RuleFrameworkRefs { rule_id: hub.rule_id.clone() }
                RuleHubStrip { hub, on_jump, alternatives, on_ruling, on_open_place }
            }
        }
    }
}
