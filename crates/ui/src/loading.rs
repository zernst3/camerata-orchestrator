//! Global ref-counted loading state.
//!
//! A single `Signal<usize>` in the Dioxus context tracks the number of
//! in-flight operations.  The background Bombe machine watches this count:
//!
//! - count > 0  →  `.bombe-running` class active (animations on, overlay lightens)
//! - count == 0 →  class absent (idle, dark overlay, animations paused)
//!
//! Two additional signals live alongside the count:
//!
//! - `BombeEnabled` — persisted ON/OFF toggle (localStorage key
//!   `camerata.bombe.enabled`).  When OFF, the bombe is not drawn at all.
//! - `BombePreview` — transient Play/Pause flag that lets Settings trigger
//!   the animation without touching real loading state.
//! - `BombeDrift` and `BombeBudget` — how the running bombe is drawn (persisted; see
//!   `crate::bombe_bg`).
//!
//! The bombe's effective running state is:
//!   `running = enabled && (count > 0 || preview)`
//!
//! # How to use
//!
//! **At the app root** (done once in `App`):
//! ```ignore
//! crate::loading::provide_loading_context();
//! ```
//!
//! **At any async call site** (wraps ANY awaited work):
//! ```ignore
//! let _guard = crate::loading::LoadingGuard::new();
//! let result = some_long_await.await;
//! // guard drops here → count decrements
//! ```
//!
//! **Critical behaviour (count, NOT toggle):**
//! If two operations overlap — op A starts (count 0→1), op B starts (1→2),
//! op A finishes (2→1) — the machine STAYS running until B also finishes
//! (1→0).  Decrement is saturating so a stray double-drop can never
//! underflow.

use dioxus::prelude::*;

use crate::bombe_bg::FrameBudget;

/// The shared loading count type alias.
pub type LoadingCount = Signal<usize>;

/// Global animation enabled/disabled toggle.  Persisted to localStorage
/// under key `camerata.bombe.enabled` by the Settings panel and read back
/// when the app starts (`crate::bombe_bg`).
/// Default: `true` (animations on).
///
/// Newtype (not a type alias) so Dioxus context can distinguish it from
/// `BombePreview` — both wrap `Signal<bool>` but type aliases resolve to the
/// same type and collide in the context map.
#[derive(Clone, Copy)]
pub struct BombeEnabled(pub Signal<bool>);

/// Transient preview flag: lets Settings fire a Play/Pause preview WITHOUT
/// touching the real loading count or the enabled toggle.
/// Default: `false` (no preview active).
///
/// Newtype (not a type alias) so Dioxus context can distinguish it from
/// `BombeEnabled` — both wrap `Signal<bool>` but type aliases resolve to the
/// same type and collide in the context map.
#[derive(Clone, Copy)]
pub struct BombePreview(pub Signal<bool>);

/// Whether the camera drifts slowly while the bombe runs.  Default: `false`.
#[derive(Clone, Copy)]
pub struct BombeDrift(pub Signal<bool>);

impl BombeDrift {
    /// The app's signal, or one of its own where a component is mounted alone. Call it once, in a
    /// `use_hook`.
    pub(crate) fn here() -> Signal<bool> {
        try_consume_context::<Self>().map_or_else(|| Signal::new(false), |c| c.0)
    }
}

/// What a running bombe may cost.  Default: 30 frames per second at most, and no light effects
/// once a frame takes more than 40 ms.
#[derive(Clone, Copy)]
pub(crate) struct BombeBudget(pub Signal<FrameBudget>);

impl BombeBudget {
    /// As [`BombeDrift::here`].
    pub(crate) fn here() -> Signal<FrameBudget> {
        try_consume_context::<Self>().map_or_else(|| Signal::new(FrameBudget::DEFAULT), |c| c.0)
    }
}

thread_local! {
    // The app's loading count, remembered when it is provided. A guard built with
    // `LoadingGuard::new()` inside a long-lived spawned task cannot always resolve the count from
    // the Dioxus context (see its doc); it falls back to this one, which is the same signal.
    // Dioxus runs every task of an app on the thread that owns the app, so the thread-local is
    // the app's count. A signal whose app is gone is detected (`try_write` fails) and ignored.
    static ROOT_COUNT: std::cell::RefCell<Option<LoadingCount>> =
        const { std::cell::RefCell::new(None) };
}

/// Provide the global loading count + bombe control signals into the Dioxus
/// context.  Call once at the app root before any child that might consume
/// them.
pub fn provide_loading_context() {
    use_context_provider(|| {
        let count = Signal::new(0usize);
        ROOT_COUNT.with(|slot| *slot.borrow_mut() = Some(count));
        count
    });
    use_context_provider(|| BombeEnabled(Signal::new(true))); // on by default
    use_context_provider(|| BombePreview(Signal::new(false))); // no preview
    use_context_provider(|| BombeDrift(Signal::new(false))); // the camera stands still
    use_context_provider(|| BombeBudget(Signal::new(FrameBudget::DEFAULT)));
}

/// RAII guard that increments the loading count on creation and decrements
/// it on `Drop`.  Create one at the start of any async op; it will
/// automatically decrement when it falls out of scope (including on early
/// return or panic unwind).
pub struct LoadingGuard {
    // `None` when there is no loading context (no Dioxus runtime, or created before
    // `provide_loading_context()`): the guard degrades to a no-op instead of panicking. This keeps
    // the async helpers that wrap themselves in a guard callable from plain unit tests.
    count: Option<LoadingCount>,
}

impl LoadingGuard {
    /// Increment the in-flight count.  When the loading context is present (provided by
    /// `provide_loading_context()` at an ancestor) this drives the Bombe animation; when it is
    /// absent (e.g. a unit test with no runtime) it is a no-op.
    ///
    /// PITFALL — do NOT call this from inside a `spawn(async move { .. })` (or any future handed
    /// to Dioxus's task spawner) that runs a long-lived background job (a job poll loop, a
    /// detached audit run). `try_consume_context` resolves the count via
    /// `Runtime::try_current()` + the CURRENT scope's context map; that lookup is only reliably
    /// populated in the synchronous render-scope call stack. A long-running detached task is not
    /// guaranteed to keep that association across `.await` points / executor handoffs, and when
    /// it doesn't, this degrades to the same silent no-op as "no runtime at all" — the count
    /// never increments and the Bombe never animates, with no panic or log to say so. Call
    /// [`LoadingGuard::from_count`] instead, with a [`LoadingCount`] captured in the component's
    /// render body (via `use_context::<LoadingCount>()`) BEFORE the `spawn`, and moved in. See
    /// `cockpit::scan::audit_job_start`'s spawn call site and `poll_job` for the pattern.
    // new_without_default: constructing a guard INCREMENTS the in-flight count, so a `Default`
    // impl would hide a side effect behind a trait that callers expect to be inert.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        // `try_consume_context` still requires an active runtime (it calls
        // `Runtime::with_current_scope`, which panics with no VirtualDom), so gate on
        // `Runtime::try_current()` first. With no runtime — e.g. a plain unit test exercising an
        // async helper that wraps itself in a guard — this degrades to a no-op.
        let from_context = if dioxus::core::Runtime::try_current().is_some() {
            try_consume_context::<LoadingCount>()
        } else {
            None
        };
        if let Some(mut c) = from_context {
            c += 1;
            return Self { count: Some(c) };
        }
        // Not resolvable here (a spawned task): the app's own count, if its app is still alive.
        let fallback = ROOT_COUNT.with(|slot| *slot.borrow()).and_then(|mut c| {
            let counted = c.try_write().map(|mut n| *n += 1).is_ok();
            counted.then_some(c)
        });
        Self { count: fallback }
    }

    /// Increment an EXPLICITLY-provided [`LoadingCount`] — the fix for the pitfall documented on
    /// [`LoadingGuard::new`]. Takes the signal directly instead of resolving it from Dioxus
    /// context, so it works correctly from inside a `spawn`ed background task: capture the count
    /// with `use_context::<LoadingCount>()` in the component's render body (context resolution
    /// is reliable there) and move the captured `Copy` signal into the `spawn`.
    pub fn from_count(count: LoadingCount) -> Self {
        let mut c = count;
        c += 1;
        Self { count: Some(c) }
    }
}

impl Drop for LoadingGuard {
    fn drop(&mut self) {
        if let Some(count) = self.count.as_mut() {
            // Saturating: a stray double-drop is silently safe, and a count whose app is gone
            // is left alone.
            if let Ok(mut n) = count.try_write() {
                *n = n.saturating_sub(1);
            }
        }
    }
}

/// Convenience: returns `true` when there is at least one in-flight
/// operation.  The `BombeBg` component uses this to toggle `.bombe-running`.
pub fn is_loading() -> bool {
    match try_consume_context::<LoadingCount>() {
        Some(c) => *c.read() > 0,
        None => false,
    }
}

/// The Bombe's effective running state, as a pure function so it can be unit-tested and stays the
/// single definition shared with [`crate::bombe_bg`].
///
/// The Bombe is RESERVED for genuine AI / heavy work — it is the visual "the machine is doing
/// real thinking" signal, and its gravitas only holds if it is not spent on trivial loads. A
/// [`LoadingGuard`] is therefore created ONLY around AI / long-running operations (chat turns,
/// authoring, investigation/development runs, scans, audits), never around a quick list fetch.
/// The guard's RAII drop is what stops the animation when the work finishes (including at the end
/// of a streamed reply, where the guard lives for the whole stream).
///
/// `running = enabled && (count > 0 || preview)` — animations fire when the Bombe is enabled AND
/// either real AI work is in flight OR Settings is previewing it.
pub fn bombe_running(enabled: bool, count: usize, preview: bool) -> bool {
    enabled && (count > 0 || preview)
}

#[cfg(test)]
mod tests {
    use super::{bombe_running, provide_loading_context, LoadingCount, LoadingGuard};
    use dioxus::prelude::*;

    #[test]
    fn idle_and_enabled_is_not_running() {
        assert!(!bombe_running(true, 0, false));
    }

    #[test]
    fn in_flight_ai_work_runs_when_enabled() {
        assert!(bombe_running(true, 1, false));
        assert!(bombe_running(true, 3, false));
    }

    #[test]
    fn disabled_never_runs_even_with_work_or_preview() {
        assert!(!bombe_running(false, 5, true));
        assert!(!bombe_running(false, 0, true));
    }

    #[test]
    fn preview_runs_with_no_real_work_when_enabled() {
        assert!(bombe_running(true, 0, true));
    }

    // ── LoadingGuard itself (the mechanism every AI call site holds) ───────────────────────
    //
    // These mount a real `VirtualDom` and drive the guard SYNCHRONOUSLY inside a component's
    // render body. LoadingGuard's increment/decrement is plain `Drop`-driven Rust — it doesn't
    // need an async executor to prove out; the exact same Drop semantics fire whether the guard
    // is dropped at the end of a sync block (as here) or at the end of an `async fn` after an
    // `.await` (as every real call site in `scan.rs` / `uow.rs` / `chat.rs` does).

    #[test]
    fn loading_guard_increments_on_creation_and_decrements_on_drop() {
        fn harness() -> Element {
            provide_loading_context();
            let count = use_context::<LoadingCount>();
            assert_eq!(*count.read(), 0, "idle before any guard is taken");
            let guard = LoadingGuard::new();
            assert_eq!(
                *count.read(),
                1,
                "one guard in flight -> count 1 -> Bombe runs"
            );
            drop(guard);
            assert_eq!(*count.read(), 0, "guard dropped -> back to idle");
            rsx! { div {} }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
    }

    #[test]
    fn nested_overlapping_guards_stay_running_until_the_last_one_drops() {
        // Mirrors the job-path pattern in `cockpit::scan` (`audit_job_start`'s call site takes
        // its OWN guard, then awaits `poll_job`, which takes a SECOND independent guard for the
        // whole poll loop): two in-flight AI calls must keep the Bombe running until BOTH clear,
        // not just the first to finish.
        fn harness() -> Element {
            provide_loading_context();
            let count = use_context::<LoadingCount>();
            let outer = LoadingGuard::new();
            assert_eq!(*count.read(), 1);
            let inner = LoadingGuard::new();
            assert_eq!(
                *count.read(),
                2,
                "two overlapping AI calls -> count 2, still running"
            );
            drop(inner);
            assert_eq!(
                *count.read(),
                1,
                "one of two finished -> STILL running (not idle yet)"
            );
            drop(outer);
            assert_eq!(*count.read(), 0, "both finished -> idle");
            rsx! { div {} }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
    }

    #[test]
    fn error_or_early_return_still_clears_the_guard_no_stuck_animation() {
        // A guard held across a fallible operation that returns early on failure (the shape
        // every `Option<T>`-returning call site in this codebase uses, e.g. a scan request
        // returning `None` on a bad response) must still decrement via Drop, proving the call site's SUCCESS path is not what clears the Bombe, so a request
        // error can never leave the animation stuck on.
        fn maybe_fails(count: LoadingCount, fail: bool) -> Option<()> {
            let _guard = LoadingGuard::new();
            assert_eq!(
                *count.read(),
                1,
                "guard held while the fallible op is in flight"
            );
            if fail {
                return None; // early return — Drop must still run on the way out
            }
            Some(())
        }

        fn harness() -> Element {
            provide_loading_context();
            let count = use_context::<LoadingCount>();
            assert!(maybe_fails(count, true).is_none());
            assert_eq!(
                *count.read(),
                0,
                "error path cleared the guard -- no stuck animation"
            );
            assert!(maybe_fails(count, false).is_some());
            assert_eq!(*count.read(), 0, "success path also cleared the guard");
            rsx! { div {} }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
    }

    /// Auditable proof for the reported miss (owner: the Bombe did not animate for "Audit code
    /// against selected rules"). The AI call sites of `cockpit::scan` (`audit_against` until #829
    /// removed it with the synchronous route, and the scan's other request helpers) declare
    /// `let _guard = LoadingGuard::new();` as their FIRST statement, before doing any network
    /// work, and let normal Rust scope-exit drop it after the work resolves (success or failure):
    /// the exact shape this test drives. `cockpit::scan::poll_job` follows the SAME
    /// "declared first, held through return" shape but now takes its guard via
    /// `LoadingGuard::from_count(loading_count)`, with `loading_count` captured by its caller in
    /// render scope rather than resolved via `new()`'s own context lookup; see
    /// `spawned_task_guard_via_from_count_moves_the_real_bombe_count` below for the regression
    /// test that shape actually needed (this one only drives the guard SYNCHRONOUSLY in-scope,
    /// which never exercises the detached-task context-resolution gap `from_count` fixes).
    /// Re-running this test after any future edit to such a call site's guard placement is the
    /// regression check for IT: moving the guard to only wrap part of the call, or dropping it
    /// early, would no longer match this "declared first, held through return" shape.
    #[test]
    fn guard_declared_first_covers_the_whole_call_like_a_scan_request_and_poll_job() {
        fn simulated_ai_call(count: LoadingCount) -> &'static str {
            // Mirrors the scan's request helpers and `poll_job`: guard first, "network round
            // trip" (here, a stand-in synchronous check) second, guard dropped on return either
            // way.
            let _guard = LoadingGuard::new();
            assert_eq!(
                *count.read(),
                1,
                "Bombe is running for the whole simulated round trip"
            );
            "report"
        }
        fn harness() -> Element {
            provide_loading_context();
            let count = use_context::<LoadingCount>();
            assert_eq!(*count.read(), 0, "idle before the audit starts");
            let report = simulated_ai_call(count);
            assert_eq!(report, "report");
            assert_eq!(*count.read(), 0, "guard dropped when the call returned");
            rsx! { div {} }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
    }

    // ── BOMBE-SILENT-MISS regression: a guard driven from inside a REAL spawned task ─────────
    //
    // Every test above drives `LoadingGuard` SYNCHRONOUSLY, inside the render call stack — that
    // proves the Drop/RAII bookkeeping is correct but never exercises an actual async task
    // boundary. `cockpit::scan`'s audit-job spawn (and `poll_job`, which it awaits) build their
    // guard from INSIDE a real `spawn(async move { .. })` task body that lives across a genuine
    // `.await` suspension/wake/resume cycle — not a single synchronous call. This test drives
    // that exact shape with Dioxus's OWN task spawner (`dioxus::prelude::spawn`), not
    // `tokio::spawn`: Dioxus tasks are `!Send` (a `LoadingCount`/`Signal` is `!Send`), so they run
    // on Dioxus's own single-threaded task queue, polled via `VirtualDom::process_events`. It
    // captures `LoadingCount` in the harness's render body (mirroring every real call site) and
    // proves `LoadingGuard::from_count` still moves the count correctly across a real suspend
    // (`tokio::time::sleep`) and a real wake, not just a same-stack synchronous call.

    thread_local! {
        // Scratch slot for handing a `LoadingCount` captured during `rebuild_in_place` back out
        // to the surrounding test body, which runs outside that render call. `VirtualDom::new`
        // only accepts a bare `fn() -> Element` (no captures), so a thread-local is the plumbing
        // — safe here because each `#[test]` fn runs start-to-finish on one thread and always
        // writes before it reads.
        static CAPTURED_COUNT: std::cell::RefCell<Option<LoadingCount>> = const { std::cell::RefCell::new(None) };
    }

    fn harness_spawning_a_guarded_task() -> Element {
        provide_loading_context();
        let count = use_context::<LoadingCount>();
        CAPTURED_COUNT.with(|c| *c.borrow_mut() = Some(count));
        // The real call-site shape (`cockpit::scan`'s on_audit spawn / `poll_job`): a
        // `LoadingCount` captured in render scope, moved into a `spawn`ed task, and the guard
        // built from it with `from_count` INSIDE that task rather than resolved via context
        // lookup in there.
        spawn(async move {
            let _guard = LoadingGuard::from_count(count);
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            // `_guard` drops here, inside the spawned task, after a REAL async suspension —
            // not synchronously in the same call stack as the render.
        });
        rsx! { div {} }
    }

    #[tokio::test]
    async fn spawned_task_guard_via_from_count_moves_the_real_bombe_count() {
        let mut vdom = VirtualDom::new(harness_spawning_a_guarded_task);
        vdom.rebuild_in_place();
        let count = CAPTURED_COUNT
            .with(|c| c.borrow_mut().take())
            .expect("harness captured LoadingCount during render");
        assert_eq!(
            *count.read(),
            0,
            "idle before the spawned task's first poll"
        );
        // `rebuild_in_place` documents that "tasks will not be polled with this method" — the
        // spawned task above is queued but has not run a single line of its body yet.
        assert!(
            dioxus::core::Runtime::try_current().is_none(),
            "sanity: no ambient Dioxus runtime in plain test code between render calls"
        );

        // Drive the task's FIRST poll. A just-spawned task is already queued (Dioxus notifies
        // its own scheduler the instant `spawn` is called), so this runs synchronously up to
        // `tokio::time::sleep(..).await`, which is where the guard gets created.
        vdom.process_events();
        assert_eq!(
            *count.read(),
            1,
            "guard created inside the spawned task's first poll -> Bombe running"
        );

        // Let the real timer elapse, then drive the task's SECOND poll (woken by the timer),
        // which resumes past the sleep and drops the guard as the async block ends.
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        vdom.process_events();
        assert_eq!(
            *count.read(),
            0,
            "guard dropped when the spawned task completed -> back to idle"
        );
    }

    // ── A guard built with `new()` inside a spawned task still moves the app's count ─────────────

    fn harness_spawning_a_task_that_uses_new() -> Element {
        provide_loading_context();
        let count = use_context::<LoadingCount>();
        CAPTURED_COUNT.with(|c| *c.borrow_mut() = Some(count));
        // The shape of most AI triggers in the cockpit: no captured count, `LoadingGuard::new()`
        // built inside the spawned task, held across a real suspension.
        spawn(async move {
            let _guard = LoadingGuard::new();
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        });
        rsx! { div {} }
    }

    #[tokio::test]
    async fn spawned_task_guard_via_new_still_moves_the_real_bombe_count() {
        let mut vdom = VirtualDom::new(harness_spawning_a_task_that_uses_new);
        vdom.rebuild_in_place();
        let count = CAPTURED_COUNT
            .with(|c| c.borrow_mut().take())
            .expect("harness captured LoadingCount during render");
        vdom.process_events();
        assert_eq!(
            *count.read(),
            1,
            "a guard built with new() inside a spawned task moves the app's count"
        );
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        vdom.process_events();
        assert_eq!(*count.read(), 0, "and releases it when the task ends");
    }

    // ── The AI triggers that held no guard now hold one (source pins) ────────────────────────────
    //
    // These three spawn bodies cannot be rendered without a server, so the test pins the source:
    // the guard is the first statement of the spawned task that starts the model work.

    fn spawn_body_starts_with_guard(source: &str, marker: &str) -> bool {
        let at = source.find(marker).expect("the call site exists");
        let before = &source[..at];
        let spawn_at = before.rfind("spawn(async move {").expect("inside a spawn");
        source[spawn_at..at].contains("LoadingGuard::new()")
    }

    #[test]
    fn the_routine_escalation_answer_holds_the_bombe() {
        assert!(spawn_body_starts_with_guard(
            include_str!("routines.rs"),
            "answer_escalation(&app_folder(), &id, &text, \"approve\")"
        ));
    }

    #[test]
    fn the_source_screen_rescan_holds_the_bombe() {
        assert!(spawn_body_starts_with_guard(
            include_str!("source_ui.rs"),
            "rescan_changes_with(&folder, &pid, &rp, read_importers).await"
        ));
    }

    #[test]
    fn the_remediation_unit_rescan_holds_the_bombe_through_its_poll() {
        assert!(spawn_body_starts_with_guard(
            include_str!("cockpit/remediation.rs"),
            "match crate::source_ui::rescan_changes(&app_folder(), &project_id, &repo).await"
        ));
    }
}
