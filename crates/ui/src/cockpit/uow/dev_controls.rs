//! `UowDevControls`, the 3-phase cockpit shell, and the repo branch scope helpers.

use super::*;

/// The 3-phase Governed-Development cockpit shell for a selected Unit of Work.
///
/// Top bar (always visible):
/// - UoW status badge (informational only, derived from lifecycle stage)
/// - "Pull latest work item" button
/// - Phase selector: Intake / Investigation & Refinement / Development (free navigation)
///
/// Phase body delegates to `IntakePhaseView`, `InvestigationPhaseView`, or
/// `DevelopmentPhaseView`. The "Stop run" control is surfaced in the top bar whenever a
/// run is live.
///
/// The `GateSelfCheck {}` UI box has been removed from this component (the gateway
/// enforcement code in cockpit.rs is preserved; only the UI invocation is removed).
#[component]
pub(in crate::cockpit) fn UowDevControls(
    uow: UowListEntry,
    /// BUG C: the LEFT-NAV UoW list's refresh tick (owned by `GovernedDevPage`). Every
    /// lifecycle transition + assign action in here also bumps this (in addition to the
    /// existing detail-only `uow_refresh` below) so the sidebar's status badge + assignee
    /// label update immediately instead of staying stale until a UoW is next added.
    uows_refresh: Signal<u32>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    // The UoW id keys every reused governed-dev endpoint (run, sign-off, UoW panel).
    let uow_key = uow.id.clone();

    // A local copy of the work item so "Pull latest" can refresh the displayed metadata
    // without re-fetching the whole UoW list. `UowDevControls` is only rendered for a
    // LINKED UoW (its work item is `Some`); fall back to a default if somehow absent.
    let mut item = use_signal(|| uow.work_item.clone().unwrap_or_default());
    // Re-sync the displayed item when the selected UoW changes (prop change).
    use_effect(use_reactive(&uow.work_item, move |wi| {
        item.set(wi.unwrap_or_default())
    }));

    // Assign-to-me identity: resolve the authenticated GitHub login once (cached server
    // side). `None` while loading OR when there is no token, so the button is hidden then.
    let me_login_res = use_resource(fetch_me_login);
    let me_login = me_login_res.read().clone().flatten();
    // In-flight flag for the "Assign to me" call.
    let mut assigning = use_signal(|| false);
    // The delivery notice under the assign button (#1282), cleared on the next click.
    let mut assign_notice = use_signal(|| Option::<String>::None);

    // On open: quietly pull the latest work item so its assignees + updated_at populate
    // (the /api/uows-resolved item is spine-derived and carries neither), and set the
    // last-seen baseline + clear any stale CHANGED flag for this UoW. Runs once per mount
    // (the component is keyed by UoW id, so switching UoWs remounts and re-baselines).
    {
        let wid = uow
            .work_item
            .as_ref()
            .map(|w| w.id.clone())
            .unwrap_or_default();
        use_future(move || {
            let wid = wid.clone();
            async move {
                if wid.is_empty() {
                    return;
                }
                if let Some(updated) = refresh_work_item(&wid).await {
                    let ua = updated.updated_at.clone();
                    item.set(updated);
                    // Re-baseline: clear any stale CHANGED flag and advance last-seen to
                    // what was just pulled.
                    GOV_DEV_STATE.write().apply(GovDevMsg::PulledLatest {
                        id: wid,
                        updated_at: ua,
                    });
                }
            }
        });
    }

    // The reused per-UoW UoW panel / run live behind a refresh tick, same as the old page.
    let uow_refresh = use_signal(|| 0u32);

    // Fetch the UoW (keyed on the same refresh tick the panel uses) so we know the
    // current lifecycle `stage` and can derive the status label + seed the phase tab.
    let uow_for_stage = {
        let sid = uow.id;
        use_resource(move || {
            let sid = sid.clone();
            let _dep = uow_refresh();
            async move { fetch_uow(&sid).await }
        })
    };
    // The KNOWN lifecycle stage, or `None` when the UoW fetch is still loading OR failed.
    let stage: Option<UowStage> = uow_for_stage
        .read()
        .as_ref()
        .and_then(|opt| opt.as_ref().map(|u| u.stage));

    // Live run state for THIS UoW (governed fleet through the gate).
    let active_run = use_signal(|| Option::<RunView>::None);

    // Model option list for every per-step selector.
    let run_models_res = use_resource(fetch_audit_models);
    let run_models_snap = run_models_res.read().clone().flatten();

    // The active project's tier map seeds the per-phase model defaults: investigation
    // defaults to the strongest tier; development pre-fills all three tiers. Each is
    // editable per-UoW for the run, without mutating the saved project tier map.
    let project_res = use_resource(fetch_active_project);
    let project_tier_map = project_res
        .read()
        .clone()
        .flatten()
        .map(|p| p.tier_map)
        .unwrap_or_default();

    // INVESTIGATION model (single select; default = project strongest).
    let mut invest_model = use_signal(String::new);
    // DEVELOPMENT tier models (three selects; defaults from the project tier map).
    let mut dev_strongest = use_signal(String::new);
    let mut dev_balanced = use_signal(String::new);
    let mut dev_fast = use_signal(String::new);
    // Seed the per-phase selectors from the project tier map once it loads, before the
    // user has touched them. Re-seeds if the active project changes.
    {
        let tm = project_tier_map;
        use_effect(use_reactive(&tm, move |tm| {
            if invest_model.peek().is_empty() {
                invest_model.set(tm.strongest.clone());
            }
            if dev_strongest.peek().is_empty() {
                dev_strongest.set(tm.strongest.clone());
            }
            if dev_balanced.peek().is_empty() {
                dev_balanced.set(tm.balanced.first().cloned().unwrap_or_default());
            }
            if dev_fast.peek().is_empty() {
                dev_fast.set(tm.fast.first().cloned().unwrap_or_default());
            }
        }));
    }

    // Pull-latest state.
    let mut refreshing = use_signal(|| false);

    // ── 3-phase shell state ────────────────────────────────────────────────────
    // Phase tab: initialised from the lifecycle stage once known, then freely navigable.
    let mut phase = use_signal(|| PhaseTab::Intake);
    // Per-phase finish flags. Persisted to the UoW meta (#105) so Finish/Reopen survives
    // sessions; hydrated from the meta on load below.
    let mut intake_finished = use_signal(|| false);
    let mut investigation_finished = use_signal(|| false);
    let mut development_finished = use_signal(|| false);

    // Hydrate the per-phase finished flags from the persisted UoW meta (#105). One-shot so
    // a refresh doesn't fight a just-toggled Finish/Reopen before it persists.
    let mut meta_hydrated = use_signal(|| false);
    {
        let loaded_meta = uow_for_stage.read().clone().flatten().map(|u| u.meta);
        use_effect(use_reactive(&loaded_meta, move |loaded_meta| {
            if meta_hydrated() {
                return;
            }
            if let Some(meta) = loaded_meta {
                intake_finished.set(meta.intake_finished);
                investigation_finished.set(meta.investigation_finished);
                development_finished.set(meta.development_finished);
                meta_hydrated.set(true);
            }
        }));
    }

    // Persist the finished flags to the UoW meta whenever they change, AFTER hydration (so
    // the initial hydrate doesn't echo back a redundant write). Fire-and-forget.
    {
        let sid = uow_key.clone();
        use_effect(move || {
            let i = intake_finished();
            let v = investigation_finished();
            let d = development_finished();
            if !meta_hydrated() {
                return;
            }
            let sid = sid.clone();
            spawn(async move {
                let _ = save_meta(
                    &app_folder(),
                    &sid,
                    serde_json::json!({
                        "intake_finished": i,
                        "investigation_finished": v,
                        "development_finished": d,
                    }),
                )
                .await;
            });
        });
    }

    // Seed the phase tab from the lifecycle stage the FIRST time the stage loads.
    // We use a one-shot flag so user navigation isn't overwritten on every refresh.
    let mut phase_seeded = use_signal(|| false);
    use_effect(move || {
        if !phase_seeded() {
            if let Some(st) = stage {
                phase.set(stage_to_phase(st));
                phase_seeded.set(true);
            }
        }
    });

    // Persist the viewed phase to the UoW meta when the architect navigates (#105). The
    // viewed phase is informational view state; it never drives control flow.
    {
        let sid = uow_key.clone();
        use_effect(move || {
            let p = phase();
            // Don't persist the default until the stage-seed has run, to avoid clobbering a
            // stored viewed_phase with the initial Intake default before seeding.
            if !phase_seeded() {
                return;
            }
            let wire = match p {
                PhaseTab::Intake => "intake",
                PhaseTab::Investigation => "investigation",
                PhaseTab::Development => "development",
            };
            let sid = sid.clone();
            spawn(async move {
                let _ = save_meta(
                    &app_folder(),
                    &sid,
                    serde_json::json!({ "viewed_phase": wire }),
                )
                .await;
            });
        });
    }

    // Informational status label — purely display, never drives control flow.
    let status_label = stage.map(stage_to_status_label).unwrap_or("Loading…");

    // Stop-run busy flag (surfaced in top bar when a run is live).
    let mut stopping = use_signal(|| false);

    let it = item.read().clone();
    let (state_label, state_cls) = work_item_state_badge(&it.state);
    // Assignee label + whether the board changed for this item since its last-seen baseline.
    let assignees_label = assignee_label(&it.assignees);
    let item_changed = !it.id.is_empty() && GOV_DEV_STATE.read().is_changed(&it.id);

    rsx! {
        div { class: "uow-dev",
            // ── Work-item header (provider-agnostic read of the DTO) ───────────
            div { class: "uow-dev-head",
                span { class: "uow-dev-repo", "{it.repo}" }
                span { class: "uow-dev-num", "#{it.number}" }
                span { class: "wi-state {state_cls}", "{state_label}" }
                // Assignee(s), showing "Unassigned" when empty.
                span { class: "uow-dev-assignee", title: "Assigned to", "Assigned: {assignees_label}" }
                // Change icon: the board moved since this UoW was last opened / pulled.
                // Clicking it re-syncs (same as "Pull latest") and clears the flag.
                if item_changed {
                    button {
                        class: "uow-dev-changed",
                        title: "Updated on the board since you last pulled. Click to pull latest and clear.",
                        disabled: refreshing(),
                        onclick: move |_| {
                            let wid = item.read().id.clone();
                            let toasts = toasts;
                            refreshing.set(true);
                            spawn(async move {
                                match refresh_work_item(&wid).await {
                                    Some(updated) => {
                                        let ua = updated.updated_at.clone();
                                        item.set(updated);
                                        // Re-sync clears the flag + advances the baseline.
                                        GOV_DEV_STATE
                                            .write()
                                            .apply(GovDevMsg::PulledLatest { id: wid, updated_at: ua });
                                    }
                                    None => crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Warning,
                                        "Could not pull the latest work item (check the GitHub token / that the issue still exists).".to_string(),
                                    ),
                                }
                                refreshing.set(false);
                            });
                        },
                        "\u{1f504} Updated"
                    }
                }
                if !it.url.is_empty() {
                    a { class: "wi-detail-link", href: "{it.url}", target: "_blank", "Open issue ↗" }
                }
                // ── Assign to me ──────────────────────────────────────────────────
                // Shown only when we resolved an authenticated login (a token is set). On
                // success the displayed assignees update, AND the change-poll last-seen
                // baseline is re-bumped to the assign response's `updated_at` -- so this
                // assign does not itself flag the item CHANGED on the next poll (a later
                // real update still will). A delivery refusal shows the notice under the button;
                // any other failure toasts.
                if let Some(login) = me_login {
                    {
                        let already = it.assignees.iter().any(|a| a == &login);
                        rsx! {
                            div { class: "delivery-control",
                                button {
                                    class: "btn-edit-sm uow-dev-assign-me",
                                    "data-control": crate::delivery_notice::CTRL_ASSIGN,
                                    disabled: assigning() || already,
                                    title: if already { "You are already assigned" } else { "Assign this issue to you" },
                                    onclick: move |_| {
                                        let wid = item.read().id.clone();
                                        let login = login.clone();
                                        let toasts = toasts;
                                        let mut uows_refresh = uows_refresh;
                                        assigning.set(true);
                                        assign_notice.set(None);
                                        spawn(async move {
                                            match assign_work_item(&wid, &login).await {
                                                crate::delivery_notice::Delivery::Done(result) => {
                                                    item.with_mut(|w| w.assignees = result.assignees);
                                                    // Only re-baseline when the assign response
                                                    // actually carried an `updated_at` (preserves
                                                    // the pre-extraction behavior: an empty value
                                                    // here touches nothing, not even the flag).
                                                    if !result.updated_at.is_empty() {
                                                        GOV_DEV_STATE.write().apply(GovDevMsg::PulledLatest {
                                                            id: wid,
                                                            updated_at: result.updated_at,
                                                        });
                                                    }
                                                    // BUG C: the left-nav card's assignee label
                                                    // reads off the LIST fetch, not this local
                                                    // `item` signal; bump it so it updates too.
                                                    uows_refresh += 1;
                                                }
                                                // Refused on a client engagement: the notice under
                                                // the button, not a token hint (#1282).
                                                crate::delivery_notice::Delivery::Refused(notice) => {
                                                    assign_notice.set(Some(notice));
                                                }
                                                crate::delivery_notice::Delivery::Failed => crate::toast::push_toast(
                                                    toasts,
                                                    crate::toast::ToastKind::Warning,
                                                    "Could not assign the issue (check the GitHub token / permissions).".to_string(),
                                                ),
                                            }
                                            assigning.set(false);
                                        });
                                    },
                                    if assigning() { "Assigning…" } else if already { "Assigned to you" } else { "Assign to me" }
                                }
                                if let Some(notice) = assign_notice() {
                                    crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_ASSIGN.to_string() }
                                }
                            }
                        }
                    }
                }
            }
            p { class: "uow-dev-title", "{it.title}" }

            // ── Top bar: status · pull · phase selector · stop ────────────────
            div { class: "uow-phase-topbar",
                // Status (informational only — derived from lifecycle stage, not a control)
                div { class: "uow-phase-status",
                    span { class: "uow-status-label", "Status:" }
                    span { class: "uow-status-badge", "{status_label}" }
                }

                // Pull latest work item
                button {
                    class: "btn-edit-sm",
                    disabled: refreshing(),
                    onclick: move |_| {
                        let wid = item.read().id.clone();
                        let toasts = toasts;
                        refreshing.set(true);
                        spawn(async move {
                            match refresh_work_item(&wid).await {
                                Some(updated) => {
                                    // Sync the item AND clear the CHANGED flag + bump the
                                    // last-seen baseline to what we just pulled.
                                    let ua = updated.updated_at.clone();
                                    item.set(updated);
                                    GOV_DEV_STATE
                                        .write()
                                        .apply(GovDevMsg::PulledLatest { id: wid, updated_at: ua });
                                }
                                None => crate::toast::push_toast(
                                    toasts,
                                    crate::toast::ToastKind::Warning,
                                    "Could not re-pull the work item from the tracker (check the GitHub token / that the issue still exists).".to_string(),
                                ),
                            }
                            refreshing.set(false);
                        });
                    },
                    if refreshing() { "Pulling…" } else { "Pull latest work item" }
                }

                // Phase selector — free navigation, never auto-advances
                div { class: "uow-phase-tabs",
                    {
                        let tabs = [
                            (PhaseTab::Intake, intake_finished()),
                            (PhaseTab::Investigation, investigation_finished()),
                            (PhaseTab::Development, development_finished()),
                        ];
                        rsx! {
                            for (tab, finished) in tabs {
                                {
                                    let is_active = phase() == tab;
                                    let mut cls = String::from("uow-phase-tab");
                                    if is_active { cls.push_str(" active"); }
                                    if finished { cls.push_str(" finished"); }
                                    let label = if finished {
                                        format!("{} (done)", tab.label())
                                    } else {
                                        tab.label().to_string()
                                    };
                                    rsx! {
                                        button {
                                            class: "{cls}",
                                            onclick: move |_| phase.set(tab),
                                            "{label}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Stop run — visible whenever a run is live, regardless of phase
                {
                    let active = active_run();
                    let stoppable = active.as_ref().map(|r| !r.done).unwrap_or(false);
                    let rid = active.as_ref().map(|r| r.id.clone()).unwrap_or_default();
                    if stoppable {
                        rsx! {
                            div { class: "uow-run-stop-row",
                                button {
                                    class: "btn-secondary uow-run-stop",
                                    disabled: stopping(),
                                    onclick: move |_| {
                                        let rid = rid.clone();
                                        let mut uow_refresh = uow_refresh;
                                        let toasts = toasts;
                                        stopping.set(true);
                                        spawn(async move {
                                            match cancel_run(&app_folder(), &rid).await {
                                                Ok(()) => crate::toast::push_toast(
                                                    toasts,
                                                    crate::toast::ToastKind::Info,
                                                    "Stopping the run…".to_string(),
                                                ),
                                                Err(why) => crate::toast::push_toast(
                                                    toasts,
                                                    crate::toast::ToastKind::Warning,
                                                    format!("The run was not stopped (it may have already finished): {why}"),
                                                ),
                                            }
                                            uow_refresh += 1;
                                            stopping.set(false);
                                        });
                                    },
                                    if stopping() { "Stopping…" } else { "■ Stop run" }
                                }
                                span { class: "section-hint", "Cancels the running agent and stops this run." }
                            }
                        }
                    } else {
                        rsx! {}
                    }
                }
            }

            // ── Phase body: delegate to the selected phase view ───────────────
            match phase() {
                PhaseTab::Intake => rsx! {
                    IntakePhaseView {
                        story_id: uow_key,
                        uow_refresh,
                        item,
                        intake_finished,
                        models: run_models_snap,
                    }
                },
                PhaseTab::Investigation => rsx! {
                    InvestigationPhaseView {
                        story_id: uow_key,
                        story_work_item_id: item.read().id.clone(),
                        uow_refresh,
                        uows_refresh,
                        active_run,
                        models: run_models_snap,
                        invest_model,
                        investigation_finished,
                        stage,
                    }
                },
                PhaseTab::Development => rsx! {
                    DevelopmentPhaseView {
                        story_id: uow_key,
                        uow_refresh,
                        uows_refresh,
                        active_run,
                        models: run_models_snap,
                        dev_strongest,
                        dev_balanced,
                        dev_fast,
                        development_finished,
                        uow_for_stage,
                    }
                },
            }
        }
    }
}

// ── Phase view components ──────────────────────────────────────────────────────

/// Per-repo branch mode selection for Intake scoping.
#[derive(Clone, PartialEq, Debug, Default)]
pub(in crate::cockpit) enum BranchModeChoice {
    #[default]
    NewFromBase,
    Existing,
}

/// Branch selection state for one in-scope repo.
#[derive(Clone, PartialEq, Debug, Default)]
pub(in crate::cockpit) struct RepoBranchScope {
    pub mode: BranchModeChoice,
    /// When mode=Existing: the existing branch name.
    pub existing_branch: String,
    /// When mode=NewFromBase: the base branch to create from.
    pub base_branch: String,
}

/// Map a persisted `BranchMode` JSON value (tagged enum) back into the UI's
/// `RepoBranchScope`. Unknown / malformed values default to a new-from-base scope.
pub(in crate::cockpit) fn repo_scope_from_view(branch: &serde_json::Value) -> RepoBranchScope {
    let mode_tag = branch.get("mode").and_then(|m| m.as_str()).unwrap_or("");
    match mode_tag {
        "existing" => RepoBranchScope {
            mode: BranchModeChoice::Existing,
            existing_branch: branch
                .get("branch_name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            base_branch: String::new(),
        },
        _ => RepoBranchScope {
            mode: BranchModeChoice::NewFromBase,
            existing_branch: String::new(),
            base_branch: branch
                .get("base")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        },
    }
}

/// Build the `repos` JSON array (the wire shape `POST /api/uow/:id/intake/repos` expects:
/// each entry `{ repo, branch: <tagged BranchMode> }`) from the UI's selection + per-repo
/// branch modes. Repos that are selected but have no explicit mode default to new-from-base.
pub(in crate::cockpit) fn repo_scope_payload(
    selected: &[String],
    modes: &std::collections::HashMap<String, RepoBranchScope>,
) -> serde_json::Value {
    let entries: Vec<serde_json::Value> = selected
        .iter()
        .map(|repo| {
            let scope = modes.get(repo).cloned().unwrap_or_default();
            let branch = match scope.mode {
                BranchModeChoice::Existing => serde_json::json!({
                    "mode": "existing",
                    "branch_name": scope.existing_branch,
                }),
                BranchModeChoice::NewFromBase => serde_json::json!({
                    "mode": "new_from_base",
                    "base": scope.base_branch,
                    "new_name": "",
                }),
            };
            serde_json::json!({ "repo": repo, "branch": branch })
        })
        .collect();
    serde_json::Value::Array(entries)
}

/// Returns `true` when the investigation-context string is empty (after trimming
/// whitespace), so the UI can distinguish "nothing entered yet" from "content saved".
///
/// Extracted as a named function so the logic is testable and the call-site intent
/// is explicit (`is_context_empty` reads clearer than `s.trim().is_empty()`).
pub(in crate::cockpit) fn is_context_empty(s: &str) -> bool {
    s.trim().is_empty()
}
