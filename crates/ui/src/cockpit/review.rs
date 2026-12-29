//! The review timer, the Dioxus side (code viewer step 7a). INTERNAL ONLY.
//!
//! Every rule is in `camerata_ui_core::review_timer` (the idle rule, the manual override, what is
//! credited to which group, the per-row record, the time-left estimate) and
//! `camerata_ui_core::review_stats` (the numbers for the internal view). This file owns only what
//! needs a window:
//!
//! * [`ReviewHandle`]: the one timer for the results view, with the few signals the screen reads.
//!   The timer itself sits behind a `RefCell` and not in a signal, because a key or click arrives
//!   about once a second while the reviewer works and a signal would re-render its readers each
//!   time; the signals below change only when what they show changes.
//! * [`use_review_clock`]: the bridge that turns the webview's key, click, focus and blur events
//!   into timer events, and the one-second tick that applies the idle rule.
//! * [`LiveProgressStrip`] (the strip with its time-left text and Pause / Resume button) and
//!   [`ReviewStatsModal`] (the internal stats view).
//! * [`RewriteAdvisoryPanel`], drawn inside the stats view: the operator's rewrite advisory for
//!   the latest inspection (`camerata_ui_core::rewrite_advisory`), internal like the stats.
//!
//! The timer observes decisions; it never writes one. `apply_rows` writes the dispositions and then
//! tells the handle.

use crate::cockpit::long_text::RuleWords;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use camerata_ui_core::review_stats::{ReviewStats, StatLine, STATS_NOTE, STATS_TITLE};
use camerata_ui_core::review_timer::{
    eta, eta_text, ClockEvent, Moment, ReviewLog, ReviewTimer, RowRef, SavedReviewLog,
    TimerStripView,
};
use camerata_ui_core::rewrite_advisory::{PanelState, PANEL_LOADING, PANEL_NOTE, PANEL_TITLE};
use camerata_ui_core::triage::{finding_key, FindingView, TriageCounts, TriageState};
use dioxus::prelude::*;

use super::scan::ProgressStrip;

/// The log is also handed to the draft's auto-save every this many seconds of work, on top of the
/// moments it changes (a decision, a group change, a pause). Minutes and not seconds: the draft is
/// the whole scan, and the saves are ordered but still cost.
const FLUSH_EVERY_TICKS: u64 = 180;

/// The DOM id of the strip's Pause / Resume button.
pub(super) const REVIEW_TIMER_BUTTON_ID: &str = "camerata-review-timer-toggle";

/// The DOM id of the stats view, so it can take the keyboard when it opens.
pub(super) const REVIEW_STATS_ID: &str = "camerata-review-stats";

// The Pause / Resume button carries `data-review-no-activity` (see `ProgressStrip`), and the
// bridge below does not count a press inside such an element as the reviewer's activity: its own
// press must not first resume an idle timer (as a key or click would) and then have its action
// undo that. A test pins that the strip and the script use the same attribute name.

/// How far the click-through build has moved the timer's clocks forward, in milliseconds (#1544).
///
/// The click-through build (feature `liveview-review`) reads it from the file
/// `CAMERATA_REVIEW_CLOCK_FILE` names, so a test can let three idle minutes pass in no time and
/// show they are not counted, and can put a known stretch of work before a decision. A missing or
/// unreadable file is no skew. Without that feature this is always zero and the variable is never
/// read: the shipped app's timer runs on the real clocks only. (The undo bars keep their own
/// manual clock, `undo_clock`.)
#[cfg(feature = "liveview-review")]
fn clock_skew_ms() -> u64 {
    static FILE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    FILE.get_or_init(|| std::env::var_os("CAMERATA_REVIEW_CLOCK_FILE").map(Into::into))
        .as_ref()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

/// The shipped build moves no clock.
#[cfg(not(feature = "liveview-review"))]
fn clock_skew_ms() -> u64 {
    0
}

/// The one review timer for the results view, cheap to clone and compare (props).
#[derive(Clone)]
pub(super) struct ReviewHandle {
    timer: Rc<RefCell<ReviewTimer>>,
    /// What the strip shows about the timer; written only when it changes.
    strip: Signal<TimerStripView>,
    /// The decision times behind the time-left estimate; written only when a decision is made or
    /// undone.
    samples: Signal<Vec<u64>>,
    /// The log as last handed to the draft's auto-save. The draft effect reads THIS, not the
    /// timer, so it fires on decisions, group changes, pauses and every few minutes of work, and
    /// not on every key press.
    saved: Signal<ReviewLog>,
    /// The zero of the monotonic clock.
    epoch: Instant,
    /// The saved review-time value this build could not read, kept verbatim so every later save
    /// writes it back (`SavedReviewLog::unreadable`).
    unreadable: Rc<RefCell<Option<serde_json::Value>>>,
}

impl PartialEq for ReviewHandle {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.timer, &other.timer)
            && self.strip == other.strip
            && self.samples == other.samples
            && self.saved == other.saved
    }
}

/// Create the results view's timer. Call once, unconditionally, from the results component.
#[cfg(test)]
pub(super) fn use_review_handle() -> ReviewHandle {
    use_hook(|| ReviewHandle::new_in(dioxus::core::current_scope_id()))
}

impl ReviewHandle {
    /// A timer that has counted nothing, held by `scope`.
    pub(super) fn new_in(scope: ScopeId) -> Self {
        Self {
            timer: Rc::new(RefCell::new(ReviewTimer::default())),
            strip: Signal::new_in_scope(ReviewTimer::default().strip_view(), scope),
            samples: Signal::new_in_scope(Vec::new(), scope),
            saved: Signal::new_in_scope(ReviewLog::default(), scope),
            epoch: Instant::now(),
            unreadable: Rc::new(RefCell::new(None)),
        }
    }

    /// The results are off the screen: no time counts until the page says the window has the focus
    /// again, which it does as soon as they are back ([`use_review_clock`]).
    pub(super) fn pause(&self) {
        self.apply(ClockEvent::Focus(false));
    }

    /// Another inspection takes the place of the one this counted.
    pub(super) fn start_again(&self) {
        self.timer.replace(ReviewTimer::default());
        self.restore(SavedReviewLog::default());
    }

    /// Now, on both clocks. The only place the timer's time is read.
    pub(super) fn now(&self) -> Moment {
        let skew = clock_skew_ms();
        let wall = u64::try_from(chrono::Utc::now().timestamp_millis())
            .unwrap_or(0)
            .saturating_add(skew);
        let mono = u64::try_from(self.epoch.elapsed().as_millis())
            .unwrap_or(u64::MAX)
            .saturating_add(skew);
        Moment::new(mono, wall)
    }

    /// Bring the signals up to date with the timer, writing only what changed. Returns whether
    /// the strip changed (a state transition), which is when the log is worth saving.
    fn refresh(&self, samples_changed: bool) -> bool {
        let timer = self.timer.borrow();
        let view = timer.strip_view();
        let mut strip = self.strip;
        let changed = *strip.peek() != view;
        if changed {
            strip.set(view);
        }
        if samples_changed {
            let mut samples = self.samples;
            samples.set(timer.log().decision_samples());
        }
        changed
    }

    /// Hand the current log to the draft's auto-save, if it differs from the last one handed over.
    pub(super) fn flush(&self) {
        let log = self.timer.borrow().log().clone();
        let mut saved = self.saved;
        if *saved.peek() != log {
            saved.set(log);
        }
    }

    /// The log as last handed to the draft's auto-save. Reading it subscribes the reader.
    pub(super) fn saved_log(&self) -> ReviewLog {
        self.saved.read().clone()
    }

    /// The live log, for the stats view.
    pub(super) fn log(&self) -> ReviewLog {
        self.timer.borrow().log().clone()
    }

    /// The saved value that could not be read, to be written back verbatim with the log.
    pub(super) fn unreadable(&self) -> Option<serde_json::Value> {
        self.unreadable.borrow().clone()
    }

    /// A draft was restored: take its log (and any original it could not read, which is kept for
    /// the saves to come), keeping the session state.
    pub(super) fn restore(&self, saved: SavedReviewLog) {
        *self.unreadable.borrow_mut() = saved.unreadable;
        self.timer.borrow_mut().set_log(saved.log);
        self.refresh(true);
        self.flush();
    }

    /// A key, a click, or a focus change.
    pub(super) fn apply(&self, event: ClockEvent) {
        let now = self.now();
        let changed = self.timer.borrow_mut().apply(event, now);
        if self.refresh(false) || changed {
            self.flush();
        }
    }

    /// The once-a-second tick: applies the idle rule, and every 30 seconds saves the log.
    pub(super) fn tick(&self, count: u64) {
        let now = self.now();
        let needs = self.timer.borrow().needs_tick(now);
        if needs {
            self.timer.borrow_mut().tick(now);
            self.refresh(false);
            self.flush();
        } else if count.is_multiple_of(FLUSH_EVERY_TICKS) {
            self.flush();
        }
    }

    /// The reviewer opened a group (the cursor moved into it, or its stacked view opened).
    pub(super) fn open_group(&self, key: &str) {
        let now = self.now();
        self.timer.borrow_mut().open_group(key, now);
        self.refresh(false);
        self.flush();
    }

    /// `apply_rows` has just written `state` to these rows. A row moved back to Unresolved is no
    /// longer reviewed; anything else is a decision. Observes only: it writes no disposition.
    pub(super) fn decided(&self, rows: &[FindingView], state: TriageState) {
        let now = self.now();
        if state == TriageState::Unresolved {
            let keys: Vec<String> = rows.iter().map(finding_key).collect();
            self.timer.borrow_mut().undecided(&keys);
        } else {
            let refs: Vec<RowRef> = rows.iter().map(RowRef::of).collect();
            self.timer.borrow_mut().decided(&refs, now);
        }
        self.refresh(true);
        self.flush();
    }

    /// The Tree lane has just written a decision on these rows (one event: a group decision's
    /// time is split across its rows). The same timer and the same rule as [`Self::decided`]; the
    /// Tree names its rows by site key, which is the Flat view's `finding_key` of the same finding.
    pub(super) fn decided_rows(&self, rows: &[RowRef]) {
        if rows.is_empty() {
            return;
        }
        let now = self.now();
        self.timer.borrow_mut().decided(rows, now);
        self.refresh(true);
        self.flush();
    }

    /// An undo has restored these rows to Unresolved.
    pub(super) fn undone(&self, keys: &[String]) {
        self.timer.borrow_mut().undecided(keys);
        self.refresh(true);
        self.flush();
    }

    /// The word on the strip's Pause / Resume button right now (`Pause` or `Resume`).
    pub(super) fn timer_button(&self) -> &'static str {
        self.strip.peek().button
    }

    /// The strip's Pause / Resume button.
    pub(super) fn toggle(&self) {
        let now = self.now();
        self.timer.borrow_mut().toggle(now);
        self.refresh(false);
        self.flush();
    }
}

// ── The window bridge ────────────────────────────────────────────────────────────────────────

/// The page-side half of the bridge: a key or a click (at most one message a second), and the
/// window gaining or losing focus or being hidden. It listens in the capture phase and never
/// stops, prevents or consumes an event, so it cannot take a key from the pane.
///
/// It also carries the command palette's chord, because it is the one document-level listener the
/// results screen has: a key pressed with Ctrl or Cmd held is reported as it is (key, modifiers),
/// with whether any `.rule-modal-overlay` (a dialog, the viewer, the stacked view) is up at that
/// moment, read from the DOM so a dialog nobody listed is still seen. The Rust side decides
/// whether it is the palette's chord and whether the gate allows it.
///
/// Desktop is Dioxus 0.7 on wry, so the signals are the webview's: `focus` / `blur` on the window
/// and `visibilitychange` on the document, read as `document.hasFocus()` plus visibility. Whether
/// wry delivers them for a real window switch is a manual check (see the step's report).
pub(super) const REVIEW_BRIDGE_JS: &str = r#"
    window.__camerataReviewSend = function (payload) {
        try { dioxus.send(payload); } catch (err) { /* channel mid-reinstall */ }
    };
    var reviewFocused = function () {
        return document.hasFocus() && document.visibilityState === "visible";
    };
    if (!window.__camerataReviewBridgeInstalled) {
        window.__camerataReviewBridgeInstalled = true;
        // At most one message a second FOR EACH of the two kinds, so a click outside the review
        // surfaces can never use up the second of a key inside one.
        var lastActivity = { "true": -1e9, "false": -1e9 };
        var activity = function (e) {
            var t = e.target;
            if (t && t.closest && t.closest("[data-review-no-activity]")) return;
            // Only key and click activity inside a review surface (the Queue table, the pane,
            // the viewer, the stack) is the reviewer's; the Rust side drops the rest.
            var surface = !!(t && t.closest && t.closest("[data-review-surface]"));
            // The monotonic clock: the wall clock jumps when the system clock is changed.
            var now = performance.now();
            if (now - lastActivity[surface] < 1000) return;
            lastActivity[surface] = now;
            window.__camerataReviewSend({ k: "activity", s: surface });
        };
        document.addEventListener("keydown", activity, true);
        document.addEventListener("keydown", function (e) {
            if (!(e.ctrlKey || e.metaKey) || e.key === "Control" || e.key === "Meta") return;
            window.__camerataReviewSend({
                k: "chord", key: e.key, ctrl: !!e.ctrlKey, alt: !!e.altKey, meta: !!e.metaKey,
                shift: !!e.shiftKey,
                modal: !!document.querySelector(".rule-modal-overlay:not(.pal-overlay)")
            });
        }, true);
        document.addEventListener("pointerdown", activity, true);
        // Scrolling through code while reading is activity too (the 3-minute idle rule still
        // applies). Passive: the listener never blocks the scroll.
        document.addEventListener("wheel", activity, { capture: true, passive: true });
        var focusChanged = function () {
            window.__camerataReviewSend({ k: "focus", v: reviewFocused() });
        };
        window.addEventListener("focus", focusChanged);
        window.addEventListener("blur", focusChanged);
        document.addEventListener("visibilitychange", focusChanged);
    }
    window.__camerataReviewSend({ k: "focus", v: reviewFocused() });
    // Keep this eval (and its dioxus.send channel) alive until it is replaced.
    await new Promise(function () {});
"#;

/// A bridge message as a timer event; `None` for anything else. A key or click outside the
/// review surfaces (`s` is not `true`: say, on the Conventions panel) is `None`: it neither
/// credits time nor resumes an idle timer. Window focus is global and always counts.
pub(super) fn parse_clock_message(msg: &serde_json::Value) -> Option<ClockEvent> {
    match msg.get("k")?.as_str()? {
        "activity" => msg.get("s")?.as_bool()?.then_some(ClockEvent::Activity),
        "focus" => msg.get("v")?.as_bool().map(ClockEvent::Focus),
        _ => None,
    }
}

/// A bridge message that is a key pressed with Ctrl or Cmd held, as `(key, modifiers, a dialog is
/// up)`; `None` for anything else. Whether it is the palette's chord is the palette's call.
pub(super) fn parse_chord_message(
    msg: &serde_json::Value,
) -> Option<(String, camerata_ui_core::triage::KeyMods, bool)> {
    if msg.get("k")?.as_str()? != "chord" {
        return None;
    }
    let flag = |name: &str| msg.get(name).and_then(serde_json::Value::as_bool);
    let mods = camerata_ui_core::triage::KeyMods {
        ctrl: flag("ctrl")?,
        alt: flag("alt")?,
        meta: flag("meta")?,
        shift: flag("shift")?,
    };
    Some((msg.get("key")?.as_str()?.to_string(), mods, flag("modal")?))
}

/// Start the bridge and the one-second tick for `review`. Both stop when the component unmounts.
/// Call once, unconditionally, from the results component.
pub(super) fn use_review_clock(review: &ReviewHandle) {
    // The palette's link, to hand it the chord (the results root provides the slot first).
    let palette = try_use_context::<super::palette::PaletteSlot>();
    let bridge = review.clone();
    use_future(move || {
        let review = bridge.clone();
        async move {
            loop {
                let mut listener = dioxus::document::eval(REVIEW_BRIDGE_JS);
                // When recv errors the channel died (navigation / reload / eval error): fall out
                // and reinstall to refresh the binding.
                while let Ok(msg) = listener.recv::<serde_json::Value>().await {
                    if let Some(event) = parse_clock_message(&msg) {
                        review.apply(event);
                    } else if let Some((key, mods, modal)) = parse_chord_message(&msg) {
                        super::palette::route_chord(palette, &key, mods, modal);
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }
        }
    });
    let ticker = review.clone();
    use_future(move || {
        let review = ticker.clone();
        async move {
            let mut count = 0u64;
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                count += 1;
                review.tick(count);
            }
        }
    });
}

// ── The strip ────────────────────────────────────────────────────────────────────────────────

/// The progress strip with the review timer's part drawn: the time-left text in the strip's ETA
/// seam, the timer's state, and the Pause / Resume button. Its own component so that the one
/// readers of the timer's signals are this strip and not the whole table.
#[component]
pub(super) fn LiveProgressStrip(
    counts: TriageCounts,
    review: ReviewHandle,
    /// Open the internal stats view.
    on_open_stats: Callback<()>,
    /// The Pause / Resume button was used (the caller gives the keyboard back to the pane).
    #[props(default)]
    on_toggled: Callback<()>,
) -> Element {
    let timer = review.strip.read().clone();
    let left = counts.outstanding();
    // Never an invented number: `eta` is None until 20 decisions carry measured time.
    let estimate = (left > 0)
        .then(|| eta(left, &review.samples.read()))
        .flatten()
        .map(eta_text);
    let toggle = {
        let review = review;
        Callback::new(move |()| {
            review.toggle();
            on_toggled.call(());
        })
    };
    rsx! {
        ProgressStrip {
            counts,
            eta: estimate,
            timer: Some(timer),
            on_toggle_timer: toggle,
            on_open_stats: Some(on_open_stats),
        }
    }
}

// ── The timer control: ONE component, drawn in the strip and in both overlays ────────────────

/// The timer's state text and its Pause / Resume button. Props-only, and the only place either is
/// drawn: the progress strip, the code viewer and the stacked view all render this component, so
/// the three can never differ.
///
/// A native `<button>` (Tab reaches it) with no access key. Its press is not counted as activity
/// (`data-review-no-activity`: a press must not first resume an idle timer and then have its own
/// action undo that). Enter and Space on it stop at the button, because the overlays claim those
/// keys for themselves (Enter opens a card, Space checks one) and would otherwise swallow the
/// press that is meant to activate the button; every other key still bubbles to the overlay, so
/// Esc and the arrows keep working with the button focused.
#[component]
pub(super) fn TimerControl(
    timer: TimerStripView,
    on_toggle: Callback<()>,
    /// The button's DOM id (each place it is drawn has its own, so ids stay unique).
    #[props(default = REVIEW_TIMER_BUTTON_ID.to_string())]
    id: String,
) -> Element {
    rsx! {
        span { class: "progress-timer",
            span { class: "progress-timer-state", "{timer.label}" }
            button {
                class: "btn-edit-sm progress-timer-btn",
                id: "{id}",
                "data-review-no-activity": "true",
                title: "Pause or resume the review timer. It also pauses by itself after 3 minutes with no key or click, and while this window is not focused.",
                onkeydown: move |e: KeyboardEvent| {
                    if matches!(e.key(), Key::Enter) || e.key() == Key::Character(" ".to_string()) {
                        e.stop_propagation();
                    }
                },
                onclick: move |e| {
                    // A click on the button is not a click on the card or backdrop under it.
                    e.stop_propagation();
                    on_toggle.call(());
                },
                "{timer.button}"
            }
        }
    }
}

/// [`TimerControl`] wired to the live timer, for an overlay or for the Tree lane's strip (#1544).
/// Draws nothing when the surface has no timer (a view mounted on its own, as the props-only
/// tests and the review lanes on their own do). After a press the surface it was pressed in gets
/// the keyboard back (`return_focus`, a DOM id, through `focus_element`).
#[component]
pub(super) fn OverlayTimerControl(
    id: String,
    return_focus: String,
    /// False while the overlay's reason prompt is open: the prompt owns the keyboard (its state
    /// is the prompt's, not the DOM's), and pulling DOM focus to the panel would only take the
    /// caret out of the reason field.
    #[props(default = true)]
    focus_back: bool,
    /// Draw the strip's ` . ` before the control (the Tree lane's strip), and only when there is
    /// a control to separate.
    #[props(default)]
    separator: bool,
) -> Element {
    let Some(review) = try_use_context::<ReviewHandle>() else {
        return rsx! {};
    };
    let timer = review.strip.read().clone();
    let on_toggle = Callback::new(move |()| {
        review.toggle();
        if focus_back {
            super::viewer::focus_element(&return_focus);
        }
    });
    rsx! {
        if separator {
            span { class: "progress-eta", " \u{b7} " }
        }
        TimerControl { timer, on_toggle, id }
    }
}

// ── The internal stats view ──────────────────────────────────────────────────────────────────

/// One table of the stats view.
#[component]
fn StatsTable(title: String, lines: Vec<StatLine>, by_group: bool) -> Element {
    rsx! {
        h4 { class: "review-stats-head", "{title}" }
        if lines.is_empty() {
            p { class: "section-hint", "Nothing recorded yet." }
        } else {
            table { class: "review-stats-table",
                thead {
                    tr {
                        th { "" }
                        th { "Active time" }
                        th { "Hours" }
                        if by_group {
                            th { "Groups reviewed" }
                        }
                        th { "Rows reviewed" }
                    }
                }
                tbody {
                    for line in lines.iter() {
                        tr { key: "{line.label}",
                            td { "{line.label}" }
                            td { "{line.time_text()}" }
                            td { "{line.active_hours}" }
                            if by_group {
                                td { "{line.groups_reviewed} of {line.groups}" }
                            }
                            td { "{line.rows_reviewed}" }
                        }
                    }
                }
            }
        }
    }
}

// ── The rewrite advisory (internal) ─────────────────────────────────────────────────────────

/// `GET /api/projects/:id/rewrite-advisory`: the operator's advisory for the latest inspection,
/// or why there is none (the server's own message when it gave one).
pub(super) async fn fetch_rewrite_advisory(project_id: &str) -> PanelState {
    let url = format!(
        "{}/api/projects/{}/rewrite-advisory",
        crate::bff_base(),
        project_id
    );
    let result = match reqwest::get(url).await {
        Ok(resp) => {
            let ok = resp.status().is_success();
            match resp.text().await {
                Ok(body) => camerata_ui_core::rewrite_advisory::parse_response(ok, &body),
                Err(e) => Err(format!("The advisory could not be read: {e}")),
            }
        }
        Err(e) => Err(format!("The advisory could not be read: {e}")),
    };
    PanelState::of(result)
}

/// THE REWRITE ADVISORY PANEL (internal): the server's fixed sentences about the latest
/// inspection, opening line first. Props-only. Owner ruling: fix or rewrite is the architect's
/// call alone, so this panel shows the numbers and says on its face that no client sees it.
#[component]
pub(super) fn RewriteAdvisoryPanel(state: PanelState) -> Element {
    rsx! {
        section { class: "rewrite-advisory", "aria-label": "{PANEL_TITLE}",
            h4 { class: "review-stats-head", "{PANEL_TITLE}" }
            p { class: "section-hint", "{PANEL_NOTE}" }
            match state {
                PanelState::Loading => rsx! {
                    p { class: "section-hint", "{PANEL_LOADING}" }
                },
                PanelState::Unavailable(message) => rsx! {
                    p { class: "section-hint", role: "status", RuleWords { text: message } }
                },
                PanelState::Ready(advisory) => {
                    let run = advisory.run_text();
                    let opening = advisory.opening().to_string();
                    let rest = advisory.rest().to_vec();
                    rsx! {
                        p { class: "section-hint", "{run}" }
                        p { class: "rewrite-advisory-opening", strong { "{opening}" } }
                        for (i, line) in rest.into_iter().enumerate() {
                            p { key: "{i}", class: "rewrite-advisory-line", RuleWords { text: line } }
                        }
                    }
                }
            }
        }
    }
}

/// THE INTERNAL STATS VIEW: review hours per repo, per group type and per severity. Props-only.
/// A data view for pricing; it says on its face that no client sees it. `advisory` draws the
/// rewrite advisory panel under the tables; `None` draws none.
#[component]
pub(super) fn ReviewStatsModal(
    stats: ReviewStats,
    on_save: Callback<()>,
    on_close: Callback<()>,
    #[props(default)] advisory: Option<PanelState>,
) -> Element {
    // Take the keyboard when it opens, so Esc closes it and no key reaches the pane under it.
    use_effect(|| super::viewer::focus_element(REVIEW_STATS_ID));
    let total = stats.total_text();
    let unattributed = stats.unattributed_text();
    rsx! {
        div { class: "rule-modal-overlay", onclick: move |_| on_close.call(()),
            div {
                class: "rule-modal review-stats",
                id: "{REVIEW_STATS_ID}",
                tabindex: "0",
                role: "dialog",
                "aria-label": "{STATS_TITLE}",
                onclick: move |e| e.stop_propagation(),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        on_close.call(());
                    }
                },
                crate::cockpit::esc::EscLayer { on_close: on_close }
                div { class: "rule-modal-head",
                    span { class: "rule-modal-id", "{STATS_TITLE}" }
                    button {
                        class: "rule-modal-close",
                        "aria-label": "Close",
                        onclick: move |_| on_close.call(()),
                        "\u{2715}"
                    }
                }
                p { class: "section-hint", "{STATS_NOTE}" }
                p { class: "review-stats-total",
                    "Total active time: {total} ({stats.total_active_hours} hours). "
                    "Not yet tied to a decision: {unattributed}."
                }
                StatsTable { title: "Per repo", lines: stats.by_repo.clone(), by_group: true }
                StatsTable { title: "Per group type", lines: stats.by_group_type.clone(), by_group: true }
                StatsTable { title: "Per severity", lines: stats.by_severity, by_group: false }
                if let Some(state) = advisory {
                    RewriteAdvisoryPanel { state }
                }
                div { class: "queue-prompt-actions",
                    button {
                        class: "btn-run",
                        onclick: move |_| on_save.call(()),
                        "Save stats JSON"
                    }
                    button {
                        class: "btn-edit-sm",
                        onclick: move |_| on_close.call(()),
                        "Close"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use camerata_ui_core::review_timer::group_key;
    use camerata_ui_core::triage::TriageState;

    #[test]
    fn bridge_messages_map_to_timer_events_and_nothing_else_does() {
        let p = |s: &str| parse_clock_message(&serde_json::from_str(s).expect("json"));
        assert_eq!(
            p(r#"{"k":"activity","s":true}"#),
            Some(ClockEvent::Activity)
        );
        assert_eq!(
            p(r#"{"k":"focus","v":true}"#),
            Some(ClockEvent::Focus(true))
        );
        assert_eq!(
            p(r#"{"k":"focus","v":false}"#),
            Some(ClockEvent::Focus(false))
        );
        for bad in [
            r#"{"k":"focus"}"#,
            r#"{"k":"activity"}"#,
            r#"{"k":"activity","s":"yes"}"#,
            r#"{"k":"focus","v":"yes"}"#,
            r#"{"k":"other"}"#,
            r#"{"op":"paste"}"#,
            r#"[]"#,
            r#"null"#,
        ] {
            assert_eq!(p(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_chord_message_carries_the_key_the_modifiers_and_whether_a_dialog_is_up() {
        let p = |s: &str| parse_chord_message(&serde_json::from_str(s).expect("json"));
        let (key, mods, modal) = p(
            r#"{"k":"chord","key":"k","ctrl":true,"alt":false,"meta":false,"shift":false,"modal":true}"#,
        )
        .unwrap();
        assert_eq!(key, "k");
        assert!(mods.ctrl && !mods.alt && !mods.meta && !mods.shift);
        assert!(modal);
        for bad in [
            r#"{"k":"activity","s":true}"#,
            r#"{"k":"chord","key":"k"}"#,
            r#"{"k":"chord","key":1,"ctrl":true,"alt":false,"meta":false,"shift":false,"modal":false}"#,
            r#"null"#,
        ] {
            assert_eq!(p(bad), None, "{bad}");
        }
        // A chord message is not a timer event.
        assert_eq!(
            parse_clock_message(
                &serde_json::from_str(
                    r#"{"k":"chord","key":"k","ctrl":true,"alt":false,"meta":false,"shift":false,"modal":false}"#
                )
                .unwrap()
            ),
            None
        );
    }

    #[test]
    fn the_bridge_reports_chords_and_reads_the_dialog_state_from_the_dom() {
        assert!(REVIEW_BRIDGE_JS.contains("k: \"chord\""));
        assert!(REVIEW_BRIDGE_JS.contains("e.ctrlKey || e.metaKey"));
        // Any dialog, whatever hosts it, except the palette's own overlay.
        assert!(REVIEW_BRIDGE_JS
            .contains("document.querySelector(\".rule-modal-overlay:not(.pal-overlay)\")"));
    }

    /// Activity outside the review surfaces (a key on the Conventions panel, a click on the kind
    /// switcher) is dropped before it reaches the timer: it credits no time to the last open
    /// group and does not resume an idle timer. Driven through the real parse and the real timer.
    #[test]
    fn activity_outside_the_review_surfaces_neither_credits_nor_resumes() {
        use camerata_ui_core::review_timer::{group_key, PauseReason, TimerState};
        let feed = |timer: &mut ReviewTimer, msg: &str, at: u64| {
            let value: serde_json::Value = serde_json::from_str(msg).expect("json");
            if let Some(event) = parse_clock_message(&value) {
                timer.apply(event, Moment::new(at, at));
            }
        };
        let group = group_key("me/api", "R-1");
        let active = |t: &ReviewTimer| t.log().review_groups[&group].active_ms;
        let outside = r#"{"k":"activity","s":false}"#;
        let inside = r#"{"k":"activity","s":true}"#;

        // Running: keys elsewhere credit nothing at the moment they happen.
        let mut t = ReviewTimer::default();
        t.open_group(&group, Moment::new(0, 0));
        feed(&mut t, inside, 10_000);
        assert_eq!(active(&t), 10_000);
        feed(&mut t, outside, 20_000);
        feed(&mut t, outside, 30_000);
        assert_eq!(active(&t), 10_000, "nothing credited by activity elsewhere");

        // Idle: a key elsewhere does not resume it; a key inside does.
        let mut t = ReviewTimer::default();
        t.open_group(&group, Moment::new(0, 0));
        t.tick(Moment::new(180_000, 180_000));
        assert_eq!(t.state(), TimerState::Paused(PauseReason::Idle));
        feed(&mut t, outside, 200_000);
        assert_eq!(t.state(), TimerState::Paused(PauseReason::Idle));
        assert_eq!(active(&t), 0);
        feed(&mut t, inside, 210_000);
        assert_eq!(t.state(), TimerState::Running);

        // Window focus is global and still counts.
        feed(&mut t, r#"{"k":"focus","v":false}"#, 220_000);
        assert_eq!(t.state(), TimerState::Paused(PauseReason::Unfocused));
    }

    /// The bridge only observes: it never stops, prevents or consumes an event, so it cannot take
    /// a key from the pane; it listens in the capture phase; it skips the timer's own button; it
    /// reports focus from the window's focus and blur and the document's visibility.
    #[test]
    fn the_bridge_script_observes_and_never_consumes() {
        for forbidden in [
            "preventDefault",
            "stopPropagation",
            "stopImmediatePropagation",
        ] {
            assert!(!REVIEW_BRIDGE_JS.contains(forbidden), "{forbidden}");
        }
        assert!(REVIEW_BRIDGE_JS.contains(", true);"), "capture phase");
        for event in [
            "keydown",
            "pointerdown",
            "wheel",
            "focus",
            "blur",
            "visibilitychange",
        ] {
            assert!(
                REVIEW_BRIDGE_JS.contains(&format!("\"{event}\"")),
                "{event}"
            );
        }
        assert!(REVIEW_BRIDGE_JS.contains("data-review-no-activity"));
        // It reports whether the target is inside a review surface; the Rust side drops the rest.
        assert!(REVIEW_BRIDGE_JS.contains("[data-review-surface]"));
        assert!(REVIEW_BRIDGE_JS.contains("s: surface"));
        assert!(REVIEW_BRIDGE_JS.contains("document.hasFocus()"));
        // The monotonic clock for the throttle, and scrolling counts as activity, passively.
        assert!(REVIEW_BRIDGE_JS.contains("performance.now()"));
        assert!(!REVIEW_BRIDGE_JS.contains("Date.now"));
        assert!(REVIEW_BRIDGE_JS.contains("passive: true"));
    }

    /// A log of `n` decisions that each took 30 seconds of active time.
    fn log_of(n: u64) -> SavedReviewLog {
        let mut log = ReviewLog {
            review_samples: vec![30_000; n as usize],
            ..ReviewLog::default()
        };
        for i in 0..n {
            log.review_rows.insert(
                format!("row-{i}"),
                camerata_ui_core::review_timer::RowReview {
                    reviewed_by: camerata_ui_core::review_timer::LOCAL_OPERATOR.to_string(),
                    reviewed_at_ms: i,
                    review_decision_ms: 30_000,
                },
            );
        }
        SavedReviewLog {
            log,
            ..SavedReviewLog::default()
        }
    }

    #[component]
    fn StripHarness(decisions: u64, undecided: usize) -> Element {
        let review = use_review_handle();
        use_hook({
            let review = review.clone();
            move || review.restore(log_of(decisions))
        });
        rsx! {
            LiveProgressStrip {
                counts: TriageCounts { unresolved: undecided, confirmed: decisions as usize, ..Default::default() },
                review,
                on_open_stats: Callback::new(|()| {}),
            }
        }
    }

    fn strip_html(decisions: u64, undecided: usize) -> String {
        let mut vdom = VirtualDom::new_with_props(
            StripHarness,
            StripHarnessProps {
                decisions,
                undecided,
            },
        );
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    }

    /// B.7: the time left appears in the strip's seam as the work order words it, only once 20
    /// decisions carry measured time, and only while rows are left.
    #[test]
    fn the_strip_shows_time_left_only_after_twenty_decisions_and_never_invents_one() {
        // 19 decisions: nothing, however many rows are left.
        let page = strip_html(19, 100);
        assert!(!page.contains("progress-eta"), "{page}");
        assert!(!page.contains("left at your pace"), "{page}");
        // 20 decisions of 30s each, 100 rows left: 50 minutes.
        let page = strip_html(20, 100);
        assert!(page.contains("progress-eta"), "{page}");
        assert!(page.contains("about 50m left at your pace"), "{page}");
        // 400 rows left: 200 minutes.
        assert!(strip_html(30, 400).contains("about 3h 20m left at your pace"));
        // Nothing left to decide: no estimate to give.
        assert!(!strip_html(30, 0).contains("left at your pace"));
        assert!(!strip_html(30, 5).contains('\u{2014}'));
    }

    /// The timer's part of the strip: the state, a native button (so Tab reaches it) that is not
    /// counted as activity, the door to the stats, and no live region and no key binding.
    #[test]
    fn the_strip_carries_the_timer_state_a_tab_reachable_button_and_the_stats_door() {
        let page = strip_html(0, 3);
        assert!(
            page.contains("Review timer starts when you open a group"),
            "{page}"
        );
        assert!(page.contains("<button"), "{page}");
        assert!(
            page.contains("id=\"camerata-review-timer-toggle\""),
            "{page}"
        );
        assert!(page.contains("data-review-no-activity=\"true\""), "{page}");
        assert!(page.contains("Review time</button>"), "{page}");
        assert!(
            !page.contains("tabindex"),
            "a native button is already in the tab order"
        );
        assert!(
            !page.contains("accesskey"),
            "no key of its own: the pane keeps its keys"
        );
        assert!(!page.contains("aria-live"), "{page}");
        assert!(!page.contains('\u{2014}'));
    }

    fn stats() -> ReviewStats {
        use camerata_ui_core::review_timer::ReviewTimer;
        let f: FindingView = serde_json::from_value(serde_json::json!({
            "repo": "me/api", "path": "a.rs", "line": 1, "rule_id": "R-1",
            "severity": "high", "snippet": "x", "detail": "d", "status": "active",
            "kind": "defect"
        }))
        .expect("fixture");
        let mut t = ReviewTimer::default();
        t.open_group(&group_key("me/api", "R-1"), Moment::new(0, 1));
        t.decided(&[RowRef::of(&f)], Moment::new(90_000, 90_001));
        let mut disp = std::collections::HashMap::new();
        disp.insert(
            finding_key(&f),
            camerata_ui_core::triage::Disposition {
                state: TriageState::Confirmed,
                ..Default::default()
            },
        );
        ReviewStats::compute(t.log(), &[f], &disp)
    }

    #[test]
    fn the_stats_view_names_the_three_tables_and_says_it_is_internal() {
        #[component]
        fn Harness(stats: ReviewStats) -> Element {
            rsx! {
                ReviewStatsModal {
                    stats,
                    on_save: Callback::new(|()| {}),
                    on_close: Callback::new(|()| {}),
                }
            }
        }
        let mut vdom = VirtualDom::new_with_props(Harness, HarnessProps { stats: stats() });
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        for needle in [
            "Active review time (internal)",
            "Internal data for pricing",
            "not in any export",
            "Per repo",
            "Per group type",
            "Per severity",
            "me/api",
            "defect",
            "1 of 1",
            "2m",
            "Save stats JSON",
            "role=\"dialog\"",
        ] {
            assert!(html.contains(needle), "missing {needle:?} in\n{html}");
        }
        assert!(!html.contains('\u{2014}'), "{html}");
        // An empty view says so, in each table, and is not a blank hole.
        let mut vdom = VirtualDom::new_with_props(
            Harness,
            HarnessProps {
                stats: ReviewStats::default(),
            },
        );
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert_eq!(html.matches("Nothing recorded yet.").count(), 3, "{html}");
        assert!(
            !html.contains("Rewrite advisory"),
            "no panel unless asked: {html}"
        );
    }

    /// The rewrite advisory panel, drawn in the stats view, says on its face that it is internal
    /// and shows the server's sentences, opening line first, in each of its states.
    #[test]
    fn the_rewrite_advisory_panel_says_internal_and_shows_the_servers_sentences() {
        use camerata_ui_core::rewrite_advisory::RewriteAdvisoryView;
        #[component]
        fn Harness(advisory: PanelState) -> Element {
            rsx! {
                ReviewStatsModal {
                    stats: ReviewStats::default(),
                    on_save: Callback::new(|()| {}),
                    on_close: Callback::new(|()| {}),
                    advisory: Some(advisory),
                }
            }
        }
        let render = |advisory: PanelState| {
            let mut vdom = VirtualDom::new_with_props(Harness, HarnessProps { advisory });
            vdom.rebuild_in_place();
            dioxus_ssr::render(&vdom)
        };
        let ready = PanelState::Ready(Box::new(RewriteAdvisoryView {
            run_id: "run-1".to_string(),
            finished_at: "2026-11-15T10:00:00Z".to_string(),
            outcome: "not_fired".to_string(),
            lines: vec![
                "No rewrite signal this run.".to_string(),
                "Fix hours against code size: 3.0 to 6.0 hours per 1,000 counted lines."
                    .to_string(),
            ],
            ..RewriteAdvisoryView::default()
        }));
        let html = render(ready);
        for needle in [
            "Rewrite advisory (internal)",
            "Internal note for the architect",
            "not in any export",
            "Inspection run-1, finished 2026-11-15T10:00:00Z.",
            "<strong>No rewrite signal this run.</strong>",
            "Fix hours against code size: 3.0 to 6.0",
        ] {
            assert!(html.contains(needle), "missing {needle:?} in\n{html}");
        }
        assert!(!html.contains('\u{2014}'), "{html}");
        let loading = render(PanelState::Loading);
        assert!(
            loading.contains("(internal)") && loading.contains(PANEL_LOADING),
            "{loading}"
        );
        let none = render(PanelState::Unavailable("Run an audit first.".to_string()));
        assert!(
            none.contains("(internal)") && none.contains("Run an audit first."),
            "{none}"
        );
    }
}
