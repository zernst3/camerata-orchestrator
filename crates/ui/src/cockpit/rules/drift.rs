use super::*;
use crate::cockpit::long_text::LongText;

/// One applied-rule drift entry from `GET /api/projects/:id/rule-drift`.
/// Reports a rule that is applied to the project but whose corpus version has
/// changed since it was adopted (corpus body updated after grounding/verification).
#[derive(Clone, PartialEq, serde::Deserialize)]
pub(in crate::cockpit) struct RuleDriftEntry {
    pub rule_id: String,
    #[serde(default)]
    pub title: String,
    /// The text of the directive as it was when the rule was adopted.
    #[serde(default)]
    pub applied_directive: String,
    /// The current corpus directive (the update the architect is being asked to review).
    #[serde(default)]
    pub corpus_directive: String,
    /// Repos in the project that currently have the stale directive.
    #[serde(default)]
    pub repos: Vec<String>,
    /// `true` when the stored baseline came from an older build and cannot be compared with the
    /// current corpus (the server sends `changed: null` for these). Nothing is known to have
    /// changed; the entry is there so the architect can re-baseline it.
    #[serde(default)]
    pub legacy_baseline: bool,
    /// The rule's `version` when it was accepted; `None` when unknown (accepted before rules
    /// carried a version).
    #[serde(default)]
    pub applied_version: Option<u32>,
    /// The rule's `version` in the corpus now; `None` when the rule was removed.
    #[serde(default)]
    pub current_version: Option<u32>,
}

/// `(real changes, legacy baselines)` in a drift list. The two are told apart because they mean
/// different things to the reader: a change is a fact, a legacy baseline is an unknown.
pub(in crate::cockpit) fn drift_counts(entries: &[RuleDriftEntry]) -> (usize, usize) {
    let legacy = entries.iter().filter(|e| e.legacy_baseline).count();
    (entries.len() - legacy, legacy)
}

/// The notice's headline for `changed` real changes and `legacy` unknown baselines. A legacy
/// baseline is never described as an update: the old fingerprint says nothing either way.
pub(in crate::cockpit) fn drift_notice_title(changed: usize, legacy: usize) -> String {
    match (changed, legacy) {
        (c, 0) => format!("{c} applied rule(s) have corpus updates"),
        (0, l) => format!("{l} applied rule(s) have an older baseline"),
        (c, l) => format!("{c} applied rule(s) have corpus updates, {l} have an older baseline"),
    }
}

/// The notice's explanatory line, covering only what is actually present in the list.
pub(in crate::cockpit) fn drift_notice_hint(changed: usize, legacy: usize) -> String {
    const CHANGED: &str = "Some rules were adopted before their corpus entry was updated. \
        Review the diff and accept the update to keep your governance in sync.";
    const LEGACY: &str = "Some rules were last accepted by an older version of Camerata, \
        whose fingerprint cannot be compared with the current corpus; nothing is known to have \
        changed. Review the current text and accept it to re-baseline.";
    match (changed > 0, legacy > 0) {
        (true, false) => CHANGED.to_string(),
        (false, true) => LEGACY.to_string(),
        _ => format!("{CHANGED} {LEGACY}"),
    }
}

/// `"v2 to v4"` when the rule's version moved between acceptance and now and both ends are
/// known; `None` otherwise (an unknown end is never guessed, and an equal version is no
/// transition).
pub(in crate::cockpit) fn drift_version_note(entry: &RuleDriftEntry) -> Option<String> {
    match (entry.applied_version, entry.current_version) {
        (Some(a), Some(c)) if a != c => Some(format!("v{a} to v{c}")),
        _ => None,
    }
}

pub(in crate::cockpit) async fn fetch_rule_drift(project_id: &str) -> Option<Vec<RuleDriftEntry>> {
    let v: serde_json::Value = reqwest::get(format!(
        "{}/api/projects/{}/rule-drift",
        crate::bff_base(),
        project_id
    ))
    .await
    .ok()?
    .json()
    .await
    .ok()?;
    if !v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
        return None;
    }
    serde_json::from_value(v.get("drift").cloned()?).ok()
}

/// Apply a corpus-updated directive to a project rule (calls the update endpoint).
/// The server re-emits the governance files for the affected repos.
pub(in crate::cockpit) async fn apply_rule_drift_update(
    folder: &AppFolder,
    project_id: &str,
    rule_id: &str,
) -> bool {
    sent(
        folder,
        reqwest::Client::new().post(format!(
            "{}/api/projects/{}/rule-drift/{}/accept",
            crate::bff_base(),
            project_id,
            rule_id
        )),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// The drift-notice panel: shown in the Rules view whenever the active project has
/// rules whose corpus version has changed. Each entry shows an inline diff and an
/// "Update this rule" action.
#[component]
pub(in crate::cockpit) fn RuleDriftNotice(project_id: String) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let refresh = use_signal(|| 0u32);
    let pid = project_id.clone();
    let drift_res = use_resource(move || {
        let pid = pid.clone();
        let _ = refresh();
        async move { fetch_rule_drift(&pid).await }
    });
    let drift = drift_res.read().clone().flatten().unwrap_or_default();
    if drift.is_empty() {
        return rsx! {};
    }

    // Which entry's diff is currently expanded.
    let expanded: Signal<Option<String>> = use_signal(|| None);

    let (changed_n, legacy_n) = drift_counts(&drift);
    let title = drift_notice_title(changed_n, legacy_n);
    let hint = drift_notice_hint(changed_n, legacy_n);

    rsx! {
        div { class: "drift-notice",
            div { class: "drift-notice-header",
                span { class: "drift-notice-icon", "\u{26A0}" }
                span { class: "drift-notice-title", "{title}" }
                p { class: "drift-notice-hint", "{hint}" }
            }
            for entry in drift.iter() {
                {
                    let rule_id = entry.rule_id.clone();
                    let rule_id_exp = rule_id.clone();
                    let rule_id_update = rule_id.clone();
                    let pid_update = project_id.clone();
                    let is_expanded = expanded.read().as_deref() == Some(&rule_id);
                    let entry = entry.clone();
                    rsx! {
                        div { class: "drift-entry", key: "{rule_id}",
                            div { class: "drift-entry-head",
                                span { class: "drift-entry-id", "{rule_id}" }
                                if !entry.title.is_empty() {
                                    span { class: "drift-entry-title", " — {entry.title}" }
                                }
                                if !entry.repos.is_empty() {
                                    span { class: "drift-entry-repos", "repos: {entry.repos.join(\", \")}" }
                                }
                                if let Some(note) = drift_version_note(&entry) {
                                    span { class: "drift-entry-version", "{note}" }
                                }
                                if entry.legacy_baseline {
                                    span { class: "drift-entry-version", "older baseline" }
                                }
                                button {
                                    class: "btn-edit-sm",
                                    onclick: move |_| {
                                        let mut exp = expanded;
                                        if exp.read().as_deref() == Some(&rule_id_exp) {
                                            exp.set(None);
                                        } else {
                                            exp.set(Some(rule_id_exp.clone()));
                                        }
                                    },
                                    if is_expanded { "Hide diff" } else { "Show diff" }
                                }
                                button {
                                    class: "btn-run drift-update-btn",
                                    onclick: move |_| {
                                        let pid = pid_update.clone();
                                        let rid = rule_id_update.clone();
                                        let mut refresh = refresh;
                                        spawn(async move {
                                            if apply_rule_drift_update(&app_folder(), &pid, &rid).await {
                                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("{rid}: updated to current corpus version."));
                                                refresh += 1;
                                            } else {
                                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("{rid}: update failed — check server logs."));
                                            }
                                        });
                                    },
                                    "Update this rule"
                                }
                            }
                            if is_expanded {
                                div { class: "drift-diff",
                                    div { class: "drift-diff-col drift-diff-old",
                                        p { class: "drift-diff-label", "Applied (current)" }
                                        pre { class: "drift-diff-body", "{entry.applied_directive}" }
                                    }
                                    div { class: "drift-diff-col drift-diff-new",
                                        p { class: "drift-diff-label", "Corpus (update)" }
                                        pre { class: "drift-diff-body", "{entry.corpus_directive}" }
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

/// The scope at which a single-rule edit applies. Rules cascade: repo overrides
/// project which overrides the corpus default. The editor lets the architect pick
/// which level to write to.
// dead_code: `SingleRuleEditor` (the only constructor) was unmounted from the Rules page when
// row -> modal editing replaced the inline editor (ddfc61d), but the repo-scoped override
// (`POST /api/projects/:id/repos/:repo/rules/:rule_id`) has no other UI entry point yet, so
// the scope model is kept for re-homing into the rule modal. See
// docs/decisions/2026-06-21_cockpit_pw_wave.md.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::cockpit) enum RuleEditScope {
    /// Edit the project-level rule selection (applies to all repos in the project).
    Project,
    /// Edit a repo-specific override (applies to one repo, overrides the project value).
    Repo,
}

/// Fetch the current state of a single rule for a project (project-level option + any
/// repo overrides) from `GET /api/projects/:id/rules/:rule_id`.
/// Retained as the documented server contract; the UI currently opens the editor
/// without pre-fetching (the data is already in `ProjectView`).
#[allow(dead_code)]
pub(in crate::cockpit) async fn fetch_single_rule(
    project_id: &str,
    rule_id: &str,
) -> Option<serde_json::Value> {
    reqwest::get(format!(
        "{}/api/projects/{}/rules/{}",
        crate::bff_base(),
        project_id,
        rule_id
    ))
    .await
    .ok()?
    .json::<serde_json::Value>()
    .await
    .ok()
}

/// Persist a single-rule edit. Scope determines which endpoint the edit targets:
///
/// - `RuleEditScope::Project` → `POST /api/projects/:id/rules/:rule_id`
///   (project-level selection; `set_rule_override`).
/// - `RuleEditScope::Repo` (with `repo: Some(..)`) → `POST /api/projects/:id/repos/:repo/rules/:rule_id`
///   (repo-scoped override; `set_repo_rule_override`).
///
/// Both handlers read `{ "chosen_option": "opt-id" }` from the body; the scope is
/// carried by the URL, not a body field. Routing repo edits through the repo path
/// is what makes the override land at repo level instead of silently at project level.
// dead_code: see `RuleEditScope` (its only caller, `SingleRuleEditor`, is unmounted).
#[allow(dead_code)]
pub(in crate::cockpit) async fn save_single_rule_edit(
    folder: &AppFolder,
    project_id: &str,
    rule_id: &str,
    chosen_option: &str,
    scope: RuleEditScope,
    repo: Option<&str>,
) -> bool {
    let body = serde_json::json!({ "chosen_option": chosen_option });
    let url = match (scope, repo) {
        (RuleEditScope::Repo, Some(repo)) => format!(
            // `repo` is `owner/repo`; percent-encode it so the `/` stays inside a
            // single path segment (axum's Path extractor decodes it back). Same
            // convention as UoW/story ids — see `super::enc_seg`.
            "{}/api/projects/{}/repos/{}/rules/{}",
            crate::bff_base(),
            project_id,
            super::enc_seg(repo),
            rule_id
        ),
        // Project scope, or repo scope with no target repo, writes to the project level.
        _ => format!(
            "{}/api/projects/{}/rules/{}",
            crate::bff_base(),
            project_id,
            rule_id
        ),
    };
    sent(folder, reqwest::Client::new().post(url).json(&body))
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Single-rule editor. Shown in the Rules view when the architect selects a corpus rule
/// from the applied-rules table and clicks "Edit rule". Lets them choose the option at
/// project scope OR override it for one specific repo.
///
/// The scope cascade: repo override > project selection > corpus default.
/// Writing to "Repo" creates a repo-local override that silently wins over the
/// project-level choice for that repo; writing to "Project" updates the project
/// selection which applies to every repo that doesn't have a repo override.
#[component]
pub(in crate::cockpit) fn SingleRuleEditor(
    project: ProjectView,
    rule: ProposedRuleView,
    on_close: EventHandler<()>,
    on_saved: EventHandler<()>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut scope = use_signal(|| RuleEditScope::Project);
    let mut repo_target = use_signal(String::new);
    let chosen = use_signal(|| rule.default_option.clone().unwrap_or_default());
    let mut saving = use_signal(|| false);

    let (vbadge_label, vbadge_cls) = verif_badge(&rule.verification);

    rsx! {
        div { class: "single-rule-editor-overlay", onclick: move |_| on_close.call(()),
            div { class: "single-rule-editor", onclick: move |e| e.stop_propagation(),
                crate::cockpit::esc::EscLayer { on_close: move |()| on_close.call(()) }
                div { class: "single-rule-editor-head",
                    div { class: "single-rule-editor-id-row",
                        span { class: "rule-modal-id", "{rule.id}" }
                        span {
                            class: "verif-badge verif-badge-{vbadge_cls}",
                            "{vbadge_label}"
                        }
                        button {
                            class: "rule-modal-close",
                            onclick: move |_| on_close.call(()),
                            "\u{00D7}"
                        }
                    }
                    p { class: "rule-modal-title", "{rule.title}" }
                }

                div { class: "single-rule-editor-body",
                    // Scope picker: Project (apply to all repos) vs Repo (override for one repo).
                    div { class: "single-rule-scope",
                        p { class: "section-label", "Edit scope" }
                        p { class: "section-hint",
                            "Project scope updates the project-level selection (all repos). \
                             Repo scope creates or overwrites a repo-specific override that silently \
                             wins over the project value for that repo."
                        }
                        div { class: "single-rule-scope-btns",
                            button {
                                class: if scope() == RuleEditScope::Project { "scope-btn active" } else { "scope-btn" },
                                onclick: move |_| scope.set(RuleEditScope::Project),
                                "Project (all repos)"
                            }
                            button {
                                class: if scope() == RuleEditScope::Repo { "scope-btn active" } else { "scope-btn" },
                                onclick: move |_| scope.set(RuleEditScope::Repo),
                                "Repo override"
                            }
                        }
                        if scope() == RuleEditScope::Repo {
                            div { class: "single-rule-repo-row",
                                label { class: "single-rule-repo-label", "Target repo" }
                                select {
                                    class: "repo-select-input",
                                    value: "{repo_target}",
                                    onchange: move |e| repo_target.set(e.value()),
                                    option { value: "", "Choose a repo…" }
                                    for r in project.repos.iter() {
                                        option { key: "{r}", value: "{r}", "{r}" }
                                    }
                                }
                            }
                        }
                    }

                    // Option picker (if the rule has alternatives).
                    if rule.options.is_empty() {
                        p { class: "section-hint", "Single-variant rule — no alternatives to choose. Editing the scope or using Apply/Emit re-arms it as-is." }
                    } else {
                        div { class: "single-rule-options",
                            p { class: "section-label", "Choose the alternative" }
                            if rule.default_option.is_none() {
                                p { class: "rule-modal-mustchoose", "No default — you must choose an alternative." }
                            }
                            div { class: "rule-modal-opts",
                                for o in rule.options.iter() {
                                    {
                                        let oid = o.id.clone();
                                        let cur = chosen();
                                        let picked = cur == o.id;
                                        let is_default = rule.default_option.as_deref() == Some(o.id.as_str());
                                        let cls = if picked { "rule-opt on" } else { "rule-opt" };
                                        let mut chosen = chosen;
                                        rsx! {
                                            div {
                                                key: "{o.id}",
                                                class: "{cls}",
                                                button {
                                                    r#type: "button",
                                                    class: "rule-opt-pick",
                                                    "aria-pressed": "{picked}",
                                                    onclick: move |_| chosen.set(oid.clone()),
                                                    div { class: "rule-opt-head",
                                                        span { class: "rule-opt-label", "{o.label}" }
                                                        if is_default {
                                                            span { class: "rule-opt-default-badge", "default" }
                                                        }
                                                        if picked {
                                                            span { class: "rule-opt-picked-badge", "\u{2713} selected" }
                                                        }
                                                    }
                                                }
                                                div { class: "rule-opt-directive", LongText { text: o.directive.clone() } }
                                                if !o.why.is_empty() {
                                                    div { class: "rule-opt-why", "Why: " LongText { text: o.why.clone() } }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                div { class: "single-rule-editor-actions",
                    button {
                        class: "btn-restart",
                        onclick: move |_| on_close.call(()),
                        "Cancel"
                    }
                    button {
                        class: "btn-run",
                        disabled: saving() || (scope() == RuleEditScope::Repo && repo_target().is_empty()),
                        title: if scope() == RuleEditScope::Repo && repo_target().is_empty() {
                            "Choose a target repo for the repo override"
                        } else { "" },
                        onclick: move |_| {
                            let pid = project.id.clone();
                            let rid = rule.id.clone();
                            let opt = chosen();
                            let sc = scope();
                            let repo = if sc == RuleEditScope::Repo { Some(repo_target()) } else { None };
                            saving.set(true);
                            spawn(async move {
                                if save_single_rule_edit(&app_folder(),
                                    &pid, &rid, &opt, sc,
                                    repo.as_deref()
                                ).await {
                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("{rid}: saved."));
                                    on_saved.call(());
                                } else {
                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("{rid}: save failed."));
                                }
                                saving.set(false);
                            });
                        },
                        if saving() { "Saving\u{2026}" } else { "Save" }
                    }
                }
            }
        }
    }
}
