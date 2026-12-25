//! The Development phase view.

use super::*;
use crate::delivery_notice::Delivery;

/// Development phase view.
///
/// Contains:
/// 1. Contract boundary guard — when the UoW crosses a contract boundary and no contract
///    exists in Investigation & Refinement, shows a "needs a contract" block instead of
///    the Begin Development button.
/// 2. Begin Development button (always available when no contract block applies).
/// 3. Agent activity for the active run.
/// 4. Clarifications pause — when the run is awaiting clarification, shows structured
///    dialogs (single/multi-select + Other + chat back); answering resumes the run.
/// 5. Branch name + agent output display so the user can go test the branch.
/// 6. Bug-fix loop — free-text bug report + gated re-run on the same branch.
/// 7. Layer-2 results display (runs automatically at the end of the dev cycle — no button).
/// 8. Ship panel (§5.7) — per in-scope repo:
///    - Base-branch picker
///    - Push / Open PR / Comment link each gated on the prior step
///    - Ship all repos chain button
/// 9. UoW panel (history / provenance / sign-off readout)
/// 10. Live run panel for the active run
/// 11. Done state (read-only + archived)
///
/// Accepts `oversight: OversightMode` (default Interactive).
#[component]
pub(in crate::cockpit) fn DevelopmentPhaseView(
    story_id: String,
    uow_refresh: Signal<u32>,
    /// BUG C: the left-nav UoW list's refresh tick — bumped alongside `uow_refresh` when
    /// Begin Development starts (DecisionsApproved → Development) so the sidebar's status
    /// badge updates immediately instead of staying stale until a UoW is next added.
    uows_refresh: Signal<u32>,
    active_run: Signal<Option<RunView>>,
    models: Option<AuditModelsResp>,
    dev_strongest: Signal<String>,
    dev_balanced: Signal<String>,
    dev_fast: Signal<String>,
    mut development_finished: Signal<bool>,
    uow_for_stage: Resource<Option<UowView>>,
    /// Whether this phase is embedded in an Interactive (inline) or Batched (routine triage)
    /// context. Controls where clarification dialogs route their answers (§8).
    #[props(default = OversightMode::Interactive)]
    oversight: OversightMode,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();

    // story_id clone for the dev-run button (must be captured by value in the closure).
    let story_id_dev = story_id.clone();

    // One-time BOOTSTRAP toggle (default OFF, per-run, NOT persisted): when on, this dev
    // run skips ONLY the layer-2 post-task lint/test bounce so a brownfield repo can land
    // the linters/checkers layer-2 needs. The security gate (layer 1) + the no-code-first
    // decisions gate still apply. The architect turns it back off after the tooling lands.
    let mut bootstrap_skip_layer2 = use_signal(|| false);
    // Double-click guard for Begin Development (mirrors the Begin-investigation `starting`
    // flag): disable the button while a start is in flight so a second click can't spawn a
    // duplicate run.
    let mut dev_starting = use_signal(|| false);

    // Derive stage from the shared uow_for_stage resource (informational; not used to gate
    // Begin Development — §5.1: the button is always available unless the contract block applies).
    let _stage: Option<UowStage> = uow_for_stage
        .read()
        .as_ref()
        .and_then(|opt| opt.as_ref().map(|u| u.stage));

    let branch_name: Option<String> = uow_for_stage
        .read()
        .clone()
        .flatten()
        .and_then(|u| u.branch)
        .filter(|b| !b.trim().is_empty());

    let has_branch = branch_name.is_some();

    // ── Contract boundary guard (R3.g / §4.6 / §5.1) ─────────────────────────────
    // UI-level guard: when the story crosses a contract boundary and no contract exists,
    // show a "needs a contract" block instead of letting the user begin development.
    // The backend enforcement already exists and is authoritative: the orchestrator
    // refuses to begin development when `crosses_boundary && contract.is_empty()` (see
    // `ensure_development_gate` in camerata-server, the R3.g contract precondition).
    // This UI block is a UX hint only; the server remains the true run-time gatekeeper.
    //
    // Derive `has_contract` + `crosses_contract_boundary` from the persisted UoW
    // investigation state. The contract is settled in Investigation & Refinement and
    // read back here; the orchestrator remains the true run-time enforcer (B2/B3).
    let invest_state: Option<InvestigationStateView> = uow_for_stage
        .read()
        .clone()
        .flatten()
        .map(|u| u.investigation);
    let mut has_contract = use_signal(|| false);
    let mut crosses_contract_boundary = use_signal(|| false);
    // Keep the contract-gate signals in sync as the shared UoW resource resolves/refreshes.
    {
        let invest_state = invest_state.clone();
        use_effect(use_reactive(&invest_state, move |invest_state| {
            has_contract.set(
                invest_state
                    .as_ref()
                    .is_some_and(|i| !i.contract.trim().is_empty()),
            );
            crosses_contract_boundary
                .set(invest_state.as_ref().is_some_and(|i| i.crosses_boundary));
        }));
    }

    // ── Clarification state ────────────────────────────────────────────────────────
    let mut clarify_refresh = use_signal(|| 0u32);
    let open_clars_res = {
        let id = story_id.clone();
        use_resource(move || {
            let id = id.clone();
            let _dep = clarify_refresh();
            // Also re-read when the parent UoW refreshes (e.g. after a run finishes).
            let _dep2 = uow_refresh();
            async move { fetch_open_clarifications_for_story(&id).await }
        })
    };

    // ── Dev agent chat (development scope) ─────────────────────────────────────────
    // Persisted to the UoW development transcript (#105). User turns + the stubbed agent
    // reply are appended via the backend so the chat-back survives sessions.
    let mut dev_chat_messages: Signal<Vec<(String, String)>> = use_signal(Vec::new);
    let mut dev_chat_input = use_signal(String::new);
    let mut dev_chat_sending = use_signal(|| false);
    // Hydrate the dev chat from the persisted UoW development state (#105). One-shot.
    let mut dev_chat_hydrated = use_signal(|| false);
    {
        let dev_state: Option<DevelopmentStateView> = uow_for_stage
            .read()
            .clone()
            .flatten()
            .map(|u| u.development);
        use_effect(use_reactive(&dev_state, move |dev_state| {
            if dev_chat_hydrated() {
                return;
            }
            if let Some(dev) = dev_state {
                let msgs: Vec<(String, String)> = dev
                    .chat
                    .iter()
                    .map(|t| {
                        let role = if t.role == "user" {
                            "user"
                        } else {
                            "assistant"
                        };
                        (role.to_string(), t.text.clone())
                    })
                    .collect();
                dev_chat_messages.set(msgs);
                dev_chat_hydrated.set(true);
            }
        }));
    }

    // ── Bug-fix loop ─────────────────────────────────────────────────────────────
    let mut bug_report = use_signal(String::new);
    let mut bug_fix_running = use_signal(|| false);

    // The Layer-3 reviewer findings recorded on the unit (empty until a review has run).
    let review_findings: Vec<super::review_findings::RecordedReviewFindingView> = uow_for_stage
        .read()
        .clone()
        .flatten()
        .map(|u| u.review_findings)
        .unwrap_or_default();

    // The inspection findings this unit closes, with what each delta retest said (gap 6).
    let (findings_source, findings_retests, findings_repo, findings_project): (
        Option<super::remediation::FindingsSourceView>,
        Vec<super::remediation::RetestEvidenceView>,
        String,
        Option<String>,
    ) = uow_for_stage
        .read()
        .clone()
        .flatten()
        .map(|u| {
            let repo = u.repo.clone().unwrap_or_default();
            let source = u
                .source
                .map(|super::remediation::UowSourceView::Findings(f)| f);
            (source, u.retests, repo, u.project_id)
        })
        .unwrap_or_default();

    // ── Layer-2 results (displayed after a dev run completes — no button) ─────────
    // TODO(#105): fetch real Layer-2 bounce results from the run's provenance endpoint
    let layer2_results: Option<String> = uow_for_stage
        .read()
        .clone()
        .flatten()
        .and_then(|u| u.gate_provenance)
        .map(|p| {
            format!(
                "Layer-2: {} allowed, {} denied ({} bounces). Rules fired: {}",
                p.allow_count,
                p.deny_count,
                p.total_bounces,
                if p.rules_fired.is_empty() {
                    "none".to_string()
                } else {
                    p.rules_fired.join(", ")
                }
            )
        });

    // ── Ship panel state ──────────────────────────────────────────────────────────
    // Base branch for opening the PR (empty → server default branch).
    let mut ship_base_branch = use_signal(String::new);
    // Track the per-repo ship steps. Today's backend is single-repo; the per-repo
    // Ship row rendering uses the in-scope repos from Intake scoping state.
    // TODO(#105): bind to the UoW's in-scope repos from Intake state (R6 / §3);
    // for now we derive the repo list from the UoW's work item repo field.
    // Whether the active project is a client engagement: every Ship control then refuses (#785),
    // so Open PR stays enabled to explain itself instead of waiting for a push that cannot happen.
    let project_res = use_resource(fetch_active_project);
    let client_engagement = project_res
        .read()
        .clone()
        .flatten()
        .is_some_and(|p| p.client_engagement);
    let in_scope_repos: Vec<String> = {
        // TODO(#105): replace with actual in-scope repos from UoW intake state (R6)
        // For now, derive from the active project or the work item's repo.
        let repos = project_res
            .read()
            .clone()
            .flatten()
            .map(|p| p.repos.clone())
            .unwrap_or_default();
        if repos.is_empty() {
            // Graceful fallback: no repos configured means nothing to ship.
            Vec::new()
        } else {
            repos
        }
    };

    // Per-repo ship step state: (pushed, pr_opened, commented)
    // Each repo has its own push/PR/comment gating chain.
    // TODO(#105): true multi-repo ship fan-out via fan_out() tool (R3); today this is
    // a per-repo UI rendering over the existing single-repo PR path.
    let mut ship_pushed = use_signal(|| false);
    let mut ship_pr_opened = use_signal(|| false);
    let mut ship_commented = use_signal(|| false);
    let mut ship_running = use_signal(|| false);
    let mut ship_all_running = use_signal(|| false);
    // The notice under each Ship control when the server refuses it on a client engagement
    // (#785). A refused Push branch also lets Open PR be clicked, so it explains itself too.
    let mut push_notice = use_signal(|| Option::<String>::None);
    let mut open_notice = use_signal(|| Option::<String>::None);
    let mut ship_all_notice = use_signal(|| Option::<String>::None);
    // The notice under Comment link (#814). Like Open PR, Comment link stays enabled on a client
    // engagement (no pull request can open there), so it explains itself too.
    let mut link_notice = use_signal(|| Option::<String>::None);

    // Fetch branches for the base-branch picker (reused from UowPrControl).
    let branches_res = {
        let sid = story_id.clone();
        use_resource(move || {
            let sid = sid.clone();
            let _dep = uow_refresh();
            async move { fetch_uow_branches(&sid).await }
        })
    };
    let branches = branches_res.read().clone().unwrap_or_default();

    let _ = oversight; // established for routine reuse; routing used in future PR

    // ── Done state: read-only + archived ─────────────────────────────────────────
    if development_finished() {
        return rsx! {
            div { class: "uow-phase-body uow-phase-finished",
                div { class: "uow-phase-finished-header",
                    span { class: "uow-phase-finished-label", "Development (done)" }
                    button {
                        class: "btn-secondary",
                        onclick: move |_| development_finished.set(false),
                        "Reopen Development"
                    }
                }
                p { class: "section-hint", "(Development archived — reopen to resume work)" }

                // Read-only branch display in done state
                if let Some(ref branch) = branch_name {
                    div { class: "uow-dev-section",
                        p { class: "uow-dev-section-h", "Branch" }
                        span { class: "uow-branch-val", "{branch}" }
                    }
                }

                // Read-only gate provenance / Layer-2 results in done state
                if let Some(ref l2) = layer2_results {
                    div { class: "uow-dev-section",
                        p { class: "uow-dev-section-h", "Layer-2 results" }
                        p { class: "section-hint", "{l2}" }
                    }
                }

                UowPanel { story_id: story_id.clone(), uow_refresh }
            }
        };
    }

    // ── Contract boundary block ───────────────────────────────────────────────────
    // When the story's work crosses a contract boundary and no contract has been settled
    // in Investigation & Refinement, show a block instead of the Begin Development button.
    // This mirrors the orchestrator's refuse-and-push-back behavior (R3.g / §5.1). Both
    // flags are derived from the persisted UoW investigation state above (#105); the
    // orchestrator remains the true run-time enforcer (B2/B3).
    let show_contract_block = crosses_contract_boundary() && !has_contract();

    rsx! {
        div { class: "uow-phase-body",

            // ── §1: Contract boundary guard ─────────────────────────────────────
            if show_contract_block {
                div { class: "uow-dev-section uow-contract-block",
                    p { class: "uow-dev-section-h", "Contract required before Development" }
                    p { class: "section-hint",
                        "This story's work crosses a shared interface boundary (an API and its caller, \
                         a service and its consumer, or a shared schema and its users). The orchestrator \
                         requires a settled contract artifact in Investigation & Refinement before \
                         Development can begin. Switch to the Investigation & Refinement tab to settle it."
                    }
                    // The backend enforcer already exists: the orchestrator refuses to start
                    // the dev run when the boundary is crossed and no contract exists (R3.g,
                    // `ensure_development_gate`). This block is a UX hint mirroring that gate.
                    p { class: "section-hint",
                        "UI-level guard only; the orchestrator enforces this contract gate at run time."
                    }
                }
            }

            // ── §2: Begin Development — always available (§5.1), contract block applied above
            // The one precondition is the contract gate; if that doesn't apply we always
            // show the development run control regardless of whether Intake / Investigation
            // have run. No lifecycle-stage gating here — the architect says "go" and the
            // orchestrator enforces the contract/Layer-1 rules at run time.
            if !show_contract_block {
                div { class: "uow-step-control",
                    p { class: "uow-step-h", "Development" }
                    div { class: "uow-tier-grid",
                        div { class: "uow-tier-field",
                            span { class: "uow-field-label", "Strongest" }
                            ModelSelect { models: models.clone(), selected: dev_strongest }
                        }
                        div { class: "uow-tier-field",
                            span { class: "uow-field-label", "Balanced" }
                            ModelSelect { models: models.clone(), selected: dev_balanced }
                        }
                        div { class: "uow-tier-field",
                            span { class: "uow-field-label", "Fast" }
                            ModelSelect { models: models.clone(), selected: dev_fast }
                        }
                    }
                    p { class: "section-hint", "The strongest tier orchestrates and delegates simpler work to the balanced and fast tiers." }
                    // One-time bootstrap escape hatch (default OFF, per-run). Skips ONLY
                    // layer-2; the security gate (layer 1) still applies.
                    label { class: "uow-bootstrap-toggle",
                        input {
                            r#type: "checkbox",
                            checked: bootstrap_skip_layer2(),
                            onchange: move |e| bootstrap_skip_layer2.set(e.checked()),
                        }
                        span { class: "uow-bootstrap-text",
                            span { class: "uow-bootstrap-label", "Bootstrap run — skip layer-2 checks" }
                            span { class: "uow-bootstrap-hint",
                                "For the run that installs the linters/checkers layer-2 needs. The security gate (layer 1) still applies. Turn off afterward."
                            }
                        }
                    }
                    div { class: "run-control-row",
                        button {
                            class: "btn-run",
                            disabled: dev_starting(),
                            onclick: move |_| {
                                if dev_starting() { return; }
                                let sid = story_id_dev.clone();
                                let tm = TierMapView {
                                    strongest: dev_strongest(),
                                    balanced: vec![dev_balanced()],
                                    fast: vec![dev_fast()],
                                    vision: vec![],
                                };
                                let skip_l2 = bootstrap_skip_layer2();
                                let toasts = toasts;
                                let mut uows_refresh = uows_refresh;
                                dev_starting.set(true);
                                spawn(async move {
                                    let _guard = crate::loading::LoadingGuard::new();
                                    match start_dev_run(&app_folder(), &sid, &tm, skip_l2).await {
                                        StartRunOutcome::Started(rid) => {
                                            // BUG C: the server transitions DecisionsApproved →
                                            // Development immediately, so bump the LEFT-NAV list
                                            // refresh right away too (mirrors the detail-view
                                            // `uow_refresh` this run already drives via the poll).
                                            uows_refresh += 1;
                                            poll_run_to_done(rid, active_run, uow_refresh, Some(toasts)).await
                                        }
                                        StartRunOutcome::Blocked(reason)
                                        | StartRunOutcome::Refused(reason) => crate::toast::push_toast(
                                            toasts,
                                            crate::toast::ToastKind::Warning,
                                            reason,
                                        ),
                                        StartRunOutcome::Failed => crate::toast::push_toast(
                                            toasts,
                                            crate::toast::ToastKind::Warning,
                                            "Could not start the governed development run.".to_string(),
                                        ),
                                    }
                                    dev_starting.set(false);
                                });
                            },
                            if dev_starting() { "Starting…" } else { "\u{25b6} Begin Development" }
                        }
                    }
                }
            }

            // ── §3: Agent activity for the active run ────────────────────────────
            {
                let rid = match active_run() {
                    Some(ref r) => r.id.clone(),
                    None => String::new(),
                };
                rsx! { crate::agent_activity::AgentActivity { run_id: rid } }
            }

            // ── §4: Clarifications pause (awaiting_clarification state) ──────────
            // When the orchestrator asks for clarification the run parks; answering resumes it.
            // Reuses the Investigation ClarifyQuestion pattern verbatim (same component).
            {
                let clars = open_clars_res.read().clone().unwrap_or_default();
                if clars.is_empty() {
                    rsx! {}
                } else {
                    rsx! {
                        div { class: "uow-dev-section",
                            p { class: "uow-dev-section-h", "Clarifications (run paused)" }
                            p { class: "section-hint",
                                "The development agent is waiting for your input. Answer each question to resume the run."
                            }
                            for clar in clars.iter() {
                                {
                                    rsx! {
                                        div { key: "{clar.id}", class: "authoring-clarify",
                                            ClarifyQuestion {
                                                clar: clar.clone(),
                                                on_answered: move |_| {
                                                    clarify_refresh += 1;
                                                },
                                            }
                                        }
                                    }
                                }
                            }
                            // Chat back during a clarification pause — scoped to this UoW + repo.
                            // TODO(#105): persist to UoW development transcript and call
                            // the dev-agent clarification-chat endpoint.
                            div { class: "uow-agent-chat",
                                p { class: "uow-dev-section-h", "Chat back (development scope)" }
                                for (i , (role , text)) in dev_chat_messages().into_iter().enumerate() {
                                    {
                                        let role_cls = if role == "user" { "user" } else { "assistant" };
                                        rsx! {
                                            div { key: "{i}", class: "uow-agent-chat-turn {role_cls}",
                                                span { class: "uow-agent-chat-role", "{role}" }
                                                p { class: "uow-agent-chat-text", "{text}" }
                                            }
                                        }
                                    }
                                }
                                div { class: "uow-agent-chat-input-row",
                                    textarea {
                                        rows: "3",
                                        placeholder: "Add context for the development agent…",
                                        value: "{dev_chat_input}",
                                        disabled: dev_chat_sending(),
                                        oninput: move |e| dev_chat_input.set(e.value()),
                                    }
                                    button {
                                        class: "btn-run",
                                        disabled: dev_chat_sending() || dev_chat_input().trim().is_empty(),
                                        onclick: {
                                            let sid = story_id.clone();
                                            move |_| {
                                            let sid = sid.clone();
                                            let msg = dev_chat_input().trim().to_string();
                                            if msg.is_empty() { return; }
                                            let model = dev_balanced();
                                            let toasts = toasts;
                                            // History = the transcript BEFORE this new message.
                                            let history = phase_history_from_messages(&dev_chat_messages());
                                            dev_chat_sending.set(true);
                                            let mut msgs = dev_chat_messages();
                                            msgs.push(("user".to_string(), msg.clone()));
                                            dev_chat_messages.set(msgs);
                                            spawn(async move {
                                                // Hold the global loading indicator for the async span
                                                // (Bombe invariant): a real LLM call is in flight.
                                                let _guard = crate::loading::LoadingGuard::new();
                                                // Persist the user turn to the UoW development transcript (#105).
                                                let _ = append_development_chat(&sid, "user", &msg).await;
                                                // Ground the dev agent in the story's approved decisions
                                                // (the decisions the run is bound to build under).
                                                let decisions = fetch_investigation_review(&sid)
                                                    .await
                                                    .map(|r| approved_decision_lines(&r))
                                                    .unwrap_or_default();
                                                let system = development_chat_system_prompt(&sid, &decisions);
                                                match phase_chat_turn(&app_folder(), &msg, &model, &system, history).await {
                                                    Ok(reply) => {
                                                        // Persist the REAL AI turn so the chat round-trips.
                                                        let _ = append_development_chat(&sid, "agent", &reply).await;
                                                        let mut msgs = dev_chat_messages();
                                                        msgs.push(("assistant".to_string(), reply));
                                                        dev_chat_messages.set(msgs);
                                                        // Clear the input only on success.
                                                        dev_chat_input.set(String::new());
                                                    }
                                                    Err(e) => {
                                                        let mut msgs = dev_chat_messages();
                                                        msgs.pop();
                                                        dev_chat_messages.set(msgs);
                                                        crate::toast::push_toast(
                                                            toasts,
                                                            crate::toast::ToastKind::Error,
                                                            format!("Development chat failed: {e}"),
                                                        );
                                                    }
                                                }
                                                dev_chat_sending.set(false);
                                            });
                                            }
                                        },
                                        if dev_chat_sending() { "Sending…" } else { "Send" }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // ── §5: Branch name + agent output (go test the branch) ─────────────
            div { class: "uow-dev-section",
                p { class: "uow-dev-section-h", "Branch" }
                if let Some(ref branch) = branch_name {
                    div { class: "uow-branch-row",
                        span { class: "uow-branch-val", "{branch}" }
                        p { class: "section-hint", "Check out this branch and test the changes." }
                    }
                } else {
                    p { class: "section-hint", "No branch yet — start a development run to create one." }
                }
            }

            // ── §6: Bug-fix loop ─────────────────────────────────────────────────
            // Free-text bug report → a gated re-run on the same branch (re-runnable dev).
            // Uses the existing development run path (same gate as the initial dev run).
            div { class: "uow-dev-section",
                p { class: "uow-dev-section-h", "Bug-fix loop" }
                p { class: "section-hint",
                    "Found a bug? Describe it here and a gated agent will attempt the fix on the same branch."
                }
                if !has_branch {
                    p { class: "section-hint", "Requires a branch — run development first." }
                } else {
                    textarea {
                        class: "intake-context-input",
                        rows: "4",
                        placeholder: "Describe the bug — what you expected vs. what happened, steps to reproduce…",
                        value: "{bug_report}",
                        disabled: bug_fix_running(),
                        oninput: move |e| bug_report.set(e.value()),
                    }
                    div { class: "run-control-row",
                        button {
                            class: "btn-run",
                            disabled: bug_fix_running() || bug_report().trim().is_empty(),
                            onclick: {
                                let sid = story_id.clone();
                                let tm = TierMapView {
                                    strongest: dev_strongest(),
                                    balanced: vec![dev_balanced()],
                                    fast: vec![dev_fast()],
                                    vision: vec![],
                                };
                                move |_| {
                                    let sid = sid.clone();
                                    let tm = tm.clone();
                                    let report = bug_report().trim().to_string();
                                    if report.is_empty() { return; }
                                    let toasts = toasts;
                                    bug_fix_running.set(true);
                                    spawn(async move {
                                        let _guard = crate::loading::LoadingGuard::new();
                                        // Persist the bug report onto the UoW development transcript
                                        // so the agent actually receives it before the gated re-run
                                        // on the same branch. Without this the report is dropped.
                                        if !append_development_chat(&sid, "user", &report).await {
                                            crate::toast::push_toast(
                                                toasts,
                                                crate::toast::ToastKind::Warning,
                                                "Could not save the bug report; run not started.".to_string(),
                                            );
                                            bug_fix_running.set(false);
                                            return;
                                        }
                                        bug_report.set(String::new());
                                        match start_dev_run(&app_folder(), &sid, &tm, false).await {
                                            StartRunOutcome::Started(rid) => {
                                                poll_run_to_done(rid, active_run, uow_refresh, Some(toasts)).await;
                                            }
                                            StartRunOutcome::Blocked(reason)
                                            | StartRunOutcome::Refused(reason) => crate::toast::push_toast(
                                                toasts,
                                                crate::toast::ToastKind::Warning,
                                                reason,
                                            ),
                                            StartRunOutcome::Failed => crate::toast::push_toast(
                                                toasts,
                                                crate::toast::ToastKind::Warning,
                                                "Could not start the bug-fix run.".to_string(),
                                            ),
                                        }
                                        bug_fix_running.set(false);
                                    });
                                }
                            },
                            if bug_fix_running() { "Running bug-fix…" } else { "▶ Run bug-fix (gated)" }
                        }
                    }
                    p { class: "section-hint",
                        "Gated re-run on the same branch. The Layer-1 security gate and Layer-2 mechanical bounce both apply."
                    }
                }
            }

            // ── §7: Layer-2 results (automatic — no button) ─────────────────────
            // Layer-2 runs automatically at the end of every dev cycle and bounces failures
            // back to the agent. We display the last known results from gate provenance.
            // TODO(#105): fetch live Layer-2 bounce results from the run provenance endpoint;
            // today we read the frozen gate provenance stamped on the UoW after the run.
            div { class: "uow-dev-section",
                p { class: "uow-dev-section-h", "Layer-2 results (automatic)" }
                if let Some(ref l2) = layer2_results {
                    p { class: "section-hint", "{l2}" }
                    p { class: "section-hint",
                        "Layer-2 runs automatically at the end of the dev cycle. Failures bounce back to the agent to fix."
                    }
                } else {
                    p { class: "section-hint",
                        "No Layer-2 results yet. Results appear here after the first development run completes."
                    }
                }
                // TODO(#105): integrate live Layer-2 bounce stream and Layer-3 opt-in agentic
                // code reviewer (R7); both run with / parallel to Layer-2.
            }

            // ── Layer-3 reviewer findings (gap 4): rendered only when the unit has some ───
            super::review_findings::ReviewFindingsSection { story_id: story_id.clone(), findings: review_findings, uow_refresh }

            // ── Inspection findings this unit closes (gap 6): rendered only for such a unit ───
            if let Some(source) = findings_source {
                super::remediation::FindingsSourceSection { source, retests: findings_retests, repo: findings_repo, story_id: story_id.clone(), project_id: findings_project, uow_refresh }
            }

            // ── §8: Ship panel (§5.7) — per in-scope repo ───────────────────────
            // One Ship row per in-scope repo. The fan-out guarantees each repo's branch
            // is already coherent before this point (fleet doc R3.e-f).
            // TODO(#105): true multi-repo fan-out via fan_out() tool (R3);
            // today the per-repo rows share the existing single-repo PR path.
            div { class: "uow-dev-section",
                p { class: "uow-dev-section-h", "Ship" }
                p { class: "section-hint",
                    "Push the branch, open a PR, and link it on the story — per in-scope repo."
                }

                // Base-branch picker (shared across all repos for now)
                div { class: "run-control-row",
                    span { class: "uow-field-label", "Base branch" }
                    select {
                        class: "uow-branch-select",
                        value: "{ship_base_branch}",
                        onchange: move |e| ship_base_branch.set(e.value()),
                        option { value: "", selected: ship_base_branch().is_empty(), "Default branch" }
                        if !branches.local.is_empty() {
                            optgroup { label: "Local",
                                for b in branches.local.iter() {
                                    option { key: "ship-local:{b}", value: "{b}", "{b}" }
                                }
                            }
                        }
                        if !branches.origin.is_empty() {
                            optgroup { label: "Origin",
                                for b in branches.origin.iter() {
                                    option { key: "ship-origin:{b}", value: "{b}", "{b}" }
                                }
                            }
                        }
                    }
                }

                if !has_branch {
                    p { class: "section-hint", "No branch yet — run development first before shipping." }
                } else if in_scope_repos.is_empty() {
                    p { class: "section-hint", "No repos in scope. Select repos at Intake to enable Ship." }
                } else {
                    // One Ship row per in-scope repo
                    // TODO(#105): each repo should have its own push/PR/comment state once
                    // true multi-repo fan-out (R3) gives each repo its own branch.
                    for repo in in_scope_repos.iter() {
                        {
                            let repo = repo.clone();
                            let sid_push = story_id.clone();
                            let sid_pr = story_id.clone();
                            let sid_comment = story_id.clone();
                            rsx! {
                                div { key: "{repo}", class: "uow-ship-row",
                                    span { class: "uow-ship-repo", "{repo}" }
                                    div { class: "run-control-row",
                                        // Push branch (always enabled when has_branch)
                                        div { class: "delivery-control",
                                        button {
                                            class: "btn-run",
                                            "data-control": crate::delivery_notice::CTRL_PUSH_BRANCH,
                                            disabled: ship_running(),
                                            onclick: {
                                                let sid = sid_push.clone();
                                                let base = ship_base_branch();
                                                move |_| {
                                                    let sid = sid.clone();
                                                    let base = base.clone();
                                                    let toasts = toasts;
                                                    ship_running.set(true);
                                                    push_notice.set(None);
                                                    spawn(async move {
                                                        // Push is implicit in open_uow_pr (server pushes before opening).
                                                        // TODO(#105): expose a separate push-only endpoint per repo.
                                                        match open_uow_pr(&app_folder(), &sid, &base).await {
                                                            OpenPrOutcome::Opened(n, url) => {
                                                                crate::toast::push_toast(
                                                                    toasts,
                                                                    crate::toast::ToastKind::Info,
                                                                    format!("Pushed and opened PR #{n}: {url}"),
                                                                );
                                                                ship_pushed.set(true);
                                                                ship_pr_opened.set(true);
                                                                uow_refresh += 1;
                                                            }
                                                            OpenPrOutcome::Blocked(reason) => crate::toast::push_toast(
                                                                toasts, crate::toast::ToastKind::Warning, reason,
                                                            ),
                                                            OpenPrOutcome::Refused(notice) => push_notice.set(Some(notice)),
                                                            OpenPrOutcome::Failed => crate::toast::push_toast(
                                                                toasts,
                                                                crate::toast::ToastKind::Warning,
                                                                "Could not push / open PR.".to_string(),
                                                            ),
                                                        }
                                                        ship_running.set(false);
                                                    });
                                                }
                                            },
                                            if ship_running() { "Pushing…" } else { "Push branch" }
                                        }
                                        if let Some(notice) = push_notice() {
                                            crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_PUSH_BRANCH.to_string() }
                                        }
                                        }

                                        // Open PR: gated on Push having completed. On a client engagement a push never
                                        // completes (#785), so the control stays enabled and explains itself.
                                        div { class: "delivery-control",
                                        button {
                                            class: "btn-run",
                                            "data-control": crate::delivery_notice::CTRL_OPEN_PR_STEP,
                                            disabled: !(ship_pushed() || client_engagement || push_notice().is_some()) || ship_running(),
                                            onclick: {
                                                let sid = sid_pr.clone();
                                                let base = ship_base_branch();
                                                move |_| {
                                                    let sid = sid.clone();
                                                    let base = base.clone();
                                                    let toasts = toasts;
                                                    ship_running.set(true);
                                                    open_notice.set(None);
                                                    spawn(async move {
                                                        match open_uow_pr(&app_folder(), &sid, &base).await {
                                                            OpenPrOutcome::Opened(n, url) => {
                                                                crate::toast::push_toast(
                                                                    toasts,
                                                                    crate::toast::ToastKind::Info,
                                                                    format!("Opened PR #{n}: {url}"),
                                                                );
                                                                ship_pr_opened.set(true);
                                                                uow_refresh += 1;
                                                            }
                                                            OpenPrOutcome::Blocked(reason) => crate::toast::push_toast(
                                                                toasts, crate::toast::ToastKind::Warning, reason,
                                                            ),
                                                            OpenPrOutcome::Refused(notice) => open_notice.set(Some(notice)),
                                                            OpenPrOutcome::Failed => crate::toast::push_toast(
                                                                toasts,
                                                                crate::toast::ToastKind::Warning,
                                                                "Could not open PR.".to_string(),
                                                            ),
                                                        }
                                                        ship_running.set(false);
                                                    });
                                                }
                                            },
                                            "Open PR"
                                        }
                                        if let Some(notice) = open_notice() {
                                            crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_OPEN_PR_STEP.to_string() }
                                        }
                                        }

                                        // Comment link on story: gated on PR having been opened, except
                                        // on a client engagement, where it stays enabled to explain
                                        // itself (#814).
                                        div { class: "delivery-control",
                                        button {
                                            class: "btn-secondary",
                                            "data-control": crate::delivery_notice::CTRL_COMMENT_LINK,
                                            disabled: !(ship_pr_opened() || client_engagement || link_notice().is_some()) || ship_running(),
                                            onclick: {
                                                let sid = sid_comment.clone();
                                                move |_| {
                                                    let sid = sid.clone();
                                                    let toasts = toasts;
                                                    ship_running.set(true);
                                                    link_notice.set(None);
                                                    spawn(async move {
                                                        // Post a comment on the story's work item linking the PR.
                                                        // TODO(#105): fetch the PR url from the UoW's pr info to
                                                        // include in the comment body.
                                                        let body = "Development complete — see the pull request for the changes.".to_string();
                                                        // We post the comment on the PR itself (the work item comment
                                                        // path is analogous; both go through the tracker adapter).
                                                        match comment_on_uow_pr(&app_folder(), &sid, &body).await {
                                                            Delivery::Done(_url) => {
                                                                crate::toast::push_toast(
                                                                    toasts,
                                                                    crate::toast::ToastKind::Info,
                                                                    "Comment posted linking the PR.".to_string(),
                                                                );
                                                                ship_commented.set(true);
                                                            }
                                                            // The notice under the button (#814).
                                                            Delivery::Refused(notice) => link_notice.set(Some(notice)),
                                                            Delivery::Failed => crate::toast::push_toast(
                                                                toasts,
                                                                crate::toast::ToastKind::Warning,
                                                                "Could not post the link comment.".to_string(),
                                                            ),
                                                        }
                                                        ship_running.set(false);
                                                    });
                                                }
                                            },
                                            "Comment link"
                                        }
                                        if let Some(notice) = link_notice() {
                                            crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_COMMENT_LINK.to_string() }
                                        }
                                        }
                                    }

                                    // Inline ship-step state display
                                    div { class: "uow-ship-status",
                                        if ship_pushed() {
                                            span { class: "uow-ship-step done", "pushed \u{2713}" }
                                        }
                                        if ship_pr_opened() {
                                            span { class: "uow-ship-step done", "PR \u{2713}" }
                                        }
                                        if ship_commented() {
                                            span { class: "uow-ship-step done", "commented \u{2713}" }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Ship all repos chain button — runs push → open-PR → comment in sequence
                    // for all in-scope repos, halting on first failure.
                    // TODO(#105): true multi-repo Ship all via fan_out(); today this is a
                    // sequential single-repo chain (the per-repo rows share one backend path).
                    div { class: "uow-ship-all-row delivery-control",
                        button {
                            class: "btn-run",
                            "data-control": crate::delivery_notice::CTRL_SHIP_ALL,
                            disabled: ship_all_running() || !has_branch,
                            onclick: {
                                let sid = story_id.clone();
                                move |_| {
                                    let sid = sid.clone();
                                    let base = ship_base_branch();
                                    let toasts = toasts;
                                    ship_all_running.set(true);
                                    ship_all_notice.set(None);
                                    spawn(async move {
                                        // TODO(#105): true multi-repo fan_out(); today we run the
                                        // single-repo path sequentially as a placeholder.
                                        let push_result = open_uow_pr(&app_folder(), &sid, &base).await;
                                        match push_result {
                                            OpenPrOutcome::Opened(n, url) => {
                                                ship_pushed.set(true);
                                                ship_pr_opened.set(true);
                                                uow_refresh += 1;
                                                // Post the link comment.
                                                let body = format!("Development complete — PR #{n}: {url}");
                                                match comment_on_uow_pr(&app_folder(), &sid, &body).await {
                                                    Delivery::Done(_) => {
                                                        ship_commented.set(true);
                                                        crate::toast::push_toast(
                                                            toasts,
                                                            crate::toast::ToastKind::Info,
                                                            format!("Ship complete — pushed, PR #{n}, commented."),
                                                        );
                                                    }
                                                    // The pull request opened but its comment was
                                                    // refused: the notice under Ship all (#814).
                                                    Delivery::Refused(notice) => ship_all_notice.set(Some(notice)),
                                                    Delivery::Failed => crate::toast::push_toast(
                                                        toasts,
                                                        crate::toast::ToastKind::Warning,
                                                        "Push + PR opened, but comment failed.".to_string(),
                                                    ),
                                                }
                                            }
                                            OpenPrOutcome::Blocked(reason) => crate::toast::push_toast(
                                                toasts, crate::toast::ToastKind::Warning, reason,
                                            ),
                                            OpenPrOutcome::Refused(notice) => ship_all_notice.set(Some(notice)),
                                            OpenPrOutcome::Failed => crate::toast::push_toast(
                                                toasts,
                                                crate::toast::ToastKind::Warning,
                                                "Ship all failed at push/PR step.".to_string(),
                                            ),
                                        }
                                        ship_all_running.set(false);
                                    });
                                }
                            },
                            if ship_all_running() {
                                "Shipping\u{2026}"
                            } else {
                                "Ship all repos \u{2192}"
                            }
                        }
                        if let Some(notice) = ship_all_notice() {
                            crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_SHIP_ALL.to_string() }
                        }
                        p { class: "section-hint",
                            "Chains push \u{2192} open PR \u{2192} comment for all in-scope repos. Halts on first failure. TODO(#105): true multi-repo fan-out."
                        }
                    }
                }
            }

            // ── UoW panel (history / provenance / sign-off) ──────────────────────
            UowPanel { story_id: story_id.clone(), uow_refresh }

            // ── Live run panel ───────────────────────────────────────────────────
            if let Some(r) = active_run() {
                LiveRunPanel { run: r, uow_refresh }
            }

            // ── PR lifecycle panel (reused existing control) ──────────────────────
            UowPrControl {
                story_id: story_id.clone(),
                has_branch,
                uow_refresh,
                models: models.clone(),
            }

            // ── Finish Development / Mark Done ────────────────────────────────────
            div { class: "uow-phase-finish-row",
                button {
                    class: "btn-secondary",
                    onclick: move |_| development_finished.set(true),
                    "Mark Done (archive)"
                }
                p { class: "section-hint",
                    "Marks this UoW done and archives it (read-only). The UoW is never deleted — deletion is a separate, explicit act."
                }
            }
        }
    }
}
