use super::*;

/// The job-state view deserializes the server's `deterministic` progress section
/// (per-tool rows + done/total). An old server omitting the field defaults to empty.
#[test]
fn job_state_view_parses_deterministic_progress() {
    let json = r#"{
            "status": "running", "done": 0, "total": 0, "findings": [],
            "deterministic": {
                "tools": [
                    {"tool": "floor", "status": "done", "findings": 3},
                    {"tool": "clippy", "status": "running", "findings": 0}
                ],
                "done": 1, "total": 2
            }
        }"#;
    let js: JobStateView = serde_json::from_str(json).unwrap();
    assert_eq!((js.deterministic.done, js.deterministic.total), (1, 2));
    assert_eq!(js.deterministic.tools.len(), 2);
    assert_eq!(js.deterministic.tools[0].tool, "floor");
    assert_eq!(js.deterministic.tools[0].status, "done");
    assert_eq!(js.deterministic.tools[0].findings, 3);
    assert_eq!(js.deterministic.tools[1].status, "running");

    // Back-compat: a payload WITHOUT the field deserializes to an empty progress.
    let legacy: JobStateView =
        serde_json::from_str(r#"{"status":"running","done":1,"total":4,"findings":[]}"#).unwrap();
    assert_eq!(
        (legacy.deterministic.done, legacy.deterministic.total),
        (0, 0)
    );
    assert!(legacy.deterministic.tools.is_empty());
}

// (deterministic_tool_labels moved to camerata-ui-core::scan::det_tool_label, merged with the
// scan.rs test — the "ruff" passthrough case is preserved there.)

/// `fmt_tokens` compacts a raw token count into the headline figure shown in the usage
/// meter: bare digits below 1k, `N.Nk` in the thousands, `N.NM` in the millions. Asserts
/// the exact rendered strings (the `{:.1}` rounding is load-bearing — the meter is narrow).
#[test]
fn fmt_tokens_formats_each_magnitude_band() {
    use super::super::fmt_tokens;
    // Below 1k: the raw integer, no suffix.
    assert_eq!(fmt_tokens(0), "0");
    assert_eq!(fmt_tokens(12), "12");
    assert_eq!(fmt_tokens(999), "999");
    // Thousands: one decimal place + `k`. 1000 rounds to "1.0k"; 1500 to "1.5k".
    assert_eq!(fmt_tokens(1_000), "1.0k");
    assert_eq!(fmt_tokens(1_500), "1.5k");
    assert_eq!(fmt_tokens(3_400), "3.4k");
    assert_eq!(fmt_tokens(999_999), "1000.0k"); // still below the 1M cutoff
                                                // Millions: one decimal place + `M`.
    assert_eq!(fmt_tokens(1_000_000), "1.0M");
    assert_eq!(fmt_tokens(1_200_000), "1.2M");
}

/// The development-run body must match the frozen backend contract exactly:
/// `{ "tier_map": { "strongest", "balanced", "fast" } }`.
#[test]
fn dev_run_body_matches_frozen_contract() {
    let tm = TierMapView {
        strongest: "opus-x".to_string(),
        balanced: vec!["sonnet-x".to_string()],
        fast: vec!["haiku-x".to_string()],
        vision: vec![],
    };
    let body = dev_run_body(&tm, false);
    let tier = body.get("tier_map").expect("tier_map key present");
    assert_eq!(tier.get("strongest").unwrap(), "opus-x");
    // fast/balanced are now arrays; check the first element.
    assert_eq!(tier["balanced"][0], "sonnet-x");
    assert_eq!(tier["fast"][0], "haiku-x");
    // Exactly the three tier keys, nothing else.
    assert_eq!(tier.as_object().unwrap().len(), 3);
    // Default (skip_layer2 = false): body is exactly today's — just tier_map, no flag.
    assert_eq!(body.as_object().unwrap().len(), 1);
    assert!(body.get("skip_layer2").is_none());
}

/// The run-activity event view parses the new `layer` field (and tolerates its
/// absence on legacy / scripted payloads via `#[serde(default)]`).
#[test]
fn run_gate_event_parses_layer_and_defaults_when_absent() {
    // New-shape: carries a layer.
    let with_layer: RunGateEvent = serde_json::from_str(
            r#"{"layer":"layer-2","verdict":"fail","rule":"RUST-FMT","detail":"stage 1/2 failed layer-2: RUST-FMT."}"#,
        )
        .unwrap();
    assert_eq!(with_layer.layer, "layer-2");
    assert_eq!(with_layer.verdict, "fail");
    assert_eq!(with_layer.rule.as_deref(), Some("RUST-FMT"));

    // Legacy/scripted shape: no layer → defaults to empty (falls back to gate layer).
    let no_layer: RunGateEvent =
        serde_json::from_str(r#"{"verdict":"deny","rule":"GOV-1","detail":"x"}"#).unwrap();
    assert_eq!(no_layer.layer, "");
    assert_eq!(no_layer.verdict, "deny");
}

/// The bootstrap toggle adds `skip_layer2: true` to the body ONLY when on, and never
/// when off (so a normal run is byte-for-byte the existing contract).
#[test]
fn dev_run_body_includes_skip_layer2_only_when_on() {
    let tm = TierMapView {
        strongest: "opus-x".to_string(),
        balanced: vec!["sonnet-x".to_string()],
        fast: vec!["haiku-x".to_string()],
        vision: vec![],
    };
    // OFF: no flag at all.
    let off = dev_run_body(&tm, false);
    assert!(off.get("skip_layer2").is_none(), "off must omit the flag");

    // ON: the flag is present and true; tier_map is unchanged.
    let on = dev_run_body(&tm, true);
    assert_eq!(
        on.get("skip_layer2").unwrap(),
        &serde_json::Value::Bool(true)
    );
    let tier = on.get("tier_map").expect("tier_map still present");
    assert_eq!(tier.get("strongest").unwrap(), "opus-x");
    // Exactly tier_map + skip_layer2.
    assert_eq!(on.as_object().unwrap().len(), 2);
}

/// The default TierMapView feeds the per-phase model defaults. Investigation defaults
/// to the strongest tier; the dev-run body carries all three.
#[test]
fn default_tier_map_seeds_all_three_tiers() {
    let tm = TierMapView::default();
    assert!(!tm.strongest.is_empty());
    // fast/balanced are now Vec<String>; non-empty means at least one model in the chain.
    assert!(!tm.balanced.is_empty());
    assert!(!tm.fast.is_empty());
    let body = dev_run_body(&tm, false);
    let tier = body.get("tier_map").unwrap();
    assert_eq!(tier.get("strongest").unwrap(), &tm.strongest);
    // fast/balanced are arrays; verify the first element matches the primary.
    assert_eq!(tier["balanced"][0].as_str().unwrap(), tm.balanced[0]);
    assert_eq!(tier["fast"][0].as_str().unwrap(), tm.fast[0]);
}

// ── selection_key() unit tests ────────────────────────────────────────────

#[test]
fn selection_key_empty_view_repo_uses_sentinel() {
    assert_eq!(selection_key(""), SINGLE_REPO_SELECTION_KEY);
}

#[test]
fn selection_key_named_repo_is_passthrough() {
    assert_eq!(selection_key("owner/repo"), "owner/repo");
}

#[test]
fn selection_key_sentinel_cannot_collide_with_a_real_repo() {
    // A real `owner/repo` never contains a NUL byte, so the sentinel can't be a repo name.
    assert!(SINGLE_REPO_SELECTION_KEY.contains('\u{0}'));
    assert_ne!(selection_key("a/b"), SINGLE_REPO_SELECTION_KEY);
}

// (verif_badge tests moved to camerata-ui-core::rules — pure, now unit-tested with no VirtualDom.)

#[test]
fn verif_sources_tooltip_empty_sources_returns_empty_string() {
    assert_eq!(verif_sources_tooltip(&[]), "");
}

#[test]
fn verif_sources_tooltip_with_linter_includes_bracket_suffix() {
    let sources = vec![RuleSourceView {
        url: "https://example.com".to_string(),
        title: "Example rule".to_string(),
        linter: Some("eslint: no-unused-vars".to_string()),
    }];
    let tip = verif_sources_tooltip(&sources);
    assert!(tip.contains("Example rule"), "title absent: {tip}");
    assert!(
        tip.contains("eslint: no-unused-vars"),
        "linter absent: {tip}"
    );
}

#[test]
fn verif_sources_tooltip_without_linter_uses_title_only() {
    let sources = vec![RuleSourceView {
        url: "https://example.com".to_string(),
        title: "Google Style Guide".to_string(),
        linter: None,
    }];
    let tip = verif_sources_tooltip(&sources);
    assert_eq!(tip, "Google Style Guide");
}

#[test]
fn verif_sources_tooltip_multiple_sources_joined_with_separator() {
    let sources = vec![
        RuleSourceView {
            url: "u1".to_string(),
            title: "Source A".to_string(),
            linter: None,
        },
        RuleSourceView {
            url: "u2".to_string(),
            title: "Source B".to_string(),
            linter: Some("tool: rule".to_string()),
        },
    ];
    let tip = verif_sources_tooltip(&sources);
    // Both titles must appear; the separator is " · " (middle dot).
    assert!(tip.contains("Source A"), "Source A missing: {tip}");
    assert!(tip.contains("Source B"), "Source B missing: {tip}");
    assert!(tip.contains(" · "), "separator missing: {tip}");
}

// ── pw/cockpit-ui: Feature 1 — effective_auto_recommended ─────────────────
// Tests for the `ProposedRuleView::effective_auto_recommended()` helper which
// is the single truth-gate for pre-checking a proposed rule during onboarding.
//
// The server is now AUTHORITATIVE: `is_auto_recommended` encodes the full gate
// (stack-relevance + grounded/verified + !opt_in_only). The UI returns it
// directly without re-deriving from `recommended` or `verification`.
//
// Regression guard for the opt_in_only fallback bug: CodeQL/Semgrep rules are
// grounded + recommended (= true) but carry is_auto_recommended: false from the
// server. The old fallback `recommended && grounded/verified` would have
// overridden that and pre-checked them; the new impl must NOT.

fn make_proposed_rule(
    recommended: bool,
    verification: &str,
    is_auto_recommended: bool,
) -> ProposedRuleView {
    ProposedRuleView {
        id: "TEST-1".to_string(),
        title: "Test rule".to_string(),
        kind: "structural".to_string(),
        enforcement: "error".to_string(),
        options: vec![],
        default_option: None,
        decision_question: None,
        decision_why: None,
        scope: "repo".to_string(),
        domain: "test".to_string(),
        repos: vec![],
        placement: "AGENTS.md".to_string(),
        finding_count: 0,
        recommended,
        is_auto_recommended,
        verification: verification.to_string(),
        sources: vec![],
    }
}

/// Server sends `is_auto_recommended: true` → rule is pre-checked.
#[test]
fn effective_auto_recommended_server_true_pre_checks() {
    let r = make_proposed_rule(false, "draft", true);
    assert!(
        r.effective_auto_recommended(),
        "server flag true must pre-check"
    );
}

/// Server sends `is_auto_recommended: false` → rule is NOT pre-checked,
/// even when `recommended` is true and verification is "grounded".
/// This is the exact CodeQL/Semgrep opt_in_only regression guard:
/// those rules are grounded + recommended but the server sets
/// is_auto_recommended: false (because opt_in_only = true on the Rule).
/// The UI must honour the server's explicit false and NOT fall back to
/// `recommended && grounded` — that fallback was the root cause of the bug.
#[test]
fn effective_auto_recommended_server_false_not_pre_checked_even_if_recommended_and_grounded() {
    // Simulates CICD-CODEQL-SECURITY-SCAN-1 / CICD-SEMGREP-SECURITY-SCAN-1:
    // grounded, stack-relevant (recommended=true), but opt_in_only → server sends false.
    let r = make_proposed_rule(true, "grounded", false);
    assert!(
            !r.effective_auto_recommended(),
            "server false must not be overridden by recommended+grounded (opt_in_only regression guard)"
        );
}

/// Same regression guard for `verified` provenance level.
#[test]
fn effective_auto_recommended_server_false_not_pre_checked_even_if_recommended_and_verified() {
    let r = make_proposed_rule(true, "verified", false);
    assert!(
        !r.effective_auto_recommended(),
        "server false must not be overridden by recommended+verified"
    );
}

/// Draft rules with server false are not pre-checked.
#[test]
fn effective_auto_recommended_server_false_draft_not_pre_checked() {
    let r = make_proposed_rule(true, "draft", false);
    assert!(
        !r.effective_auto_recommended(),
        "draft rules with server false must not be pre-checked"
    );
}

/// `needs_recheck` with server false is not pre-checked.
#[test]
fn effective_auto_recommended_server_false_needs_recheck_not_pre_checked() {
    let r = make_proposed_rule(true, "needs_recheck", false);
    assert!(
        !r.effective_auto_recommended(),
        "needs_recheck with server false must not be pre-checked"
    );
}

/// Not recommended at all with server false: not pre-checked.
#[test]
fn effective_auto_recommended_server_false_not_recommended_not_pre_checked() {
    let r = make_proposed_rule(false, "grounded", false);
    assert!(
        !r.effective_auto_recommended(),
        "grounded-but-not-recommended with server false must not be pre-checked"
    );
}

// ── pw/cockpit-ui: Feature 5 — FeatureFlagMap deserialization ─────────────
// The feature flag map uses `#[serde(flatten)]` to absorb unknown future flags.
// These tests confirm the known `soc2` field parses correctly and unknown
// keys are absorbed without error.

#[test]
fn feature_flag_map_soc2_true() {
    let json = r#"{"soc2": true}"#;
    let m: FeatureFlagMap = serde_json::from_str(json).unwrap();
    assert!(m.soc2, "soc2 should be true");
}

#[test]
fn feature_flag_map_soc2_false() {
    let json = r#"{"soc2": false}"#;
    let m: FeatureFlagMap = serde_json::from_str(json).unwrap();
    assert!(!m.soc2, "soc2 should be false");
}

#[test]
fn feature_flag_map_defaults_to_false_when_key_absent() {
    let json = r#"{}"#;
    let m: FeatureFlagMap = serde_json::from_str(json).unwrap();
    assert!(!m.soc2, "soc2 should default to false when absent");
}

#[test]
fn feature_flag_map_extra_keys_do_not_error() {
    let json = r#"{"soc2": true, "future_flag": true, "another": 42}"#;
    let m: FeatureFlagMap = serde_json::from_str(json).unwrap();
    assert!(m.soc2, "soc2 should still parse when extra keys present");
    assert_eq!(
        m.extra.len(),
        2,
        "extra keys should be absorbed into the extra map"
    );
}

#[test]
fn feature_flag_map_default_impl_all_flags_off() {
    let m = FeatureFlagMap::default();
    assert!(!m.soc2, "default FeatureFlagMap should have all flags off");
    assert!(m.extra.is_empty(), "default extra should be empty");
}

// ── Governed Development: pure work-item / UoW helpers ─────────────────────

fn wi(id: &str) -> WorkItem {
    WorkItem {
        id: id.to_string(),
        provider: "github".to_string(),
        repo: "acme/web".to_string(),
        number: 1,
        title: "t".to_string(),
        body: String::new(),
        state: "open".to_string(),
        url: String::new(),
        labels: vec![],
        parent_number: None,
        assignees: vec![],
        updated_at: String::new(),
    }
}

#[test]
fn state_badge_maps_open_closed_and_unknown() {
    assert_eq!(work_item_state_badge("open"), ("OPEN", "active"));
    // Casing is normalized.
    assert_eq!(work_item_state_badge("OPEN"), ("OPEN", "active"));
    assert_eq!(work_item_state_badge("closed"), ("CLOSED", "done"));
    assert_eq!(work_item_state_badge("weird"), ("UNKNOWN", "neutral"));
}

// ── ancestor_path ───────────────────────────────────────────────────────

fn make_wi(number: u64, parent_number: Option<u64>) -> WorkItem {
    WorkItem {
        id: format!("github:o/r#{number}"),
        provider: "github".to_string(),
        repo: "o/r".to_string(),
        number,
        title: format!("Issue {number}"),
        body: String::new(),
        state: "open".to_string(),
        url: String::new(),
        labels: Vec::new(),
        parent_number,
        assignees: Vec::new(),
        updated_at: String::new(),
    }
}

#[test]
fn ancestor_path_three_level_chain() {
    // root(1) -> child(2) -> grandchild(3)
    let root = make_wi(1, None);
    let child = make_wi(2, Some(1));
    let grandchild = make_wi(3, Some(2));
    let items = [root, child, grandchild];
    let by_number: std::collections::HashMap<u64, &WorkItem> =
        items.iter().map(|it| (it.number, it)).collect();

    // Root has no ancestors.
    assert_eq!(ancestor_path(&by_number, &items[0]), vec![] as Vec<u64>);
    // Child has one ancestor: root.
    assert_eq!(ancestor_path(&by_number, &items[1]), vec![1]);
    // Grandchild has two ancestors: root, then child.
    assert_eq!(ancestor_path(&by_number, &items[2]), vec![1, 2]);
}

#[test]
fn ancestor_path_cycle_guard_stops_walk() {
    // Malformed cycle: 10 -> 11 -> 10 (should stop, not infinite-loop).
    let a = make_wi(10, Some(11));
    let b = make_wi(11, Some(10));
    let items = [a, b];
    let by_number: std::collections::HashMap<u64, &WorkItem> =
        items.iter().map(|it| (it.number, it)).collect();
    // The cycle is detected after at most 1 real step; the result is finite.
    let path_a = ancestor_path(&by_number, &items[0]);
    let path_b = ancestor_path(&by_number, &items[1]);
    // Neither path should contain a repeated number.
    assert!(path_a.len() <= 2, "cycle guard kept path short for a");
    assert!(path_b.len() <= 2, "cycle guard kept path short for b");
}

#[test]
fn ancestor_path_missing_ancestor_stops_walk() {
    // child(5) -> parent(99), but 99 is not in the list.
    let child = make_wi(5, Some(99));
    let items = [child];
    let by_number: std::collections::HashMap<u64, &WorkItem> =
        items.iter().map(|it| (it.number, it)).collect();
    // Walk records 99 as the first ancestor, then stops (99 not in by_number).
    let path = ancestor_path(&by_number, &items[0]);
    assert_eq!(path, vec![99]);
}

// ── build_work_item_rows ────────────────────────────────────────────────

#[test]
fn build_work_item_rows_two_level_parent_child_and_standalone() {
    // 2-level: root(10) -> child(11), standalone(99).
    let root = make_wi(10, None);
    let child = make_wi(11, Some(10));
    let standalone = make_wi(99, None);
    let rows = build_work_item_rows(&[root, child, standalone]);
    assert_eq!(rows.len(), 3);
    // max_depth = 1 (child has depth 1) → tiers = 1 → exactly ONE grouping column
    // per row (no phantom extra tier for a flat epic→children tree).
    assert_eq!(rows[0].hierarchy_cols.len(), 1, "root row has 1 col");
    assert_eq!(rows[1].hierarchy_cols.len(), 1, "child row has 1 col");
    assert_eq!(rows[2].hierarchy_cols.len(), 1, "standalone row has 1 col");

    // Root (number 10, has children): grouped under its own label.
    assert_eq!(rows[0].hierarchy_cols[0], "#10: Issue 10");
    // Child (number 11, leaf): grouped under its PARENT's label — a ROW in the
    // parent's group, NOT a phantom one-item subgroup named after itself.
    assert_eq!(rows[1].hierarchy_cols[0], "#10: Issue 10");
    // Standalone.
    assert_eq!(rows[2].hierarchy_cols[0], "(no parent)");
}

#[test]
fn build_work_item_rows_three_level_chain() {
    // root(1) -> child(2) -> grandchild(3), standalone(9).
    let root = make_wi(1, None);
    let child = make_wi(2, Some(1));
    let grandchild = make_wi(3, Some(2));
    let standalone = make_wi(9, None);
    let items = [root, child, grandchild, standalone];
    let rows = build_work_item_rows(&items);
    assert_eq!(rows.len(), 4);
    // max_depth = 2 → tiers = 2 → each row has 2 hierarchy cols (one per ancestor
    // tier; the item itself is the row, not an extra tier).
    for row in &rows {
        assert_eq!(
            row.hierarchy_cols.len(),
            2,
            "all rows have 2 cols at max_depth=2"
        );
    }

    // Root (number 1, depth 0, has children): own label in both tiers.
    assert_eq!(rows[0].hierarchy_cols[0], "#1: Issue 1");
    assert_eq!(rows[0].hierarchy_cols[1], "#1: Issue 1");

    // Child (number 2, depth 1, IS a parent of 3): lvl0=root, lvl1=own — it heads
    // its own subgroup so its grandchild nests under it.
    assert_eq!(rows[1].hierarchy_cols[0], "#1: Issue 1");
    assert_eq!(rows[1].hierarchy_cols[1], "#2: Issue 2");

    // Grandchild (number 3, depth 2, leaf): lvl0=root, lvl1=its parent (#2).
    assert_eq!(rows[2].hierarchy_cols[0], "#1: Issue 1");
    assert_eq!(rows[2].hierarchy_cols[1], "#2: Issue 2");

    // Standalone: all cols = "(no parent)".
    assert_eq!(rows[3].hierarchy_cols[0], "(no parent)");
    assert_eq!(rows[3].hierarchy_cols[1], "(no parent)");
}

#[test]
fn build_work_item_rows_orphan_child_uses_not_pulled_label() {
    // Child whose parent is NOT in the fetched list (e.g. filtered/closed).
    // ancestor_path records 99 as the first ancestor; since 99 is not in
    // by_number the label becomes "#99: (not pulled)".
    let orphan = make_wi(20, Some(99));
    let rows = build_work_item_rows(&[orphan]);
    assert_eq!(rows.len(), 1);
    // max_depth = 1 (orphan has depth 1) → tiers = 1 → one col. The orphan is a row
    // under its not-pulled parent's group, not a self-subgroup.
    assert_eq!(rows[0].hierarchy_cols.len(), 1);
    assert_eq!(rows[0].hierarchy_cols[0], "#99: (not pulled)");
}

#[test]
fn build_work_item_rows_all_standalone_single_col() {
    // When no item has a parent the table is flat (max_depth=0, 1 col each).
    let a = make_wi(1, None);
    let b = make_wi(2, None);
    let rows = build_work_item_rows(&[a, b]);
    for row in &rows {
        assert_eq!(row.hierarchy_cols.len(), 1);
        assert_eq!(row.hierarchy_cols[0], "(no parent)");
    }
}

// ── render_pulled_issues_for_chat ───────────────────────────────────────

#[test]
fn render_pulled_issues_for_chat_three_level_indentation() {
    // root(1) -> child(2) -> grandchild(3), standalone(9).
    let root = make_wi(1, None);
    let child = make_wi(2, Some(1));
    let grandchild = make_wi(3, Some(2));
    let standalone = make_wi(9, None);
    let items = [root, child, grandchild, standalone];
    let section = render_pulled_issues_for_chat(&items);

    // Root at depth 0: no indent.
    assert!(
        section.contains("- #1 [open]: Issue 1\n"),
        "root at no indent"
    );
    // Child at depth 1: 2-space indent.
    assert!(
        section.contains("  - #2 [open]: Issue 2\n"),
        "child 2-space indent"
    );
    // Grandchild at depth 2: 4-space indent.
    assert!(
        section.contains("    - #3 [open]: Issue 3\n"),
        "grandchild 4-space indent"
    );
    // Standalone at depth 0: no indent.
    assert!(
        section.contains("- #9 [open]: Issue 9\n"),
        "standalone no indent"
    );
    // No "Epic" wording in output.
    assert!(!section.contains("Epic"), "no Epic wording in chat output");
}

#[test]
fn render_pulled_issues_for_chat_orphan_rendered_at_root() {
    // Child whose parent (99) is not in the list: rendered at depth 0.
    let orphan = make_wi(5, Some(99));
    let section = render_pulled_issues_for_chat(&[orphan]);
    assert!(
        section.contains("- #5 [open]: Issue 5\n"),
        "orphan at root level"
    );
}

#[test]
fn render_pulled_issues_for_chat_empty_returns_empty() {
    assert_eq!(render_pulled_issues_for_chat(&[]), String::new());
}

#[test]
fn labels_summary_joins_and_placeholders() {
    assert_eq!(labels_summary(&[]), "—");
    assert_eq!(labels_summary(&["bug".to_string()]), "bug");
    assert_eq!(
        labels_summary(&["bug".to_string(), "ui".to_string()]),
        "bug, ui"
    );
}

#[test]
fn create_or_open_label_dedup_logic() {
    assert_eq!(
        create_or_open_label(false),
        "Create Unit of Work from this issue"
    );
    assert_eq!(create_or_open_label(true), "Open Unit of Work");
}

#[test]
fn existing_uow_for_matches_by_work_item_id() {
    let uows = vec![
        UowListEntry {
            id: "uow-1".to_string(),
            work_item: Some(wi("github:acme/web#10")),
            stage: UowStage::Development,
            authoring: false,
            source_kind: None,
        },
        UowListEntry {
            id: "uow-2".to_string(),
            work_item: Some(wi("github:acme/web#11")),
            stage: UowStage::Intake,
            authoring: false,
            source_kind: None,
        },
    ];
    // A match returns the right UoW (drives "Open Unit of Work").
    let found = existing_uow_for(&uows, "github:acme/web#11");
    assert_eq!(found.map(|u| u.id.as_str()), Some("uow-2"));
    // No match -> None (drives "Create Unit of Work").
    assert!(existing_uow_for(&uows, "github:acme/web#99").is_none());
    // The dedup display logic composes: no UoW -> Create label.
    assert_eq!(
        create_or_open_label(existing_uow_for(&uows, "github:acme/web#99").is_some()),
        "Create Unit of Work from this issue"
    );
    assert_eq!(
        create_or_open_label(existing_uow_for(&uows, "github:acme/web#10").is_some()),
        "Open Unit of Work"
    );
}

#[test]
fn active_mention_partial_detects_trailing_at_token() {
    // A bare `@` at the tail is an active token with an empty partial.
    assert_eq!(active_mention_partial("hey @"), Some(""));
    // `@oct` -> partial `oct`.
    assert_eq!(active_mention_partial("hey @oct"), Some("oct"));
    // No trailing token -> None.
    assert_eq!(active_mention_partial("hey there"), None);
    // A completed mention followed by a space is no longer the trailing token.
    assert_eq!(active_mention_partial("hey @octocat "), None);
    // An email-ish token (second `@`) is not a mention.
    assert_eq!(active_mention_partial("ping a@b"), None);
    // Empty input -> None.
    assert_eq!(active_mention_partial(""), None);
}

#[test]
fn apply_mention_selection_replaces_trailing_token() {
    // Completes the active partial with the chosen login + trailing space.
    assert_eq!(
        apply_mention_selection("hey @oct", "octocat"),
        "hey @octocat "
    );
    // A bare `@` completes to the full handle.
    assert_eq!(apply_mention_selection("hey @", "hubot"), "hey @hubot ");
    // No active token -> appends a mention (with a separating space).
    assert_eq!(
        apply_mention_selection("hello", "octocat"),
        "hello @octocat "
    );
    // Appending onto empty input needs no leading space.
    assert_eq!(apply_mention_selection("", "octocat"), "@octocat ");
}

#[test]
fn filter_mention_candidates_is_case_insensitive_and_capped() {
    let users: Vec<String> = vec!["Octocat", "octo-bot", "hubot", "alice"]
        .into_iter()
        .map(String::from)
        .collect();
    // Case-insensitive `contains` match on the partial.
    let m = filter_mention_candidates(&users, "OCT");
    assert_eq!(m, vec!["Octocat", "octo-bot"]);
    // Empty partial returns the leading set (so a bare `@` shows suggestions).
    assert_eq!(filter_mention_candidates(&users, "").len(), 4);
    // A non-match yields an empty list (dropdown hidden).
    assert!(filter_mention_candidates(&users, "zzz").is_empty());
}

#[test]
fn work_item_deserializes_from_contract_shape() {
    let json = r#"{
            "id": "github:acme/web#42",
            "provider": "github",
            "repo": "acme/web",
            "number": 42,
            "title": "Add CSV export",
            "body": "Members CSV",
            "state": "open",
            "url": "https://github.com/acme/web/issues/42",
            "labels": ["enhancement", "ui"]
        }"#;
    let item: WorkItem = serde_json::from_str(json).unwrap();
    assert_eq!(item.id, "github:acme/web#42");
    assert_eq!(item.number, 42);
    assert_eq!(
        item.labels,
        vec!["enhancement".to_string(), "ui".to_string()]
    );
    assert_eq!(labels_summary(&item.labels), "enhancement, ui");
}

// ── CiRulesPanel helpers ───────────────────────────────────────────────────

fn make_rule(id: &str, enforcement: &str, linter: Option<&str>) -> ProposedRuleView {
    ProposedRuleView {
        id: id.to_string(),
        title: format!("{id} title"),
        kind: "structural".to_string(),
        enforcement: enforcement.to_string(),
        options: vec![],
        default_option: None,
        decision_question: None,
        decision_why: None,
        scope: "repo".to_string(),
        domain: "test".to_string(),
        repos: vec![],
        placement: "CONVENTIONS.md".to_string(),
        finding_count: 0,
        recommended: false,
        is_auto_recommended: false,
        verification: "draft".to_string(),
        sources: linter
            .map(|l| {
                vec![RuleSourceView {
                    url: "https://example.com".to_string(),
                    title: "Source".to_string(),
                    linter: Some(l.to_string()),
                }]
            })
            .unwrap_or_default(),
    }
}

/// Only mechanical and architectural rules pass the CI-tier filter.
#[test]
fn ci_rule_items_from_proposed_filters_to_ci_tier_only() {
    let rules = vec![
        make_rule("MECH-1", "mechanical", Some("eslint: rule")),
        make_rule("ARCH-1", "architectural", None),
        make_rule("STRUCT-1", "structured", None),
        make_rule("PROSE-1", "prose", None),
    ];
    let items = ci_rule_items_from_proposed(&rules);
    assert_eq!(
        items.len(),
        2,
        "only mechanical + architectural should pass"
    );
    assert!(items.iter().any(|i| i.id == "MECH-1"));
    assert!(items.iter().any(|i| i.id == "ARCH-1"));
    assert!(!items.iter().any(|i| i.id == "STRUCT-1"));
    assert!(!items.iter().any(|i| i.id == "PROSE-1"));
}

/// The linter is carried through from the first source with one.
#[test]
fn ci_rule_items_from_proposed_carries_linter_from_first_source() {
    let rules = vec![make_rule(
        "MECH-1",
        "mechanical",
        Some("eslint: no-unused-vars"),
    )];
    let items = ci_rule_items_from_proposed(&rules);
    assert_eq!(items[0].linter.as_deref(), Some("eslint: no-unused-vars"));
}

/// Rules with no linter source yield None.
#[test]
fn ci_rule_items_from_proposed_none_linter_when_no_source() {
    let rules = vec![make_rule("ARCH-1", "architectural", None)];
    let items = ci_rule_items_from_proposed(&rules);
    assert!(items[0].linter.is_none());
}

/// Empty input produces empty output.
#[test]
fn ci_rule_items_from_proposed_empty_input() {
    assert!(ci_rule_items_from_proposed(&[]).is_empty());
}

/// `ci_rule_items_from_selections` joins by rule_id and filters to CI tier.
#[test]
fn ci_rule_items_from_selections_joins_and_filters() {
    let corpus = vec![
        make_rule("MECH-1", "mechanical", Some("eslint: rule")),
        make_rule("ARCH-1", "architectural", None),
        make_rule("PROSE-1", "prose", None),
    ];
    let selections = vec![
        RuleSelectionView {
            rule_id: "MECH-1".to_string(),
            chosen_option: None,
            repos: vec![],
        },
        RuleSelectionView {
            rule_id: "ARCH-1".to_string(),
            chosen_option: None,
            repos: vec![],
        },
        RuleSelectionView {
            rule_id: "PROSE-1".to_string(),
            chosen_option: None,
            repos: vec![],
        },
    ];
    let items = ci_rule_items_from_selections(&selections, &corpus);
    assert_eq!(items.len(), 2, "prose should be excluded");
    assert!(items.iter().any(|i| i.id == "MECH-1"));
    assert!(items.iter().any(|i| i.id == "ARCH-1"));
}

/// A selection whose rule_id is not in the corpus is silently dropped.
#[test]
fn ci_rule_items_from_selections_drops_unknown_rule_ids() {
    let corpus = vec![make_rule("MECH-1", "mechanical", None)];
    let selections = vec![
        RuleSelectionView {
            rule_id: "MECH-1".to_string(),
            chosen_option: None,
            repos: vec![],
        },
        RuleSelectionView {
            rule_id: "GHOST-99".to_string(),
            chosen_option: None,
            repos: vec![],
        },
    ];
    let items = ci_rule_items_from_selections(&selections, &corpus);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "MECH-1");
}

/// `first_linter` returns the linter from the first matching source.
#[test]
fn first_linter_returns_first_nonempty_linter() {
    let rule = ProposedRuleView {
        sources: vec![
            RuleSourceView {
                url: "u1".to_string(),
                title: "S1".to_string(),
                linter: None,
            },
            RuleSourceView {
                url: "u2".to_string(),
                title: "S2".to_string(),
                linter: Some("mypy".to_string()),
            },
        ],
        ..make_rule("R-1", "mechanical", None)
    };
    assert_eq!(first_linter(&rule).as_deref(), Some("mypy"));
}

/// `first_linter` skips empty-string linters.
#[test]
fn first_linter_skips_empty_string() {
    let rule = ProposedRuleView {
        sources: vec![RuleSourceView {
            url: "u".to_string(),
            title: "S".to_string(),
            linter: Some(String::new()),
        }],
        ..make_rule("R-1", "mechanical", None)
    };
    assert!(first_linter(&rule).is_none());
}

// ── CI-security Part B: scan-time preview findings in triage ──────────────

/// The Authority column's classification: a preview finding reads "preview"
/// (distinct from an enforced floor hit and from an AI-advisory finding). This
/// mirrors the inline accessor in `finding_columns`.
fn authority_label(f: &FindingView) -> &'static str {
    if f.preview {
        "preview"
    } else if is_enforced_floor(&f.rule_id) {
        "enforced"
    } else {
        "advisory"
    }
}

#[test]
fn preview_finding_labeled_distinctly() {
    // A scan-time preview finding (deterministic tool, not yet wired): "preview".
    let preview: FindingView = serde_json::from_str(
        r#"{"repo":"me/api","path":"q.py","line":12,"rule_id":"S608",
                "severity":"medium","snippet":"x","detail":"d",
                "preview":true,"preview_tool":"ruff"}"#,
    )
    .unwrap();
    assert!(preview.preview);
    assert_eq!(preview.preview_tool.as_deref(), Some("ruff"));
    assert_eq!(authority_label(&preview), "preview");

    // An enforced floor finding stays "enforced".
    let floor: FindingView = serde_json::from_str(
        r#"{"repo":"me/api","path":"a.rs","line":1,
                "rule_id":"SEC-NO-HARDCODED-SECRETS-1","severity":"high",
                "snippet":"x","detail":"d"}"#,
    )
    .unwrap();
    assert!(
        !floor.preview,
        "absent preview field defaults to false (back-compat)"
    );
    assert_eq!(authority_label(&floor), "enforced");

    // An AI-advisory finding (no preview, not a floor id) stays "advisory".
    let ai: FindingView = serde_json::from_str(
        r#"{"repo":"me/api","path":"x.rs","line":2,"rule_id":"AI-FOO",
                "severity":"medium","snippet":"x","detail":"d"}"#,
    )
    .unwrap();
    assert_eq!(authority_label(&ai), "advisory");
}

// Pure: idle duration formatting from milliseconds.
// (format_idle test moved to camerata-ui-core::run.)

/// `RunView` deserializes with back-compat defaults when stall fields are absent.
#[test]
fn run_view_back_compat_defaults() {
    let json = r#"{"id":"r1","story_id":"s1","status":"executing","events":[],"done":false,"mode":"scripted"}"#;
    let rv: RunView = serde_json::from_str(json).unwrap();
    assert_eq!(rv.idle_ms, 0);
    assert!(!rv.stalled);
    assert_eq!(rv.stall_threshold_ms, 0);
    assert!(rv.failure_reason.is_none());
}

/// `RunView` deserializes with stall fields when present (new server shape).
#[test]
fn run_view_parses_stall_fields() {
    let json = r#"{
            "id":"r2","story_id":"s1","status":"executing","events":[],"done":false,"mode":"live",
            "idle_ms":95000,"stalled":true,"stall_threshold_ms":120000,
            "stall_policy":"alert","failure_reason":null
        }"#;
    let rv: RunView = serde_json::from_str(json).unwrap();
    assert_eq!(rv.idle_ms, 95_000);
    assert!(rv.stalled);
    assert_eq!(rv.stall_threshold_ms, 120_000);
    assert_eq!(rv.stall_policy, "alert");
    assert!(rv.failure_reason.is_none());
}

/// `RunView` captures `failure_reason` for failed runs.
#[test]
fn run_view_parses_failure_reason() {
    let json = r#"{
            "id":"r3","story_id":"s1","status":"failed","events":[],"done":true,"mode":"live",
            "idle_ms":0,"stalled":false,"stall_threshold_ms":120000,
            "stall_policy":"cancel","failure_reason":"Stall timeout exceeded"
        }"#;
    let rv: RunView = serde_json::from_str(json).unwrap();
    assert_eq!(rv.status, "failed");
    assert_eq!(rv.failure_reason.as_deref(), Some("Stall timeout exceeded"));
}

/// BUG 1 contract regression: a FAILED run's real wire shape parses into `RunView`
/// and the failed-run render path is reachable.
///
/// The server's `RunStatus::Failed { reason }` now serializes to the BARE string
/// `"failed"` (app-core custom `Serialize`), and the reason travels separately in
/// the flattened `Run.failure_reason`. Before the fix, `Failed` serialized to the
/// OBJECT `{"failed":{"reason":"…"}}`, which the string-typed `RunView.status` could
/// NOT deserialize → `fetch_run` returned None → the "Run failed" banner + Stop
/// button never rendered. This JSON is exactly what `RunStatusResponse`
/// (`#[serde(flatten)] run: Run` + top-level stall/failure fields) emits for a
/// failed run today.
#[test]
fn run_view_parses_real_failed_wire_shape_and_banner_reachable() {
    // The REAL wire shape (post-fix): status is the plain string "failed", NOT an
    // object; the reason is carried in the separate `failure_reason` field.
    let json = r#"{
            "id":"r7","story_id":"s1","status":"failed","events":[],"done":true,"mode":"live",
            "idle_ms":0,"stalled":false,"stall_threshold_ms":120000,
            "stall_policy":"cancel","failure_reason":"Stall timeout exceeded"
        }"#;
    let rv: RunView = serde_json::from_str(json).expect("failed-run wire shape must parse");

    // Deserialized cleanly (the pre-fix object shape would have errored here).
    assert_eq!(rv.status, "failed");
    assert_eq!(rv.failure_reason.as_deref(), Some("Stall timeout exceeded"));

    // The failed-render path is now reachable: the badge resolves to FAILED, the
    // reason is available for the banner, and the run is (correctly) not cancellable.
    let (label, cls) = run_status_badge(&rv.status);
    assert_eq!(label, "FAILED");
    assert_eq!(cls, "error");
    assert!(
        !run_is_cancellable(&rv.status, rv.done),
        "a failed/done run is terminal — no Stop button"
    );
    let failure_reason = rv.failure_reason.clone().unwrap_or_default();
    assert_eq!(failure_reason, "Stall timeout exceeded");
}

/// `run_status_badge` maps `failed` and `cancelled` to their correct badge variants.
#[test]
fn run_status_badge_terminal_states() {
    let (label, cls) = run_status_badge("failed");
    assert_eq!(label, "FAILED");
    assert_eq!(cls, "error");
    let (label, cls) = run_status_badge("cancelled");
    assert_eq!(label, "CANCELLED");
    assert_eq!(cls, "neutral");
}

/// `StallThresholdsView` deserializes and defaults correctly.
#[test]
fn stall_thresholds_view_defaults() {
    // With both fields present.
    let s: StallThresholdsView =
        serde_json::from_str(r#"{"watched_secs":60,"routine_secs":300}"#).unwrap();
    assert_eq!(s.watched_secs, 60);
    assert_eq!(s.routine_secs, 300);
    // Back-compat: no fields → defaults. LIFECYCLE-6: the routine (autonomous) default is
    // the generous 30-min auto-cancel grace period, matching the server default.
    let d: StallThresholdsView = serde_json::from_str("{}").unwrap();
    assert_eq!(d.watched_secs, 120);
    assert_eq!(d.routine_secs, 1_800);
    // The Default impl agrees with the serde defaults.
    let def = StallThresholdsView::default();
    assert_eq!(def.watched_secs, 120);
    assert_eq!(def.routine_secs, 1_800);
}

/// `JobStatusEnvelope` parses the wrapped job shape.
#[test]
fn job_status_envelope_parses_wrapped_job() {
    let json = r#"{
            "job": {"status": "running", "done": 2, "total": 10, "findings": [], "deterministic": {"tools":[],"done":0,"total":0}},
            "idle_ms": 5000,
            "cancel_requested": false
        }"#;
    let env: JobStatusEnvelope = serde_json::from_str(json).unwrap();
    assert_eq!(env.job.status, "running");
    assert_eq!(env.job.done, 2);
    assert_eq!(env.idle_ms, Some(5000));
    assert!(!env.cancel_requested);
}

// ── Decisions-review surface helpers (pure) ───────────────────────────────────

#[test]
fn slugify_decision_label_is_kebab_and_safe() {
    use super::super::uow::slugify_decision_label;
    assert_eq!(
        slugify_decision_label("Auth strategy: JWT vs session"),
        "auth-strategy-jwt-vs-session"
    );
    assert_eq!(slugify_decision_label("  Trim --- me  "), "trim-me");
    // No alphanumerics → a stable fallback (never an empty artifact-id segment).
    assert_eq!(slugify_decision_label("???"), "decision");
    assert_eq!(slugify_decision_label(""), "decision");
}

#[test]
fn reviewed_for_placeholder_waives_review_when_no_real_output() {
    use super::super::uow::reviewed_for_placeholder;
    // Real output: the note-review requirement stands.
    assert!(!reviewed_for_placeholder(false, false));
    assert!(reviewed_for_placeholder(true, false));
    // No real output (placeholder/absent): review requirement is waived.
    assert!(reviewed_for_placeholder(false, true));
    assert!(reviewed_for_placeholder(true, true));
}

#[test]
fn investigation_review_view_deserializes_outcome_tag() {
    use super::super::uow::{DecisionOutcomeView, InvestigationReviewView};
    let json = r#"{
            "story_id": "S-1",
            "note_present": true,
            "note": { "story_id": "S-1", "note": "analysis", "reviewed": true,
                      "provenance": { "actor": "ai", "at": "2026-06-24T00:00:00Z" } },
            "decisions": [
                { "artifact_id": "S-1/decision/a", "story_id": "S-1", "label": "A",
                  "question": "Q?", "rationale": "R", "alternatives_considered": [],
                  "outcome": { "state": "approved" },
                  "provenance": { "actor": "user", "at": "2026-06-24T00:00:00Z" } },
                { "artifact_id": "S-1/decision/b", "story_id": "S-1", "label": "B",
                  "question": "", "rationale": "", "alternatives_considered": [],
                  "outcome": { "state": "rejected", "reason": "needs work" },
                  "provenance": { "actor": "user", "at": "2026-06-24T00:00:00Z" } }
            ]
        }"#;
    let v: InvestigationReviewView = serde_json::from_str(json).unwrap();
    assert!(v.note_present);
    assert!(v.note.unwrap().reviewed);
    assert_eq!(v.decisions.len(), 2);
    assert_eq!(v.decisions[0].outcome, DecisionOutcomeView::Approved);
    match &v.decisions[1].outcome {
        DecisionOutcomeView::Rejected { reason } => assert_eq!(reason, "needs work"),
        other => panic!("expected rejected, got {other:?}"),
    }
}
