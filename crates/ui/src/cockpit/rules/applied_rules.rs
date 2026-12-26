use super::*;

/// What "Project rules (applied)" says while the project holds no rule. The rules ticked on the
/// Inspection screen belong to the inspection being set up; the project gets them when its
/// onboarding is completed.
pub(in crate::cockpit) const NO_PROJECT_RULES: &str =
    "No rules are saved to this project yet. The \
    rules you tick on the Inspection screen are used for the inspection there. Press \"Complete \
    onboarding\" on that screen to save them here.";

/// What the table says when the project has rules, and none for the repository chosen above it.
pub(in crate::cockpit) const NO_RULES_FOR_REPO: &str =
    "No saved rule applies to this repository. Choose \"All repos\" above to see every saved rule.";

/// A row for Table 1: a selection from the project's ruleset, joined with the full
/// corpus rule for title / domain / scope / options.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct AppliedRuleRow {
    /// From the ruleset selection.
    pub selection: RuleSelectionView,
    /// Scope bucket (selections / cross_repo / process) — drives "applies to all repos" label.
    pub bucket: SelectionBucket,
    /// Full corpus rule (may be None for custom / unknown ids).
    pub corpus: Option<ProposedRuleView>,
    /// The name of the rule's language when that language's rules are off (#1787): the rule stays
    /// saved, and an inspection does not run it.
    pub parked_language: Option<&'static str>,
}

impl AppliedRuleRow {
    fn new(
        selection: &RuleSelectionView,
        bucket: SelectionBucket,
        corpus: Option<&ProposedRuleView>,
        parking: &crate::features::LanguageParking,
    ) -> Self {
        Self {
            selection: selection.clone(),
            bucket,
            corpus: corpus.cloned(),
            parked_language: corpus
                .and_then(|r| parking.language_of(&r.domain))
                .map(|l| l.name),
        }
    }
    /// The Rule column.
    pub(super) fn rule_label(&self) -> String {
        let rule = format!("{} \u{2014} {}", self.selection.rule_id, self.title());
        match self.parked_language {
            Some(language) => format!(
                "{rule} (saved, not run: the rules for {language} are switched off in inspections)"
            ),
            None => rule,
        }
    }
    pub(super) fn domain(&self) -> String {
        self.corpus
            .as_ref()
            .map(|r| r.domain.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| domain_from_rule_id(&self.selection.rule_id))
    }
    pub(super) fn title(&self) -> String {
        self.corpus
            .as_ref()
            .map(|r| r.title.clone())
            .unwrap_or_else(|| self.selection.rule_id.clone())
    }
    pub(super) fn scope_label(&self) -> &'static str {
        match self.bucket {
            SelectionBucket::Selections => "repo-local",
            SelectionBucket::CrossRepo => "cross-repo",
            SelectionBucket::Process => "process",
        }
    }
    pub(super) fn chosen_label(&self) -> String {
        match (&self.selection.chosen_option, &self.corpus) {
            (Some(oid), Some(rule)) => rule
                .options
                .iter()
                .find(|o| &o.id == oid)
                .map(|o| o.label.clone())
                .unwrap_or_else(|| oid.clone()),
            _ => String::from("\u{2014}"),
        }
    }
}

/// Map an enforcement modality string to its badge variant (label + color).
/// Shared by applied_rule_columns, corpus_columns, and the RowCellRenderer tooltips
/// so every table uses the same visual language.
pub(in crate::cockpit) fn enforcement_badges() -> BadgeVariantMap {
    BadgeVariantMap::new()
        .with("prose", BadgeVariant::new("Prose", "gray"))
        .with("structured", BadgeVariant::new("Structured", "blue"))
        .with("mechanical", BadgeVariant::new("Mechanical", "green"))
        .with(
            "architectural",
            BadgeVariant::new("Architectural", "yellow"),
        )
        .with_fallback(BadgeVariant::new("\u{2014}", "gray"))
}

/// Return the modality definition tooltip text for a given enforcement value.
/// Used both in modal `title` attributes and in the per-cell RowCellRenderer tooltips.
pub(in crate::cockpit) fn enforcement_tooltip(enforcement: &str) -> &'static str {
    match enforcement {
        "prose"        => "A principle or idiom a human judges \u{2014} a matter of degree (rendered to AGENTS.md).",
        "structured"   => "A concrete design contract with a clear conform/violate answer; human-verified, not lint-able (CONVENTIONS.md).",
        "mechanical"   => "An existing off-the-shelf linter decides it (clippy, eslint, ruff, golangci-lint, \u{2026}).",
        "architectural"=> "Deterministic, but needs a bespoke custom checker \u{2014} no off-the-shelf linter expresses it.",
        _              => "The enforcement modality for this rule is not yet classified.",
    }
}

pub(in crate::cockpit) fn applied_rule_columns(
    domains: Vec<String>,
    provenances: Vec<String>,
    scopes: Vec<String>,
) -> Vec<ColumnDef<AppliedRuleRow>> {
    let scope_badges = BadgeVariantMap::new()
        .with("repo-local", BadgeVariant::new("Repo-local", "green"))
        .with("cross-repo", BadgeVariant::new("Cross-repo", "yellow"))
        .with("process", BadgeVariant::new("Process", "gray"));
    let verif_badges = BadgeVariantMap::new()
        .with("verified", BadgeVariant::new("\u{2713} Verified", "green"))
        .with("grounded", BadgeVariant::new("\u{29bf} Grounded", "blue"))
        .with(
            "needs_recheck",
            BadgeVariant::new("Needs re-check", "yellow"),
        )
        .with("draft", BadgeVariant::new("Draft", "gray"));
    vec![
        ColumnDef::new(ColumnId("domain"), "Domain", |r: &AppliedRuleRow| {
            CellValue::Text(r.domain())
        })
        .sortable()
        .filter(FilterKind::MultiSelect { options: domains })
        .initial_width(140.0),
        ColumnDef::new(ColumnId("rule"), "Rule", |r: &AppliedRuleRow| {
            CellValue::Text(r.rule_label())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(300.0),
        // Provenance badge sourced from the corpus join. Falls back to `draft` for
        // unknown / custom rule ids that have no corpus entry.
        // Multi-select so the architect can filter to only verified/grounded rules.
        ColumnDef::new(ColumnId("verif"), "Provenance", |r: &AppliedRuleRow| {
            CellValue::Text(
                r.corpus
                    .as_ref()
                    .map(|c| c.verification.clone())
                    .unwrap_or_else(|| "draft".to_string()),
            )
        })
        .sortable()
        .filter(FilterKind::MultiSelect {
            options: provenances,
        })
        .render_kind(RenderKind::Badge(verif_badges))
        .initial_width(140.0),
        // Multi-select: the architect can filter to repo-local / cross-repo / process.
        ColumnDef::new(ColumnId("scope"), "Scope", |r: &AppliedRuleRow| {
            CellValue::Text(r.scope_label().to_string())
        })
        .sortable()
        .filter(FilterKind::MultiSelect { options: scopes })
        .render_kind(RenderKind::Badge(scope_badges))
        .initial_width(130.0),
        ColumnDef::new(ColumnId("repos"), "Applies to", |r: &AppliedRuleRow| {
            if r.bucket != SelectionBucket::Selections {
                CellValue::Text("all repos".to_string())
            } else {
                CellValue::Text(if r.selection.repos.is_empty() {
                    "\u{2014}".to_string()
                } else {
                    r.selection.repos.join(", ")
                })
            }
        })
        .filter(FilterKind::Text)
        .initial_width(200.0),
        ColumnDef::new(ColumnId("option"), "Chosen option", |r: &AppliedRuleRow| {
            CellValue::Text(r.chosen_label())
        })
        .sortable()
        .initial_width(180.0),
        // Type (enforcement modality): prose / structured / mechanical / architectural.
        // Sourced from the corpus join; falls back to empty (shown as "—" by the badge
        // fallback) when the rule id has no corpus entry (custom / unknown ids).
        // The RowCellRenderer in ProjectRulesTable adds a `title` tooltip explaining
        // the modality definition; see `enforcement_tooltip()`.
        ColumnDef::new(ColumnId("enf_type"), "Type", |r: &AppliedRuleRow| {
            CellValue::Text(
                r.corpus
                    .as_ref()
                    .map(|c| c.enforcement.clone())
                    .unwrap_or_default(),
            )
        })
        .sortable()
        .render_kind(RenderKind::Badge(enforcement_badges()))
        .initial_width(130.0),
    ]
}

pub(in crate::cockpit) fn corpus_columns() -> Vec<ColumnDef<ProposedRuleView>> {
    let scope_badges = BadgeVariantMap::new()
        .with("repo-local", BadgeVariant::new("Repo-local", "green"))
        .with("cross-repo", BadgeVariant::new("Cross-repo", "yellow"))
        .with("process", BadgeVariant::new("Process", "gray"));
    let verif_badges = BadgeVariantMap::new()
        .with("verified", BadgeVariant::new("\u{2713} Verified", "green"))
        .with("grounded", BadgeVariant::new("\u{29bf} Grounded", "blue"))
        .with(
            "needs_recheck",
            BadgeVariant::new("Needs re-check", "yellow"),
        )
        .with("draft", BadgeVariant::new("Draft", "gray"));
    vec![
        ColumnDef::new(ColumnId("domain"), "Domain", |r: &ProposedRuleView| {
            CellValue::Text(if r.domain.is_empty() {
                "general".to_string()
            } else {
                r.domain.clone()
            })
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(140.0),
        ColumnDef::new(ColumnId("rule"), "Rule", |r: &ProposedRuleView| {
            CellValue::Text(format!("{} — {}", r.id, r.title))
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(300.0),
        // Provenance / verification badge: lets the architect see which rules are
        // human-confirmed, which are grounded in a cited source, and which are still
        // AI drafts before deciding to apply them. See `verif_badge()`.
        ColumnDef::new(ColumnId("verif"), "Provenance", |r: &ProposedRuleView| {
            CellValue::Text(r.verification.clone())
        })
        .sortable()
        .render_kind(RenderKind::Badge(verif_badges))
        .initial_width(140.0),
        ColumnDef::new(ColumnId("scope"), "Scope", |r: &ProposedRuleView| {
            CellValue::Text(r.scope.clone())
        })
        .sortable()
        .render_kind(RenderKind::Badge(scope_badges))
        .initial_width(130.0),
        ColumnDef::new(
            ColumnId("applied_to"),
            "Applied to",
            |r: &ProposedRuleView| {
                CellValue::Text(if r.repos.is_empty() {
                    String::new()
                } else {
                    r.repos.join(", ")
                })
            },
        )
        .filter(FilterKind::Text)
        .initial_width(220.0),
        // Type (enforcement modality): prose / structured / mechanical / architectural.
        // The RowCellRenderer in AllRulesTable adds a `title` tooltip explaining the
        // modality; see `enforcement_tooltip()`.
        ColumnDef::new(ColumnId("enf_type"), "Type", |r: &ProposedRuleView| {
            CellValue::Text(r.enforcement.clone())
        })
        .sortable()
        .render_kind(RenderKind::Badge(enforcement_badges()))
        .initial_width(130.0),
    ]
}

/// The saved cross-repo rules this version shows. The integration contract is checked by governed
/// development, so it is left out while that part is off; it stays saved, because every save is
/// built from the project and not from the shown rows.
pub(super) fn shown_cross_repo(project: &ProjectView) -> Vec<&RuleSelectionView> {
    let contract_shown = crate::features::on(crate::features::Feature::GovernedDevelopment);
    project
        .ruleset
        .cross_repo
        .iter()
        .filter(|s| {
            contract_shown
                || !camerata_api_types::features::is_proposed_integration_contract(
                    &s.rule_id,
                    "cross-repo",
                )
        })
        .collect()
}

/// Table 1 — the project's applied rules (selections + cross_repo + process).
/// Filterable by repo; each row is clickable to open the shared `RuleDetailModal`.
/// After an option pick in the modal the ruleset is POSTed. "Remove from repo"
/// removes the current repo from the selection's repos list (or drops the selection
/// when repos becomes empty).
#[component]
pub(in crate::cockpit) fn ProjectRulesTable(
    project: ProjectView,
    corpus: Vec<ProposedRuleView>,
    refresh: Signal<u32>,
    /// Which repo Table 2 wants Table 1 to jump to (set by "Go to repo rule").
    #[props(default)]
    goto_repo: Signal<Option<String>>,
    /// Repo filter ("" = all repos). Owned by the parent so the parent's remount
    /// key can include its value: this table mints its RowIds and table handle
    /// ONCE per mount, so it only re-applies the filter when it remounts. Keeping
    /// the filter internal made the "Filter by repo" select a dead control.
    #[props(default)]
    repo_filter: Signal<String>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut detail_rule = use_context::<Signal<Option<ProposedRuleView>>>();
    let mut chosen_ctx = use_context::<Signal<std::collections::HashMap<String, String>>>();

    // Local mutable handle to the parent-owned filter signal (Signal is Copy).
    let mut repo_filter = repo_filter;

    // Consume the goto_repo signal from Table 2: read the value, then clear in a second step.
    use_effect(move || {
        let maybe_repo = goto_repo.read().clone();
        if let Some(repo) = maybe_repo {
            repo_filter.set(repo);
            goto_repo.write().take();
        }
    });

    let corpus_by_id: std::collections::HashMap<String, ProposedRuleView> =
        corpus.iter().map(|r| (r.id.clone(), r.clone())).collect();

    // Build the flat list of applied rule rows.
    let parking = crate::features::language_parking();
    let row = |sel: &RuleSelectionView, bucket| {
        AppliedRuleRow::new(sel, bucket, corpus_by_id.get(&sel.rule_id), &parking)
    };
    let rows_data: Vec<AppliedRuleRow> = {
        let mut out = Vec::new();
        for sel in &project.ruleset.selections {
            out.push(row(sel, SelectionBucket::Selections));
        }
        for sel in shown_cross_repo(&project) {
            out.push(row(sel, SelectionBucket::CrossRepo));
        }
        for sel in &project.ruleset.process {
            out.push(row(sel, SelectionBucket::Process));
        }
        out
    };

    let empty_text = if rows_data.is_empty() {
        NO_PROJECT_RULES
    } else {
        NO_RULES_FOR_REPO
    };

    // Apply repo filter: cross_repo/process always show; selections filter by repo.
    let filtered: Vec<AppliedRuleRow> = {
        let rf = repo_filter();
        if rf.is_empty() {
            rows_data.clone()
        } else {
            rows_data
                .iter()
                .filter(|r| {
                    r.bucket != SelectionBucket::Selections
                        || r.selection.repos.iter().any(|rp| rp == &rf)
                })
                .cloned()
                .collect()
        }
    };

    // Mint RowIds ONCE per (project ruleset + filter) mount. Key the component on the
    // refresh tick so a project update remounts with fresh rows.
    let rows: Vec<(RowId, AppliedRuleRow)> =
        use_hook(move || filtered.iter().map(|r| (RowId::new(), r.clone())).collect());
    let id_map: std::collections::HashMap<RowId, AppliedRuleRow> =
        rows.iter().map(|(id, r)| (*id, r.clone())).collect();
    let id_map_click = id_map.clone();
    let id_map_remove = id_map;

    // Collect distinct values for the Domain / Provenance / Scope multi-select filters.
    // Derived from the FULL (unfiltered) rows_data so filters stay stable regardless of
    // the current repo-filter selection.
    let filter_domains: Vec<String> = {
        let mut v: Vec<String> = rows_data
            .iter()
            .map(|r| r.domain())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        v.sort();
        v
    };
    let filter_provenances: Vec<String> = {
        let mut v: Vec<String> = rows_data
            .iter()
            .map(|r| {
                r.corpus
                    .as_ref()
                    .map(|c| c.verification.clone())
                    .unwrap_or_else(|| "draft".to_string())
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        v.sort();
        v
    };
    let filter_scopes: Vec<String> = {
        let mut v: Vec<String> = rows_data
            .iter()
            .map(|r| r.scope_label().to_string())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        v.sort();
        v
    };

    let handle = use_table(move || {
        TableState::new(
            rows.clone(),
            applied_rule_columns(
                filter_domains.clone(),
                filter_provenances.clone(),
                filter_scopes.clone(),
            ),
        )
    });
    use_hook(move || {
        handle.set_pagination_mode(PaginationMode::InfiniteScroll);
        let _ = handle.set_page_size(2000);
    });

    let project_repos = project.repos.clone();
    let project_id = project.id.clone();
    let project_for_remove = project.clone();

    // After the user picks an option in RuleDetailModal (via chosen_ctx), persist it.
    // We watch chosen_ctx and when it changes relative to what's saved, POST the ruleset.
    let project_for_opt = project;
    let pid_opt = project_id.clone();
    let toasts_opt = toasts;
    let mut refresh_opt = refresh;
    let corpus_for_opt = corpus_by_id;
    use_effect(move || {
        // Build the updated ruleset with any chosen-option changes applied. This is the
        // safety-net path (the immediate on_option_picked handler is the primary one);
        // both go through the SAME `apply_chosen_option` transform so they can't diverge.
        // For every chosen (rule_id, option): update it in place if present, or ADOPT it
        // when it's a not-yet-selected project-level (process / cross-repo) rule.
        let chosen = chosen_ctx.read().clone();
        let mut p = project_for_opt.clone();
        let mut changed = false;
        for (rule_id, opt) in chosen.iter() {
            changed |= apply_chosen_option(&mut p, rule_id, opt, &corpus_for_opt);
        }
        if changed {
            let body = build_ruleset_json(&p);
            let pid = pid_opt.clone();
            spawn(async move {
                if save_ruleset(&app_folder(), &pid, body).await {
                    crate::toast::push_toast(
                        toasts_opt,
                        crate::toast::ToastKind::Info,
                        "Option saved.",
                    );
                    refresh_opt += 1;
                } else {
                    crate::toast::push_toast(
                        toasts_opt,
                        crate::toast::ToastKind::Error,
                        "Could not save the option choice.",
                    );
                }
            });
        }
    });

    let rf = repo_filter();

    // Row-cell renderer for the Type (enforcement modality) column: adds a native
    // browser `title` tooltip with the modality definition. The renderer captures
    // no signals (only a free function), so it satisfies Send + Sync.
    let applied_type_renderers = {
        let mut m: std::collections::HashMap<ColumnId, RowCellRenderer<AppliedRuleRow>> =
            std::collections::HashMap::new();
        m.insert(
            ColumnId("enf_type"),
            std::sync::Arc::new(move |r: &AppliedRuleRow, _val: &CellValue| {
                let enf = r
                    .corpus
                    .as_ref()
                    .map(|c| c.enforcement.as_str())
                    .unwrap_or("");
                let tip = enforcement_tooltip(enf);
                let label = if enf.is_empty() { "\u{2014}" } else { enf };
                rsx! { span { title: "{tip}", "{label}" } }
            }) as RowCellRenderer<AppliedRuleRow>,
        );
        RowCellRenderers::new(m)
    };

    rsx! {
        // Repo filter bar — mirrors the onboarding "Repo ruleset:" selector.
        div { class: "repo-select",
            label { class: "repo-select-label", "Filter by repo:" }
            select {
                class: "repo-select-input",
                value: "{rf}",
                onchange: move |e| repo_filter.set(e.value()),
                option { value: "", "All repos" }
                for repo in project_repos.iter() {
                    option { key: "{repo}", value: "{repo}", "{repo}" }
                }
            }
            span { class: "repo-select-hint",
                "Repo-local rules filter to the selected repo. Cross-repo and process rules always show (project-level)."
            }
        }

        CamerataTable {
            handle,
            sort_enabled: true,
            filter_enabled: true,
            selection_enabled: true,
            row_cell_renderers: applied_type_renderers,
            empty_text,
            on_row_click: Callback::new(move |rid: RowId| {
                if let Some(row) = id_map_click.get(&rid) {
                    // Prefer the full corpus entry — this is the normal path and it now
                    // resolves for every real corpus rule (the table remounts when the
                    // corpus resource loads; see the `t1_key` corpus.len() note).
                    //
                    // When `row.corpus` is None we are in one of two cases, distinguished
                    // by `is_inline_only_rule_id`:
                    //   * a TRULY inline rule (the AUDIT_RULES floor ids, ARCH-NO-SECRETS-IN-URL-1,
                    //     INTEGRATION-API-CONTRACT-1, PROCESS-CONVENTIONAL-COMMIT-1) that has
                    //     joined as a single-variant stub when the corpus is absent;
                    //   * a real corpus rule whose corpus simply hasn't loaded yet — we must
                    //     NOT pretend it is a single-variant rule. Surface a clear "still
                    //     loading" title with no fabricated decision so the architect knows
                    //     to retry rather than trusting a false "nothing to choose" note.
                    let corpus_rule = row.corpus.clone().unwrap_or_else(|| {
                        let inline = is_inline_only_rule_id(&row.selection.rule_id);
                        let title = if inline {
                            row.selection.rule_id.clone()
                        } else {
                            format!("{} (corpus still loading — reopen to see full details)", row.selection.rule_id)
                        };
                        ProposedRuleView {
                            id: row.selection.rule_id.clone(),
                            title,
                            kind: "mechanical".to_string(),
                            enforcement: String::new(),
                            options: Vec::new(),
                            default_option: None,
                            decision_question: None,
                            decision_why: None,
                            scope: row.scope_label().to_string(),
                            domain: row.domain(),
                            repos: row.selection.repos.clone(),
                            placement: String::new(),
                            finding_count: 0,
                            recommended: false,
                            is_auto_recommended: false,
                            verification: "draft".to_string(),
                            sources: Vec::new(),
                        }
                    });
                    if let Some(opt) = &row.selection.chosen_option {
                        chosen_ctx.write().insert(corpus_rule.id.clone(), opt.clone());
                    }
                    detail_rule.set(Some(corpus_rule));
                }
            }),
        }

        // Remove-from-repo action: removes the currently-filtered repo from the selection's
        // repos list; if repos becomes empty, the selection is dropped entirely.
        div { class: "rules-table-toolbar",
            button {
                class: "btn-restart",
                title: if rf.is_empty() { "Select a repo filter first to remove a rule from a specific repo" } else { "Remove selected rules from the current repo filter" },
                disabled: rf.is_empty(),
                onclick: move |_| {
                    let sel = handle.selected_ids();
                    if sel.is_empty() { return; }
                    let repo_to_remove = repo_filter();
                    if repo_to_remove.is_empty() { return; }
                    let rows: Vec<AppliedRuleRow> = sel.iter()
                        .filter_map(|id| id_map_remove.get(id).cloned())
                        .collect();
                    let mut p = project_for_remove.clone();
                    let pid = project_id.clone();
                    let mut changed = false;
                    // Update selections.
                    for row in &rows {
                        if row.bucket == SelectionBucket::Selections {
                            if let Some(s) = p.ruleset.selections.iter_mut().find(|s| s.rule_id == row.selection.rule_id) {
                                // Only count a real removal: if the repo wasn't on this
                                // selection, `retain` is a no-op and we must not report
                                // (or save) a change we didn't make.
                                let before = s.repos.len();
                                s.repos.retain(|r| r != &repo_to_remove);
                                if s.repos.len() != before {
                                    changed = true;
                                }
                            }
                        }
                    }
                    // Drop selections with no repos left.
                    p.ruleset.selections.retain(|s| !s.repos.is_empty());
                    if changed {
                        let body = build_ruleset_json(&p);
                        let mut refresh = refresh;
                        spawn(async move {
                            if save_ruleset(&app_folder(), &pid, body).await {
                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("Removed rule(s) from {repo_to_remove}."));
                                refresh += 1;
                            } else {
                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not update the ruleset.");
                            }
                        });
                    }
                },
                "Remove selected from \u{201c}{rf}\u{201d}"
            }
            span { class: "rules-table-hint",
                "Click a row to edit the chosen option. Select rows + Remove to drop them from a repo."
            }
        }
    }
}

/// Table 2 — the full corpus, with "Applied to" chips and an "Add to repo" control
/// per row. Clicking "Go to repo rule" sets the Table-1 repo filter and focuses
/// that view.
#[component]
pub(in crate::cockpit) fn AllRulesTable(
    project: ProjectView,
    corpus: Vec<ProposedRuleView>,
    refresh: Signal<u32>,
    /// Signal Table 1 to switch its repo filter to this repo.
    goto_repo: Signal<Option<String>>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut detail_rule = use_context::<Signal<Option<ProposedRuleView>>>();

    // Build a map: rule_id -> Vec<repo> it's currently applied to.
    let applied_repos: std::collections::HashMap<String, Vec<String>> = {
        let mut m: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();
        for sel in project
            .ruleset
            .selections
            .iter()
            .chain(project.ruleset.cross_repo.iter())
            .chain(project.ruleset.process.iter())
        {
            m.entry(sel.rule_id.clone())
                .or_default()
                .extend(sel.repos.clone());
        }
        m
    };
    // Annotate the corpus with its currently-applied repos for the table column.
    let annotated: Vec<ProposedRuleView> = corpus
        .iter()
        .map(|r| {
            let mut rv = r.clone();
            rv.repos = applied_repos.get(&r.id).cloned().unwrap_or_default();
            // deduplicate
            rv.repos.sort();
            rv.repos.dedup();
            rv
        })
        .collect();

    // Mint row ids ONCE per mount.
    let rows: Vec<(RowId, ProposedRuleView)> = use_hook({
        let annotated = annotated.clone();
        move || {
            annotated
                .iter()
                .map(|r| (RowId::new(), r.clone()))
                .collect()
        }
    });
    let id_map: std::collections::HashMap<RowId, ProposedRuleView> =
        rows.iter().map(|(id, r)| (*id, r.clone())).collect();
    let id_map_click = id_map;

    let handle = use_table(move || TableState::new(rows.clone(), corpus_columns()));
    use_hook(move || {
        handle.set_pagination_mode(PaginationMode::InfiniteScroll);
        let _ = handle.set_page_size(5000);
    });

    let project_repos = project.repos.clone();
    let project_id = project.id.clone();

    // The "Add to repo" action, handled below the table (not in a row renderer — row
    // renderers are Arc<dyn Fn...> + Send + Sync and can't capture Dioxus signals).
    // Signal<Option<(rule_id, repo)>>: set by the per-rule selects; use_effect acts on it.
    let mut add_pending: Signal<Option<(String, String)>> = use_signal(|| None);
    let project_for_add = project.clone();
    let pid_add = project_id;
    let mut refresh_add = refresh;
    use_effect(move || {
        let maybe = add_pending.read().clone();
        if let Some((rule_id, repo)) = maybe {
            add_pending.set(None);
            let mut p = project_for_add.clone();
            let pid = pid_add.clone();
            // Scope + default option come from the corpus.
            let corpus_rule = corpus.iter().find(|r| r.id == rule_id).cloned();
            let default_opt = corpus_rule.as_ref().and_then(|r| r.default_option.clone());
            let scope_bucket = corpus_rule
                .as_ref()
                .map(bucket_of)
                .unwrap_or(SelectionBucket::Selections);
            match scope_bucket {
                SelectionBucket::CrossRepo => {
                    if let Some(sel) = p
                        .ruleset
                        .cross_repo
                        .iter_mut()
                        .find(|s| s.rule_id == rule_id)
                    {
                        if !sel.repos.contains(&repo) {
                            sel.repos.push(repo.clone());
                        }
                    } else {
                        p.ruleset.cross_repo.push(RuleSelectionView {
                            rule_id: rule_id.clone(),
                            chosen_option: default_opt,
                            repos: vec![repo.clone()],
                        });
                    }
                }
                SelectionBucket::Process => {
                    if let Some(sel) = p.ruleset.process.iter_mut().find(|s| s.rule_id == rule_id) {
                        if !sel.repos.contains(&repo) {
                            sel.repos.push(repo.clone());
                        }
                    } else {
                        p.ruleset.process.push(RuleSelectionView {
                            rule_id: rule_id.clone(),
                            chosen_option: default_opt,
                            repos: vec![repo.clone()],
                        });
                    }
                }
                SelectionBucket::Selections => {
                    if let Some(sel) = p
                        .ruleset
                        .selections
                        .iter_mut()
                        .find(|s| s.rule_id == rule_id)
                    {
                        if !sel.repos.contains(&repo) {
                            sel.repos.push(repo.clone());
                        }
                    } else {
                        p.ruleset.selections.push(RuleSelectionView {
                            rule_id: rule_id.clone(),
                            chosen_option: default_opt,
                            repos: vec![repo.clone()],
                        });
                    }
                }
            }
            let body = build_ruleset_json(&p);
            spawn(async move {
                if save_ruleset(&app_folder(), &pid, body).await {
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Info,
                        format!("Added rule to {repo}."),
                    );
                    refresh_add += 1;
                } else {
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Error,
                        "Could not update the ruleset.",
                    );
                }
            });
        }
    });

    // Row-cell renderer for the Type (enforcement modality) column in the corpus
    // (all-rules) table: adds a native browser `title` tooltip with the definition.
    let corpus_type_renderers = {
        let mut m: std::collections::HashMap<ColumnId, RowCellRenderer<ProposedRuleView>> =
            std::collections::HashMap::new();
        m.insert(
            ColumnId("enf_type"),
            std::sync::Arc::new(move |r: &ProposedRuleView, _val: &CellValue| {
                let enf = r.enforcement.as_str();
                let tip = enforcement_tooltip(enf);
                let label = if enf.is_empty() { "\u{2014}" } else { enf };
                rsx! { span { title: "{tip}", "{label}" } }
            }) as RowCellRenderer<ProposedRuleView>,
        );
        RowCellRenderers::new(m)
    };

    rsx! {
        // The chorale table: "Applied to" column shows the repos (comma-joined text from
        // the accessor). Row click opens the rule detail modal.
        CamerataTable {
            handle,
            sort_enabled: true,
            filter_enabled: true,
            row_cell_renderers: corpus_type_renderers,
            on_row_click: Callback::new(move |rid: RowId| {
                if let Some(r) = id_map_click.get(&rid) {
                    // Opening the detail modal is a READ. Writing the default option
                    // into chosen_ctx here made the save-watcher rewrite the ruleset
                    // (resetting a non-default choice to default, or adopting an
                    // unadopted process/cross-repo rule) just from a row click.
                    // Only an explicit option-button click may mutate chosen_ctx.
                    detail_rule.set(Some(r.clone()));
                }
            }),
        }

        // Per-rule actions below the table: "Add to repo" and "Go to repo rule".
        // These are here (not in a row renderer) because row renderers are Send+Sync
        // and cannot capture Dioxus signals. The list shows ALL corpus rules for
        // which the project has at least one repo they are not yet on.
        {
            let actionable: Vec<&ProposedRuleView> = annotated.iter().filter(|r| {
                project.repos.iter().any(|rp| !r.repos.contains(rp))
                || !r.repos.is_empty()  // also show go-to for applied rules
            }).collect();
            if actionable.is_empty() {
                rsx! {}
            } else {
                let unapplied_count = annotated.iter().filter(|r| {
                    project.repos.iter().any(|rp| !r.repos.contains(rp))
                }).count();
                rsx! {
                    details { class: "add-to-repo-details",
                        summary { class: "add-to-repo-summary",
                            "Rule actions \u{2014} add to repo, go to project rules ({unapplied_count} rules have repos they\u{2019}re not yet on)"
                        }
                        div { class: "add-to-repo-list",
                            for rule in annotated.iter() {
                                {
                                    let missing_repos: Vec<String> = project_repos.iter()
                                        .filter(|rp| !rule.repos.contains(rp))
                                        .cloned()
                                        .collect();
                                    let first_applied = rule.repos.first().cloned();
                                    let rule_id = rule.id.clone();
                                    let rule_title = rule.title.clone();
                                    let has_actions = !missing_repos.is_empty() || first_applied.is_some();
                                    if has_actions {
                                        let mut add_pending = add_pending;
                                        rsx! {
                                            div { key: "{rule_id}", class: "add-to-repo-row",
                                                span { class: "add-to-repo-rule-id", "{rule_id}" }
                                                span { class: "add-to-repo-rule-title", "{rule_title}" }
                                                if !missing_repos.is_empty() {
                                                    select {
                                                        class: "add-to-repo-select",
                                                        onchange: {
                                                            move |e: Event<FormData>| {
                                                                let repo = e.value();
                                                                if repo.is_empty() { return; }
                                                                add_pending.set(Some((rule_id.clone(), repo)));
                                                            }
                                                        },
                                                        option { value: "", "Add to repo\u{2026}" }
                                                        for repo in missing_repos.iter() {
                                                            option { key: "{repo}", value: "{repo}", "{repo}" }
                                                        }
                                                    }
                                                }
                                                if let Some(first_repo) = first_applied {
                                                    button {
                                                        class: "btn-edit-sm go-to-repo-btn",
                                                        title: "Jump Table 1\u{2019}s filter to this repo",
                                                        onclick: move |_| { goto_repo.set(Some(first_repo.clone())); },
                                                        "\u{2197} View in project rules"
                                                    }
                                                }
                                            }
                                        }
                                    } else {
                                        rsx! {}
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
