use super::tests_run::repo_with_outside_links;
use super::*;
use camerata_core::RuleId;
use camerata_rules::{EnforcementKind, RuleSource, Verification};

/// Build a `lookup` closure over a slice of hand-built rules (the real caller
/// passes `|id| set.get_by_id(id)`; tests avoid the private `RuleSet` ctor).
/// The explicit HRTB matches the `&dyn Fn` param's `for<'a>` bound.
pub(super) fn lookup_over<'r>(
    rules: &'r [Rule],
) -> impl Fn(&str) -> Option<&'r Rule> + Send + Sync {
    move |id: &str| rules.iter().find(|r| r.id.0 == id)
}

pub(super) fn rule_with(
    id: &str,
    enforcement: EnforcementKind,
    layer3: bool,
    linters: &[&str],
) -> Rule {
    Rule {
        id: RuleId(id.to_string()),
        title: id.to_string(),
        enforcement,
        domain: "universal".to_string(),
        summary: String::new(),
        decision_question: None,
        decision_why: None,
        options: Vec::new(),
        default_option: None,
        cwe: Vec::new(),
        asvs: Vec::new(),
        superseded_since: None,
        current_recommendation: None,
        version: None,
        last_reviewed: None,
        applies_to: None,
        candidates: None,
        frameworks: Vec::new(),
        verification: Verification::Grounded,
        sources: linters
            .iter()
            .map(|l| RuleSource {
                url: "https://example".to_string(),
                title: "src".to_string(),
                linter: Some(l.to_string()),
                // W18 added `relevance` (author-facing source provenance). Nothing in
                // `scan_tools` reads it; `None` keeps this fixture at its prior behaviour.
                relevance: None,
            })
            .collect(),
        verified: None,
        opt_in_only: false,
        layer3_only: layer3,
        security: false,
        stack_exceptions: Vec::new(),
        extra_domains: Vec::new(),
        kind: None,
        inspectable: None,
        max_severity: None,
        min_severity: None,
        deviation_ceiling: None,
        note_only: false,
    }
}

pub(super) fn selected(id: &str) -> SelectedRule {
    SelectedRule {
        id: id.to_string(),
        directive: "do the thing".to_string(),
        repos: Vec::new(),
    }
}

// ── linter-source -> tool grouping ───────────────────────────────────────

#[test]
fn linter_source_maps_to_tool() {
    assert_eq!(
        tool_for_linter("clippy: unwrap_used"),
        Some(ScanTool::Clippy)
    );
    assert_eq!(
        tool_for_linter("clippy::unwrap_used"),
        Some(ScanTool::Clippy)
    );
    assert_eq!(tool_for_linter("Ruff: S608"), Some(ScanTool::Ruff));
    assert_eq!(tool_for_linter("semgrep"), Some(ScanTool::Semgrep));
    assert_eq!(tool_for_linter("eslint: eqeqeq"), Some(ScanTool::Eslint));
    assert_eq!(
        tool_for_linter("@typescript-eslint: no-explicit-any"),
        Some(ScanTool::Eslint)
    );
    assert_eq!(
        tool_for_linter("@angular-eslint/prefer-inject"),
        Some(ScanTool::Eslint)
    );
    // Not driven end-to-end here -> None (caller emits a graceful note).
    assert_eq!(tool_for_linter("golangci-lint: errcheck"), None);
    assert_eq!(tool_for_linter("Checkstyle: FinalClass"), None);
    assert_eq!(tool_for_linter("RuboCop: Metrics/MethodLength"), None);
}

#[test]
fn selector_extracts_rule_id() {
    assert_eq!(selector_for_linter("Ruff: S608").as_deref(), Some("S608"));
    assert_eq!(
        selector_for_linter("clippy: unwrap_used").as_deref(),
        Some("unwrap_used")
    );
    assert_eq!(
        selector_for_linter("eslint: eqeqeq").as_deref(),
        Some("eqeqeq")
    );
    assert_eq!(
        selector_for_linter("@typescript-eslint: no-explicit-any").as_deref(),
        Some("@typescript-eslint/no-explicit-any")
    );
    // semgrep selects by config pack, not id.
    assert_eq!(selector_for_linter("semgrep"), None);
}

/// JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1 / JAVASCRIPT-REACT-RULES-OF-HOOKS-1 regression
/// guard: the `react-hooks:` scope (eslint-plugin-react-hooks) must route to
/// `ScanTool::Eslint` and produce the real `react-hooks/<rule>` eslint id — before this
/// fix, `tool_for_linter` did not recognize the `react-hooks` token at all, so both
/// corpus rules (declared `enforcement = "mechanical"`) silently had NO deterministic
/// detector of any kind, relying entirely on the semantic/AI pass.
#[test]
fn react_hooks_sources_route_to_eslint() {
    assert_eq!(
        tool_for_linter("react-hooks: exhaustive-deps"),
        Some(ScanTool::Eslint)
    );
    assert_eq!(
        tool_for_linter("react-hooks: rules-of-hooks"),
        Some(ScanTool::Eslint)
    );
    assert_eq!(
        selector_for_linter("react-hooks: exhaustive-deps").as_deref(),
        Some("react-hooks/exhaustive-deps")
    );
    assert_eq!(
        selector_for_linter("react-hooks: rules-of-hooks").as_deref(),
        Some("react-hooks/rules-of-hooks")
    );
}

/// eslint-plugin-jest: real rule ids route and produce `jest/<rule>`.
#[test]
fn jest_rule_sources_route_to_eslint() {
    for (source, expected) in [
        ("jest: no-conditional-expect", "jest/no-conditional-expect"),
        ("jest: expect-expect", "jest/expect-expect"),
        ("jest: no-done-callback", "jest/no-done-callback"),
        ("jest: prefer-spy-on", "jest/prefer-spy-on"),
        ("jest: no-identical-title", "jest/no-identical-title"),
        ("jest: valid-title", "jest/valid-title"),
        ("jest: no-disabled-tests", "jest/no-disabled-tests"),
        ("jest: no-focused-tests", "jest/no-focused-tests"),
    ] {
        assert_eq!(tool_for_linter(source), Some(ScanTool::Eslint), "{source}");
        assert_eq!(
            selector_for_linter(source).as_deref(),
            Some(expected),
            "{source}"
        );
    }
}

/// A handful of `linter` annotations describe a tool CONVENTION (Jest's/Vitest's own
/// default glob matching, or a method-call mention) rather than naming a real lint
/// rule — these must route to NO tool at all (never Eslint with a bogus selector that
/// would either no-op or error when handed to `eslint --rule`).
#[test]
fn non_rule_jest_and_vitest_conventions_are_not_eslint_routable() {
    assert_eq!(
        tool_for_linter("jest: jest.useFakeTimers() API"),
        None,
        "a method-call mention is not a rule id"
    );
    assert_eq!(
        tool_for_linter("jest: testMatch default glob"),
        None,
        "a config-default description is not a rule id"
    );
    assert_eq!(
        tool_for_linter("vitest: include default glob"),
        None,
        "vitest is not a recognized eslint-family token, and this isn't a rule id either"
    );
    assert_eq!(selector_for_linter("jest: jest.useFakeTimers() API"), None);
    assert_eq!(selector_for_linter("jest: testMatch default glob"), None);
}

/// Regression: `eslint-plugin-vue: vue/component-api-style` must resolve to
/// `vue/component-api-style`, NOT `vue/vue/component-api-style`. Before this fix the
/// scope-prefixing branch always prepended `{scope}/` without checking whether `after`
/// already carried it — every Vue corpus rule (which records the rule in
/// already-fully-qualified `vue/<rule>` form after the colon) produced a doubled,
/// invalid eslint rule id that could never have matched a real rule when handed to
/// `eslint --rule`.
#[test]
fn vue_plugin_sources_are_not_double_prefixed() {
    for (source, expected) in [
        (
            "eslint-plugin-vue: vue/component-api-style",
            "vue/component-api-style",
        ),
        (
            "eslint-plugin-vue: vue/no-side-effects-in-computed-properties",
            "vue/no-side-effects-in-computed-properties",
        ),
        (
            "eslint-plugin-vue: vue/no-mutating-props",
            "vue/no-mutating-props",
        ),
        (
            "eslint-plugin-vue: vue/enforce-style-attribute",
            "vue/enforce-style-attribute",
        ),
    ] {
        assert_eq!(
            selector_for_linter(source).as_deref(),
            Some(expected),
            "{source}"
        );
    }
}

#[test]
fn group_by_tool_routes_and_excludes_layer3() {
    let rules = vec![
        rule_with(
            "RUST-A",
            EnforcementKind::Mechanical,
            false,
            &["clippy: unwrap_used"],
        ),
        rule_with("PY-A", EnforcementKind::Mechanical, false, &["Ruff: S608"]),
        // layer3_only (CodeQL-style) must be EXCLUDED from the preview pass.
        rule_with("CODEQL-1", EnforcementKind::Mechanical, true, &["semgrep"]),
        // A prose rule is not CI-enforced -> excluded.
        rule_with("PROSE-1", EnforcementKind::Prose, false, &["clippy: foo"]),
        // No corpus tool -> ungrouped (graceful note).
        rule_with(
            "GO-A",
            EnforcementKind::Mechanical,
            false,
            &["golangci-lint: errcheck"],
        ),
    ];
    let lookup = lookup_over(&rules);
    let sel = vec![
        selected("RUST-A"),
        selected("PY-A"),
        selected("CODEQL-1"),
        selected("PROSE-1"),
        selected("GO-A"),
    ];
    let (by_tool, ungrouped) = group_by_tool(&sel, &lookup, None);
    assert!(by_tool.contains_key(&ScanTool::Clippy));
    assert!(by_tool.contains_key(&ScanTool::Ruff));
    // layer3_only never previews.
    assert!(!by_tool.values().flatten().any(|s| s.id == "CODEQL-1"));
    // prose isn't CI-enforced.
    assert!(!by_tool.values().flatten().any(|s| s.id == "PROSE-1"));
    // golangci-lint isn't driven -> ungrouped.
    assert_eq!(ungrouped.len(), 1);
    assert_eq!(ungrouped[0].id, "GO-A");
}

/// W3 wiring-gap regression guard: a corpus rule with NO `[[sources]].linter` at all
/// (exactly `SEC-NO-RAW-SQL-CONCAT-1`'s and `SEC-NO-COMMAND-INJECTION-1`'s real shape —
/// see `crates/rules/principles/universal/sec-no-raw-sql-concat-1.toml`) but present in
/// `mechanical_gate::semgrep_covered_rule_ids` must still resolve to `ScanTool::Semgrep` —
/// never `None`/`ungrouped`. Before the `tool_for_rule` fallback, this id silently never
/// drove Semgrep in EITHER the headless or server scan path; see that function's doc
/// comment for the full wiring-gap writeup.
#[test]
fn tool_for_rule_falls_back_to_semgrep_covered_rule_ids_when_no_linter_source() {
    let semgrep_ids = crate::mechanical_gate::semgrep_covered_rule_ids();
    assert!(
        semgrep_ids.contains("SEC-NO-RAW-SQL-CONCAT-1"),
        "precondition: this id must be claimed-covered by semgrep"
    );
    let rule = rule_with(
        "SEC-NO-RAW-SQL-CONCAT-1",
        EnforcementKind::Mechanical,
        false,
        &[],
    );
    assert!(
        rule.sources.is_empty(),
        "precondition: no linter source at all, mirroring the real corpus TOML"
    );
    assert_eq!(
        tool_for_rule(&rule),
        Some(ScanTool::Semgrep),
        "a semgrep_covered_rule_ids id with no linter source must still route to Semgrep"
    );
}

/// A rule with NO linter source AND absent from `semgrep_covered_rule_ids` must still fall
/// through to `None` — the fallback must not swallow every ungrouped rule indiscriminately.
#[test]
fn tool_for_rule_returns_none_when_not_semgrep_covered_and_no_linter_source() {
    let rule = rule_with(
        "SOME-UNRELATED-RULE-1",
        EnforcementKind::Mechanical,
        false,
        &[],
    );
    assert_eq!(tool_for_rule(&rule), None);
}

/// A rule that several tools check goes to each of them. `SEC-NO-RAW-SQL-CONCAT-1` names a Ruff
/// check since the Python rules were merged into it, and that must not take it from Semgrep,
/// which is the only tool that finds the fault in JavaScript and TypeScript.
#[tokio::test]
async fn the_merged_sql_rule_goes_to_semgrep_everywhere_and_to_ruff_in_python() {
    let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let lookup = |id: &str| corpus.get_by_id(id);
    let selection = vec![selected("SEC-NO-RAW-SQL-CONCAT-1")];
    let tools = |language: &str| -> Vec<ScanTool> {
        let present = HashSet::from([language.to_string()]);
        let (by_tool, ungrouped) = group_by_tool(&selection, &lookup, Some(&present));
        assert!(ungrouped.is_empty(), "{ungrouped:?}");
        by_tool.into_keys().collect()
    };
    let mut python = tools("Python");
    python.sort_by_key(|t| t.name());
    assert_eq!(python, [ScanTool::Ruff, ScanTool::Semgrep]);
    assert_eq!(tools("TypeScript"), [ScanTool::Semgrep]);
    let rule = corpus.get_by_id("SEC-NO-RAW-SQL-CONCAT-1").expect("rule");
    assert_eq!(tool_for_rule(rule), Some(ScanTool::Semgrep));
    assert_eq!(rule_selectors_for_tool(rule, ScanTool::Ruff), ["S608"]);
}

/// Every linter check that ran for a rule before it was merged into another one still runs for
/// the rule that covers it. The left side is written down from the rules as they were.
#[tokio::test]
async fn no_linter_check_of_a_merged_rule_was_lost() {
    let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let lookup = |id: &str| corpus.get_by_id(id);
    for (old, tool, language, checks) in [
        (
            "PYTHON-PARAMETERIZED-SQL-1",
            ScanTool::Ruff,
            "Python",
            &["S608"][..],
        ),
        (
            "PYTHON-FLASK-PARAMETERIZED-SQL-1",
            ScanTool::Ruff,
            "Python",
            &["S608"][..],
        ),
        (
            "PYTHON-DJANGO-ORM-PARAMETERIZED-1",
            ScanTool::Ruff,
            "Python",
            &["S608"][..],
        ),
        (
            "PYTHON-DJANGO-SETTINGS-FROM-ENV-1",
            ScanTool::Ruff,
            "Python",
            &["S105"][..],
        ),
        (
            "PYTHON-FLASK-CONFIG-FROM-ENV-1",
            ScanTool::Ruff,
            "Python",
            &["S105"][..],
        ),
        (
            "JAVASCRIPT-TESTING-NAMING-1",
            ScanTool::Eslint,
            "TypeScript",
            &["jest/no-identical-title", "jest/valid-title"][..],
        ),
    ] {
        let now = camerata_rules::merged_ids::current_id(old);
        let selection = vec![selected(now)];
        let present = HashSet::from([language.to_string()]);
        let (by_tool, _) = group_by_tool(&selection, &lookup, Some(&present));
        assert!(
            by_tool.contains_key(&tool),
            "{old}: {now} no longer starts {}",
            tool.name()
        );
        let run = rule_selectors_for_tool(corpus.get_by_id(now).expect("rule"), tool);
        for check in checks {
            assert!(
                run.iter().any(|s| s == check),
                "{old}: {check} is gone from {now}"
            );
        }
    }
}

/// A rule that several tools check hands each tool its own checks only. Ruff given an ESLint rule
/// name stops with an error, and then none of its checks run.
#[test]
fn a_tool_is_never_handed_the_check_of_another_tool() {
    let rule = rule_with(
        "SEC-SEVERAL-TOOLS-1",
        EnforcementKind::Mechanical,
        false,
        &["Ruff: S608", "jest: valid-title", "clippy: unwrap_used"],
    );
    assert_eq!(rule_selectors_for_tool(&rule, ScanTool::Ruff), ["S608"]);
    assert_eq!(
        rule_selectors_for_tool(&rule, ScanTool::Eslint),
        ["jest/valid-title"]
    );
    assert_eq!(
        rule_selectors_for_tool(&rule, ScanTool::Clippy),
        ["unwrap_used"]
    );
}

/// `group_by_tool`-level proof of the same fix: the rule actually lands in
/// `by_tool[Semgrep]`, not `ungrouped` — this is what makes `run_scan_tools` actually
/// attempt (and `ensure_semgrep` provision) Semgrep for it at scan time.
#[test]
fn group_by_tool_routes_a_semgrep_covered_rule_with_no_linter_source_to_semgrep() {
    let rules = vec![rule_with(
        "SEC-NO-RAW-SQL-CONCAT-1",
        EnforcementKind::Mechanical,
        false,
        &[],
    )];
    let lookup = lookup_over(&rules);
    let sel = vec![selected("SEC-NO-RAW-SQL-CONCAT-1")];
    let (by_tool, ungrouped) = group_by_tool(&sel, &lookup, None);
    assert!(
        by_tool
            .get(&ScanTool::Semgrep)
            .map(|v| v.iter().any(|s| s.id == "SEC-NO-RAW-SQL-CONCAT-1"))
            .unwrap_or(false),
        "must route to semgrep via the semgrep_covered_rule_ids fallback: {by_tool:?}"
    );
    assert!(
        ungrouped.is_empty(),
        "must never land in ungrouped now that the fallback resolves it"
    );
}

#[test]
fn only_clippy_executes_the_repository_code() {
    assert!(ScanTool::Clippy.executes_repo_code());
    for tool in [ScanTool::Ruff, ScanTool::Eslint, ScanTool::Semgrep] {
        assert!(!tool.executes_repo_code(), "{tool:?}");
    }
}

#[test]
fn group_by_tool_skips_architectural_rules() {
    // An architectural rule must be SKIPPED entirely by group_by_tool —
    // not ungrouped (no note), not routed to a tool.
    let rules = vec![
        rule_with(
            "MECH-1",
            EnforcementKind::Mechanical,
            false,
            &["clippy: unwrap_used"],
        ),
        rule_with(
            "ARCH-1",
            EnforcementKind::Architectural,
            false,
            &["clippy: some_ast_check"],
        ),
    ];
    let lookup = lookup_over(&rules);
    let sel = vec![selected("MECH-1"), selected("ARCH-1")];
    let (by_tool, ungrouped) = group_by_tool(&sel, &lookup, None);
    // MECH-1 routes to clippy
    assert!(by_tool
        .get(&ScanTool::Clippy)
        .map(|v| v.iter().any(|s| s.id == "MECH-1"))
        .unwrap_or(false));
    // ARCH-1 must not appear anywhere
    assert!(
        !by_tool.values().flatten().any(|s| s.id == "ARCH-1"),
        "architectural must not route to a tool"
    );
    assert!(
        !ungrouped.iter().any(|s| s.id == "ARCH-1"),
        "architectural must not be ungrouped (no note)"
    );
}

// ── preview_tool_ids_for_rules ────────────────────────────────────────────

/// `preview_tool_ids_for_rules` must return the same tool names that
/// `run_scan_tools` would register on the job, without executing any tool.
/// Used by the pre-declaration step so the progress denominator ("N") reflects
/// the full pipeline before any tool starts.
#[test]
fn preview_tool_ids_returns_distinct_tool_names() {
    // Three mechanical rules backed by two distinct tools (clippy + ruff).
    let rules = vec![
        rule_with(
            "R-1",
            EnforcementKind::Mechanical,
            false,
            &["clippy: unwrap_used"],
        ),
        rule_with(
            "R-2",
            EnforcementKind::Mechanical,
            false,
            &["clippy: expect_used"],
        ),
        rule_with("R-3", EnforcementKind::Mechanical, false, &["Ruff: S608"]),
    ];
    let lookup = lookup_over(&rules);
    let sel = vec![selected("R-1"), selected("R-2"), selected("R-3")];
    let ids = preview_tool_ids_for_rules(&sel, &lookup, None);
    // Two distinct tools: clippy and ruff (order: BTreeMap order = clippy < ruff).
    assert_eq!(
        ids.len(),
        2,
        "two distinct tools for three rules: {:?}",
        ids
    );
    assert!(ids.contains(&"clippy".to_string()), "must include clippy");
    assert!(ids.contains(&"ruff".to_string()), "must include ruff");
}

#[test]
fn preview_tool_ids_empty_when_no_mechanical_rules() {
    // When no mechanical rules are selected, the tool id list is empty.
    let rules = vec![rule_with(
        "ARCH-1",
        EnforcementKind::Architectural,
        false,
        &["clippy: some_ast_check"],
    )];
    let lookup = lookup_over(&rules);
    let sel = vec![selected("ARCH-1")];
    let ids = preview_tool_ids_for_rules(&sel, &lookup, None);
    assert!(
        ids.is_empty(),
        "architectural rules yield no preview tool ids"
    );
}

#[test]
fn preview_tool_ids_includes_unrouted_for_unknown_linter() {
    // A mechanical rule whose linter is not recognized → "unrouted" in the list.
    let rules = vec![rule_with(
        "JAVA-1",
        EnforcementKind::Mechanical,
        false,
        &["Checkstyle: com.puppycrawl.tools.checkstyle.checks.naming.ConstantNameCheck"],
    )];
    let lookup = lookup_over(&rules);
    let sel = vec![selected("JAVA-1")];
    let ids = preview_tool_ids_for_rules(&sel, &lookup, None);
    assert!(
        ids.contains(&"unrouted".to_string()),
        "an ungrouped rule must produce 'unrouted' in the id list: {:?}",
        ids
    );
}

// ── FIX 1: stack-aware language gating tests ─────────────────────────────

/// `languages_from_files`: verify extension→language mapping for key extensions.
#[test]
fn languages_from_files_maps_extensions() {
    let files: Vec<(String, String)> = vec![
        ("src/main.rs".to_string(), String::new()),
        ("app.py".to_string(), String::new()),
        ("index.ts".to_string(), String::new()),
        ("utils.jsx".to_string(), String::new()),
        ("Cargo.toml".to_string(), String::new()), // no extension match → ignored
    ];
    let langs = languages_from_files(&files);
    assert!(langs.contains("Rust"), "should detect Rust from .rs");
    assert!(langs.contains("Python"), "should detect Python from .py");
    assert!(
        langs.contains("TypeScript"),
        "should detect TypeScript from .ts"
    );
    assert!(
        langs.contains("JavaScript"),
        "should detect JavaScript from .jsx"
    );
    assert!(!langs.contains("TOML"), "TOML has no language label");
}

/// `tool_languages_present` — None passthrough (backward-compat).
#[test]
fn tool_languages_present_none_always_passes() {
    for tool in [
        ScanTool::Clippy,
        ScanTool::Ruff,
        ScanTool::Eslint,
        ScanTool::Semgrep,
    ] {
        assert!(
            tool_languages_present(tool, None),
            "{:?} must pass when present_languages is None",
            tool
        );
    }
}

/// `tool_languages_present` — Rust-only repo: clippy+semgrep pass, eslint+ruff don't.
#[test]
fn tool_languages_present_rust_only() {
    let langs: HashSet<String> = ["Rust".to_string()].into();
    assert!(
        tool_languages_present(ScanTool::Clippy, Some(&langs)),
        "clippy needs Rust → present"
    );
    assert!(
        tool_languages_present(ScanTool::Semgrep, Some(&langs)),
        "semgrep supports Rust → present"
    );
    assert!(
        !tool_languages_present(ScanTool::Ruff, Some(&langs)),
        "ruff needs Python → absent"
    );
    assert!(
        !tool_languages_present(ScanTool::Eslint, Some(&langs)),
        "eslint needs JS/TS → absent"
    );
}

/// `tool_languages_present` — empty lang set → all tools pass (conservative).
#[test]
fn tool_languages_present_empty_set_is_permissive() {
    let langs: HashSet<String> = HashSet::new();
    for tool in [
        ScanTool::Clippy,
        ScanTool::Ruff,
        ScanTool::Eslint,
        ScanTool::Semgrep,
    ] {
        assert!(
            tool_languages_present(tool, Some(&langs)),
            "{:?} must pass on an empty language set (conservative)",
            tool
        );
    }
}

/// FIX 1 core: a JS rule selected on a Rust-only repo must NOT include eslint in
/// the pre-declared tool list (`preview_tool_ids_for_rules`) or in the group.
#[test]
fn stack_gating_rust_only_repo_excludes_eslint_and_ruff() {
    let rules = vec![
        rule_with(
            "RUST-1",
            EnforcementKind::Mechanical,
            false,
            &["clippy: unwrap_used"],
        ),
        rule_with(
            "JS-1",
            EnforcementKind::Mechanical,
            false,
            &["eslint: eqeqeq"],
        ),
        rule_with("PY-1", EnforcementKind::Mechanical, false, &["Ruff: S608"]),
        rule_with("SG-1", EnforcementKind::Mechanical, false, &["semgrep"]),
    ];
    let lookup = lookup_over(&rules);
    let sel = vec![
        selected("RUST-1"),
        selected("JS-1"),
        selected("PY-1"),
        selected("SG-1"),
    ];

    // Rust-only language set.
    let rust_only: HashSet<String> = ["Rust".to_string()].into();

    let (by_tool, _ungrouped) = group_by_tool(&sel, &lookup, Some(&rust_only));
    assert!(
        by_tool.contains_key(&ScanTool::Clippy),
        "clippy must run (Rust present)"
    );
    assert!(
        by_tool.contains_key(&ScanTool::Semgrep),
        "semgrep must run (Rust is semgrep-supported)"
    );
    assert!(
        !by_tool.contains_key(&ScanTool::Eslint),
        "eslint must be OMITTED (no JS/TS)"
    );
    assert!(
        !by_tool.contains_key(&ScanTool::Ruff),
        "ruff must be OMITTED (no Python)"
    );

    // The pre-declared IDs must match the stack-gated set.
    let ids = preview_tool_ids_for_rules(&sel, &lookup, Some(&rust_only));
    assert!(
        ids.contains(&"clippy".to_string()),
        "clippy in pre-declared ids"
    );
    assert!(
        ids.contains(&"semgrep".to_string()),
        "semgrep in pre-declared ids"
    );
    assert!(
        !ids.contains(&"eslint".to_string()),
        "eslint NOT in pre-declared ids for Rust-only repo"
    );
    assert!(
        !ids.contains(&"ruff".to_string()),
        "ruff NOT in pre-declared ids for Rust-only repo"
    );
}

/// FIX 1: even if the selected JS rule was the ONLY selection, the stack gate
/// must omit eslint entirely from a Rust-only repo (no false "✓ 0").
#[test]
fn stack_gating_js_rule_on_rust_repo_yields_no_eslint() {
    let rules = vec![rule_with(
        "JS-ONLY",
        EnforcementKind::Mechanical,
        false,
        &["eslint: no-eval"],
    )];
    let lookup = lookup_over(&rules);
    let sel = vec![selected("JS-ONLY")];
    let rust_only: HashSet<String> = ["Rust".to_string()].into();

    let ids = preview_tool_ids_for_rules(&sel, &lookup, Some(&rust_only));
    assert!(
        !ids.contains(&"eslint".to_string()),
        "a JS rule on a Rust-only repo must produce NO eslint tool id: {:?}",
        ids
    );
}

// ── req_c11: the eslint preview failed WHOLESALE, at zero coverage and nonzero cost ──
//
// the audit findings tracker, C11 / Fable priority #4:
//
//   > The ESLint preview pass FAILED WHOLESALE on these runs: `Could not preview 10
//   > rule(s) with eslint: EOF while parsing a value at line 1 column 0`.
//
// Root cause, reproduced directly against the real provisioned workspace before any code
// changed: `EOF while parsing a value at line 1 column 0` is `serde_json` on an EMPTY
// string, and eslint's stdout was empty because
// `--format @microsoft/eslint-formatter-sarif` names an npm PACKAGE. eslint resolves a
// non-built-in `--format` with `ModuleResolver.resolve(pkg, path.join(cwd, "…"))` where
// cwd is the SCANNED REPO — not Camerata's tooling workspace, the only place that package
// is installed. Resolution failed, eslint fell back to its built-in formatter directory,
// the import failed there too, and it exited 2 having written
// `There was a problem loading formatter: …` to stderr and NOTHING to stdout.
//
// `run_capture_stdout` then discarded that stderr, so the only evidence that ever reached
// an operator was a parse error about column 0 of an empty document.
//
// These tests pin each link of that chain separately, so a regression names its own cause.

/// req_c11: the formatter Camerata asks for must be a BUILT-IN eslint formatter, never an
/// npm package name. This is the single assertion that would have prevented C11 outright.
///
/// FAILS BEFORE THE FIX: the arm passed the literal
/// `"@microsoft/eslint-formatter-sarif"`, which is a package name (it contains a `/` and
/// an `@` scope) and is not in eslint's built-in set.
#[test]
fn req_c11_eslint_formatter_is_built_in_never_an_npm_package_name() {
    // eslint's built-in formatters, as shipped inside the `eslint` package itself. Any
    // name outside this set is resolved as a module relative to eslint's CWD.
    const BUILT_IN: [&str; 4] = ["json", "stylish", "html", "json-with-metadata"];
    assert!(
        BUILT_IN.contains(&ESLINT_FORMATTER),
        "`{ESLINT_FORMATTER}` is not one of eslint's built-in formatters, so eslint will \
             try to resolve it as an npm module relative to the SCANNED REPO — the exact C11 \
             failure. Built-ins: {BUILT_IN:?}"
    );
    assert!(
        !ESLINT_FORMATTER.contains('/') && !ESLINT_FORMATTER.contains('@'),
        "a `/` or `@` in the formatter name means it is a package specifier, not a \
             built-in: {ESLINT_FORMATTER}"
    );

    let args = eslint_args("/tmp/camerata.config.mjs", &["eqeqeq".to_string()]);
    let fmt_pos = args
        .iter()
        .position(|a| a == "--format")
        .expect("eslint must always be given an explicit --format");
    assert_eq!(args[fmt_pos + 1], ESLINT_FORMATTER);
    assert!(
        !args.iter().any(|a| a.contains("eslint-formatter")),
        "no argument may name an eslint formatter PACKAGE: {args:?}"
    );
}

/// req_c11: the full argument vector's shape — config, built-in formatter, one `--rule`
/// override per selector, and the `.` target last.
#[test]
fn req_c11_eslint_args_carry_the_config_and_one_rule_override_per_selector() {
    let selectors = vec![
        "eqeqeq".to_string(),
        "react-hooks/exhaustive-deps".to_string(),
    ];
    let args = eslint_args("/cfg/camerata.config.mjs", &selectors);
    assert_eq!(args.first().map(String::as_str), Some("--config"));
    assert_eq!(
        args.get(1).map(String::as_str),
        Some("/cfg/camerata.config.mjs")
    );
    assert_eq!(args.last().map(String::as_str), Some("."));
    assert_eq!(
        args.iter().filter(|a| *a == "--rule").count(),
        2,
        "one --rule per selector: {args:?}"
    );
    assert!(
        args.iter().any(|a| a == r#"{"eqeqeq": "error"}"#),
        "{args:?}"
    );
    assert!(
        args.iter()
            .any(|a| a == r#"{"react-hooks/exhaustive-deps": "error"}"#),
        "{args:?}"
    );
}

/// req_c11: the plugin-package derivation follows eslint's own naming convention, so a
/// corpus rule citing a plugin Camerata has never heard of is still classified correctly
/// rather than mistaken for a core rule (which would hand it to `--rule` and abort the
/// whole invocation).
#[test]
fn req_c11_eslint_plugin_package_is_derived_from_the_selector_namespace() {
    assert_eq!(eslint_plugin_package_for_selector("eqeqeq"), None);
    assert_eq!(eslint_plugin_package_for_selector("no-var"), None);
    assert_eq!(
        eslint_plugin_package_for_selector("react-hooks/exhaustive-deps").as_deref(),
        Some("eslint-plugin-react-hooks")
    );
    assert_eq!(
        eslint_plugin_package_for_selector("jest/no-focused-tests").as_deref(),
        Some("eslint-plugin-jest")
    );
    assert_eq!(
        eslint_plugin_package_for_selector("@typescript-eslint/no-explicit-any").as_deref(),
        Some("@typescript-eslint/eslint-plugin")
    );
    assert_eq!(
        eslint_plugin_package_for_selector("@angular-eslint/prefer-inject").as_deref(),
        Some("@angular-eslint/eslint-plugin")
    );
    assert_eq!(
        eslint_plugin_package_for_selector("@scope/someplugin/some-rule").as_deref(),
        Some("@scope/eslint-plugin-someplugin")
    );
    // A plugin nobody wired still resolves to a package name, never to `None`.
    assert_eq!(
        eslint_plugin_package_for_selector("brand-new-plugin/a-rule").as_deref(),
        Some("eslint-plugin-brand-new-plugin")
    );
}

/// req_c11: the SECOND wholesale-abort path. A selector whose plugin package is absent
/// from the provisioned workspace must be WITHHELD from `--rule` (where it would be a
/// fatal config error killing every other rule in the same run) and disclosed, while
/// every resolvable selector still runs.
///
/// Verified against the real eslint 9.39.4 in the provisioned workspace before writing
/// this: `--rule '{"@typescript-eslint/no-explicit-any":"error"}'` with that plugin
/// absent exits 2 with `A configuration object specifies rule …, but could not find
/// plugin …` and an empty stdout — indistinguishable at the call site from the formatter
/// failure above.
#[test]
fn req_c11_a_selector_whose_plugin_package_is_absent_is_withheld_not_handed_to_eslint() {
    let ws = tempfile::TempDir::new().expect("tempdir");
    let present = ws
        .path()
        .join("node_modules")
        .join("eslint-plugin-react-hooks");
    std::fs::create_dir_all(&present).expect("mkdir");
    std::fs::write(present.join("package.json"), "{}").expect("write");

    let selectors = vec![
        "eqeqeq".to_string(),                             // core: always runnable
        "react-hooks/exhaustive-deps".to_string(),        // plugin present
        "@typescript-eslint/no-explicit-any".to_string(), // plugin ABSENT
        "jest/no-focused-tests".to_string(),              // plugin ABSENT
    ];
    let (runnable, unresolvable) = partition_eslint_selectors(&selectors, ws.path());

    assert_eq!(
        runnable,
        vec![
            "eqeqeq".to_string(),
            "react-hooks/exhaustive-deps".to_string()
        ],
        "a core rule and a provisioned plugin's rule must still run"
    );
    let missing: Vec<&str> = unresolvable.iter().map(|(s, _)| s.as_str()).collect();
    assert_eq!(
        missing,
        vec![
            "@typescript-eslint/no-explicit-any",
            "jest/no-focused-tests"
        ],
        "an absent plugin's rule must be withheld, never attempted"
    );
    assert_eq!(
        unresolvable[0].1, "@typescript-eslint/eslint-plugin",
        "the withheld entry must name the package that would fix it"
    );
}

/// req_c11: an empty directory marker (an interrupted `npm install`) counts as ABSENT —
/// the conservative direction, since a present-but-broken package is the fatal case.
#[test]
fn req_c11_a_package_dir_without_a_package_json_counts_as_absent() {
    let ws = tempfile::TempDir::new().expect("tempdir");
    std::fs::create_dir_all(ws.path().join("node_modules").join("eslint-plugin-jest"))
        .expect("mkdir");
    let (runnable, unresolvable) =
        partition_eslint_selectors(&["jest/no-focused-tests".to_string()], ws.path());
    assert!(runnable.is_empty());
    assert_eq!(unresolvable.len(), 1);
}

/// The baseline-leak filter: only findings whose eslint rule id is in the runnable selector
/// set survive, for core, plugin and scoped ids alike; an empty selection keeps nothing.
#[test]
fn keep_selected_eslint_findings_keeps_only_the_selected_rule_ids() {
    let mk =
        |rule: &str| preview_finding("me/web", ScanTool::Eslint, "a.js", 1, rule, "warning", "m");
    let all = vec![
        mk("no-console"),
        mk("eqeqeq"),
        mk("react-hooks/exhaustive-deps"),
        mk("@typescript-eslint/no-explicit-any"),
        mk("react-hooks/rules-of-hooks"),
    ];
    let selectors = vec![
        "react-hooks/exhaustive-deps".to_string(),
        "@typescript-eslint/no-explicit-any".to_string(),
    ];
    let kept = keep_selected_eslint_findings(all.clone(), &selectors);
    let ids: Vec<&str> = kept.iter().map(|f| f.rule_id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "react-hooks/exhaustive-deps",
            "@typescript-eslint/no-explicit-any"
        ]
    );
    assert!(keep_selected_eslint_findings(all, &[]).is_empty());
}

/// Belt and braces: `--quiet` drops every warning-level baseline row at the source, and the
/// baseline's one `error`-level rule (`no-duplicate-case`) is demoted to `warn` so `--quiet`
/// removes it too. A selected rule is always passed at `error`, so it survives `--quiet`.
#[test]
fn eslint_runs_quiet_and_the_bundled_baseline_has_no_error_level_rule() {
    let args = eslint_args("/cfg/c.mjs", &["eqeqeq".to_string()]);
    assert!(args.iter().any(|a| a == "--quiet"), "{args:?}");

    let config = include_str!("../../assets/eslint/camerata.config.mjs");
    let code_lines: Vec<&str> = config
        .lines()
        .map(str::trim)
        .filter(|l| !(l.starts_with("//") || l.starts_with('*') || l.starts_with("/*")))
        .collect();
    assert!(
        code_lines.iter().all(|l| !l.contains("\"error\"")),
        "a baseline rule at error level would survive --quiet and reach the report"
    );
    assert!(config.contains("\"no-duplicate-case\": \"warn\""));
}

// ── UI-REACT-HOOKS-LINT-1: who owns what, so a violation is reported exactly once ──────

/// The three React rules, selected together the way a React project's scan selects them.
pub(super) const HOOKS_OWNERS: [&str; 2] = [
    "JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1",
    "JAVASCRIPT-REACT-RULES-OF-HOOKS-1",
];

pub(super) const HOOKS_LINT_RULE: &str = "UI-REACT-HOOKS-LINT-1";

/// `UI-REACT-HOOKS-LINT-1` is the lint-configuration gap; the two `JAVASCRIPT-REACT-*`
/// rules own the eslint rule ids. If the new rule also carried a `react-hooks:` linter
/// source, the eslint run would receive each selector twice and every violation would be
/// reported under two rule ids. This pins the split against the REAL corpus.
#[tokio::test]
async fn ui_react_hooks_lint_adds_no_second_eslint_route_so_a_violation_is_never_reported_twice() {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
    let rule = corpus
        .get_by_id(HOOKS_LINT_RULE)
        .expect("UI-REACT-HOOKS-LINT-1 is in the corpus");
    assert_eq!(rule.enforcement, EnforcementKind::Architectural);
    assert!(
        rule.sources.iter().all(|s| s.linter.is_none()),
        "a `linter` annotation would route this rule to eslint a second time: {:?}",
        rule.sources
    );
    assert_eq!(tool_for_rule(rule), None);

    // Exactly the two owners claim a `react-hooks/*` selector.
    let mut claimants: Vec<&str> = corpus
        .iter()
        .filter(|r| {
            r.sources
                .iter()
                .filter_map(|s| s.linter.as_deref())
                .filter_map(selector_for_linter)
                .any(|sel| sel.starts_with("react-hooks/"))
        })
        .map(|r| r.id.0.as_str())
        .collect();
    claimants.sort_unstable();
    assert_eq!(claimants, HOOKS_OWNERS);

    // Selected together, the eslint run is handed each owner once and the new rule is
    // neither routed nor reported as unrouted (it has its own checker).
    let selection: Vec<SelectedRule> = [HOOKS_OWNERS[0], HOOKS_OWNERS[1], HOOKS_LINT_RULE]
        .into_iter()
        .map(selected)
        .collect();
    let lookup = |id: &str| corpus.get_by_id(id);
    let (by_tool, ungrouped) = group_by_tool(&selection, &lookup, None);
    assert!(
        ungrouped.is_empty(),
        "the new rule must not appear as unrouted: {ungrouped:?}"
    );
    let mut routed: Vec<&str> = by_tool[&ScanTool::Eslint]
        .iter()
        .map(|sr| sr.id.as_str())
        .collect();
    routed.sort_unstable();
    assert_eq!(routed, HOOKS_OWNERS);
    assert_eq!(
        by_tool.len(),
        1,
        "no other tool is driven: {:?}",
        by_tool.keys()
    );
}

#[cfg(unix)]
#[test]
fn symlinks_under_names_file_and_folder_links_and_skips_node_modules() {
    let (_outside, repo) = repo_with_outside_links();
    std::fs::create_dir_all(repo.path().join("node_modules").join("acme-dep")).unwrap();
    std::os::unix::fs::symlink(
        repo.path().join("src"),
        repo.path()
            .join("node_modules")
            .join("acme-dep")
            .join("acme-self"),
    )
    .unwrap();
    assert_eq!(
        symlinks_under(repo.path()),
        ["acme-linkdir", "src/acme-link.js"]
    );
}

#[test]
fn eslint_args_ignore_every_named_link_before_the_target() {
    let links = vec!["src/acme-link.js".to_string(), "#odd[1].js".to_string()];
    let args = eslint_args_ignoring_links("/cfg/c.mjs", &["eqeqeq".to_string()], &links);
    assert!(
        args.windows(2)
            .any(|w| w == ["--ignore-pattern", "src/acme-link.js"]),
        "{args:?}"
    );
    assert!(
        args.windows(2)
            .any(|w| w == ["--ignore-pattern", "\\#odd\\[1\\].js"]),
        "special characters are escaped: {args:?}"
    );
    assert_eq!(args.last().map(String::as_str), Some("."));
    // With no links the vector is exactly the plain one.
    assert_eq!(
        eslint_args_ignoring_links("/cfg/c.mjs", &["eqeqeq".to_string()], &[]),
        eslint_args("/cfg/c.mjs", &["eqeqeq".to_string()])
    );
}
