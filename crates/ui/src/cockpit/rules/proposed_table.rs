use super::*;

/// The html id of the Start button of the Start panel, below the rules table.
pub(in crate::cockpit) const RUN_INSPECTION_ID: &str = "run-inspection";

/// The rules ticked in the table on screen, read from the table at the moment of the call. The
/// shared map follows each tick one step later (an effect after the redraw), so a button pressed
/// right after a tick reads the ticks here. Reading them also puts them in the shared map. `None`
/// while no rules table has been drawn.
#[derive(Clone, Copy)]
pub(in crate::cockpit) struct TicksOnScreen(pub Signal<Option<Callback<(), Vec<String>>>>);

impl TicksOnScreen {
    /// Put the ticks on screen in the shared map now. For whatever makes the table go away: a tick
    /// of the same moment would go with it, because the effect that keeps it no longer runs.
    pub(in crate::cockpit) fn keep(self) {
        let on_screen = *self.0.peek();
        if let Some(ticks) = on_screen {
            ticks.call(());
        }
    }
}

/// The proposed-rules table with SELECTION (chorale checkboxes) — accept/reject
/// each rule into the approved starter set.
///
/// Per-repo: `rules` is the subset bound to `view_repo` (the repo this table represents),
/// and `repo_selection` is the lifted, shared `repo -> selected rule ids` map: this table seeds
/// its checkboxes from `view_repo`'s saved set (or the recommended rules on first view) and writes
/// the live selection back to it on every tick, so switching repos preserves each repo's own picks
/// and the Start panel (`StartPanel`), which acts on the ticks, finds them there. It does so from
/// the first moment, also while the saved draft is still being read: only the saving of the draft
/// waits for that. An empty `view_repo` is the single-repo / non-split case (one entry, under the
/// sentinel key).
#[component]
pub(in crate::cockpit) fn ProposedRulesTable(
    rules: Vec<ProposedRuleView>,
    #[props(default)] view_repo: String,
    #[props(default)] repo_selection: Signal<std::collections::HashMap<String, Vec<String>>>,
) -> Element {
    let chosen = use_context::<Signal<std::collections::HashMap<String, String>>>();
    // The repo whose table is in view — option choices (`chosen`) are keyed per repo, so the
    // highlight + needs-a-choice check read THIS repo's picks.
    let viewed_repo = use_context::<Signal<String>>();
    // Set once the saved draft's ticks have been put in `repo_selection`: the table then takes them
    // over (see the restore below). Provided as context by ScanResults. It stays false when there
    // is no draft, when the draft holds no ticks and when it could not be read, so the ticks on
    // screen simply stay.
    let saved_ticks_in = use_context::<Signal<bool>>();
    // Mint the row ids ONCE and persist them. `RowId::new()` is random, so doing this
    // in the render body would generate fresh ids every re-render: the Table keeps the
    // ids from its first render (use_table runs its initializer once), while id_map /
    // domain_rows / selected_set would rebuild with NEW ids that no longer match. That
    // desync is exactly why the multi-select and the table didn't share selection and
    // why "select at least one rule" fired with rules visibly ticked. use_hook persists
    // the same Vec (same RowIds) for the life of the component.
    let rows: Vec<(RowId, ProposedRuleView)> = use_hook({
        let rules = rules.clone();
        move || rules.iter().map(|r| (RowId::new(), r.clone())).collect()
    });
    let id_map: std::collections::HashMap<RowId, ProposedRuleView> =
        rows.iter().map(|(r, p)| (*r, p.clone())).collect();
    // The rows to PRE-SELECT on mount. If this repo already has a saved selection in the
    // lifted map, restore exactly that (so switching repos preserves each repo's picks);
    // otherwise fall back to the recommended rules (the first-view default). Derived BEFORE
    // use_table consumes `rows`.
    let suggested_ids: Vec<RowId> = {
        // THIS table's saved selection (manual non-recommended picks are restored exactly, not
        // re-derived from `recommended`), or, on a first view, all auto-recommended rules:
        // grounded/verified rules whose provenance has been reviewed against a real source.
        // Draft + needs_recheck rules appear listed but unchecked so the architect must opt them
        // in explicitly. Rules that are selected but still need an alternative are highlighted
        // yellow. One function with the Start panel, so the two agree before the first write-back.
        let ticked: std::collections::HashSet<String> =
            ticked_rule_ids(&repo_selection.peek(), &view_repo, &rules)
                .into_iter()
                .collect();
        rows.iter()
            .filter(|(_, p)| ticked.contains(&p.id))
            .map(|(r, _)| *r)
            .collect()
    };
    let mut domain_rows: std::collections::BTreeMap<String, Vec<RowId>> = Default::default();
    for (rid, p) in &rows {
        let d = if p.domain.is_empty() {
            "general".to_string()
        } else {
            p.domain.clone()
        };
        domain_rows.entry(d).or_default().push(*rid);
    }
    // Distinct domains (sorted, "general" for blank — matches the cell value) for the
    // Domain column's multi-select filter options.
    let domain_options: Vec<String> = domain_rows.keys().cloned().collect();
    let handle =
        use_table(move || TableState::new(rows.clone(), rule_columns(domain_options.clone())));
    // The row-detail modal is hosted by ScanResults (OUTSIDE this table's subtree)
    // via a shared signal: a row click writes the rule here, ScanResults renders the
    // modal. Hosting the full-screen overlay outside the Table avoids a Dioxus-desktop
    // quirk where mounting it as a SIBLING of the table left a ghost node that
    // swallowed the next click, so the modal wouldn't reopen after being closed.
    let mut detail_rule = use_context::<Signal<Option<ProposedRuleView>>>();
    let id_map_click = id_map.clone();
    // Switch to INFINITE SCROLL (not paginated) and LOAD EVERY rule so selection/audit
    // cover all domains (paginated select-all only grabbed the first page — that's why
    // whole domains like api-layer were missing from the audit), and PRE-SELECT the
    // suggested rules. Once, on mount. The grouping + collapse-by-default is owned by
    // `CamerataTable` (via `group_by`); it loads every row into one view, then collapses.
    use_hook(move || {
        handle.set_pagination_mode(PaginationMode::InfiniteScroll);
        let _ = handle.set_page_size(5000);
        for rid in &suggested_ids {
            handle.set_selection(*rid, true);
        }
        // The "needs_option" column is an internal filter seam only (see rule_columns) —
        // never shown as a real table column or per-column filter widget.
        handle.set_column_visibility(ColumnId("needs_option"), false);
    });
    // Publish the live selected-rule count to ScanResults (Step 2) so its cost estimate
    // tracks what the user has ticked, AND persist this repo's selection back to the lifted
    // map so a repo switch (which remounts this table) restores it. Reactive: re-runs
    // whenever the selection changes. ProposedRulesTable only mounts inside ScanResults,
    // which provides the count signal.
    let mut selected_count = use_context::<Signal<usize>>();
    let id_map_writeback = id_map.clone();
    let id_map_now = id_map.clone();
    let view_repo_wb = view_repo.clone();
    let view_repo_now = view_repo.clone();
    let mut repo_selection_wb = repo_selection;
    let mut repo_selection_now = repo_selection;
    // One-shot restore: when the saved draft's ticks are put in repo_selection, apply them to the
    // checkboxes. use_hook's pre-select ran ONCE at mount, before the draft was read, so until
    // then the checkboxes show the recommended rules or what the operator ticked since. A table
    // mounted after that moment has the saved ticks already. `selection_restored` keeps this from
    // running again and fighting the user's live ticks.
    //
    // REGISTRATION ORDER MATTERS: This effect must be registered BEFORE the writeback effect
    // below. Dioxus runs effects in registration order when multiple effects are dirtied by the
    // same signal change. The restore must apply the saved picks to the checkboxes FIRST; then the
    // writeback reads those corrected checkboxes and writes them back to repo_selection.
    let mut selection_restored = use_signal(|| *saved_ticks_in.peek());
    {
        let id_map_restore = id_map.clone();
        let view_repo_restore = view_repo.clone();
        use_effect(move || {
            if selection_restored() || !saved_ticks_in() {
                return;
            }
            let map = repo_selection.peek().clone();
            if let Some(saved_ids) = map.get(&selection_key(&view_repo_restore)) {
                let saved_set: std::collections::HashSet<String> =
                    saved_ids.iter().cloned().collect();
                // Clear ALL current checkboxes then re-apply only the saved set.
                let current = handle.selected_ids();
                for rid in &current {
                    handle.set_selection(*rid, false);
                }
                for (rid, rule) in &id_map_restore {
                    if saved_set.contains(&rule.id) {
                        handle.set_selection(*rid, true);
                    }
                }
            }
            // Also when there is no saved entry for this repo (what is on screen is then already
            // right). This unblocks the writeback effect.
            selection_restored.set(true);
        });
    }
    use_effect(move || {
        // Every tick is written back at once, before the draft is read too. Only between the moment
        // the saved ticks are put in the map and the moment the restore above has applied them do
        // the checkboxes still show the older ticks: writing those would lose the saved ones.
        if saved_ticks_in() && !selection_restored() {
            return;
        }
        let live_ids: Vec<String> = handle
            .selected_ids()
            .iter()
            .filter_map(|rid| id_map_writeback.get(rid).map(|r| r.id.clone()))
            .collect();
        // ALWAYS write this table's live selection into the lifted map (under its key), then
        // report the cross-repo total for the cost estimate. The single-repo case writes under
        // the sentinel key so its picks — recommended AND manual — persist into the auto-saved
        // draft and are restored on remount, instead of resetting to recommended-only.
        let mut map = repo_selection_wb.peek().clone();
        map.insert(selection_key(&view_repo_wb), live_ids);
        let total: usize = map.values().map(|v| v.len()).sum();
        repo_selection_wb.set(map);
        selected_count.set(total);
    });
    let ticks_now = use_callback(move |()| -> Vec<String> {
        let key = selection_key(&view_repo_now);
        // The saved ticks are in the map and not in the checkboxes yet: they are the ones that count.
        if *saved_ticks_in.peek() && !*selection_restored.peek() {
            if let Some(saved) = repo_selection.peek().get(&key) {
                return saved.clone();
            }
        }
        let ticks: Vec<String> = handle
            .selected_ids()
            .iter()
            .filter_map(|rid| id_map_now.get(rid).map(|r| r.id.clone()))
            .collect();
        if repo_selection.peek().get(&key) != Some(&ticks) {
            repo_selection_now.write().insert(key, ticks.clone());
        }
        ticks
    });
    use_hook(move || {
        if let Some(TicksOnScreen(mut on_screen)) = try_consume_context() {
            on_screen.set(Some(ticks_now));
        }
    });
    // The VIEWED table's live selection (rule ids). This is the ONE "selected" set shared
    // by the per-row highlight, the "Needs option" filter toggle below, and (layered with
    // repo_selection) the audit/arm gate — so none of them can diverge on what's selected.
    let selected_rule_ids: std::collections::HashSet<String> = handle
        .selected_ids()
        .iter()
        .filter_map(|rid| id_map.get(rid).map(|r| r.id.clone()))
        .collect();
    // Rules that are BOTH selected (in this table) AND still unresolved — they have options
    // but neither a chosen alternative nor a usable default directive. Computed via the shared
    // `rules_needing_option_chosen` predicate (ui-core) so the row highlight, this table's
    // "Needs option" filter, and the informational hint below can never disagree about which
    // rules still need a choice. Recomputed each render (reads `chosen` + the live
    // selection), so picking an alternative or (de)selecting a row updates it immediately.
    let cur_repo = viewed_repo();
    let needs_choice_hl: std::collections::HashSet<String> = {
        let cur_repo = cur_repo.clone();
        rules_needing_option_chosen(id_map.values(), &selected_rule_ids, move |rid: &str| {
            chosen.read().get(&chosen_key(&cur_repo, rid)).cloned()
        })
    };
    // The SELECTED unresolved rules ACROSS EVERY REPO's picks. Audit-integrated alternative
    // recommendation (docs/design/2026-09-22_audit-integrated-alternatives.md) removed the hard
    // gate this used to drive: an unresolved rule no longer blocks audit or arm — the audit
    // itself now recommends an alternative when none is chosen. This set is kept ONLY to power
    // the informational "these still need a choice" hint below (and the yellow row highlight /
    // "Needs option" filter above); it never disables a button.
    let unresolved_selected = unresolved_rule_ids(
        &rules,
        &repo_selection.peek(),
        &view_repo,
        &selected_rule_ids.iter().cloned().collect::<Vec<_>>(),
        &cur_repo,
        &chosen.read(),
    );
    let has_unresolved = !unresolved_selected.is_empty();

    // ── "Needs option" table filter ────────────────────────────────────────────────────
    // A toggle that narrows the table to EXACTLY `needs_choice_hl` (selected-but-unresolved
    // — the same set the row highlight above uses), routed through chorale's OWN filter
    // pipeline via an always-hidden `needs_option` column (see `rule_columns`) so it
    // AND-composes with any domain/search filter already active, instead of introducing a
    // second, competing notion of "which rows are visible". Hidden when there's nothing to
    // filter to (`has_needs_option_rows` is false).
    let mut needs_option_only = use_signal(|| false);
    let has_needs_option_rows = !needs_choice_hl.is_empty();
    {
        let id_map_filter = id_map.clone();
        let cur_repo_filter = viewed_repo;
        use_effect(move || {
            // Recompute INSIDE the effect (not from a captured outer value) so its reactive
            // reads of `chosen` / `handle`'s selection / `needs_option_only` are tracked —
            // that's what makes the effect re-fire (and re-apply the filter) the moment the
            // architect picks an alternative or changes the selection while the toggle is on.
            let on = needs_option_only();
            let chosen_map = chosen.read();
            let cur_repo = cur_repo_filter();
            let selected_ids: std::collections::HashSet<String> = handle
                .selected_ids()
                .iter()
                .filter_map(|rid| id_map_filter.get(rid).map(|r| r.id.clone()))
                .collect();
            let needing =
                rules_needing_option_chosen(id_map_filter.values(), &selected_ids, |rid: &str| {
                    chosen_map.get(&chosen_key(&cur_repo, rid)).cloned()
                });
            let desired = if on && !needing.is_empty() {
                Some(FilterValue::MultiSelect(needing))
            } else {
                None
            };
            // Compare via `peek()` (no subscription) before writing: `set_filter` dispatches
            // through the SAME table-state signal this effect reads via `selected_ids()`
            // above, so an unconditional write would re-notify this very effect on every
            // fire. The equality guard makes it settle after one harmless extra run instead
            // of looping.
            let current = handle
                .signal()
                .peek()
                .filters
                .get(&ColumnId("needs_option"))
                .cloned();
            if current != desired {
                handle.set_filter(ColumnId("needs_option"), desired);
            }
        });
    }

    // Row-cell renderer for the Type (enforcement modality) column: a native `title`
    // tooltip with the modality definition. Mirrors ProjectRulesTable / AllRulesTable.
    let rule_type_renderers = {
        let mut m: std::collections::HashMap<ColumnId, RowCellRenderer<ProposedRuleView>> =
            std::collections::HashMap::new();
        m.insert(
            ColumnId("enf_type"),
            std::sync::Arc::new(move |r: &ProposedRuleView, _val: &CellValue| {
                let enf = r.enforcement.as_str();
                let tip = enforcement_tooltip(enf);
                let label = if enf.is_empty() { "\u{2014}" } else { enf };
                rsx! { span { title: "{tip}", "{label}" } }
            }) as RowCellRenderer<ProposedRuleView>,
        );
        RowCellRenderers::new(m)
    };

    rsx! {
        // "Needs option" filter toggle — hidden entirely when nothing needs a choice (no
        // dead control, no empty-and-confusing filtered state to land in).
        if has_needs_option_rows {
            div { class: "rules-table-toolbar",
                label { class: "audit-thorough-toggle",
                    input {
                        r#type: "checkbox",
                        checked: needs_option_only(),
                        onchange: move |e| needs_option_only.set(e.checked()),
                    }
                    span { "Needs option" }
                }
                span { class: "rules-table-hint",
                    "Show only selected rules that still need an alternative chosen (same set highlighted yellow below)."
                }
            }
        }
        // Per-domain "select all" is now native: the table is grouped by domain and
        // chorale renders a tri-state select-all checkbox in each group header
        // (selection_enabled + grouping), so the old custom "Select rules by domain"
        // dropdown is gone.
        CamerataTable {
            handle,
            sort_enabled: true,
            selection_enabled: true,
            filter_enabled: true,
            row_cell_renderers: rule_type_renderers,
            // Grouped by domain; the wrapper collapses every group on mount.
            group_by: vec![ColumnId("domain")],
            // chorale: expand-all / collapse-all control in the grouped header. The table is
            // grouped by domain and mounts collapsed, so this lets the architect open every
            // domain's rules (and re-collapse them) in one click.
            group_expand_toggle: true,
            // Highlight a rule yellow ONLY while it's selected AND still needs an alternative
            // chosen — that's the state that blocks audit/arm. Unselected = no highlight;
            // selected-and-resolved = the normal blue selection. Clears when a choice is made.
            // `needs_choice_hl` is already selected-AND-unresolved (rules_needing_option_chosen),
            // so membership alone drives the highlight — no separate selection check needed.
            row_class: RowClass::new(move |r: &ProposedRuleView| {
                needs_choice_hl.contains(&r.id).then(|| "rule-row-needs-choice".to_string())
            }),
            on_row_click: Callback::new(move |rid: RowId| {
                if let Some(r) = id_map_click.get(&rid) {
                    detail_rule.set(Some(r.clone()));
                }
            }),
        }
        // Informational only — this no longer disables audit or arm (the audit recommends an
        // alternative for any rule left unresolved). Highlighted yellow above so the architect
        // can still choose one deliberately if they'd rather not wait for the recommendation.
        if has_unresolved {
            div { class: "rule-gate-warning", role: "alert",
                span { class: "rule-gate-warning-icon", "\u{26A0}" }
                span {
                    "These selected rules have no alternative chosen yet (highlighted yellow above): "
                    strong { "{unresolved_selected.join(\", \")}" }
                    ". The inspection will recommend one for you automatically; click a rule to choose one yourself if you'd rather decide now."
                }
            }
        }
    }
}

/// **Export CSV** of the rules table: the FULL cross-repo rule set (every repo's proposed rules),
/// not just the viewed repo's subset, so the CSV stays lossless for a multi-repo scan. The results
/// screen draws it at the end of the Start panel's row, so it goes wherever the table goes.
#[component]
pub(in crate::cockpit) fn ExportProposedRulesCsv(rules: Vec<ProposedRuleView>) -> Element {
    rsx! {
        button {
            class: "btn-edit-sm",
            onclick: move |_| {
                let csv = rules_csv(&rules);
                spawn(async move { let _ = save_csv("camerata-proposed-rules.csv", csv).await; });
            },
            "Export CSV"
        }
    }
}
