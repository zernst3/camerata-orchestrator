//! The cockpit shell, its nav, the usage meter, the gate self-check, the loop guard,
//! `CockpitApp` itself, and the shared `CockpitNotice` placeholder.

use super::*;

/// Which view the enterprise cockpit is showing. Routines live INSIDE the cockpit
/// (it's an architect tool), reached via the cockpit's own nav, not a top-level app.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CockpitView {
    /// The control surface: the story spine + center stage + inspector.
    Stories,
    /// Onboard a repo into governance (brownfield: install rules into an
    /// existing repo; greenfield: scaffold a new one). The ENTRY POINT for a
    /// repo new to Camerata — distinct from a story's Investigation phase.
    Onboard,
    /// Manage the active project's ruleset (repo-local / cross-repo / process /
    /// custom) AFTER onboarding — the ongoing control surface over the same
    /// project ruleset the brownfield flow first populates.
    Rules,
    /// The scheduled-routine dashboard.
    Routines,
    /// The local workspace: clone the active project's repos into the chosen folder,
    /// see their checkout status, and ship a branch (push + PR).
    Workspace,
    /// AI-assisted design canvas: create / navigate a draft work-hierarchy tree,
    /// author each node with AI, materialize proposed children, and batch-publish.
    Design,
    /// In-app documentation viewer: USER_GUIDE.md and TECHNICAL.md rendered as markdown.
    Docs,
    /// App-wide credentials (OpenRouter key, GitHub token) stored in the OS keychain.
    Credentials,
}

/// The top-level screen of the enterprise app: the projects home, or inside a project.
/// A project CONTAINS everything (repos, ruleset, baseline, workspace), so nothing in
/// the cockpit is reachable until you open one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CockpitScreen {
    /// The projects home: pick one to open, create a new one, or import.
    Projects,
    /// Inside the active project (the cockpit tabs).
    InProject,
}

/// The shell for the enterprise edition: shows the projects home first; the cockpit only
/// renders once a project is open. The screen is shared via context so the cockpit's nav
/// can navigate back to the projects list.
#[component]
pub fn CockpitShell() -> Element {
    // Which screen is showing. Lifted to App (main.rs) so the chat bubble, a sibling of this shell,
    // knows whether a project is open on screen; this shell provides its own signal only when
    // mounted without an App parent (the same pattern as the ask-a-finding signal).
    let own = use_signal(|| CockpitScreen::Projects);
    let screen = match try_consume_context::<Signal<CockpitScreen>>() {
        Some(existing) => existing,
        None => {
            use_context_provider(|| own);
            own
        }
    };
    // The inspection walkthrough's state (shared by the switch, the offer, the Help menu and the
    // palette), and its popup host. The host draws nothing while the walkthrough is off.
    crate::walkthrough::provide_tour();
    rsx! {
        match screen() {
            CockpitScreen::Projects => rsx! { ProjectGate {} },
            CockpitScreen::InProject => rsx! { CockpitApp {} },
        }
        crate::walkthrough::HelpMenuListener {}
        crate::walkthrough::WalkthroughHost {}
    }
}

/// The cockpit's internal nav: switch between the control surface (stories) and the
/// routine dashboard. Both are architect tools, so both live in the Enterprise app.
#[component]
pub(super) fn CockpitNav(view: Signal<CockpitView>) -> Element {
    let mut view = view;
    let mut screen = use_context::<Signal<CockpitScreen>>();
    // Leaving is safe: onboarding state auto-saves per project, so navigating back just
    // leaves (the resume prompt restores it on return). No "you'll lose your work" warning.
    let cls = |v: CockpitView| {
        if view() == v {
            "cockpit-nav-tab on"
        } else {
            "cockpit-nav-tab"
        }
    };
    rsx! {
        div { class: "cockpit-nav",
            button {
                class: "cockpit-nav-tab back",
                onclick: move |_| {
                    screen.set(CockpitScreen::Projects);
                },
                "← Projects"
            }
            button {
                class: cls(CockpitView::Onboard),
                "data-tour": camerata_ui_core::walkthrough::target::NAV_ONBOARD,
                onclick: move |_| view.set(CockpitView::Onboard),
                "Inspection"
            }
            button {
                class: cls(CockpitView::Stories),
                onclick: move |_| view.set(CockpitView::Stories),
                "Governed Development"
            }
            button {
                class: cls(CockpitView::Rules),
                onclick: move |_| view.set(CockpitView::Rules),
                "Rules"
            }
            button {
                class: cls(CockpitView::Routines),
                onclick: move |_| view.set(CockpitView::Routines),
                "Routines"
            }
            button {
                class: cls(CockpitView::Workspace),
                onclick: move |_| view.set(CockpitView::Workspace),
                "Repository Workspace"
            }
            button {
                class: cls(CockpitView::Design),
                onclick: move |_| view.set(CockpitView::Design),
                "Design Canvas"
            }
            button {
                class: cls(CockpitView::Docs),
                onclick: move |_| view.set(CockpitView::Docs),
                "Docs"
            }
            button {
                class: cls(CockpitView::Credentials),
                "data-tour": camerata_ui_core::walkthrough::target::SETTINGS,
                onclick: move |_| view.set(CockpitView::Credentials),
                "Settings"
            }
            // Persistent cumulative usage meter, pinned to the right of the nav row.
            UsageMeter {}
        }
    }
}

/// A compact, always-visible cumulative LLM usage readout (tokens · $ · calls), polling
/// `GET /api/usage` every few seconds. When the server reports `rate_limited`, it swaps the
/// normal readout for a distinct amber "Rate-limited — retrying" badge. Clicking it toggles
/// a small by-model breakdown. Provider-agnostic by virtue of the endpoint: the $ figure is
/// derived from tokens when the backend doesn't report one (the Gemini-shape case).
#[component]
pub(super) fn UsageMeter() -> Element {
    let mut usage = use_signal(|| None::<UsageView>);
    let mut expanded = use_signal(|| false);

    // Poll every ~4s, forever, mirroring the `poll_job` cadence pattern. A failed fetch
    // leaves the last good value in place (the meter never flickers to empty on a blip).
    use_future(move || async move {
        loop {
            if let Some(u) = fetch_usage().await {
                usage.set(Some(u));
            }
            tokio::time::sleep(std::time::Duration::from_secs(4)).await;
        }
    });

    let Some(u) = usage() else {
        // Until the first poll lands, render a neutral placeholder so the nav layout is stable.
        return rsx! {
            div { class: "usage-meter usage-meter-loading", title: "Cumulative LLM usage",
                span { class: "usage-dim", "usage —" }
            }
        };
    };

    if u.rate_limited {
        let detail = u
            .last_rate_limit
            .as_ref()
            .map(|e| e.detail.clone())
            .unwrap_or_else(|| "provider is throttling requests".to_string());
        return rsx! {
            div { class: "usage-meter usage-meter-rl", title: "{detail}",
                span { class: "usage-rl-dot" }
                span { "Rate-limited — retrying" }
            }
        };
    }

    let tokens = fmt_tokens(u.total_tokens());
    let cost = format!("${:.2}", u.total_cost_usd);
    let calls = u.calls;
    let by_model = u.by_model.clone();
    let is_expanded = expanded();

    rsx! {
        div { class: "usage-meter-wrap",
            button {
                class: "usage-meter",
                title: "Cumulative LLM usage this session — click for the by-model breakdown",
                onclick: move |_| expanded.toggle(),
                span { class: "usage-num", "{tokens}" }
                span { class: "usage-unit", "tok" }
                span { class: "usage-sep", "·" }
                span { class: "usage-num", "{cost}" }
                span { class: "usage-sep", "·" }
                span { class: "usage-num", "{calls}" }
                span { class: "usage-unit", "calls" }
            }
            if is_expanded {
                div { class: "usage-breakdown",
                    if by_model.is_empty() {
                        div { class: "usage-breakdown-empty", "No model calls yet." }
                    } else {
                        table { class: "usage-breakdown-table",
                            thead {
                                tr {
                                    th { "Model" }
                                    th { class: "usage-r", "Tokens" }
                                    th { class: "usage-r", "Cost" }
                                    th { class: "usage-r", "Calls" }
                                }
                            }
                            tbody {
                                for m in by_model.iter() {
                                    tr { key: "{m.model}",
                                        td { "{m.model}" }
                                        td { class: "usage-r", "{fmt_tokens(m.tokens)}" }
                                        td { class: "usage-r", "${m.cost:.2}" }
                                        td { class: "usage-r", "{m.calls}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The `/api/gate-probe` result (#14): the end-to-end gate-loop go/no-go.
// dead_code: the `GateSelfCheck` box was unmounted from the UoW view by the 3-phase redesign
// (the UoW three-phase redesign notes section 10: "UI affordance only"); the
// component, this view and the fetch are deliberately preserved (see `UowDevControls`).
#[allow(dead_code)]
#[derive(Clone, PartialEq, serde::Deserialize)]
pub(super) struct GateProbeView {
    #[serde(default)]
    pub(super) go: bool,
    #[serde(default)]
    pub(super) layer1_denied: usize,
    #[serde(default)]
    layer1_total: usize,
    #[serde(default)]
    pub(super) layer1_clean_allowed: bool,
    #[serde(default)]
    layer2_bounced: bool,
    #[serde(default)]
    pub(super) layer2_clean: bool,
}

// dead_code: only caller is the unmounted `GateSelfCheck` (see `GateProbeView`).
#[allow(dead_code)]
pub(super) async fn fetch_gate_probe() -> Option<GateProbeView> {
    reqwest::Client::new()
        .post(format!("{}/api/gate-probe", crate::bff_base()))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()
}

/// In-app gate self-check (#14): runs the deterministic end-to-end gate-loop probe and shows a
/// GO/NO-GO — deny-before-execute denied a forbidden write, and the bounce-and-revise loop
/// resolved a planted violation. The thesis, verifiable in one click (no model, no network out).
#[component]
pub(super) fn GateSelfCheck() -> Element {
    let mut running = use_signal(|| false);
    let mut result = use_signal(|| Option::<GateProbeView>::None);
    // Optional so the isolated render test (which builds this component without an app root)
    // does not panic on a missing provider; the running app always provides it.
    let toasts = try_consume_context::<Signal<Vec<crate::toast::Toast>>>();
    rsx! {
        div { class: "gate-selfcheck",
            div { class: "gate-selfcheck-head",
                span { class: "gate-selfcheck-title", "Gate self-check" }
                span { class: "gate-selfcheck-sub", "Deny-before-execute + bounce-and-revise, end to end — deterministic, no model." }
                button {
                    class: "btn-edit-sm",
                    disabled: running(),
                    onclick: move |_| {
                        running.set(true);
                        spawn(async move {
                            // Keep the prior verdict on failure instead of erasing it
                            // to a blank panel; surface the error via a toast.
                            match fetch_gate_probe().await {
                                Some(r) => result.set(Some(r)),
                                None => if let Some(t) = toasts {
                                    crate::toast::push_toast(t, crate::toast::ToastKind::Error, "Gate self-check could not run.");
                                },
                            }
                            running.set(false);
                        });
                    },
                    if running() { "Running…" } else { "Run gate self-check" }
                }
            }
            if let Some(r) = result() {
                {
                    let l1 = format!(
                        "Layer 1: deny-before-execute — {}/{} floor rules enforced · clean write {}",
                        r.layer1_denied,
                        r.layer1_total,
                        if r.layer1_clean_allowed { "allowed" } else { "DENIED (deny-all!)" }
                    );
                    let l2 = format!("Layer 2: bounced={}, revise resolved={}", r.layer2_bounced, r.layer2_clean);
                    let (badge, cls) = if r.go { ("GO", "gate-selfcheck-verdict go") } else { ("NO-GO", "gate-selfcheck-verdict nogo") };
                    rsx! {
                        div { class: "{cls}",
                            span { class: "gate-selfcheck-badge", "{badge}" }
                            div { class: "gate-selfcheck-lines",
                                span { "{l1}" }
                                span { "{l2}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The `data-control` mark of the Loop guard's line on how it differs from Review rounds.
const LOOP_GUARD_NOT_REVIEW_ROUNDS: &str = "loop-guard-not-review-rounds";

/// How the Loop guard differs from Review rounds in Limits (#673): two different counts.
pub(crate) const LOOP_GUARD_VS_REVIEW_ROUNDS: &str = "This is not Review rounds in Settings, \
     This project, Limits: that setting is the rounds of review a piece of work gets before it \
     comes to you to decide, and takes effect when #659 lands.";

/// The loop-guard control (#29): adjust the active project's max developer→checker
/// bounce-and-revise iterations. Reads the current value from the active project and
/// writes it back via `POST /api/projects/:id/max-iterations`. On reaching the cap a
/// dirty stage stops and surfaces its outstanding violations for human review; the
/// shipped default is 1 (a single bounce).
#[component]
pub(super) fn LoopGuardControl() -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    // Fetch the active project so we know the project id + current ceiling.
    let active = use_resource(fetch_active_project);
    // Local edit state, seeded once from the fetched value.
    let mut value = use_signal(|| 1usize);
    let mut seeded = use_signal(|| false);
    let mut saving = use_signal(|| false);

    let proj = active.read().clone().flatten();
    if let Some(p) = &proj {
        if !seeded() {
            value.set(p.max_iterations.max(1));
            seeded.set(true);
        }
    }

    let Some(project) = proj else {
        return rsx! {
            div { class: "loop-guard",
                div { class: "loop-guard-head",
                    span { class: "loop-guard-title", "Loop guard" }
                    span { class: "loop-guard-sub", "Create or select a project to configure the bounce-and-revise ceiling." }
                }
            }
        };
    };
    let pid = project.id.clone();

    rsx! {
        div { class: "loop-guard",
            div { class: "loop-guard-head",
                span { class: "loop-guard-title", "Loop guard — max revise iterations" }
                span { class: "loop-guard-sub",
                    "How many developer→checker bounce-and-revise passes a dirty stage may take before the loop stops and the outstanding violations are raised for review. Default: 1."
                }
                span { class: "loop-guard-sub", "data-control": LOOP_GUARD_NOT_REVIEW_ROUNDS,
                    "{LOOP_GUARD_VS_REVIEW_ROUNDS}"
                }
            }
            div { class: "loop-guard-row",
                button {
                    class: "btn-edit-sm",
                    disabled: value() <= 1 || saving(),
                    onclick: move |_| {
                        let v = value().saturating_sub(1).max(1);
                        value.set(v);
                    },
                    "−"
                }
                input {
                    class: "loop-guard-input",
                    r#type: "number",
                    min: "1",
                    max: "20",
                    value: "{value}",
                    oninput: move |e| {
                        if let Ok(n) = e.value().parse::<usize>() {
                            value.set(n.clamp(1, 20));
                        }
                    },
                }
                button {
                    class: "btn-edit-sm",
                    disabled: value() >= 20 || saving(),
                    onclick: move |_| {
                        let v = (value() + 1).min(20);
                        value.set(v);
                    },
                    "+"
                }
                button {
                    class: "btn-edit-sm loop-guard-save",
                    disabled: saving(),
                    onclick: move |_| {
                        let pid = pid.clone();
                        let n = value();
                        saving.set(true);
                        spawn(async move {
                            let ok = set_max_iterations(&pid, n).await;
                            saving.set(false);
                            if ok {
                                crate::toast::push_toast(
                                    toasts,
                                    crate::toast::ToastKind::Info,
                                    format!("Loop guard set to {n} iteration(s)."),
                                );
                            } else {
                                crate::toast::push_toast(
                                    toasts,
                                    crate::toast::ToastKind::Error,
                                    "Could not update the loop guard.",
                                );
                            }
                        });
                    },
                    if saving() { "Saving…" } else { "Save" }
                }
            }
        }
    }
}

#[component]
pub fn CockpitApp() -> Element {
    // Which cockpit view (control surface vs routines). Declared first so all hooks
    // below run unconditionally in a stable order regardless of the view.
    let mut view = use_signal(|| CockpitView::Stories);
    // Shared so a child (e.g. ScanResults' "Complete onboarding") can switch the tab.
    use_context_provider(|| view);
    // On open, land on the right view: Onboard while onboarding is incomplete, Governed
    // Development once every repo is onboarded. Set ONCE (a guard) so it never overrides the
    // user's manual nav after the first load.
    let active_proj = use_resource(fetch_active_project);
    let mut view_inited = use_signal(|| false);
    use_effect(move || {
        if view_inited() {
            return;
        }
        if let Some(maybe) = &*active_proj.read() {
            let fully_onboarded = matches!(
                maybe,
                Some(p) if !p.repos.is_empty() && p.repos.iter().all(|r| p.onboarded.contains(r))
            );
            view.set(if fully_onboarded {
                CockpitView::Stories
            } else {
                CockpitView::Onboard
            });
            view_inited.set(true);
        }
    });

    // The active connection (native vs GitHub), shown honestly in the Onboard view.
    let provider_res = use_resource(fetch_provider);

    // Onboard state lifted to app scope so it SURVIVES navigating between cockpit views:
    // the Phase-1 scan result, and the id of an in-flight async audit job. A background
    // job keeps running server-side regardless; these let the UI re-attach (resume the
    // poll, re-show the scan) when the user returns to Onboard instead of losing it.
    let onboard_scan = use_signal(|| Option::<ScanReportView>::None);
    use_context_provider(|| onboard_scan);
    let active_audit_job = use_signal(|| Option::<String>::None);
    use_context_provider(|| active_audit_job);

    // Governed-Development sub-view selection lifted to app scope so it SURVIVES leaving the
    // Stories tab and returning: navigating to Settings/Rules and back lands you on the same
    // UoW (or Issue Management) you left, instead of resetting to Issue Management.
    // GovernedDevPage reads this via use_context instead of owning a local signal that
    // unmounts (and resets) every time the page leaves the tree.
    let govdev_sel = use_signal(|| uow::GovDevSel::IssueManagement);
    use_context_provider(|| govdev_sel);

    // Shared clarification-refresh signal: the NEEDS-YOU queue and the per-phase clarification
    // dialogs both bump and both depend on it, so answering a question in one surface refreshes
    // the other (previously each owned a private counter, leaving "NEEDS YOU (1)" stuck after an
    // answer given in the phase view). Consumers read it via `try_consume_context` with a private
    // fallback so isolated render tests still work.
    let clarify_refresh = uow::ClarifyRefresh(use_signal(|| 0u32));
    use_context_provider(|| clarify_refresh);

    // ── Project readiness gate (2026-07-01 ADR) ───────────────────────────────────
    // On project entry / active-project change, fetch the project's DERIVED readiness. A
    // paused (Unlinked / Partial) project loads behind a single "link repo" affordance:
    // the modal auto-opens and repo-dependent action surfaces are gated so nothing fires
    // into a guaranteed 404 / no-op. `readiness_refresh` is bumped after a clone/link so
    // the state re-derives; pure logic lives in `camerata_ui_core::readiness`.
    let mut readiness_refresh = use_signal(|| 0u32);
    let readiness_res = use_resource(move || {
        let _dep = readiness_refresh();
        let pid = active_proj.read().clone().flatten().map(|p| p.id);
        async move {
            match pid {
                Some(id) => crate::readiness_gate::fetch_readiness(&id).await,
                None => None,
            }
        }
    });
    let readiness = readiness_res.read().clone().flatten();
    // Which repos' source was deleted on purpose (client source lifecycle). The project stays
    // READY (there is nothing to link), but every control that needs the source on disk reads
    // this to disable itself and say why. Shared as a context so any surface can ask.
    let scan_block_memo = use_memo(move || {
        readiness_res
            .read()
            .clone()
            .flatten()
            .and_then(|r| crate::readiness_gate::scan_block(&r.repos))
    });
    use_context_provider(|| scan_block_memo);
    let active_pid = active_proj
        .read()
        .clone()
        .flatten()
        .map(|p| p.id)
        .unwrap_or_default();
    // Whether repo-dependent primary actions (scan / run / apply / design-publish) are gated.
    let gated = readiness
        .as_ref()
        .map(|r| crate::readiness_gate::action_gated(r.state))
        .unwrap_or(false);

    // Resolve-modal open state. Auto-open ONCE when a paused project is first observed; the
    // user can dismiss it (project stays paused) and re-open via the banner CTA.
    let mut modal_open = use_signal(|| false);
    let mut modal_auto_inited = use_signal(|| false);
    use_effect(move || {
        if modal_auto_inited() {
            return;
        }
        if let Some(Some(r)) = &*readiness_res.read() {
            if crate::readiness_gate::action_gated(r.state) {
                modal_open.set(true);
            }
            modal_auto_inited.set(true);
        }
    });

    // The shared paused banner (renders nothing when Ready) + resolve modal, injected into
    // every in-project surface's chrome so the gate is inescapable while paused.
    let gate_chrome = {
        let readiness = readiness.clone();
        let pid = active_pid.clone();
        rsx! {
            if let Some(r) = readiness.clone() {
                crate::readiness_gate::PausedBanner {
                    readiness: r.clone(),
                    open_modal: move |_| modal_open.set(true),
                }
                if modal_open() {
                    crate::readiness_gate::ResolveModal {
                        project_id: pid.clone(),
                        readiness: r.clone(),
                        on_resolved: move |_| {
                            readiness_refresh += 1;
                            // Close the modal state eagerly so it can't linger open after the
                            // last repo resolves. The ResolveModal early-return (unresolved empty)
                            // is the authoritative guard; this ensures `modal_open` is clean and
                            // prevents the PausedBanner from re-opening a stale modal on the next
                            // render before the readiness re-fetch completes.
                            modal_open.set(false);
                        },
                        on_close: move |_| modal_open.set(false),
                    }
                }
            }
        }
    };

    // For gated repo-dependent surfaces (scan / run / apply / design-publish), we render the
    // banner + modal in place of the surface body so the primary actions can't fire. Workspace
    // (where you clone/link) and the config/read-only surfaces stay reachable.
    let gated_notice = rsx! {
        p { class: "ws-hint readiness-gated-hint",
            "This action is paused until the project's repo is linked. Use \u{201c}Link repo\u{201d} above to resolve it."
        }
    };

    // Routines + Onboard live inside the cockpit (architect tools). All hooks above
    // have run, so branching here is safe.
    if view() == CockpitView::Onboard {
        let conn = provider_res.read().clone().flatten();
        return rsx! {
            div { class: "cockpit",
                AppUpdateBanner {}
                CockpitNav { view }
                div { class: "cockpit-scroll",
                    {gate_chrome.clone()}
                    // Onboarding runs the brownfield SCAN — a repo-dependent action. Gated while paused.
                    if gated { {gated_notice.clone()} } else { OnboardView { connection: conn } }
                }
            }
        };
    }
    if view() == CockpitView::Rules {
        return rsx! {
            div { class: "cockpit",
                AppUpdateBanner {}
                CockpitNav { view }
                div { class: "cockpit-scroll",
                    {gate_chrome.clone()}
                    // Rules hosts APPLY (install rules into the local checkout) — repo-dependent. Gated.
                    if gated { {gated_notice.clone()} } else { RulesView {} }
                }
            }
        };
    }
    if view() == CockpitView::Routines {
        return rsx! {
            div { class: "cockpit",
                AppUpdateBanner {}
                CockpitNav { view }
                div { class: "cockpit-scroll",
                    {gate_chrome.clone()}
                    crate::routines::RoutineDashboard {}
                }
            }
        };
    }
    if view() == CockpitView::Design {
        return rsx! {
            div { class: "cockpit",
                AppUpdateBanner {}
                CockpitNav { view }
                div { class: "cockpit-scroll cockpit-scroll-full",
                    {gate_chrome.clone()}
                    // The Design Canvas hosts design-PUBLISH (push nodes to GitHub) — repo-dependent. Gated.
                    if gated { {gated_notice.clone()} } else { crate::design::DesignCanvasView {} }
                }
            }
        };
    }
    if view() == CockpitView::Workspace {
        // Workspace is where you CLONE/LINK, so it must stay reachable while paused — show the
        // banner (so the modal is one click away) but never gate the surface itself.
        return rsx! {
            div { class: "cockpit",
                AppUpdateBanner {}
                CockpitNav { view }
                div { class: "cockpit-scroll",
                    {gate_chrome.clone()}
                    crate::workspace::WorkspaceView {}
                }
            }
        };
    }
    if view() == CockpitView::Docs {
        return rsx! {
            div { class: "cockpit",
                AppUpdateBanner {}
                CockpitNav { view }
                div { class: "cockpit-scroll",
                    {gate_chrome.clone()}
                    DocsView {}
                }
            }
        };
    }
    if view() == CockpitView::Credentials {
        return rsx! {
            div { class: "cockpit",
                AppUpdateBanner {}
                CockpitNav { view }
                div { class: "cockpit-scroll",
                    {gate_chrome.clone()}
                    SettingsView { global_only: false }
                }
            }
        };
    }

    // The Governed Development page (work-item / UoW surface). It hosts the "Begin
    // Development" / "Begin investigation" RUN controls — repo-dependent. Gated while paused.
    rsx! {
        div { class: "cockpit",
            AppUpdateBanner {}
            CockpitNav { view }
            div { class: "cockpit-scroll",
                {gate_chrome.clone()}
                if gated { {gated_notice.clone()} } else { GovernedDevPage {} }
            }
        }
    }
}

/// Loading / error / empty placeholder for the cockpit, shown while the BFF fetch
/// is pending or if it fails.
#[component]
pub(super) fn CockpitNotice(kind: String) -> Element {
    let (title, body) = match kind.as_str() {
        "loading" => (
            "Connecting to the engine…",
            "Reaching the local Camerata server.",
        ),
        "error" => (
            "Can't reach the engine",
            "The Camerata server isn't responding on localhost:8787. It starts with the app; if this persists, restart the app.",
        ),
        _ => (
            "No stories yet — clean slate",
            "Nothing is seeded. Connect GitHub, then onboard one or more repos (the \u{201c}Inspection\u{201d} tab) or adopt a tracker issue to bring real stories into the spine.",
        ),
    };
    rsx! {
        div { class: "cockpit-notice",
            p { class: "cockpit-notice-title", "{title}" }
            p { class: "cockpit-notice-body", "{body}" }
        }
    }
}
