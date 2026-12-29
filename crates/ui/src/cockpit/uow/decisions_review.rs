//! `DecisionsReviewPanel` and its pure helpers.

use super::*;
use crate::cockpit::long_text::LongText;

/// The decisions-review surface, shown at the Investigating stage. It makes the
/// otherwise-invisible investigation output actionable:
///
/// - Renders the investigation NOTE (Markdown). When no note has been recorded (e.g. the
///   run refused because live mode is off, or it has not finished yet), it shows an
///   EXPLICIT "no output" state with the reason — never a silent Investigating.
/// - Lists the proposed DECISION records with per-decision Approve / Reject controls
///   (each POSTs the full updated set to `/decisions`, matching the server's shape).
/// - Lets the architect ADD a decision manually (needed when the agent surfaced none, so
///   the development gate — which requires ≥1 approved decision — can be satisfied).
/// - A "Mark investigation reviewed" control (ROUTE-B).
///
/// Once the note is reviewed AND every decision is approved, the architect uses the
/// **"Approve decisions"** button rendered by this panel (below the readiness hint) to
/// advance Investigating → DecisionsApproved via `post_uow_transition`. This panel keeps
/// the data model consistent: it always POSTs the complete decision set the server stores.
#[component]
pub(in crate::cockpit) fn DecisionsReviewPanel(
    story_id: String,
    /// The KNOWN lifecycle stage. The "Approve decisions" button only renders while the
    /// stage is `Investigating` — once the server has already advanced to
    /// `DecisionsApproved` (or beyond), re-showing it would be confusing (and a stale click
    /// would just 409).
    stage: Option<UowStage>,
    uow_refresh: Signal<u32>,
    /// BUG C pattern: the left-nav UoW list's refresh tick — bumped alongside `uow_refresh`
    /// on a successful transition so the sidebar's status badge (Investigating →
    /// Decisions Approved) updates immediately, matching Begin investigation / Begin
    /// Development.
    uows_refresh: Signal<u32>,
    /// BUG B: shared with the parent [`InvestigationPhaseView`] so a re-run started from
    /// this panel streams into the SAME `AgentActivity` display already shown above it.
    active_run: Signal<Option<RunView>>,
    models: Option<AuditModelsResp>,
    invest_model: Signal<String>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();

    // Local refresh tick so an approve/reject/add re-reads without bouncing the whole UoW.
    let local_refresh = use_signal(|| 0u32);
    let review_res = {
        let sid = story_id.clone();
        use_resource(move || {
            let sid = sid.clone();
            let _dep = local_refresh();
            // Also re-read when the parent UoW refreshes (e.g. after the run completes).
            let _dep2 = uow_refresh();
            async move { fetch_investigation_review(&sid).await }
        })
    };
    let review = review_res.read().clone().flatten().unwrap_or_default();

    let note = review.note.clone();
    let note_text = note.as_ref().map(|n| n.note.clone()).unwrap_or_default();
    let reviewed = note.as_ref().map(|n| n.reviewed).unwrap_or(false);
    // A refused (live-mode-off) investigation writes NO note, and a run that has not finished
    // yet has none either — in both cases there is no real analysis to review.
    let no_real_output = !review.note_present;
    let note_html = crate::md::md_to_html(&note_text);
    let decisions = review.decisions.clone();
    let all_approved = !decisions.is_empty() && decisions.iter().all(|d| d.outcome.is_approved());

    // BUG B: the reason the LAST investigation run failed (if it did) + whether live mode
    // is on — both come straight off the `/investigation` fetch so this panel can surface
    // "Investigation failed: {reason}" instead of a silent "no note recorded" gap.
    let last_run_failed_reason = review.last_run_failed_reason.clone();
    let live_mode_on = review.live_mode_enabled;

    // New-decision composer state.
    let mut new_label = use_signal(String::new);
    let mut new_question = use_signal(String::new);
    let mut new_rationale = use_signal(String::new);
    let mut busy = use_signal(|| false);

    // BUG B: "Re-run investigation" — busy flag for the re-run request, mirroring the
    // `starting` guard on `UowStepRunControls`' "Begin investigation" (disables the button
    // + prevents a double-click firing a second overlapping run).
    let mut rerunning = use_signal(|| false);
    // The notice under Re-run investigation when a client engagement refuses it (#913).
    let mut rerun_notice = use_signal(|| Option::<String>::None);

    // Busy flag for "Approve decisions" — disables the button + prevents a double-click
    // firing a second overlapping transition request (mirrors `starting` / `rerunning`).
    let mut approving = use_signal(|| false);

    rsx! {
        div { class: "uow-decisions-review",
            p { class: "uow-step-h", "Investigation & decisions" }

            // ── Investigation note ─────────────────────────────────────────────
            if no_real_output {
                div { class: "uow-investigation-empty",
                    p { class: "uow-investigation-empty-h",
                        if let Some(reason) = &last_run_failed_reason {
                            "Investigation failed: "
                            LongText { text: reason.clone() }
                        } else {
                            "Investigation produced no output"
                        }
                    }
                    p { class: "section-hint",
                        if last_run_failed_reason.is_some() {
                            "The last investigation run did not complete successfully (see the reason above). Use \"Re-run investigation\" below to try again, or record the decisions below manually to proceed."
                        } else if !live_mode_on {
                            "Live mode is off, so investigation only records a placeholder instead of a real analysis. Set CAMERATA_LIVE_BUILD=1, then use \"Re-run investigation\" below for a real note — or record the decisions below manually to proceed."
                        } else if review.note_present {
                            "The investigation recorded a placeholder instead of a real analysis. Use \"Re-run investigation\" below for a real note — or record the decisions below manually to proceed."
                        } else {
                            "No investigation note has been recorded yet. If the run just finished, give it a moment and refresh; otherwise use \"Re-run investigation\" below, or record the decisions below manually to proceed."
                        }
                    }
                }
            } else {
                div { class: "uow-investigation-note",
                    div { class: "uow-investigation-note-head",
                        span { class: "uow-field-label", "Investigation note" }
                        if reviewed {
                            span { class: "wi-state done", "REVIEWED" }
                        } else {
                            span { class: "wi-state neutral", "UNREVIEWED" }
                        }
                    }
                    div { class: "chat-md", dangerous_inner_html: "{note_html}" }
                    if !reviewed {
                        button {
                            class: "btn-secondary",
                            disabled: busy(),
                            onclick: {
                                let sid = story_id.clone();
                                move |_| {
                                    let sid = sid.clone();
                                    let mut local_refresh = local_refresh;
                                    let toasts = toasts;
                                    busy.set(true);
                                    spawn(async move {
                                        if mark_investigation_reviewed(&app_folder(), &sid).await {
                                            local_refresh += 1;
                                        } else {
                                            crate::toast::push_toast(
                                                toasts,
                                                crate::toast::ToastKind::Warning,
                                                "Could not mark the note reviewed (it may already be reviewed).".to_string(),
                                            );
                                        }
                                        busy.set(false);
                                    });
                                }
                            },
                            "Mark investigation reviewed"
                        }
                    }
                }
            }

            // ── Re-run investigation (BUG B) ────────────────────────────────────
            // Always available in this phase — NOT gated on `no_real_output` — so the
            // architect can re-run any time (a stale/placeholder note, a run that just
            // failed, or simply wanting a fresh pass), not only when the note is empty.
            // This is the fix for "the Begin investigation button disappears after the
            // stage advances past Intake, with no way to re-run."
            div { class: "uow-step-control uow-rerun-investigation",
                div { class: "run-control-row",
                    div { class: "delivery-control",
                    button {
                        class: "btn-run",
                        "data-control": crate::run_hold_notice::CTRL_RERUN_INVESTIGATION,
                        disabled: rerunning(),
                        onclick: {
                            let sid = story_id.clone();
                            move |_| {
                                if rerunning() {
                                    return;
                                }
                                rerunning.set(true);
                                rerun_notice.set(None);
                                let sid = sid.clone();
                                let md = invest_model();
                                let uow_refresh = uow_refresh;
                                let mut rerunning = rerunning;
                                let toasts = toasts;
                                spawn(async move {
                                    let _guard = crate::loading::LoadingGuard::new();
                                    match rerun_investigation_run(&app_folder(), &sid, &md).await {
                                        crate::cockpit::BeginInvestigationOutcome::Started(rid) => {
                                            // `poll_run_to_done` bumps `uow_refresh` itself once the
                                            // run reaches a terminal state, which re-triggers this
                                            // panel's `review_res` fetch — no manual bump needed here
                                            // (unlike Begin investigation, this never changes the
                                            // UoW's stage, so there's no stale-button risk to guard).
                                            poll_run_to_done(rid, active_run, uow_refresh, Some(toasts)).await;
                                        }
                                        crate::cockpit::BeginInvestigationOutcome::Blocked(reason) => {
                                            crate::toast::push_toast(
                                                toasts,
                                                crate::toast::ToastKind::Warning,
                                                reason,
                                            );
                                        }
                                        // #913: a client engagement refused it; the notice goes
                                        // under the button.
                                        crate::cockpit::BeginInvestigationOutcome::Refused(notice) => {
                                            rerun_notice.set(Some(notice));
                                        }
                                        crate::cockpit::BeginInvestigationOutcome::Failed => {
                                            crate::toast::push_toast(
                                                toasts,
                                                crate::toast::ToastKind::Warning,
                                                "Could not re-run the investigation.".to_string(),
                                            );
                                        }
                                    }
                                    rerunning.set(false);
                                });
                            }
                        },
                        if rerunning() {
                            span { "Re-running\u{2026}" }
                        } else {
                            "\u{25b6} Re-run investigation"
                        }
                    }
                    if let Some(notice) = rerun_notice() {
                        crate::run_hold_notice::RunHoldNotice { notice, control: crate::run_hold_notice::CTRL_RERUN_INVESTIGATION.to_string() }
                    }
                    }
                    ModelSelect { models, selected: invest_model }
                }
                p { class: "section-hint",
                    "Runs another investigation pass without changing the UoW's stage. Requires live mode (CAMERATA_LIVE_BUILD=1)."
                }
            }

            // ── Decisions ──────────────────────────────────────────────────────
            div { class: "uow-decisions",
                p { class: "uow-field-label", "Decisions ({decisions.len()})" }
                p { class: "section-hint",
                    "The investigation proposes decisions. Approve, change or reject each one. Development starts only when every decision is approved."
                }
                if decisions.is_empty() {
                    p { class: "section-hint",
                        "No decisions recorded yet. The development gate requires at least one APPROVED decision. Add one below."
                    }
                }
                for (i, d) in decisions.iter().enumerate() {
                    if super::decision_cards::proposed_decision_vm(d).is_some() {
                        super::decision_cards::ProposedDecisionCard {
                            // Keyed on the rationale too, so a new pass that changes the
                            // recommendation remounts the card with a fresh preselection.
                            key: "{d.artifact_id}|{d.rationale}",
                            story_id: story_id.clone(),
                            decisions: decisions.clone(),
                            index: i,
                            busy,
                            local_refresh,
                        }
                    } else {
                        {
                        let (olabel, ocss) = (d.outcome.label(), d.outcome.css());
                        let decisions_for_approve = decisions.clone();
                        let decisions_for_reject = decisions.clone();
                        let sid_a = story_id.clone();
                        let sid_r = story_id.clone();
                        rsx! {
                            div { key: "{d.artifact_id}", class: "uow-decision-card",
                                div { class: "uow-decision-head",
                                    span { class: "uow-decision-label", "{d.label}" }
                                    span { class: "wi-state {ocss}", "{olabel}" }
                                }
                                // A decision the architect has ruled on collapses to its one-line
                                // outcome; the question and reasoning stay one click away.
                                if let DecisionOutcomeView::Rejected { reason } = &d.outcome {
                                    if !reason.is_empty() {
                                        p { class: "uow-decision-reject-reason", "Rejected: " LongText { text: reason.clone() } }
                                    }
                                }
                                if matches!(d.outcome, DecisionOutcomeView::Pending) {
                                    if !d.question.is_empty() {
                                        p { class: "uow-decision-q", "Q: " LongText { text: d.question.clone() } }
                                    }
                                    if !d.rationale.is_empty() {
                                        p { class: "uow-decision-rationale", LongText { text: d.rationale.clone() } }
                                    }
                                } else if !d.question.is_empty() || !d.rationale.is_empty() {
                                    details { class: "uow-decision-details",
                                        summary { "Details" }
                                        if !d.question.is_empty() {
                                            p { class: "uow-decision-q", "Q: " LongText { text: d.question.clone() } }
                                        }
                                        if !d.rationale.is_empty() {
                                            p { class: "uow-decision-rationale", LongText { text: d.rationale.clone() } }
                                        }
                                    }
                                }
                                div { class: "uow-decision-actions",
                                    if !d.outcome.is_approved() {
                                        button {
                                            class: "btn-secondary",
                                            disabled: busy(),
                                            onclick: move |_| {
                                                let sid = sid_a.clone();
                                                let mut updated = decisions_for_approve.clone();
                                                updated[i].outcome = DecisionOutcomeView::Approved;
                                                let mut local_refresh = local_refresh;
                                                let toasts = toasts;
                                                busy.set(true);
                                                spawn(async move {
                                                    if post_decisions(&app_folder(), &sid, &updated).await {
                                                        local_refresh += 1;
                                                    } else {
                                                        crate::toast::push_toast(
                                                            toasts,
                                                            crate::toast::ToastKind::Warning,
                                                            "Could not approve the decision.".to_string(),
                                                        );
                                                    }
                                                    busy.set(false);
                                                });
                                            },
                                            "Approve"
                                        }
                                    }
                                    if d.outcome.is_approved() {
                                        button {
                                            class: "btn-secondary",
                                            disabled: busy(),
                                            onclick: move |_| {
                                                let sid = sid_r.clone();
                                                let mut updated = decisions_for_reject.clone();
                                                updated[i].outcome = DecisionOutcomeView::Rejected {
                                                    reason: "Needs changes".to_string(),
                                                };
                                                let mut local_refresh = local_refresh;
                                                let toasts = toasts;
                                                busy.set(true);
                                                spawn(async move {
                                                    if post_decisions(&app_folder(), &sid, &updated).await {
                                                        local_refresh += 1;
                                                    } else {
                                                        crate::toast::push_toast(
                                                            toasts,
                                                            crate::toast::ToastKind::Warning,
                                                            "Could not update the decision.".to_string(),
                                                        );
                                                    }
                                                    busy.set(false);
                                                });
                                            },
                                            "Needs changes"
                                        }
                                    }
                                }
                            }
                        }
                        }
                    }
                }

                // ── Add a decision manually ─────────────────────────────────────
                div { class: "uow-decision-add",
                    p { class: "uow-field-label", "Add a decision" }
                    input {
                        class: "uow-decision-input",
                        r#type: "text",
                        placeholder: "Label (e.g. Auth strategy: JWT vs session)",
                        value: "{new_label}",
                        oninput: move |e| new_label.set(e.value()),
                    }
                    input {
                        class: "uow-decision-input",
                        r#type: "text",
                        placeholder: "Question / ambiguity",
                        value: "{new_question}",
                        oninput: move |e| new_question.set(e.value()),
                    }
                    textarea {
                        class: "uow-decision-input",
                        rows: 2,
                        placeholder: "Rationale / chosen option",
                        value: "{new_rationale}",
                        oninput: move |e| new_rationale.set(e.value()),
                    }
                    button {
                        class: "btn-run",
                        disabled: busy() || new_label().trim().is_empty(),
                        onclick: {
                            let sid = story_id;
                            let existing = decisions;
                            move |_| {
                                let sid = sid.clone();
                                let label = new_label().trim().to_string();
                                if label.is_empty() { return; }
                                // Build the new record, mirroring the server's DecisionRecord
                                // shape. The artifact_id follows the documented convention
                                // "{story_id}/decision/{slug}". Architect-authored, so it
                                // starts Approved (the architect is recording a settled call).
                                let slug = slugify_decision_label(&label);
                                let rec = DecisionRecordView {
                                    artifact_id: format!("{sid}/decision/{slug}"),
                                    story_id: sid.clone(),
                                    label,
                                    question: new_question().trim().to_string(),
                                    rationale: new_rationale().trim().to_string(),
                                    alternatives_considered: Vec::new(),
                                    option_descriptions: Vec::new(),
                                    outcome: DecisionOutcomeView::Approved,
                                    // Stamp a real provenance: an empty {actor:"",at:""} fails to
                                    // deserialize server-side (actor enum + DateTime), which 422'd
                                    // the only manual path to satisfy the dev gate.
                                    provenance: RevisionProvenanceView {
                                        actor: "user".to_string(),
                                        at: chrono::Utc::now().to_rfc3339(),
                                    },
                                };
                                let mut updated = existing.clone();
                                updated.push(rec);
                                let mut local_refresh = local_refresh;
                                let toasts = toasts;
                                busy.set(true);
                                spawn(async move {
                                    if post_decisions(&app_folder(), &sid, &updated).await {
                                        new_label.set(String::new());
                                        new_question.set(String::new());
                                        new_rationale.set(String::new());
                                        local_refresh += 1;
                                    } else {
                                        crate::toast::push_toast(
                                            toasts,
                                            crate::toast::ToastKind::Warning,
                                            "Could not add the decision.".to_string(),
                                        );
                                    }
                                    busy.set(false);
                                });
                            }
                        },
                        "Add decision (approved)"
                    }
                }

                // ── Approve-decisions transition (Investigating → DecisionsApproved) ──
                // Only rendered while the stage is still Investigating: once the server
                // has advanced to DecisionsApproved the transition is done, so the button
                // disappears rather than inviting a stale re-click (which would just 409).
                if stage == Some(UowStage::Investigating) {
                    {
                        let ready = reviewed && all_approved && !no_real_output;
                        let ready_placeholder = reviewed_for_placeholder(reviewed, no_real_output) && all_approved;
                        let can_approve = ready || ready_placeholder;
                        rsx! {
                            if can_approve {
                                p { class: "uow-decisions-ready",
                                    "Ready — use \"Approve decisions\" below to advance to Decisions approved."
                                }
                            } else {
                                p { class: "section-hint",
                                    "To advance: every decision must be Approved"
                                    if !no_real_output { " and the investigation note marked reviewed" }
                                    "."
                                }
                            }
                            div { class: "uow-step-control uow-approve-decisions",
                                button {
                                    class: "btn-run",
                                    disabled: !can_approve || approving(),
                                    onclick: {
                                        let sid = story_id.clone();
                                        move |_| {
                                            if approving() {
                                                return;
                                            }
                                            approving.set(true);
                                            let sid = sid.clone();
                                            let mut uow_refresh = uow_refresh;
                                            let mut uows_refresh = uows_refresh;
                                            let toasts = toasts;
                                            spawn(async move {
                                                match post_uow_transition(&app_folder(), &sid, "approve-decisions").await {
                                                    TransitionOutcome::Ok => {
                                                        // Bump BOTH ticks: the detail view
                                                        // re-fetches the UoW (stage flips to
                                                        // DecisionsApproved, hiding this button),
                                                        // and the left-nav list's status badge
                                                        // updates immediately too (same BUG C
                                                        // pattern as Begin investigation / Begin
                                                        // Development).
                                                        uow_refresh += 1;
                                                        uows_refresh += 1;
                                                    }
                                                    TransitionOutcome::Blocked(reason) => {
                                                        crate::toast::push_toast(
                                                            toasts,
                                                            crate::toast::ToastKind::Warning,
                                                            reason,
                                                        );
                                                    }
                                                    TransitionOutcome::Failed => {
                                                        crate::toast::push_toast(
                                                            toasts,
                                                            crate::toast::ToastKind::Warning,
                                                            "Could not approve the decisions.".to_string(),
                                                        );
                                                    }
                                                }
                                                approving.set(false);
                                            });
                                        }
                                    },
                                    if approving() {
                                        span { "Approving\u{2026}" }
                                    } else {
                                        "\u{25b6} Approve decisions"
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

/// kebab-case slug for a decision label (alnum runs → hyphens, lowercased, trimmed).
/// Mirrors the `"{story_id}/decision/{slug}"` artifact-id convention. Pure + testable.
pub(in crate::cockpit) fn slugify_decision_label(label: &str) -> String {
    // One implementation, shared with the server (which files the AI proposals).
    camerata_worktracker::investigation::slugify_decision_label(label)
}

/// Whether the note-review requirement is satisfied for the readiness hint. When the
/// investigation produced no real output (no note was recorded — e.g. a live-mode-off
/// refusal, or the run has not finished), there is no meaningful note to review, so the
/// note-review requirement is treated as satisfied and only the decision gate governs
/// readiness. Pure.
pub(in crate::cockpit) fn reviewed_for_placeholder(reviewed: bool, no_real_output: bool) -> bool {
    reviewed || no_real_output
}
