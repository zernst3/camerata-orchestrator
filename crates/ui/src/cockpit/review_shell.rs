//! The review shell (review UI spec section 4): the lane switcher and the progress strip above
//! whichever lane is showing.
//!
//! ```text
//! [ Tree 1,204 undecided ] [ Escalations 347 ] [ Engine Check 50 ] [ Flat view ] [ Settings ]
//! Undecided 1,204 of 30,112 . Confirmed 27,900 . Ignored 600 . FP 310 . Tech debt 98 . Held 3
//! ```
//!
//! [`ReviewShell`] is props-only (the gallery renders it from fixtures); [`ReviewShellHost`] owns
//! the lane and the shell read, and mounts the lane that is showing. The lanes other work orders
//! build (Escalations, Engine Check) show their tab and say so until they land; the Flat view is
//! the existing Queue, handed in as `flat`.

use camerata_api_types::review_view::{ReviewShellView, EARLIER_INSPECTION_READ_ONLY};
use camerata_ui_core::tree::shell::{
    held_text, is_empty_run, lane_for_key, lane_tabs, strip_text, tasks_text, Lane, NO_INSPECTION,
};
use camerata_ui_core::tree::ViewStatus;
use dioxus::prelude::*;

use super::bff::open_project_id;
use super::engine_check::EngineHost;
use super::queue::{AppliedBudget, QueueHost};
use super::review_settings::ReviewSettingsHost;
use super::scan::AuditJobs;
use super::tree::{DoorRequest, SharedReads, ShellRefresh, TreeHost};
use camerata_api_types::review_view::EscalationBudgetOutcome;
use camerata_ui::app_folder::use_app_folder;
use camerata_ui::review_io::ReviewApi;
use camerata_ui_core::queue::applied_budget_stands;
use camerata_ui_core::review_settings::effect_sentence;
use camerata_ui_core::tree::jump::{lane_origin_after_door, LaneOrigin};

/// A request, from the shell's palette to the Escalations lane, to put the cursor on the first row
/// that still needs a decision. The lane clears it once it has done so.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct NeedsDecisionRequest(pub Signal<bool>);

/// The DOM id of the review timer's Pause / Resume button on the Tree lane's strip (#1544).
pub(crate) const TREE_TIMER_BUTTON_ID: &str = "camerata-tree-timer-toggle";

/// The mark of the read-only banner's **Open latest** button (a value, so a click test finds it).
pub(crate) const OPEN_LATEST: &str = "open-latest";

/// The inspection the review screens show, opened by its id (#790): `None` is the latest. #419's
/// **Open** sets it; **Open latest** clears it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct OpenInspection(pub Signal<Option<String>>);

/// The lane signal, provided by the host so a lane can switch to another with `1` to `5`.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct LaneControl(pub Signal<Lane>);

/// The shell: lane tabs, the strip, and the lane's body as `children`.
#[component]
pub(crate) fn ReviewShell(
    status: ViewStatus<ReviewShellView>,
    active: Lane,
    #[props(default)] on_lane: Callback<Lane>,
    /// A key pressed on the tab row, as `(key, a modifier that claims it is held)`. The host runs
    /// it through `lane_for_key`.
    #[props(default)]
    on_tab_key: Callback<(String, bool)>,
    #[props(default)] on_retry: Callback<()>,
    /// Say "No inspection to review" under the tabs when the run has no sites. The lane that is
    /// showing says it itself, so only a shell shown alone asks for it.
    #[props(default)]
    note_when_empty: bool,
    /// **Open latest** on an earlier inspection's banner (#790).
    #[props(default)]
    on_open_latest: Callback<()>,
    /// Draw the review timer's control at the end of the strip (#1544): the lane that is showing
    /// feeds the timer (the Tree). The control draws nothing where the screen has no timer.
    #[props(default)]
    timer: bool,
    children: Element,
) -> Element {
    rsx! {
        div { class: "review-shell",
            {
                match &status {
                    ViewStatus::Loading => rsx! {
                        div { class: "triage-switch",
                            for lane in Lane::ALL {
                                button { key: "{lane.slug()}", class: "triage-tab", disabled: true, "{lane.label()}" }
                            }
                        }
                        p { class: "review-loading", "Loading the review" }
                    },
                    ViewStatus::Failed(message) => rsx! {
                        div { class: "review-banner", role: "alert",
                            span { class: "review-banner-msg", "{message}" }
                            button { class: "btn-edit-sm", onclick: move |_| on_retry.call(()), "Retry" }
                        }
                    },
                    ViewStatus::Ready(shell) => rsx! {
                        if shell.read_only {
                            div { class: "review-read-only", role: "status",
                                span { class: "review-read-only-msg", "{EARLIER_INSPECTION_READ_ONLY}" }
                                button {
                                    class: "btn-edit-sm",
                                    "data-control": OPEN_LATEST,
                                    onclick: move |_| on_open_latest.call(()),
                                    "Open latest"
                                }
                            }
                        }
                        div {
                            class: "triage-switch",
                            role: "tablist",
                            "aria-label": "Review lanes",
                            onkeydown: move |e: KeyboardEvent| {
                                let m = e.modifiers();
                                let claimed = m.contains(Modifiers::CONTROL)
                                    || m.contains(Modifiers::ALT)
                                    || m.contains(Modifiers::META);
                                on_tab_key.call((e.key().to_string(), claimed));
                            },
                            for tab in lane_tabs(&shell.lanes, active) {
                                button {
                                    key: "{tab.lane.slug()}",
                                    id: "review-lane-{tab.lane.slug()}",
                                    class: if tab.active { "triage-tab active" } else { "triage-tab" },
                                    role: "tab",
                                    "aria-selected": "{tab.active}",
                                    title: "Press {tab.lane.digit()} to switch to {tab.lane.label()}",
                                    onclick: move |_| on_lane.call(tab.lane),
                                    "{tab.label} "
                                    if let Some(count) = tab.count.clone() {
                                        span { class: "triage-tab-count", "{count}" }
                                    }
                                }
                            }
                        }
                        if is_empty_run(&shell.counts) {
                            if note_when_empty {
                                p { class: "pane-empty", "{NO_INSPECTION}" }
                            }
                        } else {
                            div { class: "progress-strip review-strip", role: "group", "aria-label": "Review progress",
                                span { class: "progress-counts", "{strip_text(&shell.counts)}" }
                                // The headline in Tasks, as the client package states it (#703).
                                if let Some(tasks) = tasks_text(&shell.tasks, &shell.fixes) {
                                    span { class: "progress-eta", " \u{b7} " }
                                    span { class: "strip-tasks", "{tasks}" }
                                }
                                if let Some(held) = held_text(&shell.counts) {
                                    span { class: "progress-eta", " \u{b7} " }
                                    span { class: "strip-held", "{held}" }
                                }
                                if timer {
                                    // The one timer control, the Flat view's; a press gives the
                                    // keyboard back to the tree.
                                    super::review::OverlayTimerControl {
                                        id: TREE_TIMER_BUTTON_ID.to_string(),
                                        return_focus: super::tree::TREE_REGION_ID.to_string(),
                                        separator: true,
                                    }
                                }
                            }
                        }
                    },
                }
            }
            {children}
        }
    }
}

/// The shell with its I/O, on the inspection [`OpenInspection`] names (the latest when there is
/// none, or when the screen provides none). Opening another inspection mounts the shell afresh,
/// with an api whose every read and write carries that inspection's id (#790).
#[component]
pub(crate) fn ReviewShellHost(
    project_id: String,
    /// The existing Queue, shown in the Flat view lane.
    children: Element,
) -> Element {
    let own = use_signal(|| Option::<String>::None);
    let opened = try_use_context::<OpenInspection>().map_or(own, |o| o.0);
    let shown = opened.read().clone();
    // One keyed child per inspection: a different id is a different shell, never a mix of two.
    rsx! {
        for inspection in std::iter::once(shown) {
            ShellOnInspection {
                key: "{inspection.as_deref().unwrap_or(\"latest\")}",
                project_id: project_id.clone(),
                inspection,
                opened,
                {children.clone()}
            }
        }
    }
}

/// The shell on one inspection: it reads the shell once and again after every write, owns the
/// lane, listens for `1` to `5`, and mounts the lane that is showing. An earlier inspection's
/// shell says it is read only and offers **Open latest**, which clears `opened`.
#[component]
fn ShellOnInspection(
    project_id: String,
    inspection: Option<String>,
    opened: Signal<Option<String>>,
    children: Element,
) -> Element {
    let folder = use_app_folder();
    let api = use_context_provider(|| {
        ReviewApi::http_for(
            &crate::bff_base(),
            project_id.clone(),
            inspection.as_deref(),
            folder,
        )
    });
    use_context_provider(|| camerata_ui::review_io::ReviewProject(project_id.clone()));
    // One counter for everything that reads the shell: the results screen provides it so the
    // export panel's gate re-reads after a decision too; a shell mounted alone makes its own.
    let own = use_signal(|| 0u32);
    let mut refresh = try_use_context::<ShellRefresh>().map_or(own, |r| r.0);
    use_context_provider(|| ShellRefresh(refresh));
    // A request from outside (the export panel's `open`) to show a site in the tree.
    let door = try_use_context::<DoorRequest>();
    let mut lane = use_signal(|| Lane::Tree);
    use_context_provider(|| LaneControl(lane));
    // What the Settings lane last applied, for the queue's "Budget is now ..." banner.
    let mut applied = use_signal(|| Option::<EscalationBudgetOutcome>::None);
    use_context_provider(|| AppliedBudget(applied));
    let mut shell = use_signal(|| ViewStatus::<ReviewShellView>::Loading);
    // The banner describes the run that was current when the rate changed. A different run read
    // later is a new queue: drop it (Dismiss is not the only way out).
    let mut seen_run = use_signal(|| Option::<String>::None);
    use_effect(move || {
        let Some(run) = shell.read().ready().map(|v| v.run_id.clone()) else {
            return;
        };
        if !applied_budget_stands(seen_run.peek().as_deref(), &run) {
            applied.set(None);
        }
        seen_run.set(Some(run));
    });

    let reads = use_hook(SharedReads::default);
    let load = use_callback({
        let api = api;
        move |()| {
            let api = api.clone();
            let reads = reads.clone();
            let ticket = reads.borrow_mut().ask("shell");
            spawn(async move {
                let answer = api.reads.shell().await;
                if !reads.borrow().is_latest(&ticket) {
                    return;
                }
                match answer {
                    Ok(v) => shell.set(ViewStatus::Ready(v)),
                    // A refresh that fails keeps the counts already on screen.
                    Err(e) if shell.peek().ready().is_none() => {
                        shell.set(ViewStatus::Failed(e.message));
                    }
                    Err(_) => {}
                }
            });
        }
    });
    // Read the shell now and whenever a lane writes.
    use_effect(move || {
        let _ = refresh.read();
        load.call(());
    });

    // A door from the export panel switches to the lane that owns what it opens: the tree for a
    // site or a node, the Engine Check lane for a held card. That lane's host takes the request.
    // The lane a door left is kept here, in the shell, so every lane has a "Back to" (#1137).
    let mut back = use_signal(|| Option::<LaneOrigin>::None);
    use_effect(move || {
        if let Some(wanted) = door.and_then(|d| d.0.read().clone()) {
            let current = *lane.peek();
            let next = lane_origin_after_door(current, wanted.lane(), *back.peek());
            if next != *back.peek() {
                back.set(next);
            }
            lane.set(wanted.lane());
        }
    });
    // Being back in the lane it names (by the control or by the tabs) ends the step.
    use_effect(move || {
        let here = lane();
        if back.peek().is_some_and(|o| o.lane == here) {
            back.set(None);
        }
    });

    // The command palette (Ctrl or Cmd K): lines to go to each lane and to the first row that
    // needs a decision. The shell registers its link in the slot the results view provides, like
    // the flat Queue does, and takes it back when it unmounts.
    let palette_slot = try_use_context::<super::palette::PaletteSlot>();
    let mut palette_open = use_signal(|| Option::<super::palette::PaletteOpen>::None);
    let mut palette_serial = use_signal(|| 0u64);
    let mut needs_decision = use_signal(|| false);
    use_context_provider(|| NeedsDecisionRequest(needs_decision));
    // The one table's palette lines (#1588): its order while it is mounted, and the line run.
    let table_order = use_signal(|| Option::<camerata_ui_core::tree::order::ReviewOrder>::None);
    let mut table_request = use_signal(|| Option::<super::tree::TableRequest>::None);
    use_context_provider(|| super::tree::TableBridge {
        order: table_order,
        request: table_request,
    });
    let run_palette = use_callback(
        move |entry: camerata_ui_core::palette::PaletteEntry| -> bool {
            use camerata_ui_core::palette::PaletteAction;
            match entry.action {
                PaletteAction::GoLane(next) => {
                    lane.set(next);
                    true
                }
                PaletteAction::FirstNeedingDecision => {
                    lane.set(Lane::Escalations);
                    needs_decision.set(true);
                    true
                }
                PaletteAction::SetTableOrder(order) => {
                    table_request.set(Some(super::tree::TableRequest::SetOrder(order)));
                    true
                }
                PaletteAction::ExportTableCsv => {
                    table_request.set(Some(super::tree::TableRequest::ExportCsv));
                    true
                }
                _ => false,
            }
        },
    );
    let toggle_palette = use_callback(move |dom_modal: bool| {
        if palette_open.peek().is_some() {
            palette_open.set(None);
            super::palette::restore_focus();
            return;
        }
        // A dialog the page has up draws above the palette: refuse, as the flat Queue does.
        if dom_modal {
            return;
        }
        super::palette::remember_focus();
        let id = *palette_serial.peek() + 1;
        palette_serial.set(id);
        palette_open.set(Some(super::palette::PaletteOpen {
            id,
            entries: {
                let mut entries = camerata_ui_core::palette::shell_entries();
                // The table's own lines, while the Tree lane shows it.
                if *lane.peek() == Lane::Tree {
                    if let Some(order) = *table_order.peek() {
                        entries.extend(camerata_ui_core::palette::table_entries(order));
                    }
                }
                entries
            },
        }));
    });
    {
        let link = use_hook(|| super::palette::PaletteLink {
            open: palette_open,
            on_run: run_palette,
            on_chord: toggle_palette,
        });
        use_effect(move || {
            if let Some(mut slot) = palette_slot {
                slot.0.set(Some(link.clone()));
            }
        });
        use_drop(move || {
            if let Some(mut slot) = palette_slot {
                slot.0.set(None);
            }
        });
    }

    let active = lane();
    // The commit each repo was inspected at, for the code viewer and the stack the tree opens.
    let audited_shas = shell
        .read()
        .ready()
        .map(|v| v.audited_shas.clone())
        .unwrap_or_default();
    rsx! {
        div {
            ReviewShell {
                status: shell.read().clone(),
                active,
                on_lane: move |l: Lane| lane.set(l),
                // `1` to `5` switch lanes from the tab row; the tree switches them the same way
                // while its own region has focus. No text field is inside either.
                on_tab_key: move |(key, claimed): (String, bool)| {
                    if let Some(next) = lane_for_key(&key, claimed, false) {
                        lane.set(next);
                    }
                },
                on_retry: move |()| {
                    shell.set(ViewStatus::Loading);
                    refresh += 1;
                },
                on_open_latest: move |()| {
                    let mut opened = opened;
                    opened.set(None);
                },
                timer: active == Lane::Tree,
                if let Some(origin) = back() {
                    if origin.lane != active {
                        button {
                            id: "lane-back",
                            class: "btn-edit-sm lane-back",
                            title: "Return to the lane you came from",
                            onclick: move |_| {
                                back.set(None);
                                lane.set(origin.lane);
                            },
                            "{origin.label()}"
                        }
                    }
                }
                {lane_body(active, &children, audited_shas)}
            }
        }
    }
}

/// The lane that is showing.
fn lane_body(
    active: Lane,
    flat: &Element,
    audited_shas: std::collections::BTreeMap<String, String>,
) -> Element {
    match active {
        Lane::Tree => rsx! { TreeHost { audited_shas } },
        Lane::Escalations => rsx! { QueueHost { audited_shas } },
        Lane::EngineCheck => rsx! { EngineHost {} },
        Lane::Flat => flat.clone(),
        Lane::Settings => rsx! { SettingsLane {} },
    }
}

/// What to say once the settings lane has re-marked the line: the outcome in words, which always
/// includes that no model was called.
pub(crate) fn applied_message(outcome: &EscalationBudgetOutcome) -> String {
    effect_sentence(outcome)
}

/// The Settings lane: the shared Inspection settings (they read the project, so they show before
/// the first inspection), then the host over the shell's api, and a run-in-flight flag from the
/// scan panel's job. After an apply it says what happened and has the
/// shell read the counts again (the line moved, so the Escalations count may have).
#[component]
fn SettingsLane() -> Element {
    let api = use_context::<ReviewApi>();
    let mut refresh = use_context::<ShellRefresh>().0;
    let applied = try_use_context::<AppliedBudget>();
    let toasts = try_use_context::<Signal<Vec<crate::toast::Toast>>>();
    // An inspection of this project that runs locks the lane.
    let jobs = try_use_context::<AuditJobs>();
    let folder = use_app_folder();
    let open = use_resource(move || {
        let folder = folder.clone();
        async move { open_project_id(&folder).await }
    });
    let open = open.read().clone().flatten();
    let run_in_flight = jobs.is_some_and(|jobs| jobs.of(open.as_deref()).is_some());
    rsx! {
        // The Inspection settings read the PROJECT, so they show before the first inspection has
        // a result; the lane below them is the part that waits for one.
        // On the Inspection screen the same panel is already at the top, and a second copy would
        // repeat every control id on the page; the lane says where it is instead.
        if try_use_context::<super::scan::InspectionPanelOnScreen>().is_some() {
            p { class: "audit-model-hint", "The Inspection settings are at the top of this screen." }
        } else {
            super::inspection_settings::InspectionSettingsHost {
                project_id: String::new(),
                run_in_flight,
            }
        }
        ReviewSettingsHost {
            api,
            run_in_flight,
            on_applied: move |outcome: EscalationBudgetOutcome| {
                if let Some(mut applied) = applied {
                    applied.0.set(Some(outcome.clone()));
                }
                if let Some(toasts) = toasts {
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Info,
                        applied_message(&outcome),
                    );
                }
                refresh += 1;
            },
        }
    }
}

#[cfg(test)]
mod read_only_tests;

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use camerata_api_types::review::EscalationBudget;
    use camerata_ui::review_source::FixtureReviewSource;

    use super::*;

    #[derive(Clone, PartialEq, Props)]
    struct Case {
        lane: Lane,
        api: ReviewApi,
    }

    // A Dioxus root component: the runtime calls it as `fn(Props) -> Element`.
    #[allow(clippy::needless_pass_by_value)]
    fn harness(case: Case) -> Element {
        use_context_provider(|| case.api.clone());
        let refresh = use_signal(|| 0u32);
        use_context_provider(|| ShellRefresh(refresh));
        let flat = rsx! { p { "the flat view" } };
        lane_body(case.lane, &flat, Default::default())
    }

    fn lane_html(lane: Lane) -> String {
        let fixture = Rc::new(FixtureReviewSource::base());
        crate::test_harness::render_fragment(
            harness,
            Case {
                lane,
                api: ReviewApi {
                    reads: fixture.clone(),
                    writes: fixture,
                },
            },
        )
    }

    #[test]
    fn the_settings_lane_mounts_the_settings_host() {
        let html = lane_html(Lane::Settings);
        assert!(html.contains("Loading settings"), "{html}");
        assert!(!html.contains("not built yet"), "{html}");
    }

    /// Review > Settings mounts the shared Inspection settings component above the lane, and it
    /// does not wait for the review settings route (which refuses until a result exists).
    #[test]
    fn the_settings_lane_mounts_the_shared_inspection_settings_above_the_lane() {
        let html = lane_html(Lane::Settings);
        let inspection = html
            .find("class=\"inspection-settings\"")
            .unwrap_or_else(|| panic!("no Inspection settings in the lane: {html}"));
        let lane = html.find("class=\"review-settings\"").expect("the lane");
        assert!(
            inspection < lane,
            "the component sits above the lane: {html}"
        );
    }

    #[derive(Clone, PartialEq, Props)]
    struct UnderTheScreen {
        api: ReviewApi,
    }

    /// The lane as it sits on the Inspection screen: below the panel that screen already shows.
    fn under_the_inspection_screen(case: UnderTheScreen) -> Element {
        use_context_provider(|| crate::cockpit::scan::InspectionPanelOnScreen);
        harness(Case {
            lane: Lane::Settings,
            api: case.api,
        })
    }

    /// The Inspection screen shows the Inspection settings at its top, so Review > Settings does
    /// not draw a second copy: every control id on the page stays unique, and the lane says where
    /// the settings are.
    #[test]
    fn review_settings_on_the_inspection_screen_points_to_the_top_panel_and_repeats_no_id() {
        let fixture = Rc::new(FixtureReviewSource::base());
        let html = crate::test_harness::render_fragment(
            under_the_inspection_screen,
            UnderTheScreen {
                api: ReviewApi {
                    reads: fixture.clone(),
                    writes: fixture,
                },
            },
        );
        for repeated in [
            "is-model-finder",
            "inspection-client-name",
            "Finder and models",
        ] {
            assert!(
                !html.contains(repeated),
                "{repeated} is drawn twice: {html}"
            );
        }
        assert!(
            html.contains("The Inspection settings are at the top of this screen."),
            "{html}"
        );
        // The part that is the lane's own is still there.
        assert!(html.contains("class=\"review-settings\""), "{html}");
    }

    #[test]
    fn the_escalations_and_engine_check_lanes_mount_their_hosts_and_the_flat_view_is_handed_in() {
        let queue = lane_html(Lane::Escalations);
        assert!(queue.contains("Loading the escalations"), "{queue}");
        let engine = lane_html(Lane::EngineCheck);
        assert!(engine.contains("Loading the Engine Check"), "{engine}");
        for html in [&queue, &engine] {
            assert!(!html.contains("not built yet"), "{html}");
        }
        assert!(lane_html(Lane::Flat).contains("the flat view"));
    }

    #[derive(Clone, PartialEq, Props)]
    struct TimerCase {
        timer: bool,
        with_handle: bool,
    }

    /// The shell on the base inspection, under the results view's timer when `with_handle`.
    #[allow(clippy::needless_pass_by_value)]
    fn timer_harness(case: TimerCase) -> Element {
        if case.with_handle {
            let review = crate::cockpit::review::use_review_handle();
            use_context_provider(|| review.clone());
        }
        let shell = camerata_ui_core::test_support::review_fixtures::dataset_base().shell;
        rsx! {
            ReviewShell { status: ViewStatus::Ready(shell), active: Lane::Tree, timer: case.timer }
        }
    }

    fn timer_html(timer: bool, with_handle: bool) -> String {
        crate::test_harness::render_fragment(timer_harness, TimerCase { timer, with_handle })
    }

    /// #1544: the Tree lane's strip draws the Flat view's timer control (the same component, its
    /// state text and its Pause / Resume button), and only where there is a timer to show.
    #[test]
    fn the_tree_lanes_strip_draws_the_one_timer_control() {
        let html = timer_html(true, true);
        let strip = &html[html.find("review-strip").expect("the strip")..];
        assert!(strip.contains(TREE_TIMER_BUTTON_ID), "{html}");
        assert!(
            strip.contains("Review timer starts when you open a group"),
            "the timer's own state text: {html}"
        );
        assert!(strip.contains(">Pause</button>"), "{html}");
        // A native button marked so that its own press is not activity, with no access key.
        assert!(strip.contains("data-review-no-activity"), "{html}");
        assert!(!strip.contains("accesskey"), "{html}");
        // Another lane, or a screen with no timer: no control.
        assert!(!timer_html(false, true).contains(TREE_TIMER_BUTTON_ID));
        let alone = timer_html(true, false);
        assert!(!alone.contains(TREE_TIMER_BUTTON_ID), "{alone}");
        assert!(!alone.contains("Review timer"), "{alone}");
    }

    #[test]
    fn an_applied_line_is_announced_with_the_no_model_sentence() {
        let line = EscalationBudget::default();
        let outcome = EscalationBudgetOutcome {
            applied: true,
            before: line,
            after: line,
            moved_above: 103,
            moved_below: 0,
        };
        let said = applied_message(&outcome);
        assert!(
            said.starts_with("103 candidates moved above the line."),
            "{said}"
        );
        assert!(said.ends_with("No model call was made."), "{said}");
    }
}
