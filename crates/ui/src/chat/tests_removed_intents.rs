//! #1136: the intents of the prompt-format tests the router change removed (`LAYER n` headers),
//! restated against the router. The table lives in `docs/notes/1136_removed_tests.md`.

use super::*;
const BUDGET: u64 = camerata_ui_core::chat_router::DEFAULT_CHAT_CONTEXT_BUDGET;

fn project(client: bool) -> OpenProject {
    OpenProject {
        id: "proj-9".into(),
        name: "Faktura Test".into(),
        client_engagement: client,
        backend: "api".into(),
        ..OpenProject::default()
    }
}

fn base_ctx() -> ChatContext {
    ChatContext {
        rules_catalog: "- RULE-1 [security \u{b7} repo-local \u{b7} prose]: no hardcoded secrets\n"
            .into(),
        project_open: true,
        context_resolved: true,
        project: Some(project(false)),
        ..ChatContext::default()
    }
}

fn finding() -> FindingContext {
    FindingContext {
        rule_id: "SEC-NO-HARDCODED-SECRETS-1".into(),
        severity: "high".into(),
        path: "src/main.rs".into(),
        line: 42,
        snippet: "let pwd = \"hunter2\";".into(),
        detail: "Hardcoded password literal found.".into(),
        repo: "me/api".into(),
        project_id: "proj-9".into(),
        ..FindingContext::default()
    }
}

fn all_piece_ids(ctx: &ChatContext) -> Vec<String> {
    ctx.registry()
        .sources()
        .iter()
        .flat_map(|s| s.pieces().iter().map(|p| p.id().to_string()))
        .collect()
}

#[test]
fn a_picked_doc_section_reaches_the_prompt_verbatim() {
    let ctx = base_ctx();
    let registry = ctx.registry();
    for doc in ["technical", "user-guide"] {
        let piece = registry
            .sources()
            .iter()
            .find(|s| s.id() == doc)
            .and_then(|s| s.pieces().first().cloned())
            .unwrap_or_else(|| panic!("{doc} has no pieces"));
        let a = ctx.routed_prompt(&[piece.id().to_string()], "q", BUDGET);
        assert!(a.system.contains(&format!("=== {} (", piece.id())), "{doc}");
        assert!(a.system.contains(piece.body().trim()), "{doc} body");
    }
}

#[test]
fn the_rules_catalog_reaches_the_prompt_when_loaded_and_is_absent_when_empty() {
    let ctx = base_ctx();
    let a = ctx.routed_prompt(&["rules".to_string()], "q", BUDGET);
    assert!(a.system.contains("RULE-1"), "the catalog line is fetched");
    for blank in ["", "   \n\t  "] {
        let mut c = base_ctx();
        c.rules_catalog = blank.into();
        let a = c.routed_prompt(&["rules".to_string()], "q", BUDGET);
        assert!(!a.system.contains("=== rules:"), "{blank:?}");
        assert!(!a.system.contains("RULE-1"), "{blank:?}");
        let row = c
            .rows()
            .into_iter()
            .find(|r| r.label.starts_with("Governance rules catalog"))
            .expect("the rules row stays in the panel");
        assert!(!row.lit, "a catalog that is not loaded is dim: {blank:?}");
    }
}

#[test]
fn the_fixed_instructions_name_the_open_project_or_say_none_is_open() {
    let named = fixed_instructions(Some("agora-api"));
    assert!(named.contains("The open project is agora-api"));
    for none in [None, Some(""), Some("  ")] {
        let generic = fixed_instructions(none);
        assert!(generic.contains("No project is open"), "{none:?}");
        assert!(
            generic.contains("NO information about any project"),
            "{none:?}"
        );
        assert!(!generic.contains("The open project is"), "{none:?}");
    }
}

#[test]
fn the_not_covered_guardrail_leads_every_prompt_and_survives_every_piece() {
    let mut ctx = base_ctx();
    ctx.uow = vec![UowSnapshot {
        story_id: "CAM-1".into(),
        stage: "development".into(),
        sign_off: None,
        updated: "2026-06-21T10:00:00Z".into(),
        gate_provenance: None,
    }];
    ctx.finding = Some(finding());
    ctx.scan = Some("Total findings: 3\n".into());
    for ids in [vec![], all_piece_ids(&ctx)] {
        let s = ctx.routed_prompt(&ids, "q", BUDGET).system;
        let phrase = s.find(UNIFIED_NOT_COVERED_PHRASE).expect("the phrase");
        assert!(s.contains("CRITICAL"), "the guardrail is marked critical");
        let first_piece = s.find("\n=== ").unwrap_or(s.len());
        let directory = s.find("DIRECTORY").unwrap_or(s.len());
        assert!(phrase < first_piece, "the phrase comes before every piece");
        assert!(phrase < directory, "the phrase comes before the directory");
    }
}

#[test]
fn the_focused_finding_piece_carries_its_facts_and_only_when_asked_about() {
    let mut ctx = base_ctx();
    ctx.finding = Some(finding());
    let s = ctx.routed_prompt(&[], "why", BUDGET).system;
    assert!(
        s.contains("=== finding:focused"),
        "always included when asked about"
    );
    for fact in [
        "SEC-NO-HARDCODED-SECRETS-1",
        "high",
        "src/main.rs",
        "Hardcoded password literal found",
    ] {
        assert!(s.contains(fact), "the focused finding must carry {fact}");
    }
    assert!(
        s.contains(UNIFIED_NOT_COVERED_PHRASE),
        "the guardrail stays"
    );
    let none = base_ctx().routed_prompt(&[], "why", BUDGET).system;
    assert!(!none.contains("=== finding:"), "no finding, no piece");
    // An empty finding (no rule id) is dropped when the context is assembled.
    let empty = ChatContext::assemble(
        true,
        String::new(),
        Some(ProjectCtx {
            project: project(false),
            scan: None,
            selected_rules: None,
            ruleset: None,
            ..ProjectCtx::default()
        }),
        None,
        None,
        Some(FindingContext::default()),
    );
    assert!(empty.finding.is_none());
    assert!(!empty
        .routed_prompt(&[], "q", BUDGET)
        .system
        .contains("=== finding:"));
}

#[test]
fn pulled_issues_ride_verbatim_when_picked_and_a_blank_section_is_not_a_source() {
    let issues = "- #10 [Epic, open]: Auth overhaul\n  - #11 [child, open]: Token refresh\n";
    let mut ctx = base_ctx();
    ctx.pulled_issues = Some(issues.into());
    let s = ctx
        .routed_prompt(&["issues".to_string()], "q", BUDGET)
        .system;
    assert!(s.contains("=== issues:") && s.contains(issues.trim()));
    assert!(!base_ctx()
        .registry()
        .sources()
        .iter()
        .any(|x| x.id() == "issues"));
    let blank = ChatContext::assemble(
        true,
        String::new(),
        Some(ProjectCtx {
            project: project(false),
            scan: None,
            selected_rules: None,
            ruleset: None,
            ..ProjectCtx::default()
        }),
        None,
        Some("   \n ".into()),
        None,
    );
    assert!(blank.pulled_issues.is_none());
}

#[test]
fn an_absent_source_is_not_in_the_directory_and_the_instructions_say_what_that_means() {
    // The old prompt rendered NONE/ZERO markers so the model never invented findings, a selection
    // count or a ruleset. Now an absent source has no directory entry, and the fixed instructions
    // say that a source not in the directory is empty and must never be inferred.
    let ctx = base_ctx();
    let dir = ctx.registry().directory_for_budget(true, BUDGET);
    for src in ["inspection", "selected-rules", "ruleset", "issues", "state"] {
        assert!(
            !dir.contains(&format!("- {src}")),
            "{src} must not be listed"
        );
    }
    let fixed = fixed_instructions(Some("Faktura Test"));
    assert!(fixed.contains("A source that is not in the directory is empty or unavailable"));
    assert!(fixed.contains("never infer its content from another source"));
    assert!(fixed.contains("rules that EXIST, not rules the user selected"));
    assert!(fixed.contains("normal live update"));
    assert!(fixed.contains("inspection results"));
}

#[test]
fn no_project_open_lists_no_project_source() {
    let ctx = ChatContext {
        rules_catalog: "- R-1 [security \u{b7} repo-local \u{b7} prose]: t\n".into(),
        ..ChatContext::default()
    };
    let ids: Vec<String> = ctx
        .registry()
        .sources()
        .iter()
        .map(|s| s.id().to_string())
        .collect();
    for p in [
        "state",
        "issues",
        "inspection",
        "selected-rules",
        "ruleset",
        "finding",
    ] {
        assert!(!ids.contains(&p.to_string()), "{p} on the home screen");
    }
}

#[test]
fn inspection_selected_rules_and_ruleset_ride_verbatim_when_picked() {
    let mut ctx = base_ctx();
    ctx.scan = Some("Total findings: 3\n  high: 2\n  medium: 1\n".into());
    ctx.selected_rules =
        Some("Total selected: 2 rule(s) across 1 repo(s)\nRules:\n  SEC-1 (all repos)\n".into());
    ctx.ruleset = Some("SEC-NO-HARDCODED-SECRETS-1: all repos\nDOC-1: docs only\n".into());
    let ids = [
        ("inspection", "Total findings: 3"),
        ("selected-rules", "SEC-1 (all repos)"),
        ("ruleset", "SEC-NO-HARDCODED-SECRETS-1: all repos"),
    ];
    for (source, fact) in ids {
        let s = ctx.routed_prompt(&[source.to_string()], "q", BUDGET).system;
        assert!(s.contains(&format!("=== {source}")), "{source}");
        assert!(s.contains(fact), "{source} must carry {fact}");
    }
    // The selected rules and the ruleset name the open project in the panel.
    let labels: Vec<String> = ctx.rows().into_iter().map(|r| r.label).collect();
    assert!(labels
        .iter()
        .any(|l| l.contains("Selected rules (2 selected, Faktura Test)")));
    assert!(labels
        .iter()
        .any(|l| l.contains("Project ruleset (committed, Faktura Test)")));
}

#[test]
fn a_whitespace_only_section_is_not_a_source_and_has_no_panel_row() {
    // Old behavior: a blank scan, selection or ruleset rendered the explicit NONE/ZERO marker, so
    // the model never took a blank for content. Now a blank section is not registered at all.
    let mut ctx = base_ctx();
    ctx.scan = Some("   \n ".into());
    ctx.selected_rules = Some("  \n ".into());
    ctx.ruleset = Some("\t\n".into());
    let ids: Vec<String> = ctx
        .registry()
        .sources()
        .iter()
        .map(|s| s.id().to_string())
        .collect();
    for blank in ["inspection", "selected-rules", "ruleset"] {
        assert!(
            !ids.contains(&blank.to_string()),
            "{blank} registered for blank text"
        );
    }
    let labels: Vec<String> = ctx.rows().into_iter().map(|r| r.label).collect();
    assert!(
        labels.iter().all(|l| !l.starts_with("Inspection results")
            && !l.starts_with("Selected rules")
            && !l.starts_with("Project ruleset")),
        "{labels:?}"
    );
}
