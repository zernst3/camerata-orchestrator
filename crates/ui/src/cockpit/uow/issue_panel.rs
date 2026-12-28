//! The Issue Management panel: `IssueManagementPanel`, `WorkItemTable`, `WorkItemDetail`,
//! `CreateOrOpenUow`, and `NewAuthoredUowButton`.

use super::*;

use crate::delivery_notice::Delivery;

/// The Issue Management panel: a GitHub-specific connection summary + a "Pull work items"
/// button, then a provider-agnostic table of pulled `WorkItem`s and a row-detail view.
///
/// PROVIDER-ADAPTER SEAM: the connection summary + the pull action are the only
/// GitHub-aware pieces here (the BFF resolves the active project's GitHub repos). The
/// table and the detail view operate purely on `WorkItem`, so a future Jira/ADO panel
/// reuses them verbatim.
#[component]
pub(in crate::cockpit) fn IssueManagementPanel(
    uows: Vec<UowListEntry>,
    uows_refresh: Signal<u32>,
    sel: Signal<GovDevSel>,
) -> Element {
    let provider_res = use_resource(fetch_provider);
    let active_proj = use_resource(fetch_active_project);
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();

    let mut pulling = use_signal(|| false);
    // The work item whose detail is open (by stable id), if any.
    let mut detail_id = use_signal(|| Option::<String>::None);
    // Bumped on every pull and used as the table's `key`, so the Chorale work-item table
    // remounts with fresh rows (it initializes its rows once per mount via use_table).
    let mut pull_seq = use_signal(|| 0u32);

    let conn = provider_res.read().clone().flatten();
    let proj = active_proj.read().clone().flatten();
    let repos = proj.as_ref().map(|p| p.repos.clone()).unwrap_or_default();

    // GITHUB-SPECIFIC connection summary.
    let (conn_cls, conn_label) = match &conn {
        Some(p) if p.live => ("conn-ok", format!("● {} connected", p.provider)),
        Some(p) => ("conn-warn", format!("● {} (no GitHub token)", p.provider)),
        None => ("conn-warn", "● connecting…".to_string()),
    };

    // The pulled work items come from an APP-LIFETIME cache (survives navigating away and
    // back), keyed by project id so a project switch never shows stale items. None = not
    // pulled yet for the active project.
    let proj_id = proj.as_ref().map(|p| p.id.clone()).unwrap_or_default();
    // `pulled_for` returns the cache only when it belongs to the active project (and
    // never for an empty project id) — a project switch never shows stale items.
    let item_list: Option<Vec<WorkItem>> = GOV_DEV_STATE
        .read()
        .pulled_for(&proj_id)
        .map(<[WorkItem]>::to_vec);
    // Resolve the open detail item against the current pull.
    let open_item = match (&item_list, detail_id()) {
        (Some(list), Some(id)) => list.iter().find(|it| it.id == id).cloned(),
        _ => None,
    };

    rsx! {
        div { class: "issue-mgmt",
            p { class: "govdev-h", "Issue Management" }

            // ── Connection summary (GitHub adapter) ───────────────────────────
            div { class: "issue-conn",
                div { class: "issue-conn-line",
                    span { class: "issue-conn-label", "Provider" }
                    span { class: "issue-conn-prov", "GitHub" }
                    span { class: "{conn_cls}", "{conn_label}" }
                }
                div { class: "issue-conn-line",
                    span { class: "issue-conn-label", "Repositories" }
                    if repos.is_empty() {
                        span { class: "issue-conn-none", "No repos on the active project." }
                    } else {
                        span { class: "issue-conn-repos", "{repos.join(\", \")}" }
                    }
                }
            }

            div { class: "issue-pull-row",
                button {
                    class: "btn-run",
                    disabled: pulling(),
                    onclick: {
                        move |_| {
                            let proj_id = proj_id.clone();
                            let toasts = toasts;
                            pulling.set(true);
                            spawn(async move {
                                match pull_work_items().await {
                                    Some(pulled) => {
                                        GOV_DEV_STATE.write().apply(GovDevMsg::WorkItemsPulled {
                                            project_id: proj_id,
                                            items: pulled,
                                        });
                                        detail_id.set(None);
                                        pull_seq += 1;
                                    }
                                    None => crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Warning,
                                        "Could not pull work items (check the GitHub token). Keeping the last pull.".to_string(),
                                    ),
                                }
                                pulling.set(false);
                            });
                        }
                    },
                    if pulling() { "Pulling…" } else { "Pull work items" }
                }
                span { class: "section-hint", "Pulls all open issues across the active project's repos. Manual; no cache." }
            }

            // ── The work-item table (provider-agnostic) ───────────────────────
            match item_list {
                None => rsx! {
                    p { class: "section-hint", "No work items pulled yet — press \u{201c}Pull work items\u{201d}." }
                },
                Some(list) if list.is_empty() => rsx! {
                    p { class: "section-hint", "No open work items found across the active project's repos." }
                },
                Some(list) => rsx! {
                    WorkItemTable {
                        key: "{pull_seq}",
                        items: list,
                        on_open: EventHandler::new(move |id: String| detail_id.set(Some(id))),
                    }
                },
            }

            // ── The detail view for a clicked row (provider-agnostic) ─────────
            if let Some(it) = open_item {
                WorkItemDetail {
                    item: it,
                    uows,
                    on_close: EventHandler::new(move |_| detail_id.set(None)),
                    uows_refresh,
                    sel,
                    // After a "Set parent" succeeds, re-pull so the parent-driven grouping
                    // updates (the same path the "Pull work items" button uses).
                    on_set_parent: EventHandler::new({
                        let proj_id = proj_id.clone();
                        move |_| {
                            let proj_id = proj_id.clone();
                            spawn(async move {
                                if let Some(pulled) = pull_work_items().await {
                                    GOV_DEV_STATE.write().apply(GovDevMsg::WorkItemsPulled {
                                        project_id: proj_id,
                                        items: pulled,
                                    });
                                    pull_seq += 1;
                                }
                            });
                        }
                    }),
                }
            }
        }
    }
}

/// Chorale column set for the work-item table.
///
/// Emits one hidden grouping column per hierarchy depth level (`lvl0`, `lvl1`, …,
/// `lvl{max_depth}`) followed by the visible data columns (Repo, ID, Title, State,
/// Labels). The hierarchy columns drive `set_grouping` and have a minimal initial
/// width since Chorale renders them as group headers, not data columns.
///
/// `max_depth` must match the value used in `build_work_item_rows`; both are
/// derived from the same item list inside `WorkItemTable`.
/// `repo_options` and `state_options` are the distinct values present in the
/// current item list, used to populate the multi-select filters.
pub(in crate::cockpit) fn work_item_columns(
    max_depth: usize,
    repo_options: Vec<String>,
    state_options: Vec<String>,
) -> Vec<ColumnDef<WorkItemRow>> {
    let state_badges = BadgeVariantMap::new()
        .with("open", BadgeVariant::new("OPEN", "green"))
        .with("closed", BadgeVariant::new("CLOSED", "gray"))
        .with_fallback(BadgeVariant::new("Unknown", "gray"));

    // One grouping column per hierarchy level.
    // `ColumnId` wraps `&'static str`; we leak a heap-allocated string so the
    // `'static` bound is met for dynamically named columns. The number of leaked
    // strings is bounded by `max_depth + 1` (≤ 9 per table construction).
    let mut cols: Vec<ColumnDef<WorkItemRow>> = (0..=max_depth)
        .map(|lvl| {
            let id: &'static str = Box::leak(format!("lvl{lvl}").into_boxed_str());
            // The column header is intentionally blank — Chorale renders the
            // cell value as the group-header label, so no additional header text
            // is needed at the column level.
            ColumnDef::new(ColumnId(id), "", move |r: &WorkItemRow| {
                CellValue::Text(r.hierarchy_cols.get(lvl).cloned().unwrap_or_default())
            })
            .initial_width(220.0)
        })
        .collect();

    // Visible data columns.
    cols.extend([
        ColumnDef::new(ColumnId("repo"), "Repo", |r: &WorkItemRow| {
            CellValue::Text(r.work_item.repo.clone())
        })
        .sortable()
        .filter(FilterKind::MultiSelect {
            options: repo_options,
        })
        .initial_width(180.0),
        ColumnDef::new(ColumnId("num"), "ID", |r: &WorkItemRow| {
            CellValue::Text(format!("#{}", r.work_item.number))
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(80.0),
        ColumnDef::new(ColumnId("title"), "Title", |r: &WorkItemRow| {
            CellValue::Text(r.work_item.title.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(420.0),
        ColumnDef::new(ColumnId("state"), "State", |r: &WorkItemRow| {
            CellValue::Text(r.work_item.state.to_ascii_lowercase())
        })
        .sortable()
        .filter(FilterKind::MultiSelect {
            options: state_options,
        })
        .render_kind(RenderKind::Badge(state_badges))
        .initial_width(110.0),
        ColumnDef::new(ColumnId("labels"), "Labels", |r: &WorkItemRow| {
            CellValue::Text(labels_summary(&r.work_item.labels))
        })
        .filter(FilterKind::Text)
        .initial_width(240.0),
    ]);
    cols
}

/// What `WorkItemTable` builds once per item list: the keyed rows, the hierarchy depth, and the
/// distinct repo / state values feeding the multi-select filters.
type WorkItemTableData = (Vec<(RowId, WorkItemRow)>, usize, Vec<String>, Vec<String>);

/// A provider-agnostic Chorale table of `WorkItem`s with N-level hierarchy grouping.
/// Columns: one hidden `lvlN` column per ancestor depth (grouping), then Repo, #,
/// Title, State, Labels as visible data columns.
/// Clicking a row opens its detail modal via `on_open` — the parent
/// (`IssueManagementPanel`) hosts the modal, outside this table's subtree.
#[component]
pub(in crate::cockpit) fn WorkItemTable(
    items: Vec<WorkItem>,
    on_open: EventHandler<String>,
) -> Element {
    // Build rows and derive max_depth from the same item list so the column set
    // and the grouping call are always in sync.
    let (rows, max_depth, repo_options, state_options): WorkItemTableData = use_hook({
        let items = items;
        move || {
            let built = build_work_item_rows(&items);
            let max_depth = built
                .first()
                .map(|r| r.hierarchy_cols.len().saturating_sub(1))
                .unwrap_or(0);
            // Derive distinct sorted repo and state values for the multi-select filters.
            let mut repos: Vec<String> = {
                let mut seen = std::collections::BTreeSet::new();
                for r in &built {
                    seen.insert(r.work_item.repo.clone());
                }
                seen.into_iter().collect()
            };
            repos.sort();
            let mut states: Vec<String> = {
                let mut seen = std::collections::BTreeSet::new();
                for r in &built {
                    seen.insert(r.work_item.state.to_ascii_lowercase());
                }
                seen.into_iter().collect()
            };
            states.sort();
            let rows = built.into_iter().map(|r| (RowId::new(), r)).collect();
            (rows, max_depth, repos, states)
        }
    });
    let id_map: std::collections::HashMap<RowId, String> = rows
        .iter()
        .map(|(r, row)| (*r, row.work_item.id.clone()))
        .collect();
    let handle = use_table(move || {
        TableState::new(
            rows.clone(),
            work_item_columns(max_depth, repo_options.clone(), state_options.clone()),
        )
    });
    // Group by all hierarchy levels (lvl0..lvl{max_depth}), producing genuinely nested
    // subgroups (mirrors the 2-level findings-triage pattern). The wrapper collapses every
    // group on mount so the architect drills in deliberately.
    let grouping: Vec<ColumnId> = (0..=max_depth)
        .map(|lvl| ColumnId(Box::leak(format!("lvl{lvl}").into_boxed_str())))
        .collect();
    rsx! {
        CamerataTable {
            handle,
            sort_enabled: true,
            filter_enabled: true,
            group_by: grouping,
            on_row_click: Callback::new(move |rid: RowId| {
                if let Some(id) = id_map.get(&rid) {
                    on_open.call(id.clone());
                }
            }),
        }
    }
}

/// The detail view for one work item: full title + body + state + a link to the issue,
/// the comments thread, plus (optionally) the create/open-UoW affordance (dedup-aware).
/// Provider-agnostic.
///
/// `show_uow_action` defaults to true (the work-item TABLE opens it to create/open a
/// UoW). When opened from INSIDE an existing UoW's dev controls, pass `false` to hide the
/// redundant create/open-UoW button — the UoW already exists.
#[component]
pub(in crate::cockpit) fn WorkItemDetail(
    item: WorkItem,
    uows: Vec<UowListEntry>,
    on_close: EventHandler<()>,
    uows_refresh: Signal<u32>,
    sel: Signal<GovDevSel>,
    #[props(default = true)] show_uow_action: bool,
    /// Called after a successful "Set parent" so the caller can re-pull / re-group the
    /// work items (the grouping is parent-driven). `None` (the default) hides the
    /// "Set parent" affordance — used where there's no pulled-items context to refresh.
    #[props(default)]
    on_set_parent: Option<EventHandler<()>>,
) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let (state_label, state_cls) = work_item_state_badge(&item.state);
    let existing = existing_uow_for(&uows, &item.id).cloned();
    // "Set parent" affordance state: the typed parent number + an in-flight flag.
    let mut parent_input = use_signal(String::new);
    let mut setting_parent = use_signal(|| false);
    // The delivery notice under "Set parent" (#1097): set when the server refuses the write on
    // a client engagement, cleared when the button is clicked again.
    let mut set_parent_notice = use_signal(|| Option::<String>::None);
    // Fetch this work item's comments once per item id (re-fetches if the id changes).
    let comments_res = {
        let wid = item.id.clone();
        use_resource(move || {
            let wid = wid.clone();
            async move { fetch_work_item_comments(&wid).await }
        })
    };
    let comments = comments_res.read().clone();
    rsx! {
        // Modal overlay (click backdrop to close); the inner box stops propagation so
        // clicks inside don't dismiss. Same overlay/box pattern as the rule detail modal.
        div { class: "rule-modal-overlay", onclick: move |_| on_close.call(()),
            div { class: "rule-modal wi-detail-modal", onclick: move |e| e.stop_propagation(),
                crate::cockpit::esc::EscLayer { on_close: move |()| on_close.call(()) }
                div { class: "wi-detail-head",
                    span { class: "wi-detail-repo", "{item.repo}" }
                    span { class: "wi-detail-num", "#{item.number}" }
                    span { class: "wi-state {state_cls}", "{state_label}" }
                    button {
                        class: "rule-modal-close",
                        onclick: move |_| on_close.call(()),
                        "\u{2715}"
                    }
                }
                p { class: "wi-detail-title", "{item.title}" }
                if item.body.is_empty() {
                    p { class: "wi-detail-body empty", "(no description)" }
                } else {
                    // GitHub issue bodies are Markdown — render to HTML (same renderer as
                    // the chat bubble and docs view), not raw text.
                    div {
                        class: "wi-detail-body md chat-turn-text",
                        dangerous_inner_html: crate::md::md_to_html(&item.body),
                    }
                }
                if !item.url.is_empty() {
                    a { class: "wi-detail-link", href: "{item.url}", target: "_blank", "Open issue \u{2197}" }
                }

                // ── Set parent (native GitHub sub-issue link) ─────────────────────
                // Shown only when the caller can refresh the grouping after a change.
                // The current parent (when set) is surfaced so re-parenting is informed.
                if let Some(on_set_parent) = on_set_parent {
                    div { class: "wi-set-parent",
                        p { class: "wi-set-parent-h", "Parent issue" }
                        if let Some(pn) = item.parent_number {
                            p { class: "section-hint", "Currently a sub-issue of #{pn}. Enter a number to re-parent." }
                        } else {
                            p { class: "section-hint", "No parent. Enter an issue number to make this a sub-issue." }
                        }
                        div { class: "wi-set-parent-row",
                            input {
                                class: "govdev-parent-id-input",
                                "data-control": crate::delivery_notice::CTRL_SET_PARENT_INPUT,
                                r#type: "text",
                                placeholder: "e.g. 42 or #42",
                                disabled: setting_parent(),
                                value: "{parent_input}",
                                oninput: move |e| parent_input.set(e.value()),
                            }
                            div { class: "delivery-control",
                                button {
                                    class: "btn-edit-sm",
                                    "data-control": crate::delivery_notice::CTRL_SET_PARENT,
                                    disabled: setting_parent() || parent_input().trim().is_empty(),
                                    onclick: {
                                        let wid = item.id.clone();
                                        move |_| {
                                            let wid = wid.clone();
                                            let number = parent_input().trim().to_string();
                                            let toasts = toasts;
                                            let on_set_parent = on_set_parent;
                                            setting_parent.set(true);
                                            set_parent_notice.set(None);
                                            spawn(async move {
                                                match set_work_item_parent(&wid, &number).await {
                                                    Delivery::Done(Ok(())) => {
                                                        crate::toast::push_toast(
                                                            toasts,
                                                            crate::toast::ToastKind::Info,
                                                            format!("Set parent to #{}.", number.trim_start_matches('#')),
                                                        );
                                                        parent_input.set(String::new());
                                                        setting_parent.set(false);
                                                        // Re-pull so the grouping reflects the new linkage.
                                                        on_set_parent.call(());
                                                    }
                                                    Delivery::Done(Err(msg)) => {
                                                        crate::toast::push_toast(
                                                            toasts,
                                                            crate::toast::ToastKind::Warning,
                                                            msg,
                                                        );
                                                        setting_parent.set(false);
                                                    }
                                                    // Refused on a client engagement: the notice under the
                                                    // control, and the typed number stays (#1097).
                                                    Delivery::Refused(notice) => {
                                                        set_parent_notice.set(Some(notice));
                                                        setting_parent.set(false);
                                                    }
                                                    Delivery::Failed => {
                                                        crate::toast::push_toast(
                                                            toasts,
                                                            crate::toast::ToastKind::Warning,
                                                            "Could not set parent.".to_string(),
                                                        );
                                                        setting_parent.set(false);
                                                    }
                                                }
                                            });
                                        }
                                    },
                                    if setting_parent() { "Setting…" } else { "Set parent" }
                                }
                                if let Some(notice) = set_parent_notice() {
                                    crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_SET_PARENT.to_string() }
                                }
                            }
                        }
                    }
                }

                // ── Comments thread (read-only, fetched for this item) ────────────
                div { class: "wi-comments",
                    p { class: "wi-comments-h", "Comments" }
                    match comments {
                        // Still loading the comments fetch.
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

                if show_uow_action {
                    div { class: "wi-detail-actions",
                        CreateOrOpenUow { item: item.clone(), existing, uows_refresh, sel, compact: false }
                    }
                }
            }
        }
    }
}

/// The dedup-aware create/open-UoW button shared by the table rows and the detail view.
/// If a UoW already exists for the work item, it shows "Open Unit of Work" and selects it;
/// otherwise it creates one (`POST /api/uow/from-workitem`), bumps the UoW list, and opens
/// the new UoW. `compact` renders the small in-row variant.
#[component]
pub(in crate::cockpit) fn CreateOrOpenUow(
    item: WorkItem,
    existing: Option<UowListEntry>,
    uows_refresh: Signal<u32>,
    sel: Signal<GovDevSel>,
    compact: bool,
) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut working = use_signal(|| false);
    let has_uow = existing.is_some();
    let label = create_or_open_label(has_uow);
    let base_cls = if compact { "btn-edit-sm" } else { "btn-run" };

    rsx! {
        button {
            class: "{base_cls}",
            disabled: working(),
            // Stop the row's onclick (open-detail) from also firing.
            onclick: move |evt| {
                evt.stop_propagation();
                let mut sel = sel;
                let mut uows_refresh = uows_refresh;
                let toasts = toasts;
                if let Some(ref u) = existing {
                    sel.set(GovDevSel::Uow(u.id.clone()));
                    return;
                }
                let wid = item.id.clone();
                working.set(true);
                spawn(async move {
                    match create_uow_from_work_item(&wid).await {
                        Some(res) => {
                            uows_refresh += 1;
                            sel.set(GovDevSel::Uow(res.uow_id.clone()));
                            if !res.created {
                                crate::toast::push_toast(
                                    toasts,
                                    crate::toast::ToastKind::Info,
                                    "A Unit of Work already existed for this issue — opened it.".to_string(),
                                );
                            }
                        }
                        None => {
                            crate::toast::push_toast(
                                toasts,
                                crate::toast::ToastKind::Warning,
                                "Could not create a Unit of Work from this issue.".to_string(),
                            );
                        }
                    }
                    working.set(false);
                });
            },
            if working() { "Working…" } else { "{label}" }
        }
    }
}

/// The "New Unit of Work — author a story" action in the left nav. Creates a blank draft
/// UoW (`POST /api/uow/blank`) and selects it so the authoring panel opens. The inverse of
/// "create from issue": author the story first, then publish it to the board.
///
/// The "Parent ID (optional)" field moved OUT of the nav and INTO the authoring screen
/// (see [`StoryAuthoringPanel`]), so the nav card is now just this button. The draft is
/// created with no parent; the architect sets the parent (if any) on the authoring screen.
#[component]
pub(in crate::cockpit) fn NewAuthoredUowButton(
    uows_refresh: Signal<u32>,
    sel: Signal<GovDevSel>,
) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut working = use_signal(|| false);
    rsx! {
        div { class: "govdev-new-uow-area",
            button {
                class: "govdev-nav-top",
                disabled: working(),
                onclick: move |_| {
                    let mut sel = sel;
                    let mut uows_refresh = uows_refresh;
                    let toasts = toasts;
                    working.set(true);
                    spawn(async move {
                        // Create with no parent; the parent is set on the authoring screen.
                        match create_blank_uow(None).await {
                            Some(id) => {
                                uows_refresh += 1;
                                sel.set(GovDevSel::Uow(id));
                            }
                            None => {
                                crate::toast::push_toast(
                                    toasts,
                                    crate::toast::ToastKind::Warning,
                                    "Could not create a new draft Unit of Work.".to_string(),
                                );
                            }
                        }
                        working.set(false);
                    });
                },
                span { class: "govdev-nav-top-title",
                    if working() { "Creating…" } else { "\u{2728} New Unit of Work — author a story" }
                }
                span { class: "govdev-nav-top-sub", "Draft a story with AI · push to the board" }
            }
        }
    }
}
