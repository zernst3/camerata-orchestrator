use super::*;
use crate::cockpit::long_text::LongText;

/// Context payload for the modal's "Applies to repos" picker. `project_repos` is the
/// project's full repo list (real `owner/repo` strings, never a sentinel); `applied` maps
/// each rule id to the repos its repo-local selection currently covers. The parent
/// (`RulesView`) rebuilds this from the live `ProjectView` each render, so the modal always
/// reflects the persisted state and re-renders after a toggle round-trips through `refresh`.
#[derive(Clone, PartialEq, Default)]
pub(in crate::cockpit) struct RepoScopeData {
    pub project_repos: Vec<String>,
    pub applied: std::collections::HashMap<String, Vec<String>>,
}

/// A thin modal wrapper for `RulesView`: provides the `detail_rule` + `chosen` contexts
/// that `RuleDetailModal` reads, and renders the modal outside the table subtree
/// (same ghost-click rationale as `ScanResults`).
///
/// After the user picks an option the caller's `on_option_picked` callback is invoked
/// with `(rule_id, option_id)` so the parent can POST the updated ruleset.
///
/// The "Applies to repos" picker (repo-local rules only) reads the project's repos +
/// currently-applied repos from the `RepoScopeData` context and REQUESTS a toggle by
/// setting the `repo_scope_pending` context signal to `(rule_id, repo, add)`. The parent
/// owns persistence: a `use_effect` in `RulesView` consumes the request, applies
/// `apply_repo_scope`, POSTs via `save_ruleset`, and bumps `refresh` — mirroring the
/// `add_pending` pattern so the modal itself stays free of `ProjectView`/persist wiring.
#[component]
pub(in crate::cockpit) fn RulesDetailModalHost(
    on_option_picked: EventHandler<(String, String)>,
) -> Element {
    let detail_rule = use_context::<Signal<Option<ProposedRuleView>>>();
    let chosen = use_context::<Signal<std::collections::HashMap<String, String>>>();
    let repo_scope = use_context::<Signal<RepoScopeData>>();
    let repo_scope_pending = use_context::<Signal<Option<(String, String, bool)>>>();
    let Some(r) = detail_rule() else {
        return rsx! {};
    };
    let mut detail_rule_mut = use_context::<Signal<Option<ProposedRuleView>>>();
    let (vbadge_label, vbadge_cls) = verif_badge(&r.verification);
    let vsources_tip = verif_sources_tooltip(&r.sources);
    rsx! {
        div { class: "rule-modal-overlay", onclick: move |_| detail_rule_mut.set(None),
            div { class: "rule-modal", onclick: move |e| e.stop_propagation(),
                crate::cockpit::esc::EscLayer { on_close: move |()| detail_rule_mut.set(None) }
                div { class: "rule-modal-head",
                    span { class: "rule-modal-id", "{r.id}" }
                    button { class: "rule-modal-close", onclick: move |_| detail_rule_mut.set(None), "\u{2715}" }
                }
                div { class: "rule-modal-title-row",
                    p { class: "rule-modal-title", "{r.title}" }
                    span {
                        class: "verif-badge verif-badge-{vbadge_cls}",
                        title: "{vsources_tip}",
                        "{vbadge_label}"
                    }
                }
                div { class: "rule-modal-meta",
                    span { class: "rule-modal-tag", "domain \u{00b7} {r.domain}" }
                    span { class: "rule-modal-tag", "scope \u{00b7} {r.scope}" }
                    span { class: "rule-modal-tag", "kind \u{00b7} {r.kind}" }
                    if !r.enforcement.is_empty() {
                        span {
                            class: "rule-modal-tag",
                            title: "{enforcement_tooltip(&r.enforcement)}",
                            "enforcement \u{00b7} {r.enforcement}"
                        }
                    }
                }
                // "Applies to repos" — per-repo scoping for repo-local rules, chosen right on
                // the rule. Project-level (cross-repo / process) rules apply project-wide and
                // must never be scoped to specific repos, so they show a static line instead.
                {
                    let scope_data = repo_scope();
                    let mut repo_scope_pending = repo_scope_pending;
                    match bucket_of(&r) {
                        SelectionBucket::Selections => {
                            let applied: std::collections::HashSet<String> = scope_data
                                .applied
                                .get(&r.id)
                                .cloned()
                                .unwrap_or_default()
                                .into_iter()
                                .collect();
                            rsx! {
                                div { class: "rule-modal-section",
                                    span { class: "rule-modal-label", "Applies to repos" }
                                    if scope_data.project_repos.is_empty() {
                                        p { class: "rule-modal-note", "This project has no repos yet — onboard a repo to scope this rule." }
                                    } else {
                                        div { class: "rule-modal-repo-scope",
                                            for repo in scope_data.project_repos.iter() {
                                                {
                                                    let repo = repo.clone();
                                                    let rid = r.id.clone();
                                                    let checked = applied.contains(&repo);
                                                    rsx! {
                                                        label { key: "{repo}", class: "rule-modal-repo-check",
                                                            input {
                                                                r#type: "checkbox",
                                                                checked,
                                                                onchange: move |e: Event<FormData>| {
                                                                    repo_scope_pending.set(Some((rid.clone(), repo.clone(), e.checked())));
                                                                },
                                                            }
                                                            span { "{repo}" }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        SelectionBucket::CrossRepo | SelectionBucket::Process => rsx! {
                            div { class: "rule-modal-section",
                                span { class: "rule-modal-label", "Applies to repos" }
                                p { class: "rule-modal-note", "Applies project-wide (all repos)" }
                            }
                        },
                    }
                }
                // Sources: the cited corpus source(s) backing this rule's grounding, shown
                // as a real panel (not only a badge hover) and extensible to multiple sources.
                if !r.sources.is_empty() {
                    div { class: "rule-modal-section",
                        span { class: "rule-modal-label", "Sources" }
                        for s in r.sources.iter() {
                            div { class: "rule-modal-source-row",
                                a {
                                    href: "{s.url}",
                                    class: "rule-modal-source-link",
                                    "{s.title}"
                                }
                                if let Some(linter) = s.linter.as_ref().filter(|l| !l.is_empty()) {
                                    span { class: "rule-modal-source-linter", "[{linter}]" }
                                }
                                div { class: "rule-modal-source-url", "{s.url}" }
                            }
                        }
                    }
                }
                if let Some(q) = r.decision_question.as_ref().filter(|s| !s.is_empty()) {
                    div { class: "rule-modal-section",
                        span { class: "rule-modal-label", "The decision" }
                        p { class: "rule-modal-question", "{q}" }
                    }
                }
                if let Some(w) = r.decision_why.as_ref().filter(|s| !s.is_empty()) {
                    div { class: "rule-modal-section",
                        // "Why the default" only makes sense when the rule HAS a default; a rule
                        // with no default has a rationale for the decision itself, not for a
                        // default that doesn't exist. Label it plainly "Why" in that case.
                        span { class: "rule-modal-label",
                            if r.default_option.is_some() { "Why the default" } else { "Why" }
                        }
                        p { class: "rule-modal-why", LongText { text: w.clone() } }
                    }
                }
                if r.options.is_empty() {
                    // A real corpus rule that hasn't loaded yet is tagged in its title by the
                    // Table-1 click handler; never claim it is single-variant. Genuinely
                    // single-variant rules (inline floor rules, variant-less corpus rules)
                    // show the "nothing to choose" note as before.
                    if r.title.contains("corpus still loading") {
                        p { class: "rule-modal-note", "The rule library is still loading. Close this and reopen the rule to see its full description, decision, and options." }
                    } else {
                        p { class: "rule-modal-note", "Single-variant rule — nothing to choose; arm it as-is." }
                    }
                } else {
                    div { class: "rule-modal-section",
                        span { class: "rule-modal-label", "Choose the alternative to adopt" }
                        if r.default_option.is_none() {
                            p { class: "rule-modal-mustchoose", "No default set. Pick an alternative here if you'd like, or leave it: the inspection will recommend one for you." }
                        }
                        div { class: "rule-modal-opts",
                            for o in r.options.iter() {
                                {
                                    let rid = r.id.clone();
                                    let oid = o.id.clone();
                                    let cur = chosen.read().get(&r.id).cloned().or_else(|| r.default_option.clone());
                                    let picked = cur.as_deref() == Some(o.id.as_str());
                                    let is_default = r.default_option.as_deref() == Some(o.id.as_str());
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
                                                onclick: move |_| {
                                                    chosen.write().insert(rid.clone(), oid.clone());
                                                    on_option_picked.call((rid.clone(), oid.clone()));
                                                },
                                                div { class: "rule-opt-head",
                                                    span { class: "rule-opt-label", "{o.label}" }
                                                    if is_default {
                                                        span { class: "rule-opt-default-badge", "default" }
                                                    }
                                                    if picked {
                                                        span { class: "rule-opt-picked-badge", "\u{2713} adopted" }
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
        }
    }
}
