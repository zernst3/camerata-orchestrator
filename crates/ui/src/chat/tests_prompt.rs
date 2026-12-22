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
        s.contains("review=not reviewed"),
        "Should include the review state"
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
    assert!(
        s.contains("review=reviewed"),
        "Should say the run was reviewed"
    );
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
        ..ProjectCtx::default()
    }
}

const PROJECT_LABELS: [&str; 6] = [
    "Development state",
    "Pulled issues",
    "Inspection results",
    "Selected rules",
    "Project ruleset",
    "Focused finding",
];

/// The project sources whose pieces can reach the prompt: the ids of the registry's pieces from
/// project sources, mapped back to the panel label of their source.
fn prompt_layers_with_content(ctx: &ChatContext) -> Vec<&'static str> {
    let registry = ctx.registry();
    let mut ids: Vec<String> = Vec::new();
    for s in registry.sources() {
        if s.id() != "rules" && !CHAT_DOCS.iter().any(|d| d.0 == s.id()) {
            ids.extend(s.pieces().iter().map(|p| p.id().to_string()));
        }
    }
    let prompt = ctx.routed_prompt(&ids, "", 1_000_000).system;
    PROJECT_LABELS
        .iter()
        .copied()
        .filter(|label| {
            registry.sources().iter().any(|s| {
                s.label().starts_with(label)
                    && s.pieces()
                        .iter()
                        .any(|p| prompt.contains(&format!("=== {} (", p.id())))
            })
        })
        .collect()
}

fn row_layers(ctx: &ChatContext) -> Vec<&'static str> {
    let rows = ctx.rows();
    PROJECT_LABELS
        .iter()
        .copied()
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
    let registry = ctx.registry();
    assert!(
        registry
            .sources()
            .iter()
            .all(|s| !PROJECT_LABELS.iter().any(|l| s.label().starts_with(l))),
        "no project source is registered"
    );
    let prompt = ctx
        .routed_prompt(&["rules".to_string()], "rules", 60_000)
        .system;
    assert!(
        !prompt.contains("Faktura") && !prompt.contains("Total findings: 41"),
        "no project data"
    );
    assert!(prompt.contains("=== rules:"), "the rules catalog stays");
    assert_eq!(ctx.project_id(), None, "the request names no project");
    assert!(ctx.project_line().starts_with("No project open"));
    assert_eq!(
        ctx.rows().len(),
        CHAT_DOCS.len() + 1,
        "docs and catalog only"
    );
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
            prompt_layers_with_content(&ctx),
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
        labels.contains(&"Inspection results (Faktura Test)".to_string()),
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
        .all(|r| !r.label.starts_with("Inspection results")));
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
    let failed = loading.with_context_resolved(true);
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
        assert!(!ctx.registry().sources().iter().any(|s| s.id() == "finding"));
    }
    let ctx = ChatContext::assemble(
        true,
        "R\n".into(),
        Some(project_ctx(Some("s\n"), None, None)),
        None,
        None,
        Some(make_finding()),
    );
    assert!(ctx.registry().sources().iter().any(|s| s.id() == "finding"));
}
