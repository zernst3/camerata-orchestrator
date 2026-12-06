use super::*;

// ── fixtures ─────────────────────────────────────────────────────────────

fn make_finding() -> FindingContext {
    FindingContext {
        rule_id: "SEC-NO-HARDCODED-SECRETS-1".to_string(),
        severity: "high".to_string(),
        path: "src/main.rs".to_string(),
        line: 42,
        snippet: "let pwd = \"hunter2\";".to_string(),
        detail: "Hardcoded password literal found.".to_string(),
        repo: "me/api".to_string(),
        project_id: "proj-16".to_string(),
        ..FindingContext::default()
    }
}

fn make_uow(story_id: &str, stage: &str, signed_off: bool) -> UowSnapshot {
    UowSnapshot {
        story_id: story_id.to_string(),
        stage: stage.to_string(),
        sign_off: if signed_off {
            Some(serde_json::json!({"by": "zach", "ts": "2026-06-21T00:00:00Z", "run_id": "r1"}))
        } else {
            None
        },
        updated: "2026-06-21T10:00:00Z".to_string(),
        gate_provenance: None,
    }
}

fn make_uow_with_gate(story_id: &str, deny_count: u64, rules: Vec<&str>) -> UowSnapshot {
    UowSnapshot {
        story_id: story_id.to_string(),
        stage: "awaiting_qa".to_string(),
        sign_off: None,
        updated: "2026-06-21T10:00:00Z".to_string(),
        gate_provenance: Some(GateProvenanceLite {
            allow_count: 5,
            deny_count,
            total_bounces: deny_count,
            rules_fired: rules.into_iter().map(|s| s.to_string()).collect(),
            mode: "scripted".to_string(),
        }),
    }
}

// ── compile-time doc constants ────────────────────────────────────────────

#[test]
fn technical_doc_constant_is_non_empty_and_contains_known_content() {
    assert!(
        !TECHNICAL_DOC.is_empty(),
        "TECHNICAL_DOC is empty — include_str! path likely broken"
    );
    assert!(
        TECHNICAL_DOC.contains("camerata"),
        "TECHNICAL_DOC does not mention 'camerata' — file may be wrong"
    );
}

#[test]
fn user_guide_constant_is_non_empty_and_contains_known_content() {
    assert!(
        !USER_GUIDE.is_empty(),
        "USER_GUIDE is empty — include_str! path likely broken"
    );
    assert!(
        USER_GUIDE.contains("Camerata"),
        "USER_GUIDE does not mention 'Camerata' — file may be wrong"
    );
}

// ── UNIFIED_NOT_COVERED_PHRASE constant ──────────────────────────────────

#[test]
fn unified_not_covered_phrase_is_well_formed() {
    assert!(
        !UNIFIED_NOT_COVERED_PHRASE.is_empty(),
        "UNIFIED_NOT_COVERED_PHRASE should not be empty"
    );
    assert!(
        !UNIFIED_NOT_COVERED_PHRASE.starts_with(' '),
        "UNIFIED_NOT_COVERED_PHRASE should not start with a space"
    );
    assert!(
        UNIFIED_NOT_COVERED_PHRASE
            .chars()
            .any(|c| c.is_alphabetic()),
        "UNIFIED_NOT_COVERED_PHRASE should contain at least one letter"
    );
}

// ── unified_system_prompt — structural shape ──────────────────────────────

#[test]
fn unified_prompt_contains_technical_reference_layer() {
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        prompt.contains("=== LAYER 1: CAMERATA TECHNICAL REFERENCE ==="),
        "Unified prompt missing LAYER 1 header"
    );
    assert!(
        prompt.contains(TECHNICAL_DOC),
        "Unified prompt does not contain TECHNICAL_DOC content"
    );
}

#[test]
fn unified_prompt_contains_user_guide_layer() {
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        prompt.contains("=== LAYER 1b: CAMERATA USER GUIDE ==="),
        "Unified prompt missing LAYER 1b header"
    );
    assert!(
        prompt.contains(USER_GUIDE),
        "Unified prompt does not contain USER_GUIDE content"
    );
}

#[test]
fn unified_prompt_includes_rules_catalog_when_present() {
    let catalog = "- RULE-1 [security · repo-local]: no hardcoded secrets\n";
    let prompt =
        unified_system_prompt(catalog, "No stories.\n", None, None, None, None, None, None);
    assert!(
        prompt.contains("=== LAYER 2: GOVERNANCE RULES CATALOG"),
        "Unified prompt missing LAYER 2 header"
    );
    assert!(
        prompt.contains(catalog),
        "Unified prompt does not contain the rules catalog"
    );
}

#[test]
fn unified_prompt_omits_rules_catalog_when_empty() {
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        !prompt.contains("=== LAYER 2: GOVERNANCE RULES CATALOG"),
        "Unified prompt should omit LAYER 2 header when catalog is empty"
    );
}

#[test]
fn unified_prompt_omits_rules_catalog_for_whitespace_only_input() {
    let prompt = unified_system_prompt(
        "   \n\t  ",
        "No stories.\n",
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert!(
        !prompt.contains("=== LAYER 2: GOVERNANCE RULES CATALOG"),
        "Unified prompt should omit LAYER 2 header for whitespace-only catalog"
    );
}

#[test]
fn unified_prompt_contains_layer3_dev_state_header() {
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        prompt.contains("=== LAYER 3: LIVE DEVELOPMENT STATE"),
        "Unified prompt missing LAYER 3 header"
    );
}

#[test]
fn unified_prompt_layer3_header_names_active_project_when_present() {
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        None,
        None,
        None,
        None,
        None,
        Some("agora-api"),
    );
    assert!(
        prompt.contains(
            "=== LAYER 3: LIVE DEVELOPMENT STATE (project: agora-api, refreshed this turn) ==="
        ),
        "Layer 3 header must name the active project when a name is supplied"
    );
}

#[test]
fn unified_prompt_layer3_header_generic_when_no_project_name() {
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        prompt.contains(
            "=== LAYER 3: LIVE DEVELOPMENT STATE (all tracked stories, refreshed this turn) ==="
        ),
        "Layer 3 header must fall back to the generic form when no project name is supplied"
    );
}

#[test]
fn unified_prompt_layer3d_header_names_active_project_when_present() {
    let sel = "Total selected: 1 rule(s) across 1 repo(s)\nRules:\n  SEC-1 (all repos)\n";
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        None,
        None,
        None,
        Some(sel),
        None,
        Some("agora-api"),
    );
    assert!(
        prompt.contains(
            "=== LAYER 3d: SELECTED RULES & OPTIONS (from agora-api onboarding draft) ==="
        ),
        "Layer 3d header must name the active project when a name is supplied"
    );
}

#[test]
fn unified_prompt_layer3d_header_generic_when_no_project_name() {
    let sel = "Total selected: 1 rule(s) across 1 repo(s)\nRules:\n  SEC-1 (all repos)\n";
    let prompt =
        unified_system_prompt("", "No stories.\n", None, None, None, Some(sel), None, None);
    assert!(
        prompt.contains(
            "=== LAYER 3d: SELECTED RULES & OPTIONS (this project, from onboarding draft) ==="
        ),
        "Layer 3d header must fall back to the generic form when no project name is supplied"
    );
}

// ── honesty guardrail ─────────────────────────────────────────────────────

#[test]
fn unified_prompt_contains_not_covered_phrase() {
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        prompt.contains(UNIFIED_NOT_COVERED_PHRASE),
        "Unified prompt missing the not-covered phrase: {:?}",
        UNIFIED_NOT_COVERED_PHRASE
    );
}

#[test]
fn unified_prompt_not_covered_phrase_survives_catalog_and_uow() {
    let catalog = "- RULE-1 [security · repo-local]: no hardcoded secrets\n";
    let uow = "- CAM-1: stage=development, gate=no run yet, sign-off=not signed off\n";
    let prompt = unified_system_prompt(catalog, uow, None, None, None, None, None, None);
    assert!(
        prompt.contains(UNIFIED_NOT_COVERED_PHRASE),
        "Unified prompt missing the not-covered phrase after adding catalog + uow"
    );
}

#[test]
fn unified_prompt_not_covered_phrase_marked_critical() {
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        prompt.contains("CRITICAL"),
        "Unified prompt should mark the not-covered guardrail as CRITICAL"
    );
}

/// The not-covered constraint must appear BEFORE the first layer header,
/// so the model encounters the constraint before reading grounding data.
#[test]
fn unified_prompt_not_covered_phrase_appears_before_first_layer() {
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    let phrase_pos = prompt
        .find(UNIFIED_NOT_COVERED_PHRASE)
        .expect("UNIFIED_NOT_COVERED_PHRASE not found");
    let layer1_pos = prompt
        .find("=== LAYER 1: CAMERATA TECHNICAL REFERENCE ===")
        .expect("LAYER 1 header not found");
    assert!(
        phrase_pos < layer1_pos,
        "not-covered phrase must appear before LAYER 1 header \
         (phrase at {phrase_pos}, layer at {layer1_pos})"
    );
}

// ── Layer 3 ordering: UoW tail after static prefix ────────────────────────

/// Layer 3 (UoW, refreshed per turn) must appear AFTER Layers 1+2 (static,
/// cached prefix). This is the structural guarantee that adding a fresh UoW
/// snapshot does not disturb the cached prefix.
#[test]
fn layer3_appears_after_layers_1_and_2() {
    let catalog = "- RULE-1 [security · repo-local]: foo\n";
    let uow = "- CAM-1: stage=development, gate=no run yet\n";
    let prompt = unified_system_prompt(catalog, uow, None, None, None, None, None, None);
    let layer1_pos = prompt
        .find("=== LAYER 1: CAMERATA TECHNICAL REFERENCE ===")
        .expect("LAYER 1 header not found");
    let layer2_pos = prompt
        .find("=== LAYER 2: GOVERNANCE RULES CATALOG")
        .expect("LAYER 2 header not found");
    let layer3_pos = prompt
        .find("=== LAYER 3: LIVE DEVELOPMENT STATE")
        .expect("LAYER 3 header not found");
    assert!(
        layer1_pos < layer2_pos,
        "LAYER 1 must precede LAYER 2 (found at {layer1_pos} and {layer2_pos})"
    );
    assert!(
        layer2_pos < layer3_pos,
        "LAYER 2 must precede LAYER 3 (found at {layer2_pos} and {layer3_pos})"
    );
}

// ── Layer 4: focused finding ──────────────────────────────────────────────

#[test]
fn unified_prompt_with_finding_includes_focused_finding_section() {
    let f = make_finding();
    let prompt = unified_system_prompt("", "No stories.\n", None, Some(&f), None, None, None, None);
    assert!(
        prompt.contains("=== LAYER 4: FOCUSED FINDING"),
        "Prompt with finding missing LAYER 4 header"
    );
    assert!(
        prompt.contains("SEC-NO-HARDCODED-SECRETS-1"),
        "Prompt with finding must include the rule id"
    );
    assert!(
        prompt.contains("high"),
        "Prompt with finding must include severity"
    );
    assert!(
        prompt.contains("src/main.rs"),
        "Prompt with finding must include file path"
    );
    assert!(
        prompt.contains("Hardcoded password literal found"),
        "Prompt with finding must include the gate detail"
    );
}

#[test]
fn unified_prompt_without_finding_has_no_layer4() {
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        !prompt.contains("=== LAYER 4: FOCUSED FINDING"),
        "Prompt without finding must not include LAYER 4"
    );
}

#[test]
fn unified_prompt_with_empty_finding_has_no_layer4() {
    let empty = FindingContext::default();
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        None,
        Some(&empty),
        None,
        None,
        None,
        None,
    );
    assert!(
        !prompt.contains("=== LAYER 4: FOCUSED FINDING"),
        "Prompt with empty finding must not include LAYER 4"
    );
}

#[test]
fn unified_prompt_with_finding_retains_not_covered_guardrail() {
    let f = make_finding();
    let prompt = unified_system_prompt("", "No stories.\n", None, Some(&f), None, None, None, None);
    assert!(
        prompt.contains(UNIFIED_NOT_COVERED_PHRASE),
        "Finding-scoped prompt must retain the not-covered guardrail"
    );
}

/// Layer 4 (finding) must appear AFTER Layer 3 (UoW), so it is the
/// innermost-focused additive context (closest to the conversation).
#[test]
fn layer4_appears_after_layer3() {
    let f = make_finding();
    let uow = "- CAM-1: stage=development\n";
    let prompt = unified_system_prompt("", uow, None, Some(&f), None, None, None, None);
    let layer3_pos = prompt
        .find("=== LAYER 3: LIVE DEVELOPMENT STATE")
        .expect("LAYER 3 header not found");
    let layer4_pos = prompt
        .find("=== LAYER 4: FOCUSED FINDING")
        .expect("LAYER 4 header not found");
    assert!(
        layer3_pos < layer4_pos,
        "LAYER 3 must precede LAYER 4 (found at {layer3_pos} and {layer4_pos})"
    );
}

// ── Layer 3b: pulled issues section ──────────────────────────────────────

#[test]
fn unified_prompt_layer3b_present_when_pulled_issues_supplied() {
    let issues = "- #10 [Epic, open]: Auth overhaul\n  - #11 [child, open]: Token refresh\n";
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        Some(issues),
        None,
        None,
        None,
        None,
        None,
    );
    assert!(
        prompt.contains("=== LAYER 3b: PULLED ISSUES"),
        "Layer 3b header must appear when pulled_issues_section is Some"
    );
    assert!(
        prompt.contains(issues),
        "Pulled issues content must appear verbatim"
    );
}

#[test]
fn unified_prompt_layer3b_absent_when_none() {
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        !prompt.contains("=== LAYER 3b:"),
        "Layer 3b header must not appear when pulled_issues_section is None"
    );
}

#[test]
fn unified_prompt_layer3b_absent_when_whitespace_only() {
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        Some("   \n "),
        None,
        None,
        None,
        None,
        None,
    );
    assert!(
        !prompt.contains("=== LAYER 3b:"),
        "Layer 3b header must not appear for whitespace-only pulled_issues_section"
    );
}

#[test]
fn layer3b_appears_after_layer3_and_before_layer4() {
    let f = make_finding();
    let uow = "- CAM-1: stage=development\n";
    let issues = "- #10 [Epic, open]: Auth\n";
    let prompt = unified_system_prompt("", uow, Some(issues), Some(&f), None, None, None, None);
    let layer3_pos = prompt
        .find("=== LAYER 3: LIVE DEVELOPMENT STATE")
        .expect("LAYER 3 not found");
    let layer3b_pos = prompt
        .find("=== LAYER 3b: PULLED ISSUES")
        .expect("LAYER 3b not found");
    let layer4_pos = prompt
        .find("=== LAYER 4: FOCUSED FINDING")
        .expect("LAYER 4 not found");
    assert!(
        layer3_pos < layer3b_pos,
        "LAYER 3 must precede LAYER 3b ({layer3_pos} < {layer3b_pos})"
    );
    assert!(
        layer3b_pos < layer4_pos,
        "LAYER 3b must precede LAYER 4 ({layer3b_pos} < {layer4_pos})"
    );
}

// ── render_uow_section ────────────────────────────────────────────────────

#[test]
fn render_uow_section_empty_input() {
    let s = render_uow_section(&[]);
    assert!(
        s.contains("No development stories"),
        "Empty UoW list should explain no stories"
    );
}

#[test]
fn render_uow_section_single_story_fields() {
    let snap = make_uow("CAM-1", "development", false);
    let s = render_uow_section(&[snap]);
    assert!(s.contains("CAM-1"), "Should include story id");
    assert!(s.contains("stage=development"), "Should include stage");
    assert!(s.contains("gate=no run yet"), "Should include gate status");
    assert!(
        s.contains("not signed off"),
        "Should include sign-off state"
    );
    assert!(
        s.contains("2026-06-21"),
        "Should include last-activity timestamp"
    );
}

#[test]
fn render_uow_section_signed_off_story() {
    let snap = make_uow("CAM-2", "signed_off", true);
    let s = render_uow_section(&[snap]);
    assert!(s.contains("signed-off"), "Should indicate signed-off state");
    assert!(s.contains("stage=signed_off"), "Should include stage");
}

#[test]
fn render_uow_section_gate_blocked_surfaces_rules() {
    let snap = make_uow_with_gate("CAM-3", 2, vec!["SEC-1", "ARCH-1"]);
    let s = render_uow_section(&[snap]);
    assert!(
        s.contains("gate=gate blocked"),
        "Should label gate as blocked"
    );
    assert!(s.contains("SEC-1"), "Should surface rules that fired");
    assert!(s.contains("ARCH-1"), "Should surface all rules that fired");
}

#[test]
fn render_uow_section_gate_passed_no_rules_surfaced() {
    let snap = make_uow_with_gate("CAM-4", 0, vec![]);
    let s = render_uow_section(&[snap]);
    assert!(
        s.contains("gate=gate passed"),
        "Should label gate as passed when deny_count == 0"
    );
    // No "rules that blocked" line when deny_count is zero.
    assert!(
        !s.contains("rules that blocked"),
        "Should not surface rules when gate passed"
    );
}

#[test]
fn render_uow_section_multiple_stories() {
    let snaps = vec![
        make_uow("CAM-1", "intake", false),
        make_uow("CAM-2", "awaiting_qa", false),
        make_uow("CAM-3", "signed_off", true),
    ];
    let s = render_uow_section(&snaps);
    assert!(s.contains("CAM-1"), "Should include story 1");
    assert!(s.contains("CAM-2"), "Should include story 2");
    assert!(s.contains("CAM-3"), "Should include story 3");
}

#[test]
fn render_uow_section_caps_at_100_stories() {
    let snaps: Vec<UowSnapshot> = (0..150)
        .map(|i| make_uow(&format!("CAM-{i}"), "intake", false))
        .collect();
    let s = render_uow_section(&snaps);
    // CAM-99 is the 100th (index 99, 0-based), CAM-100 is the 101st.
    assert!(s.contains("CAM-99"), "Should include 100th story");
    assert!(!s.contains("CAM-100"), "Should cap at 100 stories");
}

// ── rules_catalog_loaded helper ───────────────────────────────────────────

#[test]
fn rules_catalog_loaded_returns_false_for_empty() {
    assert!(!super::rules_catalog_loaded(""));
    assert!(!super::rules_catalog_loaded("   \n\t  "));
}

#[test]
fn rules_catalog_loaded_returns_true_for_content() {
    assert!(super::rules_catalog_loaded("- RULE-1: foo\n"));
}

// ── Layer 3c: scan results section ───────────────────────────────────────

#[test]
fn unified_prompt_layer3c_present_when_scan_results_supplied() {
    let scan = "Total findings: 3\n  high: 2\n  medium: 1\n";
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        None,
        None,
        Some(scan),
        None,
        None,
        None,
    );
    assert!(
        prompt.contains("=== LAYER 3c: ACTIVE PROJECT SCAN RESULTS"),
        "Layer 3c header must appear when scan_results_section is Some, got no header in prompt"
    );
    assert!(
        prompt.contains(scan),
        "Scan results content must appear verbatim"
    );
}

#[test]
fn unified_prompt_layer3c_renders_none_marker_when_none() {
    // Absence is meaningful: Layer 3c ALWAYS renders, with an explicit NONE
    // marker when there are no scan results, so the model never invents findings.
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        prompt.contains("=== LAYER 3c:"),
        "Layer 3c header must ALWAYS appear (absence is meaningful)"
    );
    assert!(
        prompt.contains("NONE — the active project has no scan results"),
        "Layer 3c must render an explicit NONE marker when scan results are absent"
    );
}

#[test]
fn unified_prompt_layer3c_renders_none_marker_when_whitespace_only() {
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        None,
        None,
        Some("   \n "),
        None,
        None,
        None,
    );
    assert!(
        prompt.contains("NONE — the active project has no scan results"),
        "whitespace-only scan results must render the explicit NONE marker"
    );
}

#[test]
fn layer3c_appears_after_layer3b_and_before_layer4() {
    let f = make_finding();
    let uow = "- CAM-1: stage=development\n";
    let issues = "- #10 [Epic, open]: Auth\n";
    let scan = "Total findings: 1\n  high: 1\n";
    let prompt = unified_system_prompt(
        "",
        uow,
        Some(issues),
        Some(&f),
        Some(scan),
        None,
        None,
        None,
    );
    let layer3b_pos = prompt
        .find("=== LAYER 3b: PULLED ISSUES")
        .expect("LAYER 3b not found");
    let layer3c_pos = prompt
        .find("=== LAYER 3c: ACTIVE PROJECT SCAN RESULTS")
        .expect("LAYER 3c not found");
    let layer4_pos = prompt
        .find("=== LAYER 4: FOCUSED FINDING")
        .expect("LAYER 4 not found");
    assert!(
        layer3b_pos < layer3c_pos,
        "LAYER 3b must precede LAYER 3c ({layer3b_pos} < {layer3c_pos})"
    );
    assert!(
        layer3c_pos < layer4_pos,
        "LAYER 3c must precede LAYER 4 ({layer3c_pos} < {layer4_pos})"
    );
}

#[test]
fn unified_prompt_preamble_mentions_scan_findings() {
    // The preamble must tell the model it can answer questions about scan findings.
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        prompt.contains("scan findings") || prompt.contains("scan results"),
        "Preamble must mention scan findings so the model knows it can answer about them; \
         got preamble without mention"
    );
}

// ── Layer 3d: selected rules section ─────────────────────────────────────

#[test]
fn unified_prompt_layer3d_present_when_selected_rules_supplied() {
    let sel = "Total selected: 2 rule(s) across 1 repo(s)\nRules:\n  SEC-1 (all repos)\n";
    let prompt =
        unified_system_prompt("", "No stories.\n", None, None, None, Some(sel), None, None);
    assert!(
        prompt.contains("=== LAYER 3d: SELECTED RULES & OPTIONS"),
        "Layer 3d header must appear when selected_rules_section is Some"
    );
    assert!(
        prompt.contains("SEC-1"),
        "Selected rule id must appear verbatim in Layer 3d"
    );
}

#[test]
fn unified_prompt_layer3d_renders_none_marker_when_none() {
    // Absence is meaningful: Layer 3d ALWAYS renders, with an explicit ZERO
    // marker, so the model never fabricates a selection count from Layer 2.
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        prompt.contains("=== LAYER 3d:"),
        "Layer 3d header must ALWAYS appear (absence is meaningful)"
    );
    assert!(
        prompt.contains("ZERO rules selected"),
        "Layer 3d must render an explicit ZERO marker when no rules are selected"
    );
}

#[test]
fn unified_prompt_layer3d_renders_none_marker_when_whitespace_only() {
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        None,
        None,
        None,
        Some("  \n "),
        None,
        None,
    );
    assert!(
        prompt.contains("ZERO rules selected"),
        "whitespace-only selected rules must render the explicit ZERO marker"
    );
}

// ── Layer 3e: project committed ruleset section ──────────────────────────

#[test]
fn unified_prompt_layer3e_present_when_ruleset_supplied() {
    let ruleset = "SEC-NO-HARDCODED-SECRETS-1: all repos\nDOC-1: docs only\n";
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        None,
        None,
        None,
        None,
        Some(ruleset),
        None,
    );
    assert!(
        prompt
            .contains("=== LAYER 3e: PROJECT RULESET (committed rules governing this project) ==="),
        "Layer 3e header must appear when project_ruleset_section is Some"
    );
    assert!(
        prompt.contains("SEC-NO-HARDCODED-SECRETS-1"),
        "committed ruleset content must appear verbatim in Layer 3e"
    );
}

#[test]
fn unified_prompt_layer3e_renders_none_marker_when_none() {
    // Absence is meaningful: Layer 3e ALWAYS renders, with an explicit NONE
    // marker when there is no committed ruleset, so the model never infers the
    // governing rules from the Layer 2 catalog.
    let prompt = unified_system_prompt("", "No stories.\n", None, None, None, None, None, None);
    assert!(
        prompt
            .contains("=== LAYER 3e: PROJECT RULESET (committed rules governing this project) ==="),
        "Layer 3e header must ALWAYS appear (absence is meaningful)"
    );
    assert!(
        prompt.contains("NONE — no committed ruleset for this project yet"),
        "Layer 3e must render an explicit NONE marker when no committed ruleset is present"
    );
}

#[test]
fn unified_prompt_layer3e_renders_none_marker_when_whitespace_only() {
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        None,
        None,
        None,
        None,
        Some("  \n "),
        None,
    );
    assert!(
        prompt.contains("NONE — no committed ruleset for this project yet"),
        "whitespace-only committed ruleset must render the explicit NONE marker"
    );
}

#[test]
fn layer3e_appears_after_layer3d() {
    let sel = "Total selected: 1 rule(s) across 1 repo(s)\nRules:\n  SEC-1 (all repos)\n";
    let ruleset = "SEC-1: all repos\n";
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        None,
        None,
        None,
        Some(sel),
        Some(ruleset),
        None,
    );
    let layer3d_pos = prompt.find("=== LAYER 3d:").expect("LAYER 3d not found");
    let layer3e_pos = prompt.find("=== LAYER 3e:").expect("LAYER 3e not found");
    assert!(
        layer3d_pos < layer3e_pos,
        "LAYER 3d must precede LAYER 3e ({layer3d_pos} < {layer3e_pos})"
    );
}

#[test]
fn unified_prompt_preamble_treats_changed_values_as_live_not_mistakes() {
    // Calibration guardrail: differing counts across turns are live updates,
    // not prior mistakes to apologize for; quote the exact count, no trends.
    let prompt = unified_system_prompt(
        "CATALOG",
        "No stories.\n",
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert!(
        prompt.contains("NOT a prior") && prompt.contains("WITHOUT apologizing"),
        "preamble must tell the model that a changed value is a live update, not a mistake to apologize for"
    );
    assert!(
        prompt.contains("Total selected: N") && prompt.contains("never estimate"),
        "preamble must tell the model to quote the exact selection count, not estimate"
    );
}

#[test]
fn unified_prompt_preamble_forbids_inferring_selections_from_catalog() {
    // Anti-fabrication guardrail: the preamble must tell the model the Layer 2
    // catalog lists rules that EXIST, not rules the user selected.
    let prompt = unified_system_prompt(
        "CATALOG",
        "No stories.\n",
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert!(
        prompt.contains("NOT rules the user has selected"),
        "preamble must forbid deriving selected-rule counts from the Layer 2 catalog"
    );
}

#[test]
fn layer3d_appears_after_layer3c() {
    let scan = "Total findings: 1\n";
    let sel = "Total selected: 1 rule(s) across 1 repo(s)\nRules:\n  SEC-1 (all repos)\n";
    let prompt = unified_system_prompt(
        "",
        "No stories.\n",
        None,
        None,
        Some(scan),
        Some(sel),
        None,
        None,
    );
    let layer3c_pos = prompt.find("=== LAYER 3c:").expect("LAYER 3c not found");
    let layer3d_pos = prompt.find("=== LAYER 3d:").expect("LAYER 3d not found");
    assert!(
        layer3c_pos < layer3d_pos,
        "LAYER 3c must precede LAYER 3d ({layer3c_pos} < {layer3d_pos})"
    );
}

// ── Parts 2 and 3: one context for the panel and the prompt; one project for context + lock ──

use super::{ChatContext, OpenProject, ProjectCtx};

fn open_project(client: bool) -> OpenProject {
    OpenProject {
        id: "proj-16".into(),
        name: "Faktura Test".into(),
        client_engagement: client,
        ..OpenProject::default()
    }
}

fn project_ctx(scan: Option<&str>, selected: Option<&str>, ruleset: Option<&str>) -> ProjectCtx {
    ProjectCtx {
        project: open_project(true),
        scan: scan.map(str::to_string),
        selected_rules: selected.map(str::to_string),
        ruleset: ruleset.map(str::to_string),
    }
}

const PROJECT_HEADERS: [(&str, &str); 6] = [
    ("=== LAYER 3:", "Development state"),
    ("=== LAYER 3b:", "Pulled issues"),
    ("=== LAYER 3c:", "Scan results"),
    ("=== LAYER 3d:", "Selected rules"),
    ("=== LAYER 3e:", "Project ruleset"),
    ("=== LAYER 4:", "Focused finding"),
];

/// The project layers that carry CONTENT in the prompt: the header is present and the body is
/// not an explicit empty marker (NONE / no stories). Returns each layer's row-label prefix.
fn prompt_layers_with_content(prompt: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    for (header, label) in PROJECT_HEADERS {
        let Some(at) = prompt.find(header) else {
            continue;
        };
        let body = prompt[at..].lines().nth(1).unwrap_or("");
        if body.starts_with("NONE") || body.starts_with("No development stories") {
            continue;
        }
        out.push(label);
    }
    out
}

fn row_layers(ctx: &ChatContext) -> Vec<&'static str> {
    let rows = ctx.rows();
    PROJECT_HEADERS
        .iter()
        .map(|(_, l)| *l)
        .filter(|l| rows.iter().any(|r| r.lit && r.label.starts_with(l)))
        .collect()
}

#[test]
fn no_project_open_means_no_project_layer_and_the_panel_says_so() {
    // Everything is offered (a stale active client project's data, pulled issues, a finding)
    // but nothing is open on screen, so none of it may reach the prompt or the panel.
    let ctx = ChatContext::assemble(
        false,
        "R-1: sec · repo\n".into(),
        Some(project_ctx(
            Some("Total findings: 41\n"),
            Some("Total selected: 96 rule(s)\n"),
            Some("SEC-1: all repos\n"),
        )),
        Some(vec![make_uow("S-1", "development", false)]),
        Some("#1 an issue\n".into()),
        Some(make_finding()),
    );
    let prompt = ctx.system_prompt();
    for (header, _) in PROJECT_HEADERS {
        assert!(!prompt.contains(header), "{header} must not be sent");
    }
    assert!(
        !prompt.contains("Faktura") && !prompt.contains("Total findings: 41"),
        "no project data"
    );
    assert!(prompt.contains("=== LAYER 2:"), "the rules catalog stays");
    assert_eq!(ctx.project_id(), None, "the request names no project");
    assert!(ctx.project_line().starts_with("No project open"));
    assert_eq!(ctx.rows().len(), 3, "guides and catalog only");
    assert!(row_layers(&ctx).is_empty());
}

#[test]
fn panel_rows_equal_the_prompts_layers_for_each_state() {
    let uow = vec![make_uow("S-1", "development", false)];
    let sel = "Total selected: 96 rule(s)\nSEC-1\n";
    let states: Vec<(&str, ChatContext)> = vec![
        (
            "project with a review",
            ChatContext::assemble(
                true,
                "R-1\n".into(),
                Some(project_ctx(
                    Some("Total findings: 41\n"),
                    Some(sel),
                    Some("SEC-1: all repos\n"),
                )),
                Some(uow.clone()),
                Some("#1 an issue\n".into()),
                None,
            ),
        ),
        (
            "project with only an onboarding draft",
            ChatContext::assemble(
                true,
                "R-1\n".into(),
                Some(project_ctx(None, Some(sel), None)),
                Some(vec![]),
                None,
                None,
            ),
        ),
        (
            "focused finding",
            ChatContext::assemble(
                true,
                "R-1\n".into(),
                Some(project_ctx(Some("Total findings: 1\n"), None, None)),
                None,
                None,
                Some(make_finding()),
            ),
        ),
        (
            "no project",
            ChatContext::assemble(
                false,
                "R-1\n".into(),
                Some(project_ctx(Some("x\n"), Some(sel), None)),
                Some(uow),
                None,
                Some(make_finding()),
            ),
        ),
    ];
    for (name, ctx) in states {
        assert_eq!(
            row_layers(&ctx),
            prompt_layers_with_content(&ctx.system_prompt()),
            "{name}: the panel rows must be exactly the layers the prompt carries"
        );
    }
}

#[test]
fn rows_name_the_open_project_and_label_the_scan_from_what_is_sent() {
    let with_scan = ChatContext::assemble(
        true,
        "R-1\n".into(),
        Some(project_ctx(Some("Total findings: 41\n"), None, None)),
        None,
        None,
        None,
    );
    let labels: Vec<String> = with_scan.rows().into_iter().map(|r| r.label).collect();
    assert!(
        labels.contains(&"Scan results (Faktura Test)".to_string()),
        "{labels:?}"
    );
    assert_eq!(with_scan.project_line(), "Project open: Faktura Test");
    assert_eq!(with_scan.project_id(), Some("proj-16"));
    // No scan section is sent, so no scan row is claimed (the findings summary is not sent).
    let without = ChatContext::assemble(
        true,
        "R-1\n".into(),
        Some(project_ctx(None, None, None)),
        None,
        None,
        None,
    );
    assert!(without
        .rows()
        .iter()
        .all(|r| !r.label.starts_with("Scan results")));
}

#[test]
fn no_ui_text_has_em_or_en_dashes() {
    let ctx = ChatContext::assemble(
        true,
        "R-1\n".into(),
        Some(project_ctx(
            Some("s\n"),
            Some("Total selected: 2 rule(s)\n"),
            Some("r\n"),
        )),
        Some(vec![make_uow("S-1", "development", false)]),
        Some("#1 x\n".into()),
        Some(make_finding()),
    );
    let mut texts: Vec<String> = ctx.rows().into_iter().map(|r| r.label).collect();
    texts.push(ctx.project_line());
    let mut on_cli = project_ctx(None, None, None);
    on_cli.project.backend = "cli".into();
    let blocked = ChatContext::assemble(true, "R\n".into(), Some(on_cli), None, None, None);
    texts.push(blocked.send_block().unwrap_or_default());
    texts.push(ChatContext::default().project_line());
    for t in texts {
        assert!(!t.contains('\u{2014}') && !t.contains('\u{2013}'), "{t}");
    }
}

/// #454: the block follows the PROJECT's backend (the rule its inspection follows), not the Chat
/// backend setting, which only the project-less chat reads.
#[test]
fn send_is_blocked_only_for_a_client_project_on_the_cli() {
    let with_backend = |client: bool, backend: &str| {
        let mut ctx = project_ctx(None, None, None);
        ctx.project.client_engagement = client;
        ctx.project.backend = backend.to_string();
        ChatContext::assemble(true, "R\n".into(), Some(ctx), None, None, None)
    };
    let why = with_backend(true, "cli").send_block().expect("blocked");
    assert!(
        why.contains("client engagement") && why.contains("this project's Backend"),
        "{why}"
    );
    assert_eq!(with_backend(true, "api").send_block(), None);
    assert_eq!(
        with_backend(true, "").send_block(),
        None,
        "unknown backend: the server decides"
    );
    // A non-client project on the CLI is allowed.
    assert_eq!(with_backend(false, "cli").send_block(), None);
    // Home screen is allowed (no project, no lock).
    let home = ChatContext::assemble(false, "R\n".into(), None, None, None, None);
    assert_eq!(home.send_block(), None);
}

#[test]
fn project_line_tells_home_loading_failed_and_open_apart() {
    let home = ChatContext::assemble(false, "R\n".into(), None, None, None, None);
    assert!(home.project_line().starts_with("No project open"));
    let loading = ChatContext::assemble(true, "R\n".into(), None, None, None, None);
    assert_eq!(loading.project_line(), "Loading this project's context");
    let failed = loading.clone().with_context_resolved(true);
    assert!(failed
        .project_line()
        .starts_with("Could not load this project's context"));
    let open = ChatContext::assemble(
        true,
        "R\n".into(),
        Some(project_ctx(None, None, None)),
        None,
        None,
        None,
    );
    assert_eq!(open.project_line(), "Project open: Faktura Test");
}

#[test]
fn a_finding_is_dropped_unless_it_belongs_to_the_open_project() {
    let mut other = make_finding();
    other.project_id = "proj-OTHER".into();
    let mut blank = make_finding();
    blank.project_id = String::new();
    for f in [other, blank] {
        let ctx = ChatContext::assemble(
            true,
            "R\n".into(),
            Some(project_ctx(Some("s\n"), None, None)),
            None,
            None,
            Some(f),
        );
        assert!(ctx.finding.is_none());
        assert!(!ctx.system_prompt().contains("=== LAYER 4:"));
    }
    let ctx = ChatContext::assemble(
        true,
        "R\n".into(),
        Some(project_ctx(Some("s\n"), None, None)),
        None,
        None,
        Some(make_finding()),
    );
    assert!(ctx.system_prompt().contains("=== LAYER 4:"));
}
