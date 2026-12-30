//! The two forms of the Rules screen that a person writes in: a rule of one's own and a ruleset to
//! import. What is typed and not saved stays for its project (`kept_forms`).

use super::*;
use crate::cockpit::kept_forms::{read_again, save_form, use_field};

/// The `data-control` marks of the fields.
pub(in crate::cockpit) const OWN_RULE_NAME: &str = "own-rule-name";
pub(in crate::cockpit) const OWN_RULE_TEXT: &str = "own-rule-text";
pub(in crate::cockpit) const RULESET_TO_IMPORT: &str = "ruleset-to-import";
pub(in crate::cockpit) const IMPORT_RULESET: &str = "import-ruleset";

#[component]
pub(super) fn OwnRuleForm(project_id: String, repos: Vec<String>, refresh: Signal<u32>) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let name_field = use_field(&project_id, OWN_RULE_NAME, String::new);
    let mut name = name_field.text;
    let body_field = use_field(&project_id, OWN_RULE_TEXT, String::new);
    let mut body = body_field.text;
    // None = all repos.
    let on_field = use_field(&project_id, "own-rule-repos", Vec::<String>::new);
    let mut applies_to = on_field.text;
    rsx! {
        div { class: "custom-rule-editor",
            input { class: "addressee-input", "data-control": OWN_RULE_NAME, placeholder: "name", value: "{name}", oninput: move |e| name.set(e.value()) }
            // Repo scoping: which repos this custom rule applies to. None checked = all repos.
            div { class: "repo-multiselect",
                span { class: "repo-multiselect-label", "Applies to:" }
                if repos.is_empty() {
                    span { class: "section-hint", "no repos in this project yet" }
                }
                for repo in repos.iter() {
                    {
                        let repo = repo.clone();
                        let checked = applies_to().contains(&repo);
                        rsx! {
                            label { class: "emit-toggle",
                                input {
                                    r#type: "checkbox",
                                    checked,
                                    onchange: move |e| {
                                        let mut v = applies_to();
                                        if e.checked() {
                                            if !v.contains(&repo) { v.push(repo.clone()); }
                                        } else {
                                            v.retain(|r| r != &repo);
                                        }
                                        applies_to.set(v);
                                    },
                                }
                                "{repo}"
                            }
                        }
                    }
                }
                if applies_to().is_empty() {
                    span { class: "repo-multiselect-hint", "(all repos)" }
                }
            }
            textarea { class: "routine-intent-input", "data-control": OWN_RULE_TEXT, rows: "3", placeholder: "the directive the agent should follow…", value: "{body}", oninput: move |e| body.set(e.value()) }
            div { class: "custom-rule-editor-actions",
                button {
                    class: "btn-run",
                    onclick: move |_| {
                        let (called, says, on) = (name(), body(), applies_to());
                        if called.trim().is_empty() || says.trim().is_empty() { return; }
                        let pid = project_id.clone();
                        // Clear the inputs only after a confirmed save so a failed request
                        // doesn't silently discard the typed rule, nor what was typed since.
                        let folder = app_folder();
                        let (id, a, b, c) = (pid.clone(), called.clone(), says.clone(), on.clone());
                        save_form(
                            &pid,
                            async move { add_custom_rule(&folder, &id, &a, &b, &c).await },
                            move |ok| if *ok {
                                name_field.stored_as(&called, String::new());
                                body_field.stored_as(&says, String::new());
                                on_field.stored_as(&on, Vec::new());
                                read_again(refresh);
                            } else {
                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not save the custom rule.");
                            },
                            |_| {},
                        );
                    },
                    "Save custom rule"
                }
            }
        }
    }
}

#[component]
pub(in crate::cockpit) fn ImportRulesetForm(
    project_id: String,
    repos: Vec<String>,
    refresh: Signal<u32>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let emit_rules = crate::features::on(crate::features::Feature::EmitRulesToRepos);
    let text_field = use_field(&project_id, RULESET_TO_IMPORT, String::new);
    let mut text = text_field.text;
    // None = the scoping that is in the imported JSON.
    let on_field = use_field(&project_id, "import-repos", Vec::<String>::new);
    let mut only_in = on_field.text;
    rsx! {
        textarea {
            class: "routine-prompt-input",
            "data-control": RULESET_TO_IMPORT,
            rows: "6",
            placeholder: "paste a ruleset JSON…",
            value: "{text}",
            oninput: move |e| text.set(e.value()),
        }
        // Repo scoping for the import: which repos the imported rules target.
        // None checked = keep the scoping that's in the imported JSON.
        div { class: "repo-multiselect",
            span { class: "repo-multiselect-label", "Apply imported rules to:" }
            for repo in repos.iter() {
                {
                    let repo = repo.clone();
                    let checked = only_in().contains(&repo);
                    rsx! {
                        label { class: "emit-toggle",
                            input {
                                r#type: "checkbox",
                                checked,
                                onchange: move |e| {
                                    let mut v = only_in();
                                    if e.checked() {
                                        if !v.contains(&repo) { v.push(repo.clone()); }
                                    } else {
                                        v.retain(|r| r != &repo);
                                    }
                                    only_in.set(v);
                                },
                            }
                            "{repo}"
                        }
                    }
                }
            }
            if only_in().is_empty() {
                span { class: "repo-multiselect-hint", "(keep imported scoping)" }
            }
        }
        button {
            class: "btn-run",
            "data-control": IMPORT_RULESET,
            onclick: move |_| {
                let (id, raw, on) = (project_id.clone(), text(), only_in());
                if raw.trim().is_empty() { return; }
                // Re-scope to the chosen repos client-side (no-op when none chosen).
                let json = if on.is_empty() { raw.clone() } else { apply_repos_to_ruleset(&raw, &on) };
                let (folder, to) = (app_folder(), id.clone());
                save_form(
                    &id,
                    async move { import_ruleset(&folder, &to, json).await },
                    move |ok| if *ok {
                        let message = if emit_rules {
                            "Ruleset imported into the project (custom rules preserved). These are NOT in the repos yet — use 'Emit rules locally' to apply them."
                        } else {
                            "Ruleset imported into the project (custom rules preserved)."
                        };
                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, message);
                        // Only now: a ruleset that was refused stays there to be corrected, and
                        // so does one that was pasted since.
                        text_field.stored_as(&raw, String::new());
                        on_field.stored_as(&on, Vec::new());
                        read_again(refresh);
                    } else {
                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Import failed — check the JSON shape.");
                    },
                    |_| {},
                );
            },
            "Import ruleset"
        }
    }
}
