//! `UowPanel`: history, provenance, and sign-off read-out for a UoW.

use super::*;

#[component]
pub(in crate::cockpit) fn UowPanel(story_id: String, uow_refresh: Signal<u32>) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let sid = story_id.clone();
    let uow_data = use_resource(move || {
        let sid = sid.clone();
        // Re-fetch when the shared tick bumps (e.g. after a sign-off) so the panel
        // reflects the latest sign-off / history without a manual reload.
        let _dep = uow_refresh();
        async move { fetch_uow(&sid).await }
    });

    let uow = uow_data.read().clone().flatten();
    let dev_status = uow.as_ref().map(|u| u.dev_status).unwrap_or_default();
    let branch = uow.as_ref().and_then(|u| u.branch.clone());
    let history = uow.as_ref().map(|u| u.history.clone()).unwrap_or_default();
    let sign_off = uow.as_ref().and_then(|u| u.sign_off.clone());
    let gate_provenance = uow.as_ref().and_then(|u| u.gate_provenance.clone());

    // The three status options for the segmented control.
    const STATUS_OPTS: &[DevStatus] = &[DevStatus::New, DevStatus::InProgress, DevStatus::Done];

    rsx! {
        div { class: "uow-panel",
            p { class: "uow-panel-h", "UNIT OF WORK" }

            // The governed-development lifecycle strip + per-phase run controls now
            // live with the steps in `UowStepRunControls` (rendered above this panel by
            // `UowDevControls`), so runs sit ON the steps. This panel keeps the
            // post-run read-out: dev status, branch, gate provenance, sign-off, history.

            // ── Dev status: 3-state segmented control ──────────────────────────
            div { class: "uow-status-row",
                span { class: "uow-field-label", "Dev status" }
                div { class: "uow-seg",
                    for opt in STATUS_OPTS.iter().copied() {
                        {
                            let sid = story_id.clone();
                            let active = opt == dev_status;
                            let cls = if active { "uow-seg-btn active" } else { "uow-seg-btn" };
                            rsx! {
                                button {
                                    class: "{cls}",
                                    onclick: move |_| {
                                        let sid = sid.clone();
                                        let mut uow_refresh = uow_refresh;
                                        let toasts = toasts;
                                        spawn(async move {
                                            if post_uow_status(&app_folder(), &sid, opt).await.is_some() {
                                                // Bump both: the panel re-fetches its own UoW,
                                                // and the spine badges refresh via the map.
                                                uow_refresh += 1;
                                            } else {
                                                crate::toast::push_toast(
                                                    toasts,
                                                    crate::toast::ToastKind::Warning,
                                                    "Could not update dev status.".to_string(),
                                                );
                                            }
                                        });
                                    },
                                    "{opt.label()}"
                                }
                            }
                        }
                    }
                }
            }

            // ── Branch ref (read-only; auto-populated by the governed run) ─────
            div { class: "uow-branch-row",
                span { class: "uow-field-label", "Branch" }
                if let Some(ref b) = branch {
                    span { class: "uow-branch-val", "{b}" }
                } else {
                    span { class: "uow-branch-none", "not set" }
                }
            }

            // ── Frozen gate provenance (Pillar 2): the durable QA-review record ─
            // Stamped onto the UoW when a governed run finishes, so the honest gate
            // accounting survives even after the in-memory run is gone.
            if let Some(ref p) = gate_provenance {
                div { class: "uow-provenance",
                    span { class: "uow-field-label", "Gate provenance" }
                    span { class: "uow-provenance-val",
                        "run {p.run_id} ({p.mode}) — {p.allow_count} allowed, {p.deny_count} denied ({p.total_bounces} bounces)"
                    }
                    if !p.rules_fired.is_empty() {
                        span { class: "uow-provenance-rules",
                            "Bounced: {p.rules_fired.join(\", \")}"
                        }
                    }
                }
            }

            // ── Sign-off (issue #21): the architect's explicit approval, if any ─
            div { class: "uow-signoff-row",
                span { class: "uow-field-label", "Sign-off" }
                if let Some(ref so) = sign_off {
                    span { class: "uow-signoff-val", "✓ {so.by} · run {so.run_id} · {so.ts}" }
                } else {
                    span { class: "uow-signoff-none", "not signed off" }
                }
            }

            // ── AI development history ─────────────────────────────────────────
            div { class: "uow-history",
                p { class: "uow-history-h", "AI history" }
                if history.is_empty() {
                    p { class: "uow-history-empty", "No history yet — the governed run will append entries here." }
                } else {
                    div { class: "uow-history-list",
                        for entry in history.iter() {
                            div { class: "uow-history-row",
                                span { class: "uow-hist-ts", "{entry.ts}" }
                                span { class: "uow-hist-kind", "{entry.kind}" }
                                span { class: "uow-hist-text", "{entry.text}" }
                            }
                        }
                    }
                }
            }
        }
    }
}
