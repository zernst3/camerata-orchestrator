//! The cockpit shell, its nav, the usage meter, the gate self-check, the loop guard,
//! `CockpitApp` itself, and the shared `CockpitNotice` placeholder.

use camerata_ui_core::console_nav::InspectionScreen;

use super::project_menu::ProjectMenu;
use super::top_bar::{use_nav_here, ComingBack, OpenProject, TopBar};
use super::*;
use crate::features::{on, Feature};

/// The view to show for `view`: a view of a part that is off shows Inspection instead.
pub(super) fn shown_view(view: CockpitView) -> CockpitView {
    let part = match view {
        CockpitView::Stories => Feature::GovernedDevelopment,
        CockpitView::Routines => Feature::Routines,
        CockpitView::Design => Feature::DesignCanvas,
        _ => return view,
    };
    if on(part) {
        view
    } else {
        CockpitView::Onboard
    }
}

/// Which view the enterprise cockpit is showing. Routines live INSIDE the cockpit
/// (it's an architect tool), and are not a top-level app. Nothing leads to them any more (#288).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CockpitView {
    /// The project menu, which opening a project shows. It leads to every view below.
    Menu,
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
    // Decided once: a later render would find the one it provided itself.
    let screen = use_hook(|| {
        try_consume_context::<Signal<CockpitScreen>>()
            .unwrap_or_else(|| provide_context(Signal::new(CockpitScreen::Projects)))
    });
    // The data folder of this window, learned at the start from the server it opens on. It stays the
    // same while projects are opened and closed.
    let folder = use_context_provider(AppFolder::default);
    // Asked as soon as the server is there, so the strip is known before a project is open.
    let updates = use_context_provider(HeldUpdates::new);
    use_future(move || {
        let folder = folder.clone();
        async move {
            while crate::server_line::LINE.holds()
                || folder.learn(&crate::bff_base()).await.is_err()
            {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
            updates.ask.call(());
        }
    });
    // The inspections that run belong to their projects and cost money, so they are known here,
    // above the open project: whichever project is opened next, they can be stopped, and their
    // reports wait for their own.
    use_context_provider(AuditJobs::default);
    // The decisions of each project that are not stored yet. A look at the projects must not drop
    // them: **Set up a new inspection** clears the saved draft, which has the only other copy.
    use_context_provider(DecisionDesks::default);
    use_context_provider(crate::cockpit::tree::WritesOut::default);
    // What was chosen for the next inspection of each project, so it survives a look at another
    // screen.
    use_context_provider(KeptRunChoices::default);
    // Where the inspection of each project stands, and the loop that asks the server for it: they
    // go on while another screen shows.
    use_context_provider(crate::cockpit::scan::RunSessions::default);
    // What was decided, ticked and typed on the results of each project.
    use_context_provider(crate::cockpit::scan::ReviewSessions::default);
    use_context_provider(crate::cockpit::kept_texts::TextSessions::default);
    use_context_provider(crate::cockpit::kept_forms::FormSessions::default);
    use_context_provider(crate::cockpit::one_table::KeptTables::default);
    use_context_provider(|| super::projects_home::ProjectSearch(Signal::new(String::new())));
    use_context_provider(|| ComingBack(Signal::new(None)));
    use_context_provider(|| {
        super::top_bar::JustOpened(Signal::new(super::top_bar::Opened::default()))
    });
    use_context_provider(|| super::top_bar::OpenAt(Signal::new(None)));
    use_context_provider(|| super::top_bar::StepBelow(Signal::new(None)));
    use_context_provider(|| super::top_bar::NavDirection(Signal::new("forward")));
    super::esc::provide_esc_layers();
    super::rule_reader::provide_rule_reader();
    use_context_provider(|| PickedRepos(Signal::new(PickedList::default())));
    // The exports go on too, and the texts typed for the next package stay.
    use_context_provider(crate::cockpit::scan::Exports::default);
    // The inspection walkthrough's state (shared by the switch, the offer, the Help menu and the
    // palette), and its popup host. The host draws nothing while the walkthrough is off.
    crate::features::provide();
    crate::walkthrough::provide_tour();
    rsx! {
        match screen() {
            CockpitScreen::Projects => rsx! { ProjectGate {} },
            CockpitScreen::InProject => rsx! { CockpitApp {} },
        }
        super::rule_reader::RuleReaderWindow {}
        super::esc::EscListener {}
        crate::walkthrough::HelpMenuListener {}
        crate::walkthrough::WalkthroughHost {}
    }
}

/// A compact, always-visible cumulative LLM usage readout (tokens · $ · calls), polling
/// `GET /api/usage` every few seconds. When the server reports `rate_limited`, it swaps the
/// normal readout for a distinct amber "Rate-limited. Trying again" badge. Clicking it toggles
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
                span { class: "usage-dim", "usage \u{2026}" }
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
                span { "Rate-limited. Trying again" }
            }
        };
    }

    let tokens = fmt_tokens(u.total_tokens());
    let cost = format!("${:.2}", u.total_cost_usd);
    let calls = u.calls;
    let by_model = u.by_model;
    let is_expanded = expanded();

    rsx! {
        div { class: "usage-meter-wrap",
            button {
                class: "usage-meter",
                title: "Cumulative LLM usage this session. Click for the by-model breakdown",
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
                    crate::cockpit::esc::EscLayer { on_close: move |()| expanded.set(false) }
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

/// The id of the part of the page under the bar.
pub(super) const CONSOLE_PAGE: &str = "console-page";

#[component]
pub fn CockpitApp() -> Element {
    // Which cockpit view (control surface vs routines). Declared first so all hooks
    // below run unconditionally in a stable order regardless of the view.
    // A press on the run chip of Projects opens a project at its Inspection.
    let open_at = try_use_context::<super::top_bar::OpenAt>();
    let view = use_signal(|| {
        let asked = open_at.and_then(|at| at.0.write_unchecked().take());
        asked.unwrap_or(CockpitView::Menu)
    });
    // Shared so a child (e.g. ScanResults' "Complete onboarding") can switch the tab.
    use_context_provider(|| view);
    let mut active_proj = use_resource(fetch_active_project);
    // The Rules screen can open another project, and a folder can be linked in the Inspection and
    // in Repository Workspace.
    use_future(move || async move {
        let mut changes = crate::readiness_gate::project_changes();
        while changes.changed().await.is_ok() {
            active_proj.restart();
        }
    });
    let mut project = use_signal(OpenProject::default);
    use_effect(move || {
        if let Some(Some(open)) = &*active_proj.read() {
            project.set(OpenProject {
                id: open.id.clone(),
                name: open.name.clone(),
            });
        }
    });
    let nav = use_nav_here(view, project);
    // Esc on this page goes up by the same steps as Back.
    let esc = use_context::<super::esc::EscLayers>();
    let esc_gone = esc.clone();
    use_hook(move || esc.show_page(nav));
    use_drop(move || esc_gone.leave_page());

    // The active connection (native vs GitHub), shown honestly in the Onboard view.
    let provider_res = use_resource(fetch_provider);

    // Onboard state lifted to app scope so it SURVIVES navigating between cockpit views: the
    // Phase-1 scan result. The inspections that run are the shell's (`AuditJobs`).
    let onboard_scan = use_signal(|| Option::<ScanReportView>::None);
    use_context_provider(|| onboard_scan);
    // The rule file the Rules screen opens at (#816): the Start inspection error band's Show sets
    // it and switches to Rules, which shows the file and its problem.
    let rule_file_focus = RuleFileFocus(use_signal(|| Option::<RuleFileProblemView>::None));
    use_context_provider(|| rule_file_focus);
    // The credential Settings brings into view when the pre-flight's link opens it (#1185).
    let credential_focus =
        crate::credentials::CredentialFocus(use_signal(|| Option::<String>::None));
    use_context_provider(|| credential_focus);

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

    // ── Project readiness (2026-07-01 ADR) ────────────────────────────────────────
    // On project entry / active-project change, fetch the project's DERIVED readiness. A project
    // whose folder is not linked stays open: what it has is read and exported without the folder
    // (owner's decision of 2026-12-26). Each console holds the actions that need the folder and
    // says why (`source_ui::use_scan_block`), and the banner leads to the link.
    // `readiness_refresh` is bumped after a clone/link so the state re-derives; pure logic lives
    // in `camerata_ui_core::readiness`.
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
    // Which repos' folder is not on this machine: never linked, or deleted on purpose (client
    // source lifecycle; the project stays READY then, there is nothing to link). Every control
    // that needs the folder reads this to disable itself and say why. Shared as a context so any
    // surface can ask.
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
    // The window to link a repository opens only by "Link repo".
    let mut modal_open = use_signal(|| false);

    // The paused banner (renders nothing when Ready) and its window, on the menu and on every
    // console.
    let gate_chrome = {
        let pid = active_pid;
        rsx! {
            if let Some(r) = readiness {
                crate::readiness_gate::PausedBanner {
                    readiness: r.clone(),
                    open_modal: move |_| modal_open.set(true),
                }
                if modal_open() {
                    crate::readiness_gate::ResolveModal {
                        project_id: pid,
                        readiness: r,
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

    // A view of a part that is off is never drawn: Inspection is shown instead. Read once, so
    // every branch below and the breadcrumb agree. All hooks above have run, so branching here is
    // safe.
    let shown = shown_view(view());
    let console = match shown {
        CockpitView::Menu => rsx! { ProjectMenu { nav, project } },
        CockpitView::Onboard if nav.step() == Some(InspectionScreen::Schedule) => {
            rsx! { super::schedule::ScheduleHealthView {} }
        }
        CockpitView::Onboard => {
            let conn = provider_res.read().clone().flatten();
            rsx! { OnboardView { connection: conn } }
        }
        CockpitView::Rules => rsx! { RulesView {} },
        CockpitView::Routines => rsx! { crate::routines::RoutineDashboard {} },
        CockpitView::Design => rsx! { crate::design::DesignCanvasView {} },
        CockpitView::Workspace => rsx! { crate::workspace::WorkspaceView {} },
        CockpitView::Docs => rsx! { DocsView {} },
        CockpitView::Credentials => rsx! { SettingsView { global_only: false } },
        CockpitView::Stories => rsx! { GovernedDevPage {} },
    };
    let scroll = if shown == CockpitView::Design {
        "cockpit-scroll cockpit-scroll-full"
    } else {
        "cockpit-scroll"
    };
    // The button that opened a console is gone, and with it the focus. The page takes it, so that
    // the keys that scroll work at once and Tab goes on from here.
    use_effect(move || {
        let _ = nav.step();
        if shown_view(view()) != CockpitView::Menu {
            super::viewer::focus_when_nothing_has_it(CONSOLE_PAGE);
        }
    });
    rsx! {
        div { class: "cockpit", "data-screen": nav.slug(), "data-nav-direction": nav.direction(),
            AppUpdateBanner {}
            TopBar { nav }
            // The key gives each console a page of its own: it starts at the top.
            for slug in std::iter::once(nav.slug()) {
                div { id: CONSOLE_PAGE, class: scroll, tabindex: "-1", key: "{slug}",
                    {gate_chrome.clone()}
                    {console.clone()}
                }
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
            "The Camerata server isn't responding. The app starts it again when it has stopped; a line at the bottom of the window says what to do when that does not help.",
        ),
        _ => (
            "No stories yet — clean slate",
            "Nothing is seeded. Connect GitHub, then onboard one or more repos (press Inspection in the project\u{2019}s menu) or adopt a tracker issue to bring real stories into the spine.",
        ),
    };
    rsx! {
        div { class: "cockpit-notice",
            p { class: "cockpit-notice-title", "{title}" }
            p { class: "cockpit-notice-body", "{body}" }
        }
    }
}
