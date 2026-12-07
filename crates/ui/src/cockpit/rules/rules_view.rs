use super::*;

#[component]
pub(in crate::cockpit) fn RulesView() -> Element {
    let mut refresh = use_signal(|| 0u32);
    let active = use_resource(move || {
        let _ = refresh();
        async move { fetch_active_project().await }
    });
    let projects = use_resource(move || {
        let _ = refresh();
        async move { fetch_projects().await }
    });
    // Fetch ALL corpus rules for Table 2 (and for Table 1 join).
    let corpus_res = use_resource(move || {
        let _ = refresh();
        async move { fetch_corpus_rules().await }
    });
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut new_name = use_signal(String::new);
    let mut import_text = use_signal(String::new);
    let mut applied = use_signal(|| Option::<Vec<AppliedRuleView>>::None);
    let mut reconciling = use_signal(|| false);
    let mut cr_name = use_signal(String::new);
    let mut cr_body = use_signal(String::new);
    // Custom-rule repo scoping (multiselect). Empty = all repos.
    let mut cr_repos = use_signal(Vec::<String>::new);
    // Import repo scoping (multiselect): which repos the imported rules target. Empty = keep the
    // imported scoping as-is.
    let mut import_repos = use_signal(Vec::<String>::new);
    let mut emitting_local = use_signal(|| false);
    // Emitting writes into (and would re-clone) every repo's checkout, so it is off while any
    // repo's source is deleted on purpose; the notice beside it carries the way back.
    let source_block = crate::source_ui::use_scan_block();
    // Emit cascade toggles (each requires the previous): commit to a managed branch → push it →
    // open a PR. All off = write the ruleset into the local working copy only.
    let mut emit_branch = use_signal(|| false);
    let mut emit_push = use_signal(|| false);
    let mut emit_pr = use_signal(|| false);

    // Shared context: the open rule in the detail modal (Tables 1 + 2 both write here).
    let detail_rule = use_signal(|| Option::<ProposedRuleView>::None);
    use_context_provider(|| detail_rule);
    // Shared context: the per-rule chosen option (rule id -> option id).
    let chosen: Signal<std::collections::HashMap<String, String>> =
        use_signal(std::collections::HashMap::new);
    use_context_provider(|| chosen);

    // Shared context for the modal's "Applies to repos" picker: the project's repos + the
    // repos each rule is currently scoped to. Rebuilt from the live project below and kept
    // in a signal so the modal re-renders after a toggle round-trips through `refresh`.
    let repo_scope_data: Signal<RepoScopeData> = use_signal(RepoScopeData::default);
    use_context_provider(|| repo_scope_data);
    // The modal REQUESTS a repo-scope toggle by setting this to (rule_id, repo, add); the
    // effect below owns persistence (mirrors the `add_pending` pattern).
    let repo_scope_pending: Signal<Option<(String, String, bool)>> = use_signal(|| None);
    use_context_provider(|| repo_scope_pending);

    // Signal from Table 2 to Table 1: "go to this repo".
    let goto_repo: Signal<Option<String>> = use_signal(|| None);

    // Table 1's repo filter, owned here so its value can be part of the table's
    // remount key (the table mints its rows once per mount, so it only re-filters
    // when it remounts). "" = all repos.
    let repo_filter: Signal<String> = use_signal(String::new);

    let proj = active.read().clone().flatten();
    let proj_list = projects.read().clone().flatten().unwrap_or_default();
    let corpus = corpus_res.read().clone().flatten().unwrap_or_default();

    // Keep the modal's "Applies to repos" data in sync with the live project. The applied
    // map covers only repo-local `selections` (the sole bucket the picker edits); cross-repo
    // and process are project-wide and show a static line, so they need no entry here.
    {
        let mut repo_scope_data = repo_scope_data;
        let next = proj
            .as_ref()
            .map(|p| RepoScopeData {
                project_repos: p.repos.clone(),
                applied: p
                    .ruleset
                    .selections
                    .iter()
                    .map(|s| {
                        (
                            s.rule_id.clone(),
                            resolve_selection_repos(&s.repos, &p.repos),
                        )
                    })
                    .collect(),
            })
            .unwrap_or_default();
        use_effect(move || {
            if *repo_scope_data.peek() != next {
                repo_scope_data.set(next.clone());
            }
        });
    }

    // Consume a repo-scope toggle requested by the modal picker and persist it. Mirrors the
    // `add_pending` effect: find/create the repo-local selection for the rule (chosen_option
    // from the corpus default), add/remove the repo (dropping the selection when its repos
    // empty), POST via `save_ruleset`, toast, and bump `refresh` so the modal re-renders.
    {
        let mut repo_scope_pending = repo_scope_pending;
        let corpus_scope = corpus.clone();
        let proj_scope = proj.clone();
        let mut refresh_scope = refresh;
        use_effect(move || {
            let Some((rule_id, repo, add)) = repo_scope_pending.read().clone() else {
                return;
            };
            repo_scope_pending.set(None);
            let Some(mut p) = proj_scope.clone() else {
                return;
            };
            let corpus_by_id: std::collections::HashMap<String, ProposedRuleView> = corpus_scope
                .iter()
                .map(|r| (r.id.clone(), r.clone()))
                .collect();
            let changed = apply_repo_scope(&mut p, &rule_id, &repo, add, &corpus_by_id);
            if !changed {
                return;
            }
            let pid = p.id.clone();
            let body = build_ruleset_json(&p);
            let verb = if add {
                "Added rule to"
            } else {
                "Removed rule from"
            };
            spawn(async move {
                if save_ruleset(&pid, body).await {
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Info,
                        format!("{verb} {repo}."),
                    );
                    refresh_scope += 1;
                } else {
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Error,
                        "Could not update the ruleset.",
                    );
                }
            });
        });
    }

    // The rule file a refused inspection start named (#816), opened here by its Show.
    let rule_file_focus = try_consume_context::<RuleFileFocus>();
    let focused_file = rule_file_focus.and_then(|RuleFileFocus(f)| f());

    rsx! {
        div { class: "page page-wide",
            p { class: "eyebrow", "Project" }
            h1 { class: "h1", "Rules" }
            if let Some(file) = focused_file {
                RuleFileProblemBand {
                    file,
                    on_close: move |()| {
                        if let Some(RuleFileFocus(mut f)) = rule_file_focus {
                            f.set(None);
                        }
                    },
                }
            }
            p { class: "lede", "Manage the active project's ruleset: repo-local rules, the cross-repo (API contract) rules, the process (commit/PR) rules, and your custom rules. The cross-repo and process rules live at the project level (no repo owns them); the engine's gates read them here. Editing produces one emit that upserts the repo files and the project config — custom rules are preserved." }

            div { class: "proj-bar",
                span { class: "proj-label", "Project:" }
                if proj_list.is_empty() {
                    span { class: "proj-none", "none yet" }
                }
                for p in proj_list.iter() {
                    {
                        let id = p.id.clone();
                        let is_active = proj.as_ref().map(|a| a.id == p.id).unwrap_or(false);
                        let cls = if is_active { "proj-chip on" } else { "proj-chip" };
                        rsx! {
                            button {
                                class: "{cls}",
                                onclick: move |_| {
                                    let id = id.clone();
                                    spawn(async move { if set_active_project(&id).await { refresh += 1; } });
                                },
                                "{p.name}"
                            }
                        }
                    }
                }
                input {
                    class: "addressee-input",
                    placeholder: "new project name",
                    value: "{new_name}",
                    oninput: move |e| new_name.set(e.value()),
                }
                button {
                    class: "btn-restart",
                    onclick: move |_| {
                        let n = new_name();
                        if n.trim().is_empty() { return; }
                        spawn(async move { if create_project(&n, Vec::new()).await.is_some() { refresh += 1; } });
                        new_name.set(String::new());
                    },
                    "New project"
                }
            }

            match &proj {
                None => rsx! {
                    p { class: "section-hint", "Create a project, then onboard repos into it (the Onboard tab) to populate its ruleset." }
                },
                Some(p) => {
                    // Clone everything from `p` up-front so closures below can move owned values
                    // without borrowing the match-arm `p` ref (which doesn't live long enough
                    // for the 'static EventHandler / spawn closures).
                    let p_owned: ProjectView = p.clone();
                    let export = serde_json::to_string_pretty(&serde_json::json!({
                        "selections": p.ruleset.selections.iter().map(|s| serde_json::json!({"rule_id": s.rule_id, "chosen_option": s.chosen_option, "repos": s.repos})).collect::<Vec<_>>(),
                        "cross_repo": p.ruleset.cross_repo.iter().map(|s| serde_json::json!({"rule_id": s.rule_id, "repos": s.repos})).collect::<Vec<_>>(),
                        "process": p.ruleset.process.iter().map(|s| serde_json::json!({"rule_id": s.rule_id, "repos": s.repos})).collect::<Vec<_>>(),
                        "custom": p.ruleset.custom.iter().map(|c| serde_json::json!({"name": c.name, "body": c.body, "domain": c.domain})).collect::<Vec<_>>(),
                    })).unwrap_or_default();
                    let pid = p.id.clone();
                    let pid_rec = p.id.clone();
                    let pid_emit_local = p.id.clone();
                    let pid_sup = p.id.clone();
                    let pid_health = p.id.clone();
                    let pid_drift = p.id.clone();
                    let p_t1 = p_owned.clone();
                    let p_t2 = p_owned.clone();
                    let corpus_t1 = corpus.clone();
                    let corpus_t2 = corpus.clone();
                    rsx! {
                        // The modal host is rendered at this subtree root (outside the chorale
                        // tables) to avoid the ghost-click-eater bug. option_picked persists
                        // the chosen option immediately on every pick.
                        RulesDetailModalHost {
                            // Persistence is handled exactly once by the `chosen_ctx` watcher in
                            // ProjectRulesTable: the option button writes the pick into `chosen_ctx`,
                            // which the watcher observes and saves (via the SHARED `apply_chosen_option`
                            // transform, so adopting a not-yet-selected process / cross-repo rule works
                            // the same way). This handler previously ALSO saved + toasted on the same
                            // click, producing a duplicate write and a duplicate "Option saved." toast.
                            // Leave it as a no-op so there is a single save path.
                            on_option_picked: move |_: (String, String)| {}
                        }

                        // Broken-path health check (issue #33): up top so a path that doesn't
                        // resolve to a local checkout is the first thing the architect sees.
                        RepoHealthPanel { project_id: pid_health }

                        // pw/cockpit-ui Feature 2: rule-drift notice. Shows rules whose corpus
                        // entry changed since they were adopted, with inline diffs and "Update".
                        RuleDriftNotice { project_id: pid_drift }

                        // Table 1: the project's applied rules, filterable by repo, with
                        // option-edit (via modal) and remove-from-repo actions.
                        p { class: "section-label", "Project rules (applied)" }
                        p { class: "section-hint", "Rules the project has selected. Filter by repo to focus on one repo\u{2019}s rules. Click a row to edit the chosen option; select rows and use Remove to drop them from a repo. Cross-repo and process rules are project-level (no repo owns them) and always show." }
                        // Keyed wrapper divs remount the table components (and their use_hook
                        // row ids) when the ruleset or corpus changes. The key is on the div
                        // itself, which IS the first node of each expression block below.
                        {
                            // The corpus length MUST be part of this key. `ProjectRulesTable`
                            // mints its rows once (via use_hook) by joining each selection
                            // against `corpus_by_id`. On first paint `corpus_res` is still
                            // resolving, so `corpus` is the empty fallback and every
                            // `AppliedRuleRow.corpus` is None — which is what made the detail
                            // modal show a stub for every rule. Keying on `corpus.len()`
                            // remounts the table the moment the corpus resolves, re-minting the
                            // rows with their real corpus join. (Table 2's key already does this.)
                            let t1_key = format!("pt-{}-{}-{}-{}-{}-{}", refresh(), p_owned.ruleset.selections.len(), p_owned.ruleset.cross_repo.len(), p_owned.ruleset.process.len(), corpus.len(), repo_filter());
                            rsx! {
                                div {
                                    key: "{t1_key}",
                                    ProjectRulesTable {
                                        project: p_t1,
                                        corpus: corpus_t1,
                                        refresh,
                                        goto_repo,
                                        repo_filter,
                                    }
                                }
                            }
                        }

                        // Table 2: the full corpus, with "Applied to" and "Add to repo".
                        p { class: "section-label", "All rules (corpus reference)" }
                        p { class: "section-hint", "Every rule in the corpus. \u{201c}Applied to\u{201d} shows which project repos already have it. Use the add-to-repo panel below the table to add a rule to a new repo. Click a rule row to read its full context. Use \u{201c}View in project rules\u{201d} to jump Table 1\u{2019}s filter to a repo." }
                        {
                            let t2_key = format!("at-{}-{}", refresh(), corpus.len());
                            rsx! {
                                div {
                                    key: "{t2_key}",
                                    AllRulesTable {
                                        project: p_t2,
                                        corpus: corpus_t2,
                                        refresh,
                                        goto_repo,
                                    }
                                }
                            }
                        }

                        div { class: "rules-sections",
                            RuleCount { label: "Repo-local rules", n: p_owned.ruleset.selections.len() }
                            RuleCount { label: "Cross-repo rules (API contracts)", n: p_owned.ruleset.cross_repo.len() }
                            RuleCount { label: "Process rules (commit/PR)", n: p_owned.ruleset.process.len() }
                            RuleCount { label: "Custom rules", n: p_owned.ruleset.custom.len() }
                        }

                        SuppressionsPanel { project_id: pid_sup }

                        CiRulesPanel {
                            repos: p_owned.repos.clone(),
                            rules: ci_rule_items_from_selections(&p_owned.ruleset.selections, &corpus),
                        }

                        // Emit: write this project's ruleset (base selections + custom) into each
                        // repo's LOCAL working copy. Rules ONLY ever emit locally; the cascade
                        // toggles below escalate from there (each requires the previous):
                        // commit onto a managed branch → push it → open a PR.
                        div { class: "rules-emit",
                            button {
                                class: "btn-run",
                                disabled: emitting_local() || source_block.is_some(),
                                onclick: move |_| {
                                    let id = pid_emit_local.clone();
                                    let (b, pu, pr) = (emit_branch(), emit_push(), emit_pr());
                                    emitting_local.set(true);
                                    spawn(async move {
                                        let (ok, msg) = emit_project_local(&id, b, pu, pr).await;
                                        crate::toast::push_toast(
                                            toasts,
                                            if ok { crate::toast::ToastKind::Info } else { crate::toast::ToastKind::Error },
                                            msg,
                                        );
                                        emitting_local.set(false);
                                    });
                                },
                                if emitting_local() { "Emitting…" } else { "Emit rules locally" }
                            }
                            if let Some(block) = source_block.clone() {
                                crate::source_ui::ScanBlockNotice { block }
                            }
                            // Cascading toggles. Unchecking a level clears the deeper ones so a
                            // request can never be branch=false but push=true.
                            label { class: "emit-toggle",
                                input {
                                    r#type: "checkbox",
                                    checked: emit_branch(),
                                    onchange: move |e| {
                                        let on = e.checked();
                                        emit_branch.set(on);
                                        if !on { emit_push.set(false); emit_pr.set(false); }
                                    },
                                }
                                "Save emits on a new branch"
                            }
                            label { class: if emit_branch() { "emit-toggle" } else { "emit-toggle disabled" },
                                input {
                                    r#type: "checkbox",
                                    checked: emit_push(),
                                    disabled: !emit_branch(),
                                    onchange: move |e| {
                                        let on = e.checked();
                                        emit_push.set(on);
                                        if !on { emit_pr.set(false); }
                                    },
                                }
                                "Push to GitHub"
                            }
                            label { class: if emit_push() { "emit-toggle" } else { "emit-toggle disabled" },
                                input {
                                    r#type: "checkbox",
                                    checked: emit_pr(),
                                    disabled: !emit_push(),
                                    onchange: move |e| emit_pr.set(e.checked()),
                                }
                                "Open a PR"
                            }
                            span { class: "rules-emit-hint", "Rebuilds each repo's AGENTS.md / CONVENTIONS.md / gate config from this project's ruleset into the local checkout. Custom rules are always carried through. Push and Open-a-PR require a connected GitHub token." }
                        }

                        // Reconcile: read what's ACTUALLY in the repos and rehydrate
                        // each rule's source (alternatives + context) from the rule-bank.
                        p { class: "section-label", "Applied in the repos (reconciled with the rule-bank)" }
                        p { class: "section-hint", "Reads each repo's emitted gate config (the ground truth of what's applied) and matches every rule id back to its source rule — so you see the alternatives and context, not just the adopted directive. Needs GitHub connected." }
                        button {
                            class: "btn-restart",
                            disabled: reconciling(),
                            onclick: move |_| {
                                let id = pid_rec.clone();
                                reconciling.set(true);
                                spawn(async move {
                                    let res = fetch_reconcile(&id).await;
                                    let n = res.as_ref().map(|v| v.len()).unwrap_or(0);
                                    applied.set(res);
                                    // Reconcile adopts the repos' rules into the project; refresh
                                    // the resources so the selected-rules table reflects it.
                                    refresh += 1;
                                    crate::toast::push_toast(
                                        toasts,
                                        if n > 0 { crate::toast::ToastKind::Info } else { crate::toast::ToastKind::Warning },
                                        if n > 0 {
                                            format!("Reconciled {n} rule(s) from the repos into this project's selections.")
                                        } else {
                                            "No rules found in the repos (nothing emitted locally yet, or no local clones).".to_string()
                                        },
                                    );
                                    reconciling.set(false);
                                });
                            },
                            if reconciling() { "Reconciling…" } else { "Reconcile with repos" }
                        }
                        if let Some(rules) = applied() {
                            div { class: "applied-list",
                                if rules.is_empty() {
                                    p { class: "section-hint", "No rules found in the repos (nothing emitted locally yet, or no local clones to read)." }
                                }
                                for r in rules.iter() {
                                    div { class: "applied-rule",
                                        div { class: "applied-rule-head",
                                            span { class: "applied-rule-id", "{r.id}" }
                                            span { class: "applied-rule-repo", "{r.repo}" }
                                            if r.is_custom { span { class: "applied-tag custom", "custom" } }
                                            if !r.in_corpus && !r.is_custom { span { class: "applied-tag drift", "not in rule-bank" } }
                                        }
                                        if !r.title.is_empty() && r.title != r.id {
                                            p { class: "applied-rule-title", "{r.title}" }
                                        }
                                        if !r.summary.is_empty() {
                                            p { class: "applied-rule-summary", "{r.summary}" }
                                        }
                                        if !r.options.is_empty() {
                                            div { class: "applied-options",
                                                for o in r.options.iter() {
                                                    {
                                                        let is_chosen = r.chosen_option.as_deref() == Some(o.id.as_str());
                                                        let cls = if is_chosen { "applied-option chosen" } else { "applied-option" };
                                                        rsx! {
                                                            div { class: "{cls}", title: "{o.directive}",
                                                                span { class: "applied-option-mark", if is_chosen { "● chosen" } else { "○" } }
                                                                span { class: "applied-option-label", "{o.label}" }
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
                        // Custom rules editor: add/edit (by name) + a grouped table.
                        p { class: "section-label", "Custom rules" }
                        p { class: "section-hint", "Your own rules — no corpus source. They're carried into every emit and removed only when you delete them here. Adding a name that already exists edits it." }
                        {
                            let pid_add = p_owned.id.clone();
                            let custom_rules = p_owned.ruleset.custom.clone();
                            let project_id_cr = p_owned.id.clone();
                            let cr_repo_opts = p_owned.repos.clone();
                            rsx! {
                                // Adopts the same .custom-rule-editor/-actions structure the
                                // scan-side editor uses (rules.rs ~4596), instead of the
                                // ad-hoc routine-* classes this form used before.
                                div { class: "custom-rule-editor",
                                    input { class: "addressee-input", placeholder: "name", value: "{cr_name}", oninput: move |e| cr_name.set(e.value()) }
                                    // Repo scoping: which repos this custom rule applies to. None checked = all repos.
                                    div { class: "repo-multiselect",
                                        span { class: "repo-multiselect-label", "Applies to:" }
                                        if cr_repo_opts.is_empty() {
                                            span { class: "section-hint", "no repos in this project yet" }
                                        }
                                        for repo in cr_repo_opts.iter() {
                                            {
                                                let repo = repo.clone();
                                                let checked = cr_repos().contains(&repo);
                                                rsx! {
                                                    label { class: "emit-toggle",
                                                        input {
                                                            r#type: "checkbox",
                                                            checked,
                                                            onchange: move |e| {
                                                                let mut v = cr_repos();
                                                                if e.checked() {
                                                                    if !v.contains(&repo) { v.push(repo.clone()); }
                                                                } else {
                                                                    v.retain(|r| r != &repo);
                                                                }
                                                                cr_repos.set(v);
                                                            },
                                                        }
                                                        "{repo}"
                                                    }
                                                }
                                            }
                                        }
                                        if cr_repos().is_empty() {
                                            span { class: "repo-multiselect-hint", "(all repos)" }
                                        }
                                    }
                                    textarea { class: "routine-intent-input", rows: "3", placeholder: "the directive the agent should follow…", value: "{cr_body}", oninput: move |e| cr_body.set(e.value()) }
                                    div { class: "custom-rule-editor-actions",
                                        button {
                                            class: "btn-run",
                                            onclick: move |_| {
                                                let (name, body, repos) = (cr_name(), cr_body(), cr_repos());
                                                if name.trim().is_empty() || body.trim().is_empty() { return; }
                                                let pid = pid_add.clone();
                                                // Clear the inputs only after a confirmed save so a
                                                // failed request doesn't silently discard the typed rule.
                                                spawn(async move {
                                                    if add_custom_rule(&pid, &name, &body, &repos).await {
                                                        refresh += 1;
                                                        cr_name.set(String::new());
                                                        cr_body.set(String::new());
                                                        cr_repos.set(Vec::new());
                                                    } else {
                                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not save the custom rule.");
                                                    }
                                                });
                                            },
                                            "Save custom rule"
                                        }
                                    }
                                }
                                if !custom_rules.is_empty() {
                                    CustomRulesTable { key: "cr-{refresh()}-{custom_rules.len()}", custom: custom_rules, project_id: project_id_cr, refresh }
                                }
                            }
                        }

                        p { class: "section-label", "Export ruleset (source of truth)" }
                        textarea { class: "routine-prompt-input", rows: "8", readonly: true, value: "{export}" }
                        {
                            let export_dl = export.clone();
                            rsx! {
                                button {
                                    class: "btn-restart",
                                    onclick: move |_| {
                                        let json = export_dl.clone();
                                        spawn(async move {
                                            if save_json_file("ruleset.json", json).await {
                                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Ruleset saved to disk.");
                                            }
                                        });
                                    },
                                    "Save JSON…"
                                }
                            }
                        }
                        p { class: "section-label", "Import ruleset (updates the project only — re-emit to apply)" }
                        textarea {
                            class: "routine-prompt-input",
                            rows: "6",
                            placeholder: "paste a ruleset JSON…",
                            value: "{import_text}",
                            oninput: move |e| import_text.set(e.value()),
                        }
                        // Repo scoping for the import: which repos the imported rules target.
                        // None checked = keep the scoping that's in the imported JSON.
                        {
                            let import_repo_opts = p_owned.repos.clone();
                            rsx! {
                                div { class: "repo-multiselect",
                                    span { class: "repo-multiselect-label", "Apply imported rules to:" }
                                    for repo in import_repo_opts.iter() {
                                        {
                                            let repo = repo.clone();
                                            let checked = import_repos().contains(&repo);
                                            rsx! {
                                                label { class: "emit-toggle",
                                                    input {
                                                        r#type: "checkbox",
                                                        checked,
                                                        onchange: move |e| {
                                                            let mut v = import_repos();
                                                            if e.checked() {
                                                                if !v.contains(&repo) { v.push(repo.clone()); }
                                                            } else {
                                                                v.retain(|r| r != &repo);
                                                            }
                                                            import_repos.set(v);
                                                        },
                                                    }
                                                    "{repo}"
                                                }
                                            }
                                        }
                                    }
                                    if import_repos().is_empty() {
                                        span { class: "repo-multiselect-hint", "(keep imported scoping)" }
                                    }
                                }
                            }
                        }
                        button {
                            class: "btn-run",
                            onclick: move |_| {
                                let (id, raw, repos) = (pid.clone(), import_text(), import_repos());
                                if raw.trim().is_empty() { return; }
                                // Re-scope to the chosen repos client-side (no-op when none chosen).
                                let json = if repos.is_empty() { raw } else { apply_repos_to_ruleset(&raw, &repos) };
                                spawn(async move {
                                    if import_ruleset(&id, json).await {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, "Ruleset imported into the project (custom rules preserved). These are NOT in the repos yet — use 'Emit rules locally' to apply them.");
                                        refresh += 1;
                                    } else {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Import failed — check the JSON shape.");
                                    }
                                });
                                import_text.set(String::new());
                                import_repos.set(Vec::new());
                            },
                            "Import ruleset"
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub(in crate::cockpit) fn RuleCount(label: String, n: usize) -> Element {
    rsx! {
        div { class: "rule-count",
            span { class: "rule-count-n", "{n}" }
            span { class: "rule-count-l", "{label}" }
        }
    }
}

/// The html id of the rule file band on the Rules screen (#816).
pub(in crate::cockpit) const RULE_FILE_BAND_ID: &str = "rules-file-problem";

/// The `data-control` mark of the band's **Close** (a const, so the click tests can find it).
pub(in crate::cockpit) const CTRL_CLOSE_RULE_FILE: &str = "close-rule-file";

/// The Rules screen at one rule file that did not load (#816): where the Start inspection error
/// band's **Show** lands. The file did not load, so it is not in the rule tables below; the band
/// names it, says what is wrong and what to do, and stays until it is closed.
#[component]
pub(in crate::cockpit) fn RuleFileProblemBand(
    file: RuleFileProblemView,
    on_close: EventHandler<()>,
) -> Element {
    rsx! {
        div {
            id: "{RULE_FILE_BAND_ID}",
            class: "onboard-gate rules-file-problem",
            role: "alert",
            "data-file": "{file.path}",
            // Brought into view as it opens: Show lands on the file, not the top of a long page.
            onmounted: move |e| {
                spawn(async move {
                    let _ = e.scroll_to(dioxus::html::ScrollBehavior::Instant).await;
                });
            },
            span { class: "onboard-gate-dot" }
            div {
                p { class: "onboard-gate-h", "This rule file did not load" }
                p { class: "onboard-gate-b rules-file-path", "{file.path}" }
                p { class: "onboard-gate-b rules-file-why", "{file.problem}." }
                p { class: "onboard-gate-hint",
                    "No inspection starts until every rule file loads. Fix this file, then start the inspection again."
                }
                button {
                    class: "btn-secondary",
                    "data-control": CTRL_CLOSE_RULE_FILE,
                    onclick: move |_| on_close.call(()),
                    "Close"
                }
            }
        }
    }
}
