//! `GovernedDevPage`, its left-nav selection, and the shared clarification-refresh signal.

use super::*;

/// App-scoped clarification-refresh signal, shared via context so the NEEDS-YOU queue and
/// the per-phase clarification dialogs stay in lock-step: answering a question in either
/// surface bumps this, and both fetch resources depend on it. Newtype so it is a distinct
/// context entry from other `Signal<u32>` counters. Consumers read it with a private fallback
/// (`clarify_refresh_signal`) so isolated render tests don't need a provider.
#[derive(Clone, Copy)]
pub(in crate::cockpit) struct ClarifyRefresh(pub Signal<u32>);

/// Resolve the shared clarification-refresh signal from context, falling back to a private
/// per-component signal when no provider is present (isolated SSR render tests). Always
/// registers exactly one hook so the hook count is stable regardless of the branch taken.
pub(in crate::cockpit) fn clarify_refresh_signal() -> Signal<u32> {
    let local = use_signal(|| 0u32);
    try_consume_context::<ClarifyRefresh>()
        .map(|c| c.0)
        .unwrap_or(local)
}

/// Which sub-view of the Governed Development page is selected in the left nav:
/// the top-level Issue Management panel, or a specific UoW's dev controls.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::cockpit) enum GovDevSel {
    /// The Issue Management panel (connection summary + pull + work-item table).
    IssueManagement,
    /// A selected UoW (by its id), showing that UoW's dev controls.
    Uow(String),
}

/// The Governed Development page. Left: "Issue Management" entry + a card per UoW.
/// Right (main): the issue-management panel, or the selected UoW's dev controls.
#[component]
pub(in crate::cockpit) fn GovernedDevPage() -> Element {
    // Selection in the left nav. Lifted to app scope (provided by CockpitApp) so it persists
    // across tab navigation — leaving Stories and returning lands on the same UoW instead of
    // resetting. Defaults to the Issue Management panel on first app load.
    let mut sel = use_context::<Signal<GovDevSel>>();

    // The UoW list (left-nav cards). Re-fetched whenever this tick bumps (e.g. after a
    // UoW is created from a work item).
    let uows_refresh = use_signal(|| 0u32);
    // Which UoW (by id) is awaiting a delete confirmation, if any. Gates the trash icon.
    let mut confirm_delete = use_signal(|| Option::<String>::None);
    let uows_res = use_resource(move || {
        let _dep = uows_refresh();
        async move { fetch_uows().await }
    });

    let uows = uows_res.read().clone().flatten().unwrap_or_default();

    // A repo whose source was deleted on purpose: governed development edits, builds, tests and
    // ships that source, so the dev controls stay visible but disabled, with the reason on top.
    // Issue Management reads the board, not the repos, and stays live.
    let source_block = crate::source_ui::use_scan_block();

    // ── Background update poll (Feature 3) ─────────────────────────────────────────
    // Every ~60s, quietly ask the board whether any of this project's UoWs changed. This
    // holds NO LoadingGuard (it is a passive check, not AI work), and a failed poll is
    // silent (retains prior state, no toast). Each fresh `updated_at` is folded into the
    // shared last-seen / changed maps: a value NEWER than the per-UoW baseline flags that
    // UoW CHANGED (rendered as an icon on the nav card + the detail header). The loop reads
    // `uows_res` each tick so it always polls the current UoW set.
    use_future(move || async move {
        loop {
            // Snapshot the current linked UoWs' work items as (id, repo, number) triples.
            let items: Vec<(String, String, u64)> = uows_res
                .read()
                .clone()
                .flatten()
                .unwrap_or_default()
                .iter()
                .filter_map(|u| u.work_item.as_ref())
                .filter(|wi| !wi.id.is_empty() && !wi.repo.is_empty())
                .map(|wi| (wi.id.clone(), wi.repo.clone(), wi.number))
                .collect();
            if !items.is_empty() {
                if let Some(updates) = check_work_items_updated(&items).await {
                    // Fold each polled row into the pure state machine; the change-flag
                    // logic itself lives (and is unit-tested) in ui-core's reducer.
                    let mut state = GOV_DEV_STATE.write();
                    for row in updates {
                        state.apply(GovDevMsg::PollObserved {
                            id: row.work_item_id,
                            updated_at: row.updated_at,
                        });
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        }
    });

    rsx! {
        div { class: "govdev",
            // ── LEFT NAV: Issue Management + one card per UoW ──────────────────
            aside { class: "govdev-nav",
                button {
                    class: if sel() == GovDevSel::IssueManagement { "govdev-nav-top on" } else { "govdev-nav-top" },
                    onclick: move |_| sel.set(GovDevSel::IssueManagement),
                    span { class: "govdev-nav-top-title", "Issue Management" }
                    span { class: "govdev-nav-top-sub", "Pull issues · create Units of Work" }
                }
                // ── New Unit of Work: author a story with AI ──────────────────────
                NewAuthoredUowButton { uows_refresh, sel }
                // ── NEEDS YOU: open structured clarifications (resumable pause points) ──
                NeedsYouQueue {}
                p { class: "govdev-nav-label", "UNITS OF WORK ({uows.len()})" }
                div { class: "govdev-uow-list",
                    if uows.is_empty() {
                        p { class: "govdev-uow-empty", "No Units of Work yet. Pull work items and create one from an issue, or author a new story with AI." }
                    }
                    for u in uows.iter() {
                        {
                            let uid = u.id.clone();
                            let selected = sel() == GovDevSel::Uow(uid.clone());
                            let cls = if selected { "govdev-uow-card sel" } else { "govdev-uow-card" };
                            // A draft (authoring) UoW has no work item yet; show a draft label.
                            let title = match &u.work_item {
                                Some(wi) => wi.title.clone(),
                                None => "Untitled draft story".to_string(),
                            };
                            let repo = match &u.work_item {
                                Some(wi) => wi.repo.clone(),
                                None => String::new(),
                            };
                            // Assignee(s) for the card meta, and whether the board changed for
                            // this UoW's work item since its last-seen baseline (change icon).
                            let (assignees, changed) = match &u.work_item {
                                Some(wi) => (
                                    assignee_label(&wi.assignees),
                                    GOV_DEV_STATE.read().is_changed(&wi.id),
                                ),
                                None => ("Unassigned".to_string(), false),
                            };
                            let stage = if u.authoring { "Authoring" } else { u.stage.label() };
                            let confirming = confirm_delete() == Some(uid.clone());
                            let uid_sel = uid.clone();
                            let uid_trash = uid.clone();
                            let uid_yes = uid;
                            rsx! {
                                div { class: "{cls}",
                                    div {
                                        class: "govdev-uow-cardmain",
                                        onclick: move |_| sel.set(GovDevSel::Uow(uid_sel.clone())),
                                        div { class: "govdev-uow-titlerow",
                                            span { class: "govdev-uow-title", "{title}" }
                                            // Change icon: the board moved for this UoW since it was
                                            // last opened / pulled. Clicking the card (above) opens the
                                            // UoW, where "Pull latest" re-syncs and clears the flag.
                                            if changed {
                                                span {
                                                    class: "govdev-uow-changed",
                                                    title: "Updated on the board since you last pulled. Open and Pull latest to sync.",
                                                    "\u{1f504}"
                                                }
                                            }
                                        }
                                        div { class: "govdev-uow-meta",
                                            if !repo.is_empty() {
                                                span { class: "govdev-uow-repo", "{repo}" }
                                            }
                                            span { class: "govdev-uow-assignee", "{assignees}" }
                                            span { class: "govdev-uow-stage", "{stage}" }
                                            if u.source_kind.as_deref() == Some("findings") {
                                                span { class: "govdev-uow-source", "from inspection" }
                                            }
                                        }
                                    }
                                    if confirming {
                                        div { class: "govdev-uow-confirm",
                                            span { class: "govdev-uow-confirm-q", "Delete?" }
                                            button {
                                                class: "govdev-uow-confirm-yes",
                                                title: "Confirm delete",
                                                onclick: move |_| {
                                                    let sid = uid_yes.clone();
                                                    let mut uows_refresh = uows_refresh;
                                                    let mut sel = sel;
                                                    let mut confirm_delete = confirm_delete;
                                                    spawn(async move {
                                                        if delete_uow(&sid).await {
                                                            if sel() == GovDevSel::Uow(sid.clone()) {
                                                                sel.set(GovDevSel::IssueManagement);
                                                            }
                                                            uows_refresh += 1;
                                                        }
                                                        confirm_delete.set(None);
                                                    });
                                                },
                                                "Delete"
                                            }
                                            button {
                                                class: "govdev-uow-confirm-no",
                                                onclick: move |_| confirm_delete.set(None),
                                                "Cancel"
                                            }
                                        }
                                    } else {
                                        button {
                                            class: "govdev-uow-trash",
                                            title: "Delete this Unit of Work",
                                            onclick: move |_| confirm_delete.set(Some(uid_trash.clone())),
                                            "\u{1f5d1}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // ── MAIN: the issue-management panel, or a UoW's dev controls ──────
            section { class: "govdev-main",
                if let Some(block) = source_block.clone() {
                    crate::source_ui::ScanBlockNotice { block }
                }
                match sel() {
                    GovDevSel::IssueManagement => rsx! {
                        IssueManagementPanel { uows, uows_refresh, sel }
                    },
                    GovDevSel::Uow(uid) => {
                        match uows.iter().find(|u| u.id == uid).cloned() {
                            // Key by the UoW id so switching UoWs REMOUNTS the controls with
                            // fresh per-UoW state. Without the key, Dioxus reused one instance and
                            // just swapped the prop, so the first UoW's use_signal/use_resource
                            // state (dev status, stage, run model, etc.) bled into every other UoW.
                            //
                            // A DRAFT (authoring) UoW renders the story-authoring panel instead of
                            // the dev controls; once published it becomes a normal linked UoW.
                            Some(u) if u.authoring => rsx! {
                                StoryAuthoringPanel { key: "{u.id}", uow_id: u.id, uows_refresh, sel }
                            },
                            // `disabled` on a fieldset disables every control inside it natively, so a
                            // folder that is not linked or a deleted source switches off the whole dev surface without touching each
                            // button. The server also refuses (409 `source_deleted`).
                            Some(u) => rsx! {
                                fieldset {
                                    key: "{u.id}",
                                    class: "src-fieldset",
                                    disabled: source_block.is_some(),
                                    UowDevControls { uow: u, uows_refresh }
                                }
                            },
                            // The UoW vanished from the list (e.g. between refreshes): fall back.
                            None => rsx! {
                                p { class: "section-hint", "That Unit of Work is no longer available." }
                            },
                        }
                    }
                }
            }
        }
    }
}
