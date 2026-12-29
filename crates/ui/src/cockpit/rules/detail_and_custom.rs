use super::*;
use crate::cockpit::long_text::LongText;

/// The row-click detail modal: full rule context + alternative picker. Hosted by
/// `ScanResults` so it renders OUTSIDE the chorale table's subtree — see the note in
/// `ProposedRulesTable` for why (a sibling-of-table overlay left a ghost click-eater
/// in the desktop webview, breaking modal reopen). Reads the open rule and the
/// per-rule choice from context.
#[component]
pub(in crate::cockpit) fn RuleDetailModal() -> Element {
    let mut detail_rule = use_context::<Signal<Option<ProposedRuleView>>>();
    let chosen = use_context::<Signal<std::collections::HashMap<String, String>>>();
    // The repo whose table is in view — option choices are recorded per repo.
    let viewed_repo = use_context::<Signal<String>>();
    let Some(r) = detail_rule() else {
        return rsx! {};
    };
    let (vbadge_label, vbadge_cls) = verif_badge(&r.verification);
    let vsources_tip = verif_sources_tooltip(&r.sources);
    rsx! {
        div { class: "rule-modal-overlay", onclick: move |_| detail_rule.set(None),
            div { class: "rule-modal", onclick: move |e| e.stop_propagation(),
                crate::cockpit::esc::EscLayer { on_close: move |()| detail_rule.set(None) }
                div { class: "rule-modal-head",
                    span { class: "rule-modal-id", "{r.id}" }
                    button { class: "rule-modal-close", onclick: move |_| detail_rule.set(None), "\u{2715}" }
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
                    span { class: "rule-modal-tag", "domain · {r.domain}" }
                    span { class: "rule-modal-tag", "scope · {r.scope}" }
                    span { class: "rule-modal-tag", "kind · {r.kind}" }
                    if !r.enforcement.is_empty() {
                        span {
                            class: "rule-modal-tag",
                            title: "{enforcement_tooltip(&r.enforcement)}",
                            "enforcement · {r.enforcement}"
                        }
                    }
                }
                p { class: "rule-modal-placement", "Enforced via: {r.placement}" }
                // The decision this rule frames — what the architect is actually choosing between.
                if let Some(q) = r.decision_question.as_ref().filter(|s| !s.is_empty()) {
                    div { class: "rule-modal-section",
                        span { class: "rule-modal-label", "The decision" }
                        p { class: "rule-modal-question", "{q}" }
                    }
                }
                // The rationale for the adopted default (decision.why).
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
                    p { class: "rule-modal-note", "Single-variant rule — nothing to choose; arm it as-is." }
                } else {
                    div { class: "rule-modal-section",
                        span { class: "rule-modal-label", "Choose the alternative to adopt" }
                        if r.default_option.is_none() {
                            p { class: "rule-modal-mustchoose", "No default set. Pick an alternative here if you'd like, or leave it: the inspection will recommend one for you." }
                        }
                        div { class: "rule-modal-opts",
                            for o in r.options.iter() {
                                {
                                    let oid = o.id.clone();
                                    let key = chosen_key(&viewed_repo(), &r.id);
                                    let cur = chosen.read().get(&key).cloned().or_else(|| r.default_option.clone());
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
                                                onclick: move |_| { chosen.write().insert(key.clone(), oid.clone()); },
                                                div { class: "rule-opt-head",
                                                    span { class: "rule-opt-label", "{o.label}" }
                                                    if is_default {
                                                        span { class: "rule-opt-default-badge", "default" }
                                                    }
                                                    if picked {
                                                        span { class: "rule-opt-picked-badge", "✓ adopted" }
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

/// A rule of one's own while it is written: the name it had (none for a new one), its name, its
/// text and whether it applies to every repository.
pub(in crate::cockpit) type OwnRuleDraft = (Option<String>, String, String, bool);

/// Create / edit / delete the architect's custom rules during onboarding (#49). Custom rules
/// also show in the proposed-rules table (Custom / Custom Global domain groups) and are
/// selectable there; this panel manages their lifecycle. A "Custom rule" is scoped to the
/// viewed repo; a "Global custom rule" applies to every repo. Reads/writes the shared
/// `custom_rules` + `repo_selection` contexts so a new rule appears in the table auto-selected.
#[component]
pub(in crate::cockpit) fn CustomRulesPanel(
    all_repos: Vec<String>,
    /// The editor, when it is open. It is kept with the ticks.
    mut editor: Signal<Option<OwnRuleDraft>>,
) -> Element {
    let mut custom_rules = use_context::<Signal<Vec<CustomRuleView>>>();
    let mut repo_selection =
        use_context::<Signal<std::collections::HashMap<String, Vec<String>>>>();
    let viewed_repo = use_context::<Signal<String>>();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    // A change of the custom rules draws the rules table anew: its ticks are kept first.
    let on_screen = use_hook(try_consume_context::<TicksOnScreen>);
    let keep_ticks = move || {
        if let Some(ticks) = on_screen {
            ticks.keep();
        }
    };

    rsx! {
        div { class: "custom-rules",
            div { class: "custom-rules-head",
                span { class: "custom-rules-title", "Custom rules" }
                button {
                    class: "btn-edit-sm",
                    onclick: move |_| editor.set(Some((None, String::new(), String::new(), false))),
                    "+ Custom rule (this repo)"
                }
                button {
                    class: "btn-edit-sm",
                    onclick: move |_| editor.set(Some((None, String::new(), String::new(), true))),
                    "+ Global custom rule"
                }
            }
            p { class: "custom-rules-sub",
                "Free-text rules you author. The text IS the directive (you own its wording); name the rule so it reads in the table. They appear under the Custom / Custom Global groups, and are selectable like any rule."
                if crate::features::on(crate::features::Feature::EmitRulesToRepos) {
                    " They are written into AGENTS.md on apply."
                }
            }
            {
                let rules = custom_rules.read().clone();
                rsx! {
                    if rules.is_empty() {
                        p { class: "custom-rules-empty", "No custom rules yet." }
                    } else {
                        div { class: "custom-rules-list",
                            for c in rules {
                                {
                                    let c_edit = c.clone();
                                    let c_del = c.clone();
                                    let scope_label = if c.is_global() { "global".to_string() } else { c.domain.clone() };
                                    rsx! {
                                        div { class: "custom-rule-row", key: "{c.name}",
                                            span { class: "custom-rule-name", "{c.name}" }
                                            span { class: "custom-rule-scope", "{scope_label}" }
                                            button {
                                                class: "btn-edit-sm",
                                                onclick: move |_| editor.set(Some((Some(c_edit.name.clone()), c_edit.name.clone(), c_edit.body.clone(), c_edit.is_global()))),
                                                "Edit"
                                            }
                                            button {
                                                class: "btn-delete-sm",
                                                onclick: move |_| {
                                                    let id = c_del.rule_id();
                                                    keep_ticks();
                                                    custom_rules.write().retain(|x| x.name != c_del.name);
                                                    let mut m = repo_selection.peek().clone();
                                                    for v in m.values_mut() { v.retain(|x| x != &id); }
                                                    repo_selection.set(m);
                                                },
                                                "Delete"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some((orig, name, body, global)) = editor() {
                {
                    let all_repos = all_repos;
                    let cur_repo = viewed_repo();
                    let scope_text = if global { "applies to all repos".to_string() } else { format!("applies to {cur_repo}") };
                    rsx! {
                        div { class: "custom-rule-editor",
                            input {
                                class: "addressee-input",
                                placeholder: "rule name",
                                value: "{name}",
                                oninput: move |e| { if let Some(ed) = editor.write().as_mut() { ed.1 = e.value(); } },
                            }
                            textarea {
                                class: "routine-intent-input",
                                rows: "3",
                                placeholder: "the directive the agent should follow…",
                                value: "{body}",
                                oninput: move |e| { if let Some(ed) = editor.write().as_mut() { ed.2 = e.value(); } },
                            }
                            div { class: "custom-rule-editor-actions",
                                span { class: "custom-rule-scope", "{scope_text}" }
                                button { class: "btn-secondary", onclick: move |_| editor.set(None), "Cancel" }
                                button {
                                    class: "btn-run",
                                    onclick: move |_| {
                                        let name = name.trim().to_string();
                                        if name.is_empty() {
                                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, "Name the custom rule.");
                                            return;
                                        }
                                        let domain = if global { "*".to_string() } else { cur_repo.clone() };
                                        let rule = CustomRuleView { name, body: body.clone(), domain };
                                        let id = rule.rule_id();
                                        keep_ticks();
                                        {
                                            let mut list = custom_rules.write();
                                            match &orig {
                                                Some(old) => {
                                                    if let Some(slot) = list.iter_mut().find(|x| &x.name == old) { *slot = rule; }
                                                    else { list.push(rule); }
                                                }
                                                None => list.push(rule),
                                            }
                                        }
                                        // Auto-select the rule for its repo(s) so it's included by default.
                                        // The single-repo case (one repo) stores its selection under the
                                        // sentinel key — same key the single-repo ProposedRulesTable seeds
                                        // from — so the new rule is actually pre-checked on the table's
                                        // remount (and survives the draft) instead of being written under a
                                        // repo name the table never reads.
                                        let multi_repo = all_repos.len() > 1;
                                        let repos: Vec<String> = if !multi_repo {
                                            vec![SINGLE_REPO_SELECTION_KEY.to_string()]
                                        } else if global {
                                            all_repos.clone()
                                        } else {
                                            vec![cur_repo.clone()]
                                        };
                                        let mut m = repo_selection.peek().clone();
                                        for r in &repos {
                                            let e = m.entry(r.clone()).or_default();
                                            if !e.contains(&id) { e.push(id.clone()); }
                                        }
                                        repo_selection.set(m);
                                        editor.set(None);
                                    },
                                    "Save"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
