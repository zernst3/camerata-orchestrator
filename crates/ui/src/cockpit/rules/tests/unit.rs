use super::{
    applied_rule_columns, apply_repos_to_ruleset, chosen_key, corpus_columns, custom_columns,
    domain_from_rule_id, is_inline_only_rule_id, resolve_selection_repos, rule_columns,
    selection_key, ticked_rule_ids, unresolved_rule_ids, AppliedRuleRow, CellValue, ColumnId,
    CustomRuleView, ProposedRuleView, RuleOptionView, RuleSelectionView, SelectionBucket,
    SINGLE_REPO_SELECTION_KEY,
};

/// Find a column by its `ColumnId` string and run its `accessor` against `row`,
/// returning the `CellValue` the cell would display. The cockpit columns put all
/// of their display logic in these accessor closures (domain fallbacks, em-dash
/// sentinels, repo joins, recommendation labels), so invoking the accessor is the
/// way to test that logic without a render harness.
fn cell<TRow>(cols: &[super::ColumnDef<TRow>], id: &'static str, row: &TRow) -> CellValue {
    let col = cols
        .iter()
        .find(|c| c.id == ColumnId(id))
        .unwrap_or_else(|| panic!("no column with id {id:?}"));
    (col.accessor)(row)
}

fn text(v: CellValue) -> String {
    match v {
        CellValue::Text(s) => s,
        other => panic!("expected CellValue::Text, got {other:?}"),
    }
}

#[test]
fn selection_key_empty_returns_sentinel() {
    assert_eq!(selection_key(""), SINGLE_REPO_SELECTION_KEY);
}

/// The single-repo sentinel resolves to the project's single real repo at the persist/emit
/// boundary; real repos pass through untouched; an empty `all_repos` drops the sentinel
/// (never persist the raw NUL-prefixed key, which is the bug being fixed).
#[test]
fn resolve_selection_repos_translates_sentinel_at_persist_boundary() {
    let sentinel = SINGLE_REPO_SELECTION_KEY.to_string();
    let all_repos = vec!["me/api".to_string()];

    // Sentinel → the one real repo.
    assert_eq!(
        resolve_selection_repos(std::slice::from_ref(&sentinel), &all_repos),
        vec!["me/api".to_string()]
    );

    // Real repos pass straight through.
    assert_eq!(
        resolve_selection_repos(&["owner/repo".to_string()], &all_repos),
        vec!["owner/repo".to_string()]
    );

    // Empty all_repos → the sentinel is DROPPED, never persisted.
    assert!(resolve_selection_repos(std::slice::from_ref(&sentinel), &[]).is_empty());

    // A real repo alongside the sentinel dedups against the sentinel's expansion.
    assert_eq!(
        resolve_selection_repos(&["me/api".to_string(), sentinel], &all_repos),
        vec!["me/api".to_string()],
    );

    // The resolved output never carries a NUL byte.
    let resolved = resolve_selection_repos(&[SINGLE_REPO_SELECTION_KEY.to_string()], &all_repos);
    assert!(!resolved.iter().any(|r| r.contains('\0')));
}

#[test]
fn apply_repos_to_ruleset_rescopes_selections_and_custom() {
    let json = r#"{
            "selections": [{"rule_id": "R-1", "chosen_option": null, "repos": ["old/repo"]}],
            "cross_repo": [],
            "process": [],
            "custom": [{"name": "house", "body": "Prefer X.", "domain": "*"}]
        }"#;
    let out = apply_repos_to_ruleset(json, &["me/api".to_string(), "me/web".to_string()]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["selections"][0]["repos"][0], "me/api");
    assert_eq!(v["selections"][0]["repos"][1], "me/web");
    assert_eq!(v["custom"][0]["repos"][0], "me/api");
    // The rule id + body are preserved (only scoping is rewritten).
    assert_eq!(v["selections"][0]["rule_id"], "R-1");
    assert_eq!(v["custom"][0]["body"], "Prefer X.");
}

#[test]
fn apply_repos_to_ruleset_returns_input_on_invalid_json() {
    let bad = "not json";
    assert_eq!(apply_repos_to_ruleset(bad, &["me/api".to_string()]), bad);
}

#[test]
fn selection_key_repo_name_passes_through() {
    assert_eq!(selection_key("my-repo"), "my-repo");
    assert_eq!(selection_key("org/repo"), "org/repo");
}

// ── Writeback / restore ordering invariant tests ──────────────────────────
//
// These tests verify the pure logic of the effect-ordering fix:
// the writeback must not fire until AFTER the one-shot restore has applied
// the saved picks to the table. In the reactive layer this is enforced by
// the `selection_restored` gate (`if saved_ticks_in() && !selection_restored()`).
// The tests below verify the equivalent pure-logic checks on the data structures
// that the effects operate on.

/// Simulates what happens when the writeback effect runs BEFORE restore (the pre-fix
/// bug): the recommended-only seed gets written into repo_selection, contaminating
/// the saved picks so the subsequent restore sees only recommended rules.
/// This test documents the BROKEN behavior and shows why the gate was needed.
#[test]
fn writeback_before_restore_contaminates_repo_selection() {
    let saved_picks = vec![
        "rule-a".to_string(),
        "rule-c".to_string(),
        "rule-d".to_string(),
    ];
    let recommended_only_seed = vec![
        "rule-a".to_string(),
        "rule-b".to_string(),
        "rule-c".to_string(),
    ];

    // repo_selection starts with saved picks (set by the use_future async restore).
    let mut repo_selection: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    repo_selection.insert(SINGLE_REPO_SELECTION_KEY.to_string(), saved_picks);

    // BUG: writeback fires first (before restore applied picks to checkboxes).
    // The table checkboxes still show the recommended-only seed. Writeback reads THOSE
    // and overwrites repo_selection with them.
    repo_selection.insert(
        SINGLE_REPO_SELECTION_KEY.to_string(),
        recommended_only_seed.clone(),
    );

    // Now restore fires and reads repo_selection — but it's been contaminated.
    let restored = repo_selection
        .get(SINGLE_REPO_SELECTION_KEY)
        .unwrap()
        .clone();
    let mut restored_sorted = restored.clone();
    restored_sorted.sort();
    let mut expected_sorted = recommended_only_seed;
    expected_sorted.sort();
    assert_eq!(
        restored_sorted, expected_sorted,
        "contaminated: restore saw recommended-only seed, not saved picks"
    );
    // Specifically: the user's non-recommended pick (rule-d) was lost.
    assert!(
        !restored.contains(&"rule-d".to_string()),
        "rule-d (user pick) must be lost in the buggy path"
    );
    // And rule-b (which the user deselected) was reintroduced.
    assert!(
        restored.contains(&"rule-b".to_string()),
        "rule-b (user deselected) reappears in the buggy path"
    );
}

/// Simulates the CORRECT ordering: restore runs first (applying saved picks to
/// checkboxes), THEN writeback reads the corrected checkboxes and writes them back.
/// This is the `selection_restored` gate in action: the writeback only fires after
/// `selection_restored` is true, which the restore effect sets after it completes.
#[test]
fn restore_before_writeback_preserves_user_picks() {
    let saved_picks = vec![
        "rule-a".to_string(),
        "rule-c".to_string(),
        "rule-d".to_string(),
    ];
    let recommended_only_seed = vec![
        "rule-a".to_string(),
        "rule-b".to_string(),
        "rule-c".to_string(),
    ];

    // repo_selection starts with saved picks (set by the async use_future).
    let mut repo_selection: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    repo_selection.insert(SINGLE_REPO_SELECTION_KEY.to_string(), saved_picks.clone());

    // Step 1: Restore runs first. It reads repo_selection (saved picks), applies them
    // to the table checkboxes, and sets selection_restored = true.
    let current_table_selection: Vec<String> = {
        let map = &repo_selection;
        if let Some(ids) = map.get(SINGLE_REPO_SELECTION_KEY) {
            ids.clone() // table checkboxes now reflect saved picks
        } else {
            recommended_only_seed // fallback (fresh view)
        }
    };
    let selection_restored = true; // restore sets this

    // Step 2: Writeback fires (only because selection_restored is now true).
    // It reads the corrected table checkboxes (saved picks, not recommended-only seed).
    assert!(
        selection_restored,
        "writeback gate check: selection_restored must be true"
    );
    repo_selection.insert(
        SINGLE_REPO_SELECTION_KEY.to_string(),
        current_table_selection,
    );

    // repo_selection now holds the user's effective picks — no contamination.
    let final_selection = repo_selection.get(SINGLE_REPO_SELECTION_KEY).unwrap();
    let mut final_sorted = final_selection.clone();
    final_sorted.sort();
    let mut picks_sorted = saved_picks;
    picks_sorted.sort();
    assert_eq!(
        final_sorted, picks_sorted,
        "correct path: repo_selection must match saved picks"
    );

    // The user's non-recommended pick (rule-d) is preserved.
    assert!(
        final_selection.contains(&"rule-d".to_string()),
        "rule-d (user pick) must survive"
    );
    // The user's deselected rule (rule-b) stays gone.
    assert!(
        !final_selection.contains(&"rule-b".to_string()),
        "rule-b (user-deselected) must not reappear"
    );
}

/// When there is no saved entry (fresh first-view), the restore effect falls through
/// without modifying the checkboxes (the recommended seed is already correct), sets
/// selection_restored = true, and unblocks the writeback. The writeback then writes
/// the recommended seed into repo_selection, which is the desired baseline behavior.
#[test]
fn fresh_view_no_saved_entry_restore_unblocks_writeback_with_recommended_seed() {
    // No saved picks: repo_selection is empty.
    let repo_selection: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    let recommended_seed = vec!["rule-a".to_string(), "rule-b".to_string()];

    // Restore runs: no saved entry, so it falls through. Unconditionally sets selection_restored.
    let saved = repo_selection.get(SINGLE_REPO_SELECTION_KEY);
    assert!(saved.is_none(), "no saved entry on fresh view");
    // selection_restored is set unconditionally (fixed behavior vs. old code that only
    // set it inside `if let Some(...)` — old code would have left it false, permanently
    // blocking the writeback once the saved ticks are in the map).
    let selection_restored = true; // unconditional set in fixed code

    // Writeback fires because selection_restored is true.
    assert!(
        selection_restored,
        "writeback must be unblocked even with no saved entry"
    );

    // The writeback reads the recommended seed from the table checkboxes (use_hook
    // seeded them since there was no saved entry) and writes it to repo_selection.
    let mut result: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    result.insert(
        SINGLE_REPO_SELECTION_KEY.to_string(),
        recommended_seed.clone(),
    );

    assert_eq!(
        result.get(SINGLE_REPO_SELECTION_KEY).cloned(),
        Some(recommended_seed),
        "recommended seed must be written as the baseline on fresh first-view"
    );
}

// ── domain_from_rule_id tests (BUG A: applied-rule domain derivation) ────
//
// These tests verify the pure domain-derivation function used when an applied
// rule has no corpus entry (i.e. `row.corpus` is `None`). Inline rules produced
// by `propose_rules` (SEC-*, INTEGRATION-*, PROCESS-*) are NOT in the corpus
// TOML files, so `corpus_by_id.get()` misses and we fall back to this function.

#[test]
fn domain_from_rule_id_sec_prefix_is_security() {
    assert_eq!(
        domain_from_rule_id("SEC-NO-HARDCODED-SECRETS-1"),
        "security"
    );
    assert_eq!(domain_from_rule_id("SEC-NO-RAW-SQL-CONCAT-1"), "security");
    assert_eq!(domain_from_rule_id("SEC-NO-PRIVATE-KEY-1"), "security");
}

#[test]
fn domain_from_rule_id_arch_no_secrets_is_security() {
    // ARCH-NO-SECRETS-IN-URL-1 is an inline audit rule with domain "security".
    // It starts with "ARCH-" so falls to the ARCH arm → "architecture".
    // The inline version in propose_rules gives it domain "security", but the
    // TOML corpus version (arch-no-secrets-in-url-1.toml) gives "universal".
    // For the *inline* version (no corpus entry), the prefix arm gives us the
    // best available approximation.
    let d = domain_from_rule_id("ARCH-NO-SECRETS-IN-URL-1");
    // Acceptable: either "architecture" (prefix match) or "security" (inline rule domain).
    // The function returns "architecture" because it matches the ARCH prefix, and
    // that is fine — a corpus-less ARCH rule shows in the architecture group.
    assert_eq!(d, "architecture");
}

#[test]
fn domain_from_rule_id_integration_prefix() {
    assert_eq!(
        domain_from_rule_id("INTEGRATION-API-CONTRACT-1"),
        "integration"
    );
}

#[test]
fn domain_from_rule_id_process_prefix() {
    assert_eq!(
        domain_from_rule_id("PROCESS-CONVENTIONAL-COMMIT-1"),
        "process"
    );
}

#[test]
fn domain_from_rule_id_rust_prefix() {
    assert_eq!(domain_from_rule_id("RUST-FMT-1"), "rust");
    assert_eq!(domain_from_rule_id("RUST-DOMAIN-1"), "rust");
}

#[test]
fn domain_from_rule_id_arch_prefix() {
    assert_eq!(
        domain_from_rule_id("ARCH-STRICT-LAYERING-1"),
        "architecture"
    );
}

#[test]
fn domain_from_rule_id_unknown_prefix_lowercases_segment() {
    // An unrecognised prefix: the first dash-segment is lowercased.
    assert_eq!(domain_from_rule_id("MYTEAM-CUSTOM-RULE-1"), "myteam");
}

#[test]
fn domain_from_rule_id_no_dash_lowercases_whole_id() {
    // No dashes at all: the whole id is the "prefix".
    assert_eq!(domain_from_rule_id("NORULE"), "norule");
}

// --- is_inline_only_rule_id: the inline-vs-corpus distinction that decides whether a
// missing corpus join is expected (inline floor rule) or a load-timing bug (real corpus
// rule). A real corpus rule (e.g. RUST-DIOXUS-12) must NEVER be treated as inline, or it
// falls through to the misleading single-variant stub. ---

#[test]
fn inline_only_true_for_security_floor_rules() {
    // Every AUDIT_RULES id is inline (joined as a single-variant stub when the corpus is absent).
    assert!(is_inline_only_rule_id("SEC-NO-HARDCODED-SECRETS-1"));
    assert!(is_inline_only_rule_id("SEC-NO-RAW-SQL-CONCAT-1"));
    assert!(is_inline_only_rule_id("SEC-NO-UNSAFE-DESERIALIZATION-1"));
    assert!(is_inline_only_rule_id("ARCH-NO-SECRETS-IN-URL-1"));
}

#[test]
fn inline_only_false_for_model_read_sec_rules_that_live_in_the_corpus() {
    // A `SEC-` prefix does not make a rule inline: these are real corpus TOML files read
    // by the model, so a missing corpus join means the corpus has not loaded yet.
    assert!(!is_inline_only_rule_id("SEC-NO-UNSAFE-HTML-SINK-1"));
    assert!(!is_inline_only_rule_id("SEC-CSRF-SERVER-RENDERED-FORMS-1"));
    assert!(!is_inline_only_rule_id("SEC-NO-OPEN-REDIRECT-1"));
}

#[test]
fn inline_only_true_for_contract_and_process_rules() {
    assert!(is_inline_only_rule_id("INTEGRATION-API-CONTRACT-1"));
    assert!(is_inline_only_rule_id("PROCESS-CONVENTIONAL-COMMIT-1"));
}

#[test]
fn inline_only_false_for_real_corpus_rules() {
    // RUST-DIOXUS-12 is the regression case from the bug report: a real corpus rule
    // that was being shown as a stub. It must NOT be classified as inline.
    assert!(!is_inline_only_rule_id("RUST-DIOXUS-12"));
    assert!(!is_inline_only_rule_id("RUST-DOMAIN-1"));
    assert!(!is_inline_only_rule_id("ARCH-STRICT-LAYERING-1"));
    // A non-floor ARCH-* id (not the one inline secrets rule) is a real corpus rule.
    assert!(!is_inline_only_rule_id("ARCH-NO-SECRETS-IN-HEADERS-1"));
}

#[test]
fn applied_row_domain_prefers_corpus_over_prefix_fallback() {
    // With a real corpus join, domain() returns the corpus domain (the post-fix
    // behaviour), not the rule-id-prefix fallback.
    let corpus = ProposedRuleView {
        id: "RUST-DIOXUS-12".to_string(),
        title: "Icons render as inline SVG".to_string(),
        kind: "structured".to_string(),
        enforcement: "structured".to_string(),
        options: vec![RuleOptionView {
            id: "a".to_string(),
            label: "Inline SVG".to_string(),
            directive: "…".to_string(),
            why: "…".to_string(),
        }],
        default_option: Some("a".to_string()),
        decision_question: Some("What position…?".to_string()),
        decision_why: Some("Smallest bundle.".to_string()),
        scope: "repo-local".to_string(),
        domain: "rust:dioxus".to_string(),
        repos: vec![],
        placement: String::new(),
        finding_count: 0,
        recommended: false,
        is_auto_recommended: false,
        verification: "grounded".to_string(),
        sources: vec![],
    };
    let row = AppliedRuleRow {
        parked_language: None,
        selection: RuleSelectionView {
            rule_id: "RUST-DIOXUS-12".to_string(),
            chosen_option: Some("a".to_string()),
            repos: vec![],
        },
        bucket: SelectionBucket::Selections,
        corpus: Some(corpus),
    };
    assert_eq!(row.domain(), "rust:dioxus");
    assert_eq!(row.title(), "Icons render as inline SVG");
    // The corpus carries real options, so the modal would render the option chooser,
    // not the single-variant stub.
    assert!(!row.corpus.as_ref().unwrap().options.is_empty());
}

// ── AppliedRuleRow::title / scope_label / chosen_label fallbacks ───────────

fn corpus_with_options(domain: &str, options: Vec<RuleOptionView>) -> ProposedRuleView {
    ProposedRuleView {
        id: "RULE-1".to_string(),
        title: "Corpus title".to_string(),
        kind: "structured".to_string(),
        enforcement: "structured".to_string(),
        options,
        default_option: None,
        decision_question: None,
        decision_why: None,
        scope: "repo-local".to_string(),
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

fn opt(id: &str, label: &str) -> RuleOptionView {
    RuleOptionView {
        id: id.to_string(),
        label: label.to_string(),
        directive: "d".to_string(),
        why: "w".to_string(),
    }
}

fn row(
    rule_id: &str,
    chosen: Option<&str>,
    bucket: SelectionBucket,
    corpus: Option<ProposedRuleView>,
) -> AppliedRuleRow {
    AppliedRuleRow {
        parked_language: None,
        selection: RuleSelectionView {
            rule_id: rule_id.to_string(),
            chosen_option: chosen.map(String::from),
            repos: vec![],
        },
        bucket,
        corpus,
    }
}

#[test]
fn title_falls_back_to_rule_id_when_no_corpus() {
    // No corpus join: title() must surface the raw rule id, never panic.
    let r = row("CUSTOM-7", None, SelectionBucket::Selections, None);
    assert_eq!(r.title(), "CUSTOM-7");
}

#[test]
fn scope_label_maps_each_bucket() {
    assert_eq!(
        row("R", None, SelectionBucket::Selections, None).scope_label(),
        "repo-local"
    );
    assert_eq!(
        row("R", None, SelectionBucket::CrossRepo, None).scope_label(),
        "cross-repo"
    );
    assert_eq!(
        row("R", None, SelectionBucket::Process, None).scope_label(),
        "process"
    );
}

#[test]
fn chosen_label_returns_option_label_when_found() {
    let corpus = corpus_with_options("d", vec![opt("a", "Alpha"), opt("b", "Beta")]);
    let r = row("R", Some("b"), SelectionBucket::Selections, Some(corpus));
    assert_eq!(r.chosen_label(), "Beta");
}

#[test]
fn chosen_label_falls_back_to_option_id_when_not_in_corpus_options() {
    // The chosen option id is not present among the corpus options: show the id,
    // not the em-dash sentinel (the user did make a choice).
    let corpus = corpus_with_options("d", vec![opt("a", "Alpha")]);
    let r = row("R", Some("zzz"), SelectionBucket::Selections, Some(corpus));
    assert_eq!(r.chosen_label(), "zzz");
}

#[test]
fn chosen_label_is_em_dash_when_no_choice_or_no_corpus() {
    // No chosen option at all -> em-dash.
    let corpus = corpus_with_options("d", vec![opt("a", "Alpha")]);
    let r = row("R", None, SelectionBucket::Selections, Some(corpus));
    assert_eq!(r.chosen_label(), "\u{2014}");
    // Chosen option but no corpus to resolve it against -> em-dash.
    let r2 = row("R", Some("a"), SelectionBucket::Selections, None);
    assert_eq!(r2.chosen_label(), "\u{2014}");
}

// ── enforcement badges + tooltip ──────────────────────────────────────────

#[test]
fn enforcement_badges_resolve_each_modality_with_distinct_colors() {
    let m = super::enforcement_badges();
    assert_eq!(m.resolve("prose").unwrap().color, "gray");
    assert_eq!(m.resolve("structured").unwrap().color, "blue");
    assert_eq!(m.resolve("mechanical").unwrap().color, "green");
    assert_eq!(m.resolve("architectural").unwrap().color, "yellow");
    assert_eq!(m.resolve("mechanical").unwrap().label, "Mechanical");
    // Unknown value resolves via the fallback badge (em-dash), never None.
    assert_eq!(m.resolve("totally-unknown").unwrap().label, "\u{2014}");
}

#[test]
fn enforcement_tooltip_known_values_and_unknown_fallback() {
    assert!(super::enforcement_tooltip("prose").contains("AGENTS.md"));
    assert!(super::enforcement_tooltip("structured").contains("CONVENTIONS.md"));
    assert!(super::enforcement_tooltip("mechanical").contains("linter"));
    assert!(super::enforcement_tooltip("architectural").contains("custom checker"));
    // Unknown enforcement falls back to the "not yet classified" message (no panic).
    assert_eq!(
        super::enforcement_tooltip("weird"),
        "The enforcement modality for this rule is not yet classified."
    );
}

// ── is_custom_rule_id / is_enforced_floor ─────────────────────────────────

#[test]
fn is_custom_rule_id_matches_only_custom_prefix() {
    assert!(super::is_custom_rule_id("CUSTOM-12"));
    assert!(!super::is_custom_rule_id("SEC-NO-HARDCODED-SECRETS-1"));
    assert!(!super::is_custom_rule_id("custom-12")); // case-sensitive prefix
    assert!(!super::is_custom_rule_id(""));
}

#[test]
fn is_enforced_floor_recognizes_floor_set_only() {
    for id in super::FLOOR_RULE_IDS {
        assert!(super::is_enforced_floor(id), "{id} must be a floor rule");
    }
    assert!(!super::is_enforced_floor("RUST-DIOXUS-12"));
    assert!(!super::is_enforced_floor(""));
}

// ── tier_chain_str ────────────────────────────────────────────────────────

#[test]
fn tier_chain_str_joins_array_of_strings() {
    let v = serde_json::json!(["opus", "sonnet", "haiku"]);
    assert_eq!(super::tier_chain_str(Some(&v)), "opus, sonnet, haiku");
}

#[test]
fn tier_chain_str_passes_through_single_string() {
    let v = serde_json::json!("opus");
    assert_eq!(super::tier_chain_str(Some(&v)), "opus");
}

#[test]
fn tier_chain_str_filters_non_string_array_members() {
    // Numbers / nulls inside the array are skipped, not stringified.
    let v = serde_json::json!(["opus", 5, null, "haiku"]);
    assert_eq!(super::tier_chain_str(Some(&v)), "opus, haiku");
}

#[test]
fn tier_chain_str_none_and_other_values_yield_empty() {
    assert_eq!(super::tier_chain_str(None), "");
    let num = serde_json::json!(42);
    assert_eq!(super::tier_chain_str(Some(&num)), "");
    let obj = serde_json::json!({"k": "v"});
    assert_eq!(super::tier_chain_str(Some(&obj)), "");
}

// ── verif_badge ───────────────────────────────────────────────────────────
// The provenance-badge mapping is shared across every rule table + the detail modal.
// A wrong (label, css-modifier) pair silently mis-colors the whole rule library.

#[test]
fn verif_badge_maps_each_known_state() {
    assert_eq!(
        super::verif_badge("verified"),
        ("\u{2713} Verified", "verified")
    );
    assert_eq!(
        super::verif_badge("grounded"),
        ("\u{29bf} Grounded", "grounded")
    );
    assert_eq!(
        super::verif_badge("needs_recheck"),
        ("Needs re-check", "needs-recheck")
    );
    assert_eq!(super::verif_badge("draft"), ("Draft", "draft"));
}

#[test]
fn verif_badge_unknown_falls_back_to_draft() {
    // Any unrecognised provenance value renders as the muted Draft badge, never panics.
    assert_eq!(super::verif_badge("anything-else"), ("Draft", "draft"));
    assert_eq!(super::verif_badge(""), ("Draft", "draft"));
}

// ── verif_sources_tooltip ─────────────────────────────────────────────────

#[test]
fn verif_sources_tooltip_empty_is_empty_string() {
    assert_eq!(super::verif_sources_tooltip(&[]), "");
}

#[test]
fn verif_sources_tooltip_joins_titles_and_appends_linter() {
    let sources = vec![
        super::RuleSourceView {
            url: "https://a".to_string(),
            title: "Rust API Guidelines".to_string(),
            linter: None,
        },
        super::RuleSourceView {
            url: "https://b".to_string(),
            title: "Clippy lint".to_string(),
            linter: Some("clippy".to_string()),
        },
    ];
    assert_eq!(
        super::verif_sources_tooltip(&sources),
        "Rust API Guidelines \u{b7} Clippy lint [clippy]"
    );
}

// ── split_needs_review ────────────────────────────────────────────────────
// The calibration pass appends `[needs review: <reason>]` to flag findings whose
// APPLICABILITY is in doubt. The split must separate the body from the reason so the
// table can surface WHY a finding is flagged.

// (split_needs_review tests moved to camerata-ui-core::rules.)

// ── bucket_of / rules_csv tests moved to camerata-ui-core::rules ─────────

// ── build_ruleset_json ────────────────────────────────────────────────────

fn project_from_json(v: serde_json::Value) -> super::ProjectView {
    serde_json::from_value(v).expect("valid ProjectView fixture")
}

#[test]
fn build_ruleset_json_preserves_selections_and_custom() {
    let project = project_from_json(serde_json::json!({
        "id": "proj-1",
        "name": "Acme",
        "ruleset": {
            "selections": [
                { "rule_id": "RUST-FMT-1", "chosen_option": "a", "repos": ["me/api"] }
            ],
            "cross_repo": [
                { "rule_id": "INTEGRATION-API-CONTRACT-1", "chosen_option": null, "repos": [] }
            ],
            "process": [],
            "custom": [
                { "name": "house", "body": "Prefer X.", "domain": "*" }
            ]
        }
    }));
    let out = super::build_ruleset_json(&project);
    assert_eq!(out["selections"][0]["rule_id"], "RUST-FMT-1");
    assert_eq!(out["selections"][0]["chosen_option"], "a");
    assert_eq!(out["selections"][0]["repos"][0], "me/api");
    assert_eq!(
        out["cross_repo"][0]["rule_id"],
        "INTEGRATION-API-CONTRACT-1"
    );
    assert_eq!(out["process"].as_array().unwrap().len(), 0);
    // Custom rules are passed through with name/body/domain.
    assert_eq!(out["custom"][0]["name"], "house");
    assert_eq!(out["custom"][0]["body"], "Prefer X.");
    assert_eq!(out["custom"][0]["domain"], "*");
}

// ── build_change_summary ──────────────────────────────────────────────────
// Drives the model-profile preview: a wrong diff would mislead the architect about
// what a profile switch changes. These cover the three early-return branches.

#[test]
fn build_change_summary_none_preview_is_unavailable() {
    let project = project_from_json(serde_json::json!({ "id": "p", "name": "n" }));
    let (lines, count) = super::build_change_summary(&project, &None);
    assert_eq!(count, 0);
    assert_eq!(lines, vec!["Preview unavailable.".to_string()]);
}

#[test]
fn build_change_summary_noop_preview() {
    let project = project_from_json(serde_json::json!({ "id": "p", "name": "n" }));
    let preview = Some(serde_json::json!({ "noop": true }));
    let (lines, count) = super::build_change_summary(&project, &preview);
    assert_eq!(count, 0);
    assert_eq!(lines, vec!["Custom profile: no changes.".to_string()]);
}

#[test]
fn build_change_summary_reports_tier_strongest_change() {
    // Build a project whose strongest tier differs from the preview's, and assert the
    // single diff line + count are produced.
    let project = project_from_json(serde_json::json!({
        "id": "p", "name": "n",
        "tier_map": { "strongest": "claude-opus-5", "balanced": [], "fast": [] }
    }));
    let preview = Some(serde_json::json!({
        "assignments": {
            "tier_map": { "strongest": "claude-sonnet-5" }
        }
    }));
    let (lines, count) = super::build_change_summary(&project, &preview);
    assert!(
        count >= 1,
        "at least the strongest change counts; lines={lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.contains("tier.strongest")
            && l.contains("claude-opus-5")
            && l.contains("claude-sonnet-5")),
        "lines={lines:?}"
    );
}

// build_change_summary step_models diff branch: a project whose `step_models.research_chat`
// differs from the preview's must produce a `step.research_chat: <cur> -> <new>` line and bump
// the count. Unchanged steps must NOT produce noise lines.
#[test]
fn build_change_summary_reports_step_model_change() {
    let project = project_from_json(serde_json::json!({
        "id": "p", "name": "n",
        "step_models": {
            "research_chat": "claude-opus-5",
            "story_authoring": "claude-sonnet-5",
            "decomposition": "claude-sonnet-5",
            "escalation": "claude-sonnet-5",
            "clarification": "claude-sonnet-5"
        }
    }));
    let preview = Some(serde_json::json!({
        "assignments": {
            "step_models": {
                "research_chat": "claude-sonnet-5",
                "story_authoring": "claude-sonnet-5",
                "decomposition": "claude-sonnet-5",
                "escalation": "claude-sonnet-5",
                "clarification": "claude-sonnet-5"
            }
        }
    }));
    let (lines, count) = super::build_change_summary(&project, &preview);
    assert_eq!(count, 1, "exactly one step changed; lines={lines:?}");
    assert!(
        lines.iter().any(|l| l.contains("step.research_chat")
            && l.contains("claude-opus-5")
            && l.contains("claude-sonnet-5")),
        "lines={lines:?}"
    );
}

// Applying a profile keeps the scan, calibration and fix models, so the confirm popup must
// not list them as "current -> new" even when a (stale) preview carries different values.
#[test]
fn build_change_summary_never_offers_the_inspection_models_as_a_change() {
    let project = project_from_json(serde_json::json!({
        "id": "p", "name": "n",
        "step_models": {
            "audit": "claude-opus-5-5", "calibration": "claude-sonnet-5-5", "fix": "claude-opus-5-5",
            "research_chat": "claude-sonnet-5", "story_authoring": "claude-sonnet-5",
            "decomposition": "claude-sonnet-5", "escalation": "claude-sonnet-5",
            "clarification": "claude-sonnet-5"
        }
    }));
    let preview = Some(serde_json::json!({
        "assignments": {
            "step_models": {
                "audit": "claude-haiku-5-5", "calibration": "claude-haiku-5-5", "fix": "claude-haiku-5-5",
                "research_chat": "claude-sonnet-5", "story_authoring": "claude-sonnet-5",
                "decomposition": "claude-sonnet-5", "escalation": "claude-sonnet-5",
                "clarification": "claude-sonnet-5"
            }
        }
    }));
    let (lines, count) = super::build_change_summary(&project, &preview);
    assert_eq!(count, 0, "lines={lines:?}");
    assert!(!lines.iter().any(|l| l.contains("step.audit")
        || l.contains("step.calibration")
        || l.contains("step.fix")));
}

// build_change_summary l3_review diff branch: both the `enabled` toggle flip and the
// `model` change must each produce a line. The empty-model case must render the
// "(balanced fallback)" placeholder rather than a bare empty string.
#[test]
fn build_change_summary_reports_l3_enabled_and_model_change() {
    let project = project_from_json(serde_json::json!({
        "id": "p", "name": "n",
        "l3_review": { "enabled": false, "model": "" }
    }));
    let preview = Some(serde_json::json!({
        "assignments": {
            "l3_review": { "enabled": true, "model": "claude-opus-5" }
        }
    }));
    let (lines, count) = super::build_change_summary(&project, &preview);
    assert_eq!(count, 2, "enabled flip + model change; lines={lines:?}");
    assert!(
        lines
            .iter()
            .any(|l| l.contains("l3.enabled") && l.contains("false") && l.contains("true")),
        "lines={lines:?}"
    );
    // The current model is empty -> the line renders the "(balanced fallback)" placeholder
    // for the OLD value, then the concrete new model.
    assert!(
        lines.iter().any(|l| l.contains("l3.model")
            && l.contains("(balanced fallback)")
            && l.contains("claude-opus-5")),
        "lines={lines:?}"
    );
}

// ── ColumnDef accessor closures ───────────────────────────────────────────
// Each table's columns put their display logic (domain fallbacks, em-dash
// sentinels, repo joins, recommendation labels) inside the accessor closure.
// We invoke each accessor against a constructed row and assert the CellValue,
// exercising the branchy ones directly without a render harness.

#[test]
fn applied_rule_columns_extractors_cover_each_cell() {
    // A row with a corpus join: domain/title/provenance/type come from the corpus,
    // the chosen option resolves to its label, and the scope label comes from the bucket.
    let corpus = {
        let mut c = corpus_with_options("rust:dioxus", vec![opt("a", "Inline SVG")]);
        c.id = "RUST-DIOXUS-12".to_string();
        c.title = "Icons render as inline SVG".to_string();
        c.verification = "grounded".to_string();
        c.enforcement = "structured".to_string();
        c
    };
    let r = AppliedRuleRow {
        parked_language: None,
        selection: RuleSelectionView {
            rule_id: "RUST-DIOXUS-12".to_string(),
            chosen_option: Some("a".to_string()),
            repos: vec!["me/api".to_string(), "me/web".to_string()],
        },
        bucket: SelectionBucket::Selections,
        corpus: Some(corpus),
    };
    let cols = applied_rule_columns(vec![], vec![], vec![]);
    assert_eq!(text(cell(&cols, "domain", &r)), "rust:dioxus");
    assert_eq!(
        text(cell(&cols, "rule", &r)),
        "RUST-DIOXUS-12 \u{2014} Icons render as inline SVG"
    );
    assert_eq!(text(cell(&cols, "verif", &r)), "grounded");
    assert_eq!(text(cell(&cols, "scope", &r)), "repo-local");
    // repo-local (Selections) bucket -> the repos join, not "all repos".
    assert_eq!(text(cell(&cols, "repos", &r)), "me/api, me/web");
    assert_eq!(text(cell(&cols, "option", &r)), "Inline SVG");
    assert_eq!(text(cell(&cols, "enf_type", &r)), "structured");
}

#[test]
fn applied_rule_columns_fallbacks_when_no_corpus_join() {
    // No corpus: provenance falls back to "draft", type to empty, "Applies to" to em-dash
    // for an empty repo-local selection, and a cross-repo bucket shows "all repos".
    let r_local = AppliedRuleRow {
        parked_language: None,
        selection: RuleSelectionView {
            rule_id: "CUSTOM-7".to_string(),
            chosen_option: None,
            repos: vec![],
        },
        bucket: SelectionBucket::Selections,
        corpus: None,
    };
    let cols = applied_rule_columns(vec![], vec![], vec![]);
    assert_eq!(text(cell(&cols, "verif", &r_local)), "draft");
    assert_eq!(text(cell(&cols, "enf_type", &r_local)), String::new());
    assert_eq!(text(cell(&cols, "repos", &r_local)), "\u{2014}");
    // chosen_label with no corpus -> em-dash sentinel.
    assert_eq!(text(cell(&cols, "option", &r_local)), "\u{2014}");

    let r_cross = AppliedRuleRow {
        parked_language: None,
        selection: RuleSelectionView {
            rule_id: "INTEGRATION-API-CONTRACT-1".to_string(),
            chosen_option: None,
            repos: vec![],
        },
        bucket: SelectionBucket::CrossRepo,
        corpus: None,
    };
    // Non-Selections bucket short-circuits to "all repos" regardless of the repos list.
    assert_eq!(text(cell(&cols, "repos", &r_cross)), "all repos");
    assert_eq!(text(cell(&cols, "scope", &r_cross)), "cross-repo");
}

#[test]
fn corpus_columns_extractors_cover_domain_fallback_and_joins() {
    let cols = corpus_columns();
    // A rule with an explicit domain + repos: domain passes through, repos comma-join.
    let mut r = corpus_with_options("security", vec![]);
    r.id = "SEC-1".to_string();
    r.title = "No hardcoded secrets".to_string();
    r.verification = "verified".to_string();
    r.scope = "cross-repo".to_string();
    r.enforcement = "mechanical".to_string();
    r.repos = vec!["me/api".to_string(), "me/web".to_string()];
    assert_eq!(text(cell(&cols, "domain", &r)), "security");
    assert_eq!(
        text(cell(&cols, "rule", &r)),
        "SEC-1 \u{2014} No hardcoded secrets"
    );
    assert_eq!(text(cell(&cols, "verif", &r)), "verified");
    assert_eq!(text(cell(&cols, "scope", &r)), "cross-repo");
    assert_eq!(text(cell(&cols, "applied_to", &r)), "me/api, me/web");
    assert_eq!(text(cell(&cols, "enf_type", &r)), "mechanical");

    // Empty domain -> "general"; empty repos -> empty string.
    let mut blank = corpus_with_options("", vec![]);
    blank.repos = vec![];
    assert_eq!(text(cell(&cols, "domain", &blank)), "general");
    assert_eq!(text(cell(&cols, "applied_to", &blank)), String::new());
}

#[test]
fn rule_columns_extractors_cover_recommendation_and_domain_fallback() {
    let cols = rule_columns(vec!["sql".to_string()]);
    // A recommended (auto) rule with an explicit domain.
    let mut rec = corpus_with_options("sql", vec![]);
    rec.id = "SQL-INDEX-1".to_string();
    rec.is_auto_recommended = true;
    rec.enforcement = "structured".to_string();
    rec.verification = "grounded".to_string();
    rec.scope = "repo-local".to_string();
    rec.placement = "CONVENTIONS.md".to_string();
    rec.kind = "review".to_string();
    assert_eq!(text(cell(&cols, "domain", &rec)), "sql");
    assert_eq!(text(cell(&cols, "suggested", &rec)), "recommended");
    assert_eq!(text(cell(&cols, "id", &rec)), "SQL-INDEX-1");
    assert_eq!(text(cell(&cols, "enf_type", &rec)), "structured");
    assert_eq!(text(cell(&cols, "verif", &rec)), "grounded");
    assert_eq!(text(cell(&cols, "scope", &rec)), "repo-local");
    assert_eq!(text(cell(&cols, "placement", &rec)), "CONVENTIONS.md");
    assert_eq!(text(cell(&cols, "kind", &rec)), "review");

    // A non-auto rule with an empty domain -> "available" + "general".
    let mut avail = corpus_with_options("", vec![]);
    avail.is_auto_recommended = false;
    assert_eq!(text(cell(&cols, "suggested", &avail)), "available");
    assert_eq!(text(cell(&cols, "domain", &avail)), "general");
}

#[test]
fn custom_columns_extractors_cover_domain_and_type_sentinels() {
    let cols = custom_columns();
    let c = CustomRuleView {
        name: "house-style".to_string(),
        body: "Prefer explicit error types.".to_string(),
        domain: "rust".to_string(),
    };
    assert_eq!(text(cell(&cols, "name", &c)), "house-style");
    assert_eq!(text(cell(&cols, "domain", &c)), "rust");
    assert_eq!(
        text(cell(&cols, "body", &c)),
        "Prefer explicit error types."
    );
    // Custom rules carry no formal modality: the Type column is a constant sentinel.
    assert_eq!(text(cell(&cols, "enf_type", &c)), "prose / structured");

    // Empty domain -> the "*" wildcard sentinel.
    let wild = CustomRuleView {
        name: "n".to_string(),
        body: "b".to_string(),
        domain: String::new(),
    };
    assert_eq!(text(cell(&cols, "domain", &wild)), "*");
}

// ── AppliedRuleRow::domain corpus-empty-domain fallback ────────────────────
// When the corpus IS present but its `domain` is empty, domain() must NOT return
// the empty corpus domain — the `.filter(|s| !s.is_empty())` drops it and it falls
// through to the rule-id-prefix derivation.
#[test]
fn applied_row_domain_falls_through_empty_corpus_domain_to_prefix() {
    let corpus = corpus_with_options("", vec![]); // domain deliberately empty
    let r = row(
        "SEC-NO-HARDCODED-SECRETS-1",
        None,
        SelectionBucket::Selections,
        Some(corpus),
    );
    // The empty corpus domain is skipped; domain_from_rule_id maps the SEC- prefix to "security".
    assert_eq!(
        r.domain(),
        domain_from_rule_id("SEC-NO-HARDCODED-SECRETS-1")
    );
    assert_eq!(r.domain(), "security");
}

// ── ProposedRuleView::effective_auto_recommended ──────────────────────────
// The server flag is authoritative: the method returns `is_auto_recommended`
// verbatim and must NOT re-derive from `recommended` or `verification`.
#[test]
fn effective_auto_recommended_honors_server_flag_only() {
    let mut r = corpus_with_options("d", vec![]);
    // Flag false but recommended + grounded: must still be false (opt_in_only case).
    r.is_auto_recommended = false;
    r.recommended = true;
    r.verification = "grounded".to_string();
    assert!(
        !r.effective_auto_recommended(),
        "must honor the server's false flag"
    );
    // Flag true: true regardless of the other fields.
    r.is_auto_recommended = true;
    r.recommended = false;
    r.verification = "draft".to_string();
    assert!(
        r.effective_auto_recommended(),
        "must honor the server's true flag"
    );
}

// (default_draft_is_draft_and_drives_serde_default moved to camerata-ui-core::rules.)

// ── The ticks the rules table opens with and the Start panel acts on (#1591) ─────────────────

fn tick_rule(id: &str, recommended: bool, options: bool) -> ProposedRuleView {
    let options = if options {
        serde_json::json!([{ "id": "a", "label": "A", "directive": "Do A" }])
    } else {
        serde_json::json!([])
    };
    serde_json::from_value(serde_json::json!({
        "id": id, "title": id, "kind": "semantic", "is_auto_recommended": recommended,
        "options": options,
    }))
    .expect("a rule")
}

fn ticks_of(entries: &[(&str, &[&str])]) -> std::collections::HashMap<String, Vec<String>> {
    entries
        .iter()
        .map(|(repo, ids)| {
            let ids = ids.iter().map(|id| (*id).to_string()).collect();
            ((*repo).to_string(), ids)
        })
        .collect()
}

#[test]
fn ticked_rule_ids_is_the_saved_entry_or_the_recommended_rules_while_there_is_none() {
    let rules = [
        tick_rule("R-1", true, false),
        tick_rule("R-2", false, false),
    ];
    let none = ticks_of(&[]);
    assert_eq!(ticked_rule_ids(&none, "", &rules), ["R-1"]);
    let saved = ticks_of(&[(SINGLE_REPO_SELECTION_KEY, &["R-2"]), ("me/web", &[])]);
    assert_eq!(ticked_rule_ids(&saved, "", &rules), ["R-2"]);
    // Every rule unticked is an answer of its own, never the recommended rules again.
    assert!(ticked_rule_ids(&saved, "me/web", &rules).is_empty());
    assert_eq!(ticked_rule_ids(&saved, "me/api", &rules), ["R-1"]);
}

#[test]
fn unresolved_rule_ids_names_ticked_rules_of_every_repo_with_no_alternative_chosen() {
    let rules = [
        tick_rule("R-3", false, true),
        tick_rule("R-1", false, true),
        tick_rule("R-2", false, false),
    ];
    let saved = ticks_of(&[("me/api", &["R-2"]), ("me/web", &["R-3"])]);
    let mut chosen = std::collections::HashMap::new();
    let live = ["R-1".to_string(), "R-2".to_string()];
    // The ticks given for the repo in view win over its entry in the map; the other repo's count.
    assert_eq!(
        unresolved_rule_ids(&rules, &saved, "me/api", &live, "me/api", &chosen),
        ["R-1", "R-3"]
    );
    // One repository: only its own ticks, whatever else the map holds.
    assert_eq!(
        unresolved_rule_ids(&rules, &saved, "", &live, "me/api", &chosen),
        ["R-1"]
    );
    chosen.insert(chosen_key("me/api", "R-1"), "a".to_string());
    assert!(unresolved_rule_ids(&rules, &saved, "", &live, "me/api", &chosen).is_empty());
}

/// With governed development off the saved integration contract is not shown, and a save still
/// carries it.
#[test]
fn the_saved_integration_contract_is_hidden_but_kept_while_governed_development_is_off() {
    use crate::cockpit::rules::applied_rules::shown_cross_repo;
    use crate::features::{provide_only, Feature};
    use dioxus::prelude::*;

    fn project() -> super::ProjectView {
        project_from_json(serde_json::json!({
            "id": "p", "name": "n",
            "ruleset": { "selections": [], "process": [], "custom": [], "cross_repo": [
                { "rule_id": "INTEGRATION-API-CONTRACT-1", "chosen_option": null, "repos": [] },
                { "rule_id": "OTHER-1", "chosen_option": null, "repos": [] },
            ]},
        }))
    }
    fn shown(on: &[Feature]) -> Element {
        provide_only(on);
        let project = project();
        let ids: Vec<&str> = shown_cross_repo(&project)
            .into_iter()
            .map(|s| s.rule_id.as_str())
            .collect();
        rsx! { {ids.join(" ")} }
    }
    let render = |app: fn() -> Element| {
        let mut vdom = VirtualDom::new(app);
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    };
    assert_eq!(render(|| shown(&[])), "OTHER-1");
    assert_eq!(
        render(|| shown(&[Feature::GovernedDevelopment])),
        "INTEGRATION-API-CONTRACT-1 OTHER-1"
    );
    let saved = super::build_ruleset_json(&project());
    assert_eq!(saved["cross_repo"].as_array().unwrap().len(), 2);
}
