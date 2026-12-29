//! The Update-branch and PR controls for a UoW.

use super::*;
use crate::cockpit::long_text::{LongList, LongText, RuleWords};
use crate::delivery_notice::Delivery;

/// "Update branch" control (the GitHub PR "Update branch" pattern, gated).
///
/// Merges a user-selected SOURCE branch (local or origin) INTO this UoW's working
/// branch. A searchable combobox (`<input>` + `<datalist>`) is populated from
/// `POST /api/uow/:story_id/branches`; the user can type to filter the branch list.
/// Branch values carry an `origin:` prefix for origin branches so the handler knows
/// the source kind. The "▶ Update branch" button POSTs to
/// `POST /api/uow/:story_id/update-branch`, then drives `AgentActivity` on the
/// returned run and refreshes the UoW when the run completes.
///
/// A clean merge commits server-side; a conflict is resolved by ONE gated agent (the
/// gate is preserved end to end). A server 4xx (e.g. no branch yet, repo not resolved
/// locally) raises a toast carrying the server's reason. Owns its OWN active-run signal
/// so it doesn't collide with the lifecycle run control.
///
/// `repo_label` is displayed as the target-repo heading so it's clear which repo's
/// branch is being updated when multiple in-scope repos are rendered.
#[component]
pub(in crate::cockpit) fn UowUpdateBranchControl(
    story_id: String,
    uow_refresh: Signal<u32>,
    models: Option<AuditModelsResp>,
    /// Owner/repo string shown in the heading so the user knows which repo this row targets.
    repo_label: String,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();

    // The mergeable branches, fetched once per UoW (and after a refresh tick).
    let branches_res = {
        let sid = story_id.clone();
        use_resource(move || {
            let sid = sid.clone();
            let _dep = uow_refresh();
            async move { fetch_uow_branches(&sid).await }
        })
    };
    let branches = branches_res.read().clone().unwrap_or_default();

    // Build a flat option list for the datalist: local branches bare, origin branches
    // with an `origin:` prefix so the submit handler can decode the source kind.
    let all_options: Vec<(String, String)> = {
        let mut opts = Vec::new();
        for b in &branches.local {
            opts.push((b.clone(), b.clone()));
        }
        for b in &branches.origin {
            opts.push((format!("origin:{b}"), format!("origin/{b}")));
        }
        opts
    };

    // The combobox input text (what the user typed / selected).
    // We store the raw option VALUE (with the `origin:` prefix when applicable) so the
    // submit handler can decode the source kind without an extra lookup.
    let mut input_text = use_signal(String::new);
    // The conflict-resolution agent's model (default = project strongest, editable).
    let model = use_signal(String::new);
    // Its own active run + busy flag (independent of the lifecycle run control).
    let active_run = use_signal(|| Option::<RunView>::None);
    let mut updating = use_signal(|| false);
    // The notice under Update branch when a client engagement refuses it (#913).
    let mut update_notice = use_signal(|| Option::<String>::None);

    let has_branches = !all_options.is_empty();
    // A stable datalist id derived from the story_id + repo_label to avoid collisions
    // when multiple per-repo rows are rendered on the same page.
    let datalist_id = format!(
        "ub-branches-{}-{}",
        story_id.replace(['/', '#', ' '], "-"),
        repo_label.replace(['/', '#', ' '], "-"),
    );

    rsx! {
        div { class: "uow-step-control uow-update-branch",
            div { class: "uow-update-branch-repo-header",
                p { class: "uow-step-h", "Update branch" }
                span { class: "uow-update-branch-repo-label", "Pulling into " strong { "{repo_label}" } }
            }
            p { class: "section-hint",
                "Merge a branch INTO this UoW's branch (GitHub's \"Update branch\"). "
                "A clean merge commits directly; AI resolves conflicts if any."
            }
            if has_branches {
                div { class: "run-control-row",
                    // Searchable combobox: native <input list="..."> + <datalist>.
                    // The user types to filter; selecting a suggestion sets the raw value
                    // (with `origin:` prefix for remote branches).
                    div { class: "uow-branch-combobox",
                        input {
                            class: "uow-branch-input",
                            "data-control": crate::run_hold_notice::CTRL_UPDATE_BRANCH_INPUT,
                            r#type: "text",
                            list: "{datalist_id}",
                            placeholder: "Search or choose a branch…",
                            value: "{input_text}",
                            oninput: move |e| input_text.set(e.value()),
                        }
                        datalist { id: "{datalist_id}",
                            for (val, label) in all_options.iter() {
                                option { key: "{val}", value: "{val}", "{label}" }
                            }
                        }
                    }
                    ModelSelect { models: models.clone(), selected: model }
                    div { class: "delivery-control",
                    button {
                        class: "btn-run",
                        "data-control": crate::run_hold_notice::CTRL_UPDATE_BRANCH,
                        disabled: updating() || input_text().trim().is_empty(),
                        onclick: move |_| {
                            let raw = input_text().trim().to_string();
                            if raw.is_empty() {
                                return;
                            }
                            // Decode the source kind from the value's `origin:` prefix.
                            let (source, branch) = match raw.strip_prefix("origin:") {
                                Some(b) => ("origin".to_string(), b.to_string()),
                                None => ("local".to_string(), raw.clone()),
                            };
                            let sid = story_id.clone();
                            let md = model();
                            updating.set(true);
                            update_notice.set(None);
                            spawn(async move {
                                let _guard = crate::loading::LoadingGuard::new();
                                match start_update_branch_run(&app_folder(), &sid, &branch, &source, &md).await {
                                    StartRunOutcome::Started(rid) => {
                                        poll_run_to_done(rid, active_run, uow_refresh, None).await;
                                    }
                                    StartRunOutcome::Blocked(reason) => crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Warning,
                                        reason,
                                    ),
                                    StartRunOutcome::Refused(notice) => update_notice.set(Some(notice)),
                                    StartRunOutcome::Failed => crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Warning,
                                        "Could not start the update-branch run.".to_string(),
                                    ),
                                }
                                updating.set(false);
                            });
                        },
                        if updating() { "Updating…" } else { "▶ Update branch" }
                    }
                    if let Some(notice) = update_notice() {
                        crate::run_hold_notice::RunHoldNotice { notice, control: crate::run_hold_notice::CTRL_UPDATE_BRANCH.to_string() }
                    }
                    }
                }
                // The gated run's live activity (conflict-resolution agent), when running.
                {
                    let rid = match active_run() {
                        Some(ref r) => r.id.clone(),
                        None => String::new(),
                    };
                    rsx! { crate::agent_activity::AgentActivity { run_id: rid } }
                }
            } else {
                p { class: "section-hint",
                    "No branches available — the repo must be cloned locally (set its path in the Rules view)."
                }
            }
        }
    }
}

/// The per-UoW PR lifecycle panel (Decision 2). Gated on the UoW having a branch.
///
/// - **Push & open PR** with a target/base-branch picker (populated from the same
///   `/branches` endpoint the update-branch picker uses). Shows the stored PR number +
///   link once known.
/// - **Pull PR info** → renders the PR state + CI checks (pass/fail/pending + failing
///   names) + comments.
/// - **Resolve with agent** → fires the GATED resolve run; its activity surfaces via the
///   reused `AgentActivity` (the gate is preserved end to end, same as the dev run).
/// - **Add comment** → posts a comment on the PR.
///
/// `has_branch` gates the whole panel: a UoW with no branch yet has nothing to PR.
#[component]
pub(in crate::cockpit) fn UowPrControl(
    story_id: String,
    has_branch: bool,
    mut uow_refresh: Signal<u32>,
    models: Option<AuditModelsResp>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();

    // Per-action owned clones of the story id: each onclick closure moves its own copy
    // (a `String` is not `Copy`, so the captures can't share one binding).
    let sid_open = story_id.clone();
    let sid_pull = story_id.clone();
    let sid_resolve = story_id.clone();
    let sid_comment = story_id.clone();

    // The base-branch picker reuses the mergeable-branches endpoint (local + origin).
    let branches_res = {
        let sid = story_id.clone();
        use_resource(move || {
            let sid = sid.clone();
            let _dep = uow_refresh();
            async move { fetch_uow_branches(&sid).await }
        })
    };
    let branches = branches_res.read().clone().unwrap_or_default();

    // The selected base branch for opening the PR (empty → server default branch).
    let mut base_branch = use_signal(String::new);
    // The pulled PR info (None until "Pull PR info" runs).
    let mut pr_info = use_signal(|| Option::<PrInfoResult>::None);
    // Busy flags + the resolve run's own active-run signal.
    let mut opening = use_signal(|| false);
    // The notice under Push & open PR when the server refuses it on a client engagement (#785).
    let mut open_notice = use_signal(|| Option::<String>::None);
    let mut pulling = use_signal(|| false);
    let mut resolving = use_signal(|| false);
    // The notice under Resolve with agent when a client engagement refuses it (#913).
    let mut resolve_notice = use_signal(|| Option::<String>::None);
    let active_run = use_signal(|| Option::<RunView>::None);
    // The PR comment composer.
    let mut pr_comment = use_signal(String::new);
    let mut commenting = use_signal(|| false);
    // The delivery notice under Post PR comment (#814), cleared on the next click.
    let mut comment_notice = use_signal(|| Option::<String>::None);
    // The model for the gated resolve agent (default = project strongest, editable).
    let resolve_model = use_signal(String::new);

    if !has_branch {
        return rsx! {
            div { class: "uow-step-control uow-pr-panel",
                p { class: "uow-step-h", "Pull request" }
                p { class: "section-hint",
                    "This UoW has no branch yet — start development first, then open a PR for its branch."
                }
            }
        };
    }

    rsx! {
        div { class: "uow-step-control uow-pr-panel",
            p { class: "uow-step-h", "Pull request" }
            p { class: "section-hint",
                "Push this UoW's branch and open a PR, pull its state / CI / comments, resolve feedback with a gated agent, or comment."
            }

            // ── The stored PR (number + link), once known ──────────────────────
            {
                let info = pr_info.read().clone();
                match info.as_ref().and_then(|r| r.pr.clone()) {
                    Some(pr) => rsx! {
                        div { class: "uow-pr-head",
                            span { class: "uow-pr-num", "PR #{pr.number}" }
                            span { class: "uow-pr-state", "{pr.state}" }
                            span { class: "section-hint", "{pr.base_branch} ← {pr.head_branch}" }
                            if !pr.url.is_empty() {
                                a { class: "wi-detail-link", href: "{pr.url}", target: "_blank", "Open PR ↗" }
                            }
                        }
                    },
                    None => rsx! {},
                }
            }

            // ── Push & open PR (with a base-branch picker) ─────────────────────
            div { class: "run-control-row",
                select {
                    class: "uow-branch-select",
                    value: "{base_branch}",
                    onchange: move |e| base_branch.set(e.value()),
                    option { value: "", selected: base_branch().is_empty(), "Default branch" }
                    if !branches.local.is_empty() {
                        optgroup { label: "Local",
                            for b in branches.local.iter() {
                                option { key: "base-local:{b}", value: "{b}", "{b}" }
                            }
                        }
                    }
                    if !branches.origin.is_empty() {
                        optgroup { label: "Origin",
                            for b in branches.origin.iter() {
                                option { key: "base-origin:{b}", value: "{b}", "{b}" }
                            }
                        }
                    }
                }
                div { class: "delivery-control",
                button {
                    class: "btn-run",
                    "data-control": crate::delivery_notice::CTRL_OPEN_PR,
                    disabled: opening(),
                    onclick: move |_| {
                        let sid = sid_open.clone();
                        let base = base_branch();
                        opening.set(true);
                        open_notice.set(None);
                        spawn(async move {
                            match open_uow_pr(&app_folder(), &sid, &base).await {
                                OpenPrOutcome::Opened(n, url) => {
                                    crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Info,
                                        format!("Opened PR #{n}: {url}"),
                                    );
                                    uow_refresh += 1;
                                    // Pull fresh info so the head + link render immediately.
                                    if let Some(r) = Some(fetch_uow_pr(&sid).await) {
                                        pr_info.set(Some(r));
                                    }
                                }
                                OpenPrOutcome::Blocked(reason) => crate::toast::push_toast(
                                    toasts, crate::toast::ToastKind::Warning, reason,
                                ),
                                OpenPrOutcome::Refused(notice) => open_notice.set(Some(notice)),
                                OpenPrOutcome::Failed => crate::toast::push_toast(
                                    toasts,
                                    crate::toast::ToastKind::Warning,
                                    "Could not open the PR.".to_string(),
                                ),
                            }
                            opening.set(false);
                        });
                    },
                    if opening() { "Opening…" } else { "Push & open PR" }
                }
                if let Some(notice) = open_notice() {
                    crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_OPEN_PR.to_string() }
                }
                }
                button {
                    class: "btn-secondary",
                    disabled: pulling(),
                    onclick: move |_| {
                        let sid = sid_pull.clone();
                        pulling.set(true);
                        spawn(async move {
                            let r = fetch_uow_pr(&sid).await;
                            pr_info.set(Some(r));
                            pulling.set(false);
                        });
                    },
                    if pulling() { "Pulling…" } else { "Pull PR info" }
                }
            }

            // ── PR state + CI checks + comments ────────────────────────────────
            {
                let info = pr_info.read().clone();
                match info {
                    None => rsx! {},
                    Some(r) if r.pr.is_none() => rsx! {
                        p { class: "section-hint",
                            if r.message.is_empty() { "No PR for this UoW yet." } else { RuleWords { text: r.message.clone() } }
                        }
                    },
                    Some(r) => {
                        let checks = r.checks.clone().unwrap_or_default();
                        let no_checks = checks.passed == 0 && checks.failed == 0 && checks.pending == 0;
                        rsx! {
                            div { class: "uow-pr-checks",
                                if no_checks {
                                    span { class: "section-hint", "No CI checks reported." }
                                } else {
                                    span { class: "uow-pr-check pass", "✓ {checks.passed} passed" }
                                    span { class: "uow-pr-check fail", "✗ {checks.failed} failed" }
                                    span { class: "uow-pr-check pending", "● {checks.pending} pending" }
                                    if !checks.failing.is_empty() {
                                        span { class: "section-hint", "Failing: " LongList { items: checks.failing.clone() } }
                                    }
                                }
                            }
                            div { class: "uow-pr-comments",
                                if r.comments.is_empty() {
                                    p { class: "section-hint", "No comments." }
                                } else {
                                    for (i, c) in r.comments.iter().enumerate() {
                                        div { key: "pr-c-{i}", class: "wi-comment",
                                            span { class: "wi-comment-author",
                                                "{c.author}"
                                                if c.review { span { class: "section-hint", " · review" } }
                                            }
                                            span { class: "wi-comment-date", "{c.created_at}" }
                                            p { class: "wi-comment-body", LongText { text: c.body.clone() } }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // ── Resolve PR feedback with a gated agent ─────────────────────────
            div { class: "run-control-row",
                ModelSelect { models: models.clone(), selected: resolve_model }
                div { class: "delivery-control",
                button {
                    class: "btn-run",
                    "data-control": crate::run_hold_notice::CTRL_RESOLVE_PR,
                    disabled: resolving(),
                    onclick: move |_| {
                        let sid = sid_resolve.clone();
                        let md = resolve_model();
                        resolving.set(true);
                        resolve_notice.set(None);
                        spawn(async move {
                            let _guard = crate::loading::LoadingGuard::new();
                            match start_pr_resolve_run(&app_folder(), &sid, &md).await {
                                StartRunOutcome::Started(rid) => {
                                    poll_run_to_done(rid, active_run, uow_refresh, None).await;
                                }
                                StartRunOutcome::Blocked(reason) => crate::toast::push_toast(
                                    toasts, crate::toast::ToastKind::Warning, reason,
                                ),
                                StartRunOutcome::Refused(notice) => resolve_notice.set(Some(notice)),
                                StartRunOutcome::Failed => crate::toast::push_toast(
                                    toasts,
                                    crate::toast::ToastKind::Warning,
                                    "Could not start the PR-resolve run.".to_string(),
                                ),
                            }
                            resolving.set(false);
                        });
                    },
                    if resolving() { "Resolving…" } else { "▶ Resolve with agent (gated)" }
                }
                if let Some(notice) = resolve_notice() {
                    crate::run_hold_notice::RunHoldNotice { notice, control: crate::run_hold_notice::CTRL_RESOLVE_PR.to_string() }
                }
                }
            }
            p { class: "section-hint",
                "Feeds open review comments + failing check names to ONE governed agent (same gate as the dev run) to fix, commit, and push."
            }
            // The gated resolve run's live activity, when running.
            {
                let rid = match active_run() {
                    Some(ref r) => r.id.clone(),
                    None => String::new(),
                };
                rsx! { crate::agent_activity::AgentActivity { run_id: rid } }
            }

            // ── Add a comment to the PR ────────────────────────────────────────
            div { class: "uow-comment",
                p { class: "clarify-h", "Add comment to PR" }
                textarea {
                    class: "clarify-q",
                    "data-control": crate::delivery_notice::CTRL_PR_COMMENT_TEXT,
                    value: "{pr_comment}",
                    rows: "3",
                    placeholder: "Write a comment to post on the pull request…",
                    oninput: move |e| pr_comment.set(e.value()),
                }
                div { class: "delivery-control",
                button {
                    class: "btn-run",
                    "data-control": crate::delivery_notice::CTRL_POST_PR_COMMENT,
                    disabled: commenting(),
                    onclick: move |_| {
                        let sid = sid_comment.clone();
                        let body = pr_comment();
                        if body.trim().is_empty() {
                            return;
                        }
                        commenting.set(true);
                        comment_notice.set(None);
                        spawn(async move {
                            match comment_on_uow_pr(&app_folder(), &sid, &body).await {
                                Delivery::Done(_url) => {
                                    pr_comment.set(String::new());
                                    crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Info,
                                        "Comment posted to the PR.".to_string(),
                                    );
                                }
                                // Refused on a client engagement: the notice under the button,
                                // and the typed comment stays (#814).
                                Delivery::Refused(notice) => comment_notice.set(Some(notice)),
                                Delivery::Failed => crate::toast::push_toast(
                                    toasts,
                                    crate::toast::ToastKind::Warning,
                                    "Could not post the PR comment.".to_string(),
                                ),
                            }
                            commenting.set(false);
                        });
                    },
                    if commenting() { "Posting…" } else { "Post PR comment" }
                }
                if let Some(notice) = comment_notice() {
                    crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_POST_PR_COMMENT.to_string() }
                }
                }
            }
        }
    }
}
