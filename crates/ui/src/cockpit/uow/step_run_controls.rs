//! `UowStepRunControls`: the lifecycle strip and the current phase's run control.

use super::*;

/// The lifecycle strip + the run control for the CURRENT phase, rendered inline with
/// the steps (Increment 1). Runs live ON THE STEPS: the control shown is the one for
/// the active stage and it REPLACES the prior phase's control rather than stacking.
///
/// This component itself renders a control ONLY for `Intake`:
/// - **Intake** → a single model `<select>` (default = project strongest, editable)
///   beside a **Begin investigation** button that calls `begin_investigation_run` and
///   then drives the live agent activity on the returned run. The server transitions
///   the stage Intake → Investigating.
///
/// The remaining lifecycle transitions have their own dedicated controls elsewhere in
/// the Investigation & Development phase views (not here, so each sits next to the
/// data that gates it):
/// - **Investigating → DecisionsApproved** (`approve-decisions`) — the **Approve
///   decisions** button in [`DecisionsReviewPanel`], enabled once every decision is
///   Approved and the note is reviewed; the server 409s with a precise reason if the
///   gate isn't satisfied.
/// - **DecisionsApproved → Development** — the **Begin Development** button in
///   [`DevelopmentPhaseView`], which calls `start_dev_run` with the per-tier model map.
/// - **AwaitingQa → SignedOff** — the explicit **Sign off** button in
///   `RunProvenancePanel` (`live_run.rs`), which calls `sign_off_run`.
///
/// Later stages (`Development`, `AwaitingQa`, `SignedOff`) are engine-driven — set by
/// the gated run, its provenance watcher, and the explicit sign-off — so no run
/// control is shown for them here. A blocked transition or run raises a toast carrying
/// the server's reason.
#[component]
pub(in crate::cockpit) fn UowStepRunControls(
    story_id: String,
    /// The KNOWN lifecycle stage, or `None` while the UoW fetch is still loading / has
    /// failed. The run control renders ONLY when the stage is known, so a stale Intake
    /// button can never appear over a UoW that is actually past Intake (the cause of the
    /// spurious "Could not begin the investigation run." 409 toast).
    stage: Option<UowStage>,
    uow_refresh: Signal<u32>,
    /// BUG C: the left-nav UoW list's refresh tick — bumped alongside `uow_refresh` here so
    /// the sidebar's status badge (Intake → Investigating) updates immediately instead of
    /// staying stale until a UoW is next added.
    uows_refresh: Signal<u32>,
    active_run: Signal<Option<RunView>>,
    models: Option<AuditModelsResp>,
    invest_model: Signal<String>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();

    let sid_begin = story_id;

    // Busy flag for "Begin investigation": disables the button + shows the Bombe while the
    // begin request is in flight, so a double-click can't fire a SECOND begin (the first
    // already advanced the stage server-side, and the second would 409).
    let mut starting = use_signal(|| false);
    // The notice under Begin investigation when a client engagement refuses it (#913).
    let mut begin_notice = use_signal(|| Option::<String>::None);

    rsx! {
        // ── Begin investigation: model select + run button ─────────────────────
        // Shown only in the Investigation & Refinement phase (§4.1). Nothing renders
        // until the stage is known so a stale button cannot fire a 409.
        match stage {
            None => rsx! {
                div { class: "uow-step-control",
                    p { class: "section-hint", "Loading…" }
                }
            },
            Some(UowStage::Intake) => rsx! {
                div { class: "uow-step-control",
                    p { class: "uow-step-h", "Investigation" }
                    div { class: "run-control-row",
                        div { class: "delivery-control",
                        button {
                            class: "btn-run",
                            "data-control": crate::run_hold_notice::CTRL_BEGIN_INVESTIGATION,
                            disabled: starting(),
                            onclick: move |_| {
                                // Guard: ignore re-clicks while a begin is already in flight.
                                if starting() {
                                    return;
                                }
                                starting.set(true);
                                begin_notice.set(None);
                                let sid = sid_begin.clone();
                                let md = invest_model();
                                let mut uow_refresh = uow_refresh;
                                let mut uows_refresh = uows_refresh;
                                let mut starting = starting;
                                spawn(async move {
                                    // Loading guard: Bombe machine runs while the investigation is in flight.
                                    let _guard = crate::loading::LoadingGuard::new();
                                    match begin_investigation_run(&app_folder(), &sid, &md).await {
                                        crate::cockpit::BeginInvestigationOutcome::Started(rid) => {
                                            // The server advances Intake → Investigating BEFORE it
                                            // returns, so refresh the lifecycle IMMEDIATELY — the
                                            // stage + control flip to Investigating right now, not
                                            // when the run finishes. A live-off placeholder run
                                            // completes instantly with nothing to stream; without
                                            // this immediate bump the stale Intake button stayed up
                                            // and a second click 409'd. Then stream the run.
                                            uow_refresh += 1;
                                            // BUG C: also bump the LEFT-NAV list refresh so the
                                            // sidebar's status badge flips to Investigating now too,
                                            // not only once a UoW is next added.
                                            uows_refresh += 1;
                                            poll_run_to_done(rid, active_run, uow_refresh, None).await;
                                        }
                                        // The UoW was not at Intake (e.g. a prior begin already
                                        // advanced it but the displayed button was stale). Surface
                                        // the server's precise reason AND refresh so the now-correct
                                        // control replaces the stale "Begin investigation" button.
                                        crate::cockpit::BeginInvestigationOutcome::Blocked(reason) => {
                                            uow_refresh += 1;
                                            uows_refresh += 1;
                                            crate::toast::push_toast(
                                                toasts,
                                                crate::toast::ToastKind::Warning,
                                                reason,
                                            );
                                        }
                                        // #913: a client engagement refused it. The stage did not
                                        // move, so nothing to refresh: the notice goes under the
                                        // button.
                                        crate::cockpit::BeginInvestigationOutcome::Refused(notice) => {
                                            begin_notice.set(Some(notice));
                                        }
                                        crate::cockpit::BeginInvestigationOutcome::Failed => {
                                            crate::toast::push_toast(
                                                toasts,
                                                crate::toast::ToastKind::Warning,
                                                "Could not begin the investigation run.".to_string(),
                                            );
                                        }
                                    }
                                    starting.set(false);
                                });
                            },
                            if starting() {
                                span { "Starting\u{2026}" }
                            } else {
                                "\u{25b6} Begin investigation"
                            }
                        }
                        if let Some(notice) = begin_notice() {
                            crate::run_hold_notice::RunHoldNotice { notice, control: crate::run_hold_notice::CTRL_BEGIN_INVESTIGATION.to_string() }
                        }
                        }
                        ModelSelect { models, selected: invest_model }
                    }
                    p { class: "section-hint", "Runs an investigation pass, then advances the stage to Investigating." }
                }
            },
            // All other stages (Investigating, DecisionsApproved, Development, …): no
            // investigation run control is shown here — the investigation is already
            // underway or complete.
            Some(_) => rsx! {},
        }
    }
}
