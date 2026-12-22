use super::*;

/// The html id of the Start button of the proposed rules table.
pub(in crate::cockpit) const RUN_INSPECTION_ID: &str = "run-inspection";

/// The proposed-rules table with SELECTION (chorale checkboxes) — accept/reject
/// each rule into the approved starter set.
///
/// Per-repo: `rules` is the subset bound to `view_repo` (the repo this table represents),
/// while `all_rules` is the full cross-repo set used to resolve the OTHER repos' saved
/// selections when building the audit/arm requests. `repo_selection` is the lifted, shared
/// `repo -> selected rule ids` map: this table seeds its checkboxes from `view_repo`'s saved
/// set (or the recommended rules on first view) and writes the live selection back to it, so
/// switching repos preserves each repo's own picks. An empty `view_repo` is the single-repo /
/// non-split case (no per-repo map; behaves like the original whole-set table).
#[component]
pub(in crate::cockpit) fn ProposedRulesTable(
    rules: Vec<ProposedRuleView>,
    #[props(default)] all_rules: Vec<ProposedRuleView>,
    #[props(default)] view_repo: String,
    #[props(default)] repo_selection: Signal<std::collections::HashMap<String, Vec<String>>>,
    findings: Vec<FindingView>,
    on_audit: EventHandler<Vec<SelectedAuditRule>>,
    auditing: bool,
    /// Set when an audited repo's source was deleted from this machine: audit, apply and
    /// open-PR then need source that is not there, so they are disabled (the notice carries the
    /// way back).
    #[props(default)]
    scan_block: Option<camerata_ui_core::readiness::ScanBlock>,
    /// Files over the read limit that the project's exclusion list does not name (a warning that
    /// leaves Start on, each with an "Exclude by agreement" action), and patterns that hold Start.
    #[props(default)]
    over_limit: Option<camerata_ui_core::readiness::OverLimitBlock>,
    /// Whether the run's security floor is on (it is off for "AI review only").
    #[props(default = true)]
    floor_on: bool,
    /// Told `(repo, path)` when a listed file's "Exclude by agreement" is clicked.
    #[props(default)]
    on_exclude: Option<EventHandler<(String, String)>>,
    /// Told the pattern when a listed pattern's "Remove pattern" is clicked.
    #[props(default)]
    on_remove: Option<EventHandler<String>>,
) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let chosen = use_context::<Signal<std::collections::HashMap<String, String>>>();
    // The repo whose table is in view — option choices (`chosen`) are keyed per repo, so the
    // highlight + needs-a-choice check read THIS repo's picks.
    let viewed_repo = use_context::<Signal<String>>();
    let placement = use_context::<Signal<std::collections::HashMap<String, Vec<String>>>>();
    // Gate: do NOT write back to repo_selection until the async draft restore has finished.
    // Without this guard the writeback effect fires immediately on mount (before the draft
    // loads) and overwrites the draft's saved repo_selection with the recommended-only seed,
    // so the restore that runs later has nothing to rehydrate. Provided as context by
    // ScanResults immediately after `let mut draft_loaded = use_signal(|| false)`.
    let draft_loaded = use_context::<Signal<bool>>();
    // Full cross-repo rule lookup (by rule id) for building audit/arm requests that span
    // every repo's saved selection, not just the one this table is currently showing.
    let all_by_id: std::collections::HashMap<String, ProposedRuleView> = if all_rules.is_empty() {
        rules.iter().map(|r| (r.id.clone(), r.clone())).collect()
    } else {
        all_rules
            .iter()
            .map(|r| (r.id.clone(), r.clone()))
            .collect()
    };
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
    let id_map_audit = id_map.clone();
    // The rows to PRE-SELECT on mount. If this repo already has a saved selection in the
    // lifted map, restore exactly that (so switching repos preserves each repo's picks);
    // otherwise fall back to the recommended rules (the first-view default). Derived BEFORE
    // use_table consumes `rows`.
    let suggested_ids: Vec<RowId> = {
        // Look up THIS table's saved selection under its map key (the sentinel for the
        // single-repo case, the repo name otherwise). Both paths persist into the same lifted
        // map, so both survive a remount via the auto-saved draft. Manual non-recommended picks
        // are restored exactly, not re-derived from `recommended`.
        let saved: Option<std::collections::HashSet<String>> = repo_selection
            .peek()
            .get(&selection_key(&view_repo))
            .map(|ids| ids.iter().cloned().collect());
        match saved {
            Some(ids) => rows
                .iter()
                .filter(|(_, p)| ids.contains(&p.id))
                .map(|(r, _)| *r)
                .collect(),
            // First view: pre-select all auto-recommended rules — grounded/verified rules
            // whose provenance has been reviewed against a real source. Draft + needs_recheck
            // rules appear listed but unchecked so the architect must opt them in explicitly.
            // Rules that are selected but still need an alternative highlighted yellow and
            // gate audit/arm until the architect picks an alternative (or deselects them).
            None => rows
                .iter()
                .filter(|(_, p)| p.effective_auto_recommended())
                .map(|(r, _)| *r)
                .collect(),
        }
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
    // What was ticked when the table was drawn, so a tick or untick made before the saved review
    // lands can be told from the first draw's own.
    let first_ticked: std::rc::Rc<std::collections::HashSet<RowId>> = use_hook({
        let suggested_ids = suggested_ids.clone();
        move || std::rc::Rc::new(suggested_ids.into_iter().collect())
    });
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
    let view_repo_wb = view_repo.clone();
    let mut repo_selection_wb = repo_selection;
    // One-shot restore: when the async draft load completes (draft_loaded flips to true),
    // re-apply the saved selection from repo_selection to the table checkboxes. This is
    // necessary because use_hook's pre-select ran ONCE at mount — before the async restore
    // could populate repo_selection — so the checkboxes reflect the recommended-only seed,
    // not the architect's saved picks. `selection_restored` guards against re-running on
    // every subsequent repo_selection write (which would fight the user's live ticks).
    //
    // REGISTRATION ORDER MATTERS: This effect must be registered BEFORE the writeback effect
    // below. Dioxus runs effects in registration order when multiple effects are dirtied by the
    // same signal change (here: draft_loaded flipping to true). The restore must apply saved
    // picks to the table checkboxes FIRST; then the writeback reads those corrected checkboxes
    // and writes them back to repo_selection. If the writeback ran first it would read the
    // recommended-only seed (checkboxes haven't been restored yet) and contaminate
    // repo_selection before restore could see the true saved picks.
    let mut selection_restored = use_signal(|| false);
    {
        let id_map_restore = id_map.clone();
        let view_repo_restore = view_repo.clone();
        use_effect(move || {
            if selection_restored() || !draft_loaded() {
                return;
            }
            // Subscribes to repo_selection so this effect re-runs if the signal is set AFTER
            // draft_loaded (the async future may set them in either order across ticks).
            let map = repo_selection.read().clone();
            if let Some(saved_ids) = map.get(&selection_key(&view_repo_restore)) {
                let saved_set: std::collections::HashSet<String> =
                    saved_ids.iter().cloned().collect();
                // Every checkbox takes the saved selection, except one the operator has changed
                // since the table was drawn: that change is newer than what was saved.
                let current: std::collections::HashSet<RowId> =
                    handle.selected_ids().into_iter().collect();
                for (rid, rule) in &id_map_restore {
                    let ticked = current.contains(rid);
                    if ticked == first_ticked.contains(rid) {
                        let saved = saved_set.contains(&rule.id);
                        if saved != ticked {
                            handle.set_selection(*rid, saved);
                        }
                    }
                }
            }
            // Always set selection_restored = true after draft_loaded is true (even when there
            // is no saved entry for this repo — that means it's a fresh first-view where the
            // recommended-only seed is already correct). This unblocks the writeback effect.
            selection_restored.set(true);
        });
    }
    use_effect(move || {
        // Do NOT write back until BOTH the async draft restore has completed AND the one-shot
        // checkbox restore has finished applying saved picks to the table. Without the
        // `selection_restored` gate this effect runs first (registration order) when
        // `draft_loaded` flips to true, reads the recommended-only seed from the table
        // (checkboxes haven't been restored yet), and overwrites repo_selection — so the
        // restore effect then reads contaminated data and permanently loses the architect's
        // saved picks.
        if !draft_loaded() || !selection_restored() {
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
    let mut arming = use_signal(|| false);
    let mut opening_pr = use_signal(|| false);
    // The delivery notice under Apply and under Open governance PR (#814): set when the server
    // refuses delivery on a client engagement (the whole request or one repository of it),
    // cleared when the control is clicked again.
    let mut apply_notice = use_signal(|| Option::<String>::None);
    let mut gov_pr_notice = use_signal(|| Option::<String>::None);
    // Apply-overwrite confirm gate: when the pre-apply preflight finds hand-written governance
    // files that Apply would clobber, we stash the conflict list + the resolved apply payload
    // here and show a confirm modal. The architect must explicitly acknowledge before we
    // overwrite. `None` = no pending confirm (Apply either ran or hasn't been requested).
    #[allow(clippy::type_complexity)]
    let mut pending_apply_overwrite: Signal<
        Option<(
            Vec<ApplyPreflightRepo>,
            Vec<ArmRuleReq>,
            Vec<CustomRuleView>,
            Vec<FindingView>,
        )>,
    > = use_signal(|| None);
    // Repos that the Apply step wrote a governance branch into (local + pushed). The "Open
    // governance PR" button targets exactly these, and is disabled until something is applied.
    let mut applied_repos = use_signal(Vec::<String>::new);
    // On a client engagement Apply is refused, so nothing is ever applied and the button below
    // would be a dead end with no reason. It stays enabled there, and a click sends the request
    // for the repositories in view so the server's notice explains (#785).
    let project_res = use_resource(crate::cockpit::bff::fetch_active_project);
    let client_engagement = project_res
        .read()
        .clone()
        .flatten()
        .is_some_and(|p| p.client_engagement);
    let pr_fallback_repos: Vec<String> = if !view_repo.is_empty() {
        vec![view_repo.clone()]
    } else {
        let mut seen: Vec<String> = Vec::new();
        for r in all_by_id.values() {
            for repo in &r.repos {
                if repo != SINGLE_REPO_SELECTION_KEY && !seen.contains(repo) {
                    seen.push(repo.clone());
                }
            }
        }
        seen
    };
    // Fire the actual Apply with a resolved payload and surface the per-repo results. Shared by
    // the Apply button's "no conflicts → go straight through" path and the overwrite-confirm
    // modal's "Overwrite & apply" button, so both run identical result handling.
    let run_apply = use_callback(
        move |(arm_reqs, custom_reqs, findings): (
            Vec<ArmRuleReq>,
            Vec<CustomRuleView>,
            Vec<FindingView>,
        )| {
            arming.set(true);
            apply_notice.set(None);
            spawn(async move {
                match apply_rules(&arm_reqs, &custom_reqs, &findings).await {
                    // Refused on a client engagement: the notice under Apply, nothing else (#814).
                    crate::delivery_notice::Delivery::Refused(notice) => {
                        apply_notice.set(Some(notice))
                    }
                    crate::delivery_notice::Delivery::Done((ok, message, results)) => {
                        if !ok && results.is_empty() {
                            crate::toast::push_toast(
                                toasts,
                                crate::toast::ToastKind::Error,
                                if message.is_empty() {
                                    "Apply failed.".to_string()
                                } else {
                                    message
                                },
                            );
                        } else {
                            let mut done = Vec::new();
                            for r in results {
                                if r.is_refused() {
                                    // One repository refused (#814): the notice under Apply.
                                    if apply_notice.peek().is_none() {
                                        apply_notice.set(Some(r.notice()));
                                    }
                                } else if r.ok {
                                    let branch = r.branch.unwrap_or_default();
                                    let path = r.path.unwrap_or_default();
                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("{}: applied to branch '{branch}' (local + pushed, no PR) — {path}", r.repo));
                                    done.push(r.repo);
                                } else {
                                    crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Error,
                                        format!("{}: {}", r.repo, r.message.unwrap_or_default()),
                                    );
                                }
                            }
                            if !done.is_empty() {
                                applied_repos.set(done);
                            }
                        }
                    }
                    crate::delivery_notice::Delivery::Failed => crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Error,
                        "Apply failed — set a workspace folder + connect GitHub (Contents write).",
                    ),
                }
                arming.set(false);
            });
        },
    );
    let arm_findings = findings;
    // Export the FULL cross-repo rule set (every repo's proposed rules), not just the
    // currently-viewed repo's subset, so the CSV stays lossless for a multi-repo scan.
    let csv_rules = if all_rules.is_empty() {
        rules.clone()
    } else {
        all_rules.clone()
    };

    // Dedicated clones for the audit closure; the originals are consumed by the arm closure.
    let all_by_id_audit = all_by_id.clone();
    let view_repo_audit = view_repo.clone();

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
    let unresolved_selected: Vec<String> = {
        let gate_selected: std::collections::HashSet<String> = if view_repo.is_empty() {
            selected_rule_ids.clone()
        } else {
            let mut map = repo_selection.peek().clone();
            map.insert(
                view_repo.clone(),
                selected_rule_ids.iter().cloned().collect(),
            );
            map.values().flatten().cloned().collect()
        };
        let cur_repo = cur_repo.clone();
        let mut v: Vec<String> =
            rules_needing_option_chosen(id_map.values(), &gate_selected, move |rid: &str| {
                chosen.read().get(&chosen_key(&cur_repo, rid)).cloned()
            })
            .into_iter()
            .collect();
        v.sort();
        v
    };
    let has_unresolved = !unresolved_selected.is_empty();
    let unresolved_hint = if has_unresolved {
        format!(
            "No alternative chosen yet for: {}. The inspection will recommend one automatically.",
            unresolved_selected.join(", ")
        )
    } else {
        String::new()
    };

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
        if let Some(block) = scan_block.clone() {
            crate::source_ui::ScanBlockNotice { block }
        }
        if let Some(block) = over_limit.clone() {
            crate::source_ui::OverLimitNotice { block, on_exclude, on_remove, floor_on }
        }
        div { class: "findings-toolbar",
            button {
                id: "{RUN_INSPECTION_ID}",
                class: "btn-run",
                "data-tour": camerata_ui_core::walkthrough::target::RUN_INSPECTION,
                disabled: auditing
                    || scan_block.is_some()
                    || over_limit.as_ref().is_some_and(|b| b.blocks()),
                title: unresolved_hint.clone(),
                onclick: move |_| {
                    // Build the audit request from EVERY repo's saved selection, so one scan
                    // covers all repos, each against its own chosen rules. The current repo's
                    // live table selection is authoritative for it (the write-back effect may
                    // not have flushed yet); other repos come from the lifted map.
                    // Resolve a rule's adopted directive for a SPECIFIC repo (choices are per-repo).
                    let resolve_directive = |repo: &str, r: &ProposedRuleView| -> String {
                        if r.options.is_empty() {
                            r.title.clone()
                        } else {
                            let oid = chosen.read().get(&chosen_key(repo, &r.id)).cloned().or_else(|| r.default_option.clone());
                            oid.and_then(|o| r.options.iter().find(|x| x.id == o).map(|x| x.directive.clone()))
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| r.title.clone())
                        }
                    };
                    let live_ids: Vec<String> = handle.selected_ids().iter()
                        .filter_map(|id| id_map_audit.get(id).map(|r| r.id.clone())).collect();
                    let chosen_rules: Vec<SelectedAuditRule> = if view_repo_audit.is_empty() {
                        // Single-repo / non-split: audit this table's picks, each carrying
                        // the rule's own repo binding (a rule bound to every repo = project-level).
                        live_ids.iter().filter_map(|id| all_by_id_audit.get(id)).map(|r| {
                            let repo = r.repos.first().cloned().unwrap_or_default();
                            SelectedAuditRule { id: r.id.clone(), directive: resolve_directive(&repo, r), repos: r.repos.clone() }
                        }).collect()
                    } else {
                        // Per-repo: each (repo, selected rule) becomes one entry scoped to that
                        // repo, with THAT repo's chosen directive. The backend audits each repo
                        // against only the rules bound to it.
                        let mut map = repo_selection.peek().clone();
                        map.insert(view_repo_audit.clone(), live_ids);
                        let mut out = Vec::new();
                        for (repo, ids) in &map {
                            for id in ids {
                                if let Some(r) = all_by_id_audit.get(id) {
                                    out.push(SelectedAuditRule { id: r.id.clone(), directive: resolve_directive(repo, r), repos: vec![repo.clone()] });
                                }
                            }
                        }
                        out
                    };
                    if chosen_rules.is_empty() {
                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, "Select at least one rule (tick its checkbox) to inspect against.");
                        return;
                    }
                    on_audit.call(chosen_rules);
                },
                if auditing {
                    span { class: "spinner" }
                    "Inspecting\u{2026}"
                } else {
                    "Inspect code against selected rules"
                }
            }
            div { class: "delivery-control",
            button {
                class: "btn-run",
                "data-control": crate::delivery_notice::CTRL_APPLY_RULES,
                disabled: arming() || scan_block.is_some(),
                title: unresolved_hint.clone(),
                onclick: move |_| {
                    // Arm across EVERY repo's selection: a rule selected in one or more repos'
                    // tables arms to exactly those repos (an explicit placement override still
                    // wins). The current repo's live table selection is authoritative for it.
                    let live_ids: Vec<String> = handle.selected_ids().iter()
                        .filter_map(|id| id_map.get(id).map(|r| r.id.clone())).collect();
                    // The project's REAL repos (distinct, non-sentinel) known to this table — used
                    // to resolve the single-repo sentinel out of the emit payload below. In the
                    // single-repo case this is exactly the one repo.
                    let arm_real_repos: Vec<String> = {
                        let mut seen: Vec<String> = Vec::new();
                        for r in all_by_id.values() {
                            for repo in &r.repos {
                                if repo != SINGLE_REPO_SELECTION_KEY && !seen.contains(repo) {
                                    seen.push(repo.clone());
                                }
                            }
                        }
                        seen
                    };
                    // rule id -> the repos that selected it.
                    let mut rule_repos: std::collections::BTreeMap<String, Vec<String>> = Default::default();
                    if view_repo.is_empty() {
                        // Single-repo / non-split: each picked rule keeps its own repo binding.
                        for id in &live_ids {
                            if let Some(r) = all_by_id.get(id) {
                                rule_repos.insert(id.clone(), r.repos.clone());
                            }
                        }
                    } else {
                        let mut map = repo_selection.peek().clone();
                        map.insert(view_repo.clone(), live_ids);
                        for (repo, ids) in &map {
                            for id in ids {
                                rule_repos.entry(id.clone()).or_default().push(repo.clone());
                            }
                        }
                    }
                    if rule_repos.is_empty() {
                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, "Select at least one rule (tick its checkbox) before arming.");
                        return;
                    }
                    // Resolve each selected rule to its adopted directive; a rule
                    // with alternatives and no choice yet blocks arming.
                    let mut arm_reqs = Vec::new();
                    let mut custom_reqs: Vec<CustomRuleView> = Vec::new();
                    let mut unresolved = Vec::new();
                    for (id, selected_repos) in &rule_repos {
                        let Some(r) = all_by_id.get(id) else { continue; };
                        // Custom rules route through the project's ruleset.custom (rendered as
                        // CUSTOM-<name> blocks), NOT the arm-request path — a base RuleSelection
                        // with a CUSTOM- id has no corpus rule to resolve on reconcile.
                        if is_custom_rule_id(id) {
                            let is_global = r.domain == "Custom Global";
                            let body = r.options.first().map(|o| o.directive.clone()).unwrap_or_default();
                            let domain = if is_global {
                                "*".to_string()
                            } else {
                                selected_repos.first().cloned().unwrap_or_default()
                            };
                            if !custom_reqs.iter().any(|c| c.name == r.title) {
                                custom_reqs.push(CustomRuleView { name: r.title.clone(), body, domain });
                            }
                            continue;
                        }
                        // Architect's explicit placement override wins; otherwise arm to the
                        // repos that selected this rule. A rule routed to zero repos is skipped.
                        let target_repos = placement.read().get(&r.id).cloned().unwrap_or_else(|| selected_repos.clone());
                        // Resolve the single-repo sentinel out of the target repos BEFORE the POST:
                        // the sentinel is a valid internal selection-map key, but must never be
                        // sent to emit (it reaches the server clone path as `git clone
                        // "\0__single_repo__"`). Map it to the project's real repo(s) — the
                        // distinct non-sentinel repos this table knows about (single-repo → the one).
                        let target_repos = resolve_selection_repos(&target_repos, &arm_real_repos);
                        // One arm request PER REPO, each carrying THAT repo's chosen directive —
                        // option choices are per-repo, so a rule armed to two repos can adopt a
                        // different alternative in each.
                        for repo in &target_repos {
                            let (directive, option) = if r.options.is_empty() {
                                (r.title.clone(), None)
                            } else {
                                let oid = chosen.read().get(&chosen_key(repo, &r.id)).cloned().or_else(|| r.default_option.clone());
                                match oid.clone().and_then(|o| r.options.iter().find(|x| x.id == o).map(|x| x.directive.clone())) {
                                    Some(d) if !d.is_empty() => (d, oid),
                                    _ => { unresolved.push(format!("{} ({repo})", r.id)); continue; }
                                }
                            };
                            arm_reqs.push(ArmRuleReq {
                                id: r.id.clone(),
                                title: r.title.clone(),
                                directive,
                                option,
                                enforcement: r.enforcement.clone(),
                                scope: r.scope.clone(),
                                repos: vec![repo.clone()],
                            });
                        }
                    }
                    if !unresolved.is_empty() {
                        unresolved.sort();
                        unresolved.dedup();
                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, format!("Choose an alternative first for: {}", unresolved.join(", ")));
                        return;
                    }
                    // Preflight FIRST: detect any hand-written governance files Apply would
                    // overwrite, and require explicit acknowledgement before clobbering them. If
                    // nothing would be overwritten (or the preflight can't run), apply directly —
                    // no nagging on the safe path.
                    let findings = arm_findings.clone();
                    arming.set(true);
                    spawn(async move {
                        let conflicts = preflight_apply(&arm_reqs, &custom_reqs, &findings).await;
                        arming.set(false);
                        match conflicts {
                            Some(repos) if !repos.is_empty() => {
                                // Stash the conflicts + the resolved payload; the modal confirms.
                                pending_apply_overwrite.set(Some((repos, arm_reqs, custom_reqs, findings)));
                            }
                            // No conflicts, or preflight unavailable: proceed straight to Apply.
                            _ => run_apply.call((arm_reqs, custom_reqs, findings)),
                        }
                    });
                },
                if arming() { "Applying…" } else { "Add rules to repo(s) (branch + push)" }
            }
            if let Some(notice) = apply_notice() {
                crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_APPLY_RULES.to_string() }
            }
            }
            div { class: "delivery-control",
            button {
                class: "btn-run",
                "data-control": crate::delivery_notice::CTRL_OPEN_GOV_PR,
                disabled: opening_pr() || (applied_repos().is_empty() && !client_engagement) || scan_block.is_some(),
                title: if applied_repos().is_empty() && !client_engagement { "Apply the rules first; then open the PR from the pushed branch." } else { "" },
                onclick: move |_| {
                    let mut repos = applied_repos();
                    if repos.is_empty() && client_engagement { repos = pr_fallback_repos.clone(); }
                    if repos.is_empty() { return; }
                    opening_pr.set(true);
                    gov_pr_notice.set(None);
                    spawn(async move {
                        match open_governance_pr(&repos).await {
                            // The owner's notice, word for word, under the button: the server
                            // refuses delivery on a client engagement and the button stays
                            // enabled to say so (#785, #814).
                            crate::delivery_notice::Delivery::Refused(notice) => gov_pr_notice.set(Some(notice)),
                            crate::delivery_notice::Delivery::Done(results) => {
                                for r in results {
                                    if r.is_refused() {
                                        // One repository refused (#814): the notice under the button.
                                        if gov_pr_notice.peek().is_none() {
                                            gov_pr_notice.set(Some(r.notice()));
                                        }
                                    } else if r.ok {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("{}: governance PR → {}", r.repo, r.url.unwrap_or_default()));
                                    } else {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("{}: {}", r.repo, r.message.unwrap_or_default()));
                                    }
                                }
                            }
                            crate::delivery_notice::Delivery::Failed => crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Open PR failed: needs PR write on the connected token."),
                        }
                        opening_pr.set(false);
                    });
                },
                if opening_pr() { "Opening PR…" } else { "Open governance PR" }
            }
            if let Some(notice) = gov_pr_notice() {
                crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_OPEN_GOV_PR.to_string() }
            }
            }
            // Export CSV goes last, consistently with the FindingsTable toolbar.
            button {
                class: "btn-edit-sm",
                onclick: move |_| {
                    let csv = rules_csv(&csv_rules);
                    spawn(async move { let _ = save_csv("camerata-proposed-rules.csv", csv).await; });
                },
                "Export CSV"
            }
        }
        p { class: "arm-note",
            "Add rules to repo(s) writes the governance files (AGENTS.md / CONVENTIONS.md / CI gate / baseline) onto a "
            code { "camerata/onboard-governance" }
            " branch in each repo's local clone AND pushes it to origin — no PR is opened. Edit the working copy as much as you want, then Open governance PR when ready."
        }

        // Overwrite-confirm modal — shown when the pre-apply preflight finds hand-written
        // governance files that Apply would clobber. Lists EXACTLY which files in which repos
        // will be overwritten; the architect must explicitly confirm before we proceed.
        if let Some((conflicts, _, _, _)) = pending_apply_overwrite() {
            div { class: "rule-modal-overlay", onclick: move |_| pending_apply_overwrite.set(None),
                div { class: "rule-modal", onclick: move |e| e.stop_propagation(),
                    div { class: "rule-modal-head",
                        span { class: "rule-modal-id", "Overwrite existing files?" }
                        button {
                            class: "rule-modal-close",
                            onclick: move |_| pending_apply_overwrite.set(None),
                            "\u{2715}"
                        }
                    }
                    p { class: "rule-modal-detail",
                        "Some of these repos already have governance files that Apply will "
                        strong { "overwrite" }
                        " on the "
                        code { "camerata/onboard-governance" }
                        " branch. Review what will be replaced, then confirm to proceed."
                    }
                    div { class: "apply-overwrite-list",
                        for repo in conflicts.iter() {
                            div { class: "apply-overwrite-repo", key: "{repo.repo}",
                                span { class: "apply-overwrite-repo-name", "{repo.repo}" }
                                ul { class: "apply-overwrite-files",
                                    for f in repo.existing_files.iter() {
                                        li { key: "{f}", code { "{f}" } }
                                    }
                                }
                            }
                        }
                    }
                    div { class: "onboard-leave-actions",
                        button {
                            class: "btn-edit-sm",
                            onclick: move |_| pending_apply_overwrite.set(None),
                            "Cancel"
                        }
                        button {
                            class: "btn-edit-sm pg-btn-danger",
                            onclick: move |_| {
                                // Take the stashed payload and run the actual Apply.
                                if let Some((_, arm_reqs, custom_reqs, findings)) = pending_apply_overwrite.take() {
                                    run_apply.call((arm_reqs, custom_reqs, findings));
                                }
                            },
                            "Overwrite & apply"
                        }
                    }
                }
            }
        }
    }
}
