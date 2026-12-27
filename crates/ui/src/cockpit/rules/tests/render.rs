use super::*;

// RuleCount: a tiny prop-only stat badge (no hooks, no context).
#[test]
fn rule_count_renders_number_and_label() {
    fn harness() -> Element {
        rsx! {
            RuleCount { label: "Applied rules".to_string(), n: 7 }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("rule-count"), "wrapper class; html=\n{html}");
    assert!(html.contains("rule-count-n"), "number class; html=\n{html}");
    assert!(html.contains("rule-count-l"), "label class; html=\n{html}");
    assert!(html.contains(">7<"), "the count renders; html=\n{html}");
    assert!(
        html.contains("Applied rules"),
        "the label renders; html=\n{html}"
    );
}

// SuppressionsPanel: hidden-by-default panel. Its use_resource is gated on `requested`
// (false on mount) so nothing is fetched; we assert the head + the press-Refresh hint.
// It does NOT read use_context, so no provider is needed.
#[test]
fn suppressions_panel_renders_head_and_press_refresh_hint() {
    fn harness() -> Element {
        rsx! {
            SuppressionsPanel { project_id: "proj-1".to_string() }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("sups-panel"), "panel wrapper; html=\n{html}");
    assert!(
        html.contains("Suppressions (waived findings)"),
        "section label; html=\n{html}"
    );
    assert!(
        html.contains("Refresh"),
        "the Refresh button; html=\n{html}"
    );
    // Before Refresh is pressed the panel shows the press-Refresh hint, not a table.
    assert!(
        html.contains("Press Refresh to list the waivers"),
        "the hidden-until-refresh hint; html=\n{html}"
    );
    assert!(
        !html.contains("sups-table"),
        "no table before Refresh; html=\n{html}"
    );
}

fn drift_entry(legacy: bool, applied: Option<u32>, current: Option<u32>) -> RuleDriftEntry {
    RuleDriftEntry {
        rule_id: "R-1".to_string(),
        title: String::new(),
        applied_directive: String::new(),
        corpus_directive: String::new(),
        repos: Vec::new(),
        legacy_baseline: legacy,
        applied_version: applied,
        current_version: current,
    }
}

// The server reports a baseline written by an older build as `changed: null` +
// `legacy_baseline: true`. The entry must deserialize both that and the pre-version shape
// (no version / legacy keys at all) without error.
#[test]
fn rule_drift_entry_deserializes_legacy_flag_and_versions() {
    let entry: RuleDriftEntry = serde_json::from_value(serde_json::json!({
        "rule_id": "R-1",
        "changed": null,
        "legacy_baseline": true,
        "applied_version": null,
        "current_version": 3,
    }))
    .expect("the new shape deserializes");
    assert!(entry.legacy_baseline);
    assert_eq!(entry.applied_version, None);
    assert_eq!(entry.current_version, Some(3));

    let old: RuleDriftEntry =
        serde_json::from_value(serde_json::json!({ "rule_id": "R-2", "changed": true }))
            .expect("a pre-version server response still deserializes");
    assert!(!old.legacy_baseline);
    assert_eq!(old.applied_version, None);
}

#[test]
fn drift_counts_split_real_changes_from_unknown_legacy_baselines() {
    let entries = vec![
        drift_entry(false, Some(1), Some(2)),
        drift_entry(true, None, Some(2)),
        drift_entry(true, None, None),
    ];
    assert_eq!(drift_counts(&entries), (1, 2));
    assert_eq!(drift_counts(&[]), (0, 0));
}

// A legacy baseline must never be described as "has a corpus update": nothing is known
// to have changed, only that the old fingerprint cannot be compared.
#[test]
fn drift_notice_title_does_not_call_a_legacy_baseline_a_corpus_update() {
    assert_eq!(
        drift_notice_title(2, 0),
        "2 applied rule(s) have corpus updates"
    );
    let legacy_only = drift_notice_title(0, 3);
    assert!(
        !legacy_only.contains("corpus updates"),
        "legacy-only title must not claim an update: {legacy_only}"
    );
    assert!(legacy_only.contains('3'));
    let both = drift_notice_title(1, 2);
    assert!(both.contains("1 applied rule(s) have corpus updates"));
    assert!(both.contains('2'));
}

#[test]
fn drift_notice_hint_matches_what_is_actually_known() {
    let changed = drift_notice_hint(1, 0);
    assert!(changed.contains("adopted before their corpus entry was updated"));
    assert!(!changed.contains("older version"));

    let legacy = drift_notice_hint(0, 1);
    assert!(legacy.contains("older version"));
    assert!(
        legacy.contains("nothing is known to have changed"),
        "{legacy}"
    );

    let both = drift_notice_hint(1, 1);
    assert!(both.contains("adopted before their corpus entry was updated"));
    assert!(both.contains("older version"));
}

#[test]
fn drift_version_note_only_when_both_versions_are_known_and_differ() {
    assert_eq!(
        drift_version_note(&drift_entry(false, Some(2), Some(4))).as_deref(),
        Some("v2 to v4")
    );
    assert_eq!(
        drift_version_note(&drift_entry(false, None, Some(4))),
        None,
        "an unknown applied version must not be guessed"
    );
    assert_eq!(drift_version_note(&drift_entry(false, Some(2), None)), None);
    assert_eq!(
        drift_version_note(&drift_entry(false, Some(3), Some(3))),
        None,
        "an unchanged version is not a transition"
    );
}

// RuleDriftNotice: returns an empty Element when there is no drift. Its use_resource is
// pending on first render, so `drift` is empty and the component renders nothing. We assert
// the drift-notice wrapper is ABSENT (the no-drift branch). It reads the toast context.
#[test]
fn rule_drift_notice_renders_nothing_while_drift_pending() {
    fn harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        rsx! {
            RuleDriftNotice { project_id: "proj-1".to_string() }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    // use_resource is pending -> drift is empty -> the early `return rsx! {}` fires.
    assert!(
        !html.contains("drift-notice"),
        "no drift banner when there is no (loaded) drift; html=\n{html}"
    );
}

// ── chorale-Table SSR probe + rule-table render tests ──────────────────────
//
// PROBE (`custom_rules_table_renders_chorale_table_and_chrome`): mounts the real
// `CustomRulesTable`, which wraps a `CamerataTable` (chorale's headless Table). It
// renders CLEANLY under SSR with SYNCHRONOUS row data (the rows are passed as a prop,
// not async-loaded), so we assert chorale's column headers AND the component's own
// static chrome (the delete button + the modality legend). This is the gate the rest
// of the rule-table family was blocked on; it passing is why the grouped
// synchronous-data tables below are worth writing.
//
// `ProposedRulesTable` is deliberately NOT covered here: it depends on six+ contexts
// (chosen / viewed_repo / placement / draft_loaded / detail_rule / selected_count) and
// its real content is async-loaded, so an SSR render is loading-shell theater. See the
// structured-summary skips.

/// A minimal custom rule fixture (synchronous prop data — no async load).
fn custom_rule(name: &str, domain: &str, body: &str) -> CustomRuleView {
    CustomRuleView {
        name: name.to_string(),
        body: body.to_string(),
        domain: domain.to_string(),
    }
}

/// A minimal corpus rule fixture for the applied/all rule tables.
fn proposed_rule(id: &str, title: &str, domain: &str, scope: &str) -> ProposedRuleView {
    ProposedRuleView {
        id: id.to_string(),
        title: title.to_string(),
        kind: "review".to_string(),
        enforcement: "structured".to_string(),
        options: vec![],
        default_option: None,
        decision_question: None,
        decision_why: None,
        scope: scope.to_string(),
        domain: domain.to_string(),
        repos: vec![],
        placement: String::new(),
        finding_count: 0,
        recommended: false,
        is_auto_recommended: false,
        verification: "grounded".to_string(),
        sources: vec![],
    }
}

/// A project carrying a single repo-local applied selection so Table 1 has a real row.
fn project_with_selection() -> ProjectView {
    serde_json::from_value(serde_json::json!({
        "id": "proj-1",
        "name": "Acme",
        "repos": ["me/api"],
        "ruleset": {
            "selections": [
                { "rule_id": "RUST-DIOXUS-12", "chosen_option": "a", "repos": ["me/api"] }
            ],
            "cross_repo": [],
            "process": [],
            "custom": []
        }
    }))
    .expect("valid ProjectView fixture")
}

/// Provide the contexts every rule table reads (toasts + the rule-detail signal + the
/// per-rule chosen-option map). Without these the components panic on `use_context`.
fn provide_rule_table_contexts() {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(Option::<ProposedRuleView>::None));
    use_context_provider(|| Signal::new(std::collections::HashMap::<String, String>::new()));
}

#[test]
fn custom_rules_table_renders_chorale_table_and_chrome() {
    // THE PROBE. CustomRulesTable wraps a CamerataTable grouped by domain, with
    // synchronous prop rows. It must render chorale's headers AND the component chrome.
    fn harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        let custom = vec![
            custom_rule("house-style", "rust", "Prefer explicit error types."),
            custom_rule("no-todos", "*", "No TODO comments on main."),
        ];
        let refresh = use_signal(|| 0u32);
        rsx! {
            CustomRulesTable {
                custom,
                project_id: "proj-1".to_string(),
                refresh,
            }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    // chorale renders each column header. These are the custom-rules columns.
    assert!(html.contains("Name"), "Name header; html=\n{html}");
    assert!(
        html.contains("Directive"),
        "Directive header; html=\n{html}"
    );
    assert!(html.contains("Domain"), "Domain header; html=\n{html}");
    // The component's own static chrome below the table.
    assert!(
        html.contains("Delete selected custom rules"),
        "delete button; html=\n{html}"
    );
    assert!(
        html.contains("modality-legend"),
        "modality legend; html=\n{html}"
    );
    assert!(
        html.contains("Type modality key"),
        "legend summary; html=\n{html}"
    );
}

#[test]
fn project_rules_table_renders_repo_filter_and_table_headers() {
    // Table 1: applied rules. The repo-filter bar + the chorale table are static
    // structure (the row comes from the project's synchronous ruleset, not an async load).
    fn harness() -> Element {
        provide_rule_table_contexts();
        let project = project_with_selection();
        let corpus = vec![proposed_rule(
            "RUST-DIOXUS-12",
            "Icons render as inline SVG",
            "rust:dioxus",
            "repo-local",
        )];
        let refresh = use_signal(|| 0u32);
        let goto_repo = use_signal(|| Option::<String>::None);
        rsx! {
            ProjectRulesTable { project, corpus, refresh, goto_repo }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    // The repo-filter bar chrome.
    assert!(
        html.contains("repo-select"),
        "repo filter wrapper; html=\n{html}"
    );
    assert!(
        html.contains("Filter by repo:"),
        "filter label; html=\n{html}"
    );
    assert!(
        html.contains("All repos"),
        "the all-repos option; html=\n{html}"
    );
    // The chorale table headers for applied rules.
    assert!(html.contains("Domain"), "Domain header; html=\n{html}");
    assert!(
        html.contains("Provenance"),
        "Provenance header; html=\n{html}"
    );
    assert!(html.contains("Scope"), "Scope header; html=\n{html}");
    // The applied selection's rule id surfaces in the "Rule" cell.
    assert!(
        html.contains("RUST-DIOXUS-12"),
        "the applied rule row; html=\n{html}"
    );
}

#[test]
fn all_rules_table_renders_corpus_headers_and_rows() {
    // Table 2: the full corpus library. Rows come from the synchronous `corpus` prop,
    // so the chorale table renders headers AND a real data row under SSR.
    fn harness() -> Element {
        provide_rule_table_contexts();
        let project = project_with_selection();
        let corpus = vec![
            proposed_rule(
                "SEC-NO-HARDCODED-SECRETS-1",
                "No hardcoded secrets",
                "security",
                "cross-repo",
            ),
            proposed_rule("RUST-FMT-1", "Format with rustfmt", "rust", "repo-local"),
        ];
        let refresh = use_signal(|| 0u32);
        let goto_repo = use_signal(|| Option::<String>::None);
        rsx! {
            AllRulesTable { project, corpus, refresh, goto_repo }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    // The corpus-table column headers.
    assert!(html.contains("Domain"), "Domain header; html=\n{html}");
    assert!(
        html.contains("Provenance"),
        "Provenance header; html=\n{html}"
    );
    assert!(
        html.contains("Applied to"),
        "Applied-to header; html=\n{html}"
    );
    // Real corpus rows render (synchronous prop data, not async).
    assert!(
        html.contains("SEC-NO-HARDCODED-SECRETS-1"),
        "a corpus row; html=\n{html}"
    );
    assert!(html.contains("RUST-FMT-1"), "a corpus row; html=\n{html}");
}

// ── Adopt-an-option regression guard (bug: picking a process option in the All
//    rules table never showed up in the Project Rules (Applied) table) ──────────
//
// These two pure/SSR tests, together with the server round-trip test
// (`camerata_server::project::tests::adopting_process_option_persists_to_ruleset`),
// prove the whole chain: pick → transform adopts the process rule into the ruleset →
// persist (server) → Applied table renders it AND the search finds it.

/// The UI ADOPT-TRANSFORM layer. `apply_chosen_option` is the one shared transform both
/// persist paths use. Applying a chosen option to a project whose ruleset does NOT yet
/// contain a process rule must ADOPT it into the `process` bucket (scoped to the
/// project's repos) with the chosen option — the exact thing that was silently dropped.
#[test]
fn adopting_process_option_persists_to_ruleset() {
    let mut project = project_with_selection(); // repos: ["me/api"], process: []
    assert!(
        project.ruleset.process.is_empty(),
        "precondition: no process rule selected yet"
    );
    // A PROCESS-scope corpus rule the user opens in the All rules table.
    let corpus: std::collections::HashMap<String, ProposedRuleView> = [(
        "PROCESS-BRANCH-NAMING-1".to_string(),
        proposed_rule(
            "PROCESS-BRANCH-NAMING-1",
            "Branch naming",
            "process",
            "process",
        ),
    )]
    .into_iter()
    .collect();

    let changed = apply_chosen_option(&mut project, "PROCESS-BRANCH-NAMING-1", "b", &corpus);

    assert!(changed, "adopting a fresh process rule mutates the ruleset");
    assert_eq!(
        project.ruleset.process.len(),
        1,
        "the process rule is adopted into the process bucket"
    );
    let sel = &project.ruleset.process[0];
    assert_eq!(sel.rule_id, "PROCESS-BRANCH-NAMING-1");
    assert_eq!(
        sel.chosen_option.as_deref(),
        Some("b"),
        "the chosen option is carried onto the adopted selection"
    );
    assert_eq!(
        sel.repos,
        vec!["me/api".to_string()],
        "adopted project-level selection is scoped to the project's real repos (survives GC)"
    );
    // Idempotent: re-applying the same option is a no-op (no duplicate, no spurious save).
    let again = apply_chosen_option(&mut project, "PROCESS-BRANCH-NAMING-1", "b", &corpus);
    assert!(
        !again,
        "re-adopting the same option does not report a change"
    );
    assert_eq!(
        project.ruleset.process.len(),
        1,
        "no duplicate process selection"
    );

    // Repo-local rules are NEVER auto-adopted from an option pick (no target repo).
    let repo_local: std::collections::HashMap<String, ProposedRuleView> = [(
        "RUST-DIOXUS-99".to_string(),
        proposed_rule(
            "RUST-DIOXUS-99",
            "Some repo-local rule",
            "rust",
            "repo-local",
        ),
    )]
    .into_iter()
    .collect();
    let adopted_repo_local = apply_chosen_option(&mut project, "RUST-DIOXUS-99", "a", &repo_local);
    assert!(
        !adopted_repo_local,
        "a repo-local rule is not auto-adopted from an option pick"
    );
    assert!(
        project
            .ruleset
            .selections
            .iter()
            .all(|s| s.rule_id != "RUST-DIOXUS-99"),
        "and it is not added to any bucket"
    );
}

// ── apply_repo_scope (the "Applies to repos" picker transform) ─────────────
// The one shared, pure transform behind the modal's repo checkboxes. Mirrors
// `apply_chosen_option`: add/remove a real repo on a repo-local selection, create the
// selection on first add, drop it when its repos empty, and NEVER touch project-level
// rules.

/// A corpus map for the repo-scope tests: a repo-local rule (with a default option) and a
/// process rule (project-level, must never be repo-scoped by this path).
fn repo_scope_corpus() -> std::collections::HashMap<String, ProposedRuleView> {
    let mut repo_local = proposed_rule("RUST-FMT-1", "Format with rustfmt", "rust", "repo-local");
    repo_local.default_option = Some("a".to_string());
    [
        ("RUST-FMT-1".to_string(), repo_local),
        (
            "PROCESS-BRANCH-NAMING-1".to_string(),
            proposed_rule(
                "PROCESS-BRANCH-NAMING-1",
                "Branch naming",
                "process",
                "process",
            ),
        ),
    ]
    .into_iter()
    .collect()
}

#[test]
fn apply_repo_scope_add_creates_repo_local_selection_with_chosen_option() {
    // A project with two repos and NO selection for the repo-local rule yet.
    let mut project: ProjectView = serde_json::from_value(serde_json::json!({
        "id": "proj-1", "name": "Acme", "repos": ["me/api", "me/web"],
        "ruleset": { "selections": [], "cross_repo": [], "process": [], "custom": [] }
    }))
    .expect("valid ProjectView");
    let corpus = repo_scope_corpus();

    // Add me/api → a fresh selection is created, carrying the corpus default option.
    let changed = apply_repo_scope(&mut project, "RUST-FMT-1", "me/api", true, &corpus);
    assert!(
        changed,
        "adding a repo to an unselected repo-local rule mutates the ruleset"
    );
    assert_eq!(
        project.ruleset.selections.len(),
        1,
        "one repo-local selection created"
    );
    let sel = &project.ruleset.selections[0];
    assert_eq!(sel.rule_id, "RUST-FMT-1");
    assert_eq!(
        sel.chosen_option.as_deref(),
        Some("a"),
        "the corpus default option is carried"
    );
    assert_eq!(sel.repos, vec!["me/api".to_string()]);

    // Add me/web → extends the SAME selection (no duplicate entry).
    let changed = apply_repo_scope(&mut project, "RUST-FMT-1", "me/web", true, &corpus);
    assert!(changed);
    assert_eq!(
        project.ruleset.selections.len(),
        1,
        "still one selection, extended"
    );
    assert_eq!(
        project.ruleset.selections[0].repos,
        vec!["me/api".to_string(), "me/web".to_string()]
    );

    // Idempotent: re-adding an already-scoped repo is a no-op.
    let again = apply_repo_scope(&mut project, "RUST-FMT-1", "me/api", true, &corpus);
    assert!(!again, "re-adding a scoped repo reports no change");
}

#[test]
fn apply_repo_scope_removing_last_repo_drops_the_selection() {
    // A repo-local selection scoped to exactly one repo.
    let mut project = project_with_selection(); // selections: RUST-DIOXUS-12 -> [me/api]
    let mut repo_local = proposed_rule("RUST-DIOXUS-12", "Icons", "rust", "repo-local");
    repo_local.default_option = Some("a".to_string());
    let corpus: std::collections::HashMap<String, ProposedRuleView> =
        [("RUST-DIOXUS-12".to_string(), repo_local)]
            .into_iter()
            .collect();

    // Removing a repo the rule ISN'T scoped to is a no-op.
    let noop = apply_repo_scope(&mut project, "RUST-DIOXUS-12", "me/other", false, &corpus);
    assert!(!noop, "removing an unscoped repo reports no change");
    assert_eq!(project.ruleset.selections.len(), 1, "selection untouched");

    // Removing the LAST scoped repo drops the whole selection (repos-empty GC).
    let changed = apply_repo_scope(&mut project, "RUST-DIOXUS-12", "me/api", false, &corpus);
    assert!(changed, "removing the last repo mutates the ruleset");
    assert!(
        project.ruleset.selections.is_empty(),
        "the emptied selection is dropped (unselecting the rule)"
    );
}

#[test]
fn apply_repo_scope_never_touches_project_level_rules() {
    // A project with a PROCESS rule already selected (project-level).
    let mut project = project_with_selection();
    project.ruleset.process.push(RuleSelectionView {
        rule_id: "PROCESS-BRANCH-NAMING-1".to_string(),
        chosen_option: Some("b".to_string()),
        repos: vec!["me/api".to_string()],
    });
    let corpus = repo_scope_corpus();

    // Trying to add OR remove a repo on the process rule is a no-op — project-level rules
    // apply project-wide and are never scoped to specific repos from this picker.
    let added = apply_repo_scope(
        &mut project,
        "PROCESS-BRANCH-NAMING-1",
        "me/web",
        true,
        &corpus,
    );
    assert!(
        !added,
        "a project-level rule is not repo-scoped by this path"
    );
    let removed = apply_repo_scope(
        &mut project,
        "PROCESS-BRANCH-NAMING-1",
        "me/api",
        false,
        &corpus,
    );
    assert!(
        !removed,
        "a project-level rule is not repo-unscoped by this path"
    );
    // The process selection is byte-for-byte unchanged, and no stray repo-local selection
    // was created for the process rule.
    assert_eq!(project.ruleset.process.len(), 1);
    assert_eq!(project.ruleset.process[0].repos, vec!["me/api".to_string()]);
    assert!(
        project
            .ruleset
            .selections
            .iter()
            .all(|s| s.rule_id != "PROCESS-BRANCH-NAMING-1"),
        "the process rule never leaks into the repo-local selections bucket"
    );
}

// ── The modal's "Applies to repos" section (SSR) ───────────────────────────
// Provide the four contexts RulesDetailModalHost reads, open a rule, and assert the
// section renders checkboxes for a repo-local rule and the project-wide line for a
// process rule.

fn provide_modal_scope_contexts(open: ProposedRuleView, repos: Vec<String>) {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(Some(open)));
    use_context_provider(|| Signal::new(std::collections::HashMap::<String, String>::new()));
    use_context_provider(|| {
        Signal::new(RepoScopeData {
            project_repos: repos,
            applied: std::collections::HashMap::new(),
        })
    });
    use_context_provider(|| Signal::new(Option::<(String, String, bool)>::None));
}

#[test]
fn modal_shows_repo_checkboxes_for_repo_local_rule() {
    fn harness() -> Element {
        let rule = proposed_rule("RUST-FMT-1", "Format with rustfmt", "rust", "repo-local");
        provide_modal_scope_contexts(rule, vec!["me/api".to_string(), "me/web".to_string()]);
        rsx! {
            RulesDetailModalHost { on_option_picked: move |_: (String, String)| {} }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("Applies to repos"),
        "the section label; html=\n{html}"
    );
    assert!(
        html.contains("rule-modal-repo-scope"),
        "the checkbox container; html=\n{html}"
    );
    assert!(
        html.contains("type=\"checkbox\""),
        "at least one checkbox; html=\n{html}"
    );
    // Both project repos are offered.
    assert!(
        html.contains("me/api"),
        "first repo checkbox; html=\n{html}"
    );
    assert!(
        html.contains("me/web"),
        "second repo checkbox; html=\n{html}"
    );
    // A repo-local rule must NOT show the project-wide line.
    assert!(
        !html.contains("Applies project-wide"),
        "no project-wide line for repo-local; html=\n{html}"
    );
}

#[test]
fn modal_shows_project_wide_line_for_process_rule() {
    fn harness() -> Element {
        let rule = proposed_rule(
            "PROCESS-BRANCH-NAMING-1",
            "Branch naming",
            "process",
            "process",
        );
        provide_modal_scope_contexts(rule, vec!["me/api".to_string()]);
        rsx! {
            RulesDetailModalHost { on_option_picked: move |_: (String, String)| {} }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("Applies to repos"),
        "the section label; html=\n{html}"
    );
    assert!(
        html.contains("Applies project-wide (all repos)"),
        "the project-wide line; html=\n{html}"
    );
    // A project-level rule must NOT render repo checkboxes.
    assert!(
        !html.contains("rule-modal-repo-scope"),
        "no per-repo checkboxes for a process rule; html=\n{html}"
    );
}

/// The APPLIED-ROW rendering + SEARCH layer. Once a process rule is in
/// `project.ruleset.process`, the Applied table must (1) render a row for it, and
/// (2) match it by rule id through the SAME text-filter predicate the search box uses
/// (so the user who "searched for it" actually finds it).
#[test]
fn applied_table_includes_and_finds_process_rules() {
    // (1) It RENDERS: mount ProjectRulesTable with a process rule in the ruleset.
    fn harness() -> Element {
        provide_rule_table_contexts();
        let mut project = project_with_selection();
        project.ruleset.process.push(RuleSelectionView {
            rule_id: "PROCESS-BRANCH-NAMING-1".to_string(),
            chosen_option: Some("b".to_string()),
            repos: vec!["me/api".to_string()],
        });
        let corpus = vec![proposed_rule(
            "PROCESS-BRANCH-NAMING-1",
            "Branch naming",
            "process",
            "process",
        )];
        let refresh = use_signal(|| 0u32);
        let goto_repo = use_signal(|| Option::<String>::None);
        rsx! {
            ProjectRulesTable { project, corpus, refresh, goto_repo }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("PROCESS-BRANCH-NAMING-1"),
        "the adopted process rule renders as an Applied-table row; html=\n{html}"
    );

    // (2) The SEARCH finds it: drive the ACTUAL "Rule" column filter predicate the
    // search box uses (FilterKind::Text → CellValue::matches_filter(FilterValue::Text)).
    let process_row = AppliedRuleRow {
        parked_language: None,
        selection: RuleSelectionView {
            rule_id: "PROCESS-BRANCH-NAMING-1".to_string(),
            chosen_option: Some("b".to_string()),
            repos: vec!["me/api".to_string()],
        },
        bucket: SelectionBucket::Process,
        corpus: Some(proposed_rule(
            "PROCESS-BRANCH-NAMING-1",
            "Branch naming",
            "process",
            "process",
        )),
    };
    let cols = applied_rule_columns(vec![], vec![], vec![]);
    let rule_col = cols
        .iter()
        .find(|c| c.id == ColumnId("rule"))
        .expect("the Applied table has a Rule column");
    let cell = (rule_col.accessor)(&process_row);
    // The user typed the rule id into the Rule-column search.
    let query = chorale_core::FilterValue::Text("PROCESS-BRANCH-NAMING-1".to_string());
    assert!(
        cell.matches_filter(&query),
        "searching the Rule column for the process rule id matches its row; cell={cell:?}"
    );
    // A case-insensitive substring also matches (the filter lowercases both sides).
    let partial = chorale_core::FilterValue::Text("branch-naming".to_string());
    assert!(
        cell.matches_filter(&partial),
        "a case-insensitive substring of the rule id also finds the row; cell={cell:?}"
    );
}

// BackendEditor (`docs/design/2026-09-22_per-project-backend.md`): reads only
// `project.backend` via use_signal and the toast context, no use_resource — so both the
// CLI (default) and API seed states render deterministically under SSR with no async gap
// to account for.
fn project_with_backend(backend: &str) -> ProjectView {
    serde_json::from_value(serde_json::json!({
        "id": "proj-backend-1",
        "name": "Acme",
        "backend": backend,
    }))
    .expect("valid ProjectView fixture")
}

fn project_with_no_backend_field() -> ProjectView {
    serde_json::from_value(serde_json::json!({
        "id": "proj-backend-legacy",
        "name": "Acme Legacy",
    }))
    .expect("valid ProjectView fixture, backend absent")
}

#[test]
fn backend_editor_renders_label_and_cli_state_by_default() {
    fn harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        rsx! {
            BackendEditor { project: project_with_backend("cli") }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("backend-editor"),
        "wrapper class; html=\n{html}"
    );
    assert!(
        html.contains("Backend"),
        "the heading renders; html=\n{html}"
    );
    assert!(
        html.contains("backend-toggle"),
        "the segmented toggle renders; html=\n{html}"
    );
    // CLI is the active segment when the project backend is cli.
    assert!(
        html.contains("backend-seg backend-seg-active"),
        "the active segment class renders; html=\n{html}"
    );
    assert!(
        html.contains("CLI selected"),
        "the CLI-selected hint renders; html=\n{html}"
    );
    assert!(
        !html.contains("API selected"),
        "the API-selected hint must not render when CLI is active; html=\n{html}"
    );
}

#[test]
fn backend_editor_renders_api_state_when_project_backend_is_api() {
    fn harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        rsx! {
            BackendEditor { project: project_with_backend("api") }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("API selected"),
        "the API-selected hint renders; html=\n{html}"
    );
    assert!(
        html.contains("API selected. Runs on the Anthropic API. Needs a saved Anthropic API key."),
        "the API hint renders; html=\n{html}"
    );
    // The no-key consequence moved behind the "?": the topic must still say an API run does
    // not start until a key is saved.
    let topic = camerata_ui_core::help::inspection::backend_topic();
    assert!(
        topic
            .body
            .contains("the AI steps on this project do not run until one is saved"),
        "the no-key consequence is explained in the help topic: {}",
        topic.body
    );
    assert!(
        html.contains("aria-label=\"About Backend\""),
        "the topic is one press away; html=\n{html}"
    );
    assert!(
        !html.contains("CLI selected"),
        "the CLI-selected hint must not render when API is active; html=\n{html}"
    );
}

/// A project persisted before this field existed (or with the old, now-dead `cli_active`
/// key) has no `backend` field at all — the migration path from
/// `docs/design/2026-09-22_per-project-backend.md` must deserialize it to `Cli`, the same
/// default a freshly-created project gets.
#[test]
fn backend_editor_treats_legacy_absent_backend_field_as_cli() {
    fn harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        rsx! {
            BackendEditor { project: project_with_no_backend_field() }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("CLI selected"),
        "a legacy project with no backend field defaults to Cli; html=\n{html}"
    );
}

// ClientEngagementEditor (H2): reads only `project.client_engagement` /
// `project.client_tooling_opt_in` via use_signal, so SSR renders it deterministically.
fn render_client_engagement(project: ProjectView) -> String {
    #[component]
    fn Harness(project: ProjectView) -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        rsx! {
            ClientEngagementEditor { project }
        }
    }
    let mut vdom = VirtualDom::new_with_props(Harness, HarnessProps { project });
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

#[test]
fn client_engagement_editor_is_on_for_a_project_without_the_field() {
    let html = render_client_engagement(project_with_no_backend_field());
    assert!(html.contains("client-engagement-editor"), "html=\n{html}");
    assert!(html.contains("Client engagement"), "html=\n{html}");
    assert!(
        html.contains("Client work runs only on the Anthropic API"),
        "the on-state hint renders; html=\n{html}"
    );
    assert!(
        html.contains("Run client tooling"),
        "the opt-in renders while the engagement is on; html=\n{html}"
    );
}

#[test]
fn client_engagement_editor_off_hides_the_tooling_opt_in() {
    let project: ProjectView = serde_json::from_value(serde_json::json!({
        "id": "proj-internal",
        "name": "Own",
        "client_engagement": false,
    }))
    .unwrap();
    let html = render_client_engagement(project);
    assert!(
        html.contains("Not a client engagement"),
        "the off-state hint renders; html=\n{html}"
    );
    assert!(
        !html.contains("Run client tooling"),
        "no opt-in to offer when nothing is withheld; html=\n{html}"
    );
}

// ── A language whose rules are off in inspections (#1787) ───────────────────────────────────

/// The Rules screen offers no rule of a language that is off, says which languages those are, and
/// keeps showing a saved one with what happens to it.
#[test]
fn a_rule_of_a_language_that_is_off_is_not_offered_and_a_saved_one_is_marked() {
    use crate::cockpit::rules::rules_view::{rules_not_offered, rules_offered};
    use crate::features::LanguageParking;
    let corpus = [
        proposed_rule("GO-A-1", "Go handlers are thin", "go:gin", "repo-local"),
        proposed_rule("SEC-A-1", "No keys in code", "universal", "repo-local"),
    ];
    let off = LanguageParking::all_but::<&str>(&[]);
    let offered = |parking: &LanguageParking| -> Vec<String> {
        let rules = rules_offered(&corpus, parking).into_iter();
        rules.map(|r| r.id).collect()
    };
    assert_eq!(offered(&off), ["SEC-A-1"]);
    assert_eq!(offered(&LanguageParking::none()), ["GO-A-1", "SEC-A-1"]);
    assert_eq!(rules_not_offered(&LanguageParking::none()), None);
    assert_eq!(
        rules_not_offered(&off).as_deref(),
        Some(
            "Not in this list: the rules for C# (.NET), Go, Java, Ruby, Rust. They are switched \
             off in inspections, and code in these languages is read under the general rules only."
        )
    );
}

/// The table of the project's own rules, with the languages of `parking` off.
fn saved_go_rule(parking: crate::features::LanguageParking) -> Element {
    crate::features::provide_parking(parking);
    provide_rule_table_contexts();
    let project: ProjectView = serde_json::from_value(serde_json::json!({
        "id": "p", "name": "n", "repos": ["me/api"],
        "ruleset": { "cross_repo": [], "process": [], "custom": [], "selections": [
            { "rule_id": "GO-A-1", "chosen_option": null, "repos": ["me/api"] },
        ]},
    }))
    .expect("a project");
    let corpus = vec![proposed_rule(
        "GO-A-1",
        "Go handlers are thin",
        "go:gin",
        "repo-local",
    )];
    let refresh = use_signal(|| 0u32);
    let goto_repo = use_signal(|| Option::<String>::None);
    rsx! { ProjectRulesTable { project, corpus, refresh, goto_repo } }
}

/// The project's own rules with `saved` of them saved and the repository filter on `repo`.
#[component]
fn OwnRules(saved: bool, repo: String) -> Element {
    provide_rule_table_contexts();
    let selections = if saved {
        serde_json::json!([{ "rule_id": "R-1", "chosen_option": null, "repos": ["me/api"] }])
    } else {
        serde_json::json!([])
    };
    let project: ProjectView = serde_json::from_value(serde_json::json!({
        "id": "p", "name": "n", "repos": ["me/api", "me/web"],
        "ruleset": { "cross_repo": [], "process": [], "custom": [], "selections": selections },
    }))
    .expect("a project");
    let refresh = use_signal(|| 0u32);
    let goto_repo = use_signal(|| Option::<String>::None);
    let repo_filter = use_signal(|| repo.clone());
    rsx! { ProjectRulesTable { project, corpus: vec![], refresh, goto_repo, repo_filter } }
}

#[test]
fn an_empty_list_of_the_projects_rules_says_where_the_ticked_rules_are() {
    let render = |saved: bool, repo: &str| {
        let props = OwnRulesProps {
            saved,
            repo: repo.to_string(),
        };
        let mut vdom = VirtualDom::new_with_props(OwnRules, props);
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    };
    let by_filter = "No rows match the current filter";
    let empty = render(false, "");
    assert!(
        empty.contains("No rules are saved to this project yet."),
        "{empty}"
    );
    assert!(!empty.contains(by_filter), "no filter is set: {empty}");
    let other = render(true, "me/web");
    assert!(
        other.contains("No saved rule applies to this repository."),
        "{other}"
    );
    let held = render(true, "me/api");
    assert!(
        held.contains("R-1") && !held.contains("No saved rule"),
        "{held}"
    );
}

#[test]
fn a_saved_rule_of_a_language_that_is_off_stays_on_the_projects_list() {
    use crate::features::LanguageParking;
    let render = |app: fn() -> Element| {
        let mut vdom = VirtualDom::new(app);
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    };
    let note = "saved, not run: the rules for Go are switched off in inspections";
    let off = render(|| saved_go_rule(LanguageParking::all_but::<&str>(&[])));
    assert!(
        off.contains("Go handlers are thin") && off.contains(note),
        "{off}"
    );
    let on = render(|| saved_go_rule(LanguageParking::none()));
    assert!(
        on.contains("Go handlers are thin") && !on.contains(note),
        "{on}"
    );
}

/// The head of a rule's details holds the cross that closes them: it stays at the top while the
/// text under it scrolls, over the same background.
#[test]
fn the_head_of_a_rules_details_stays_in_sight() {
    let css = crate::style::GLOBAL_CSS;
    let head = css
        .split_once(".rule-modal > .rule-modal-head {")
        .and_then(|(_, rest)| rest.split_once('}'))
        .map(|(rule, _)| rule)
        .expect("the head has its own rule");
    // The top of the window: the browser measures from inside the window's padding of 22px, so
    // `top: 0` stood 22px too low, over the first line of the text (tester, point 26).
    for part in ["position: sticky", "top: -22px", "background: inherit"] {
        assert!(head.contains(part), "{part:?} is not in {head}");
    }
}
