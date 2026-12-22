//! Failing-first tests for AI detection through the PRODUCTION path, `detect_stack` then
//! `domains_for_stack`, never the mapping table directly (the A6 gates exist because table-direct
//! tests once hid orphaned domains): one case per kind of evidence, the monorepo and no-AI repos,
//! the rule binding and the fixtures through the real file reader. The per-ecosystem cases and
//! their negative twins are in the `camerata-ai-detect` crate.

use super::{detect_stack, domains_for_stack, propose_corpus_rules};

fn files(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

/// Whether the production pipeline arms `AI app` and the `ai-app` domain for this repo. Both
/// halves must agree, or the test fails on the mismatch.
fn arms(pairs: &[(&str, &str)]) -> bool {
    let stack = detect_stack("acme/app", &files(pairs));
    let framework = stack.frameworks.iter().any(|f| f == "AI app");
    let domain = domains_for_stack(&stack).iter().any(|d| d == "ai-app");
    assert_eq!(
        framework, domain,
        "AI app label and ai-app domain disagree for {stack:?}"
    );
    framework
}

// ── One case per kind of evidence ────────────────────────────────────────────────────────────

#[test]
fn a_library_only_in_dev_dependencies_arms_the_family() {
    // The owner accepted the default on 2026-11-27: a dev dependency often means a real AI
    // feature exists elsewhere in the repo.
    assert!(arms(&[(
        "package.json",
        r#"{"devDependencies":{"openai":"4.0.0"}}"#
    )]));
}

#[test]
fn a_library_in_one_monorepo_sub_folder_arms_the_whole_repo() {
    assert!(arms(&[
        ("package.json", r#"{"name":"root","workspaces":["apps/*"]}"#),
        (
            "apps/web/package.json",
            r#"{"dependencies":{"react":"18"}}"#
        ),
        (
            "apps/chat/package.json",
            r#"{"dependencies":{"@anthropic-ai/sdk":"0.30.0"}}"#
        ),
    ]));
}

#[test]
fn a_supabase_edge_function_with_an_npm_specifier_arms_ai_app() {
    assert!(arms(&[(
        "supabase/functions/summarize/index.ts",
        "import OpenAI from \"npm:openai@4.52.0\";\nDeno.serve(async () => new Response(\"ok\"));\n"
    )]));
    assert!(arms(&[(
        "supabase/functions/chat/index.ts",
        "import Anthropic from 'npm:@anthropic-ai/sdk';\n"
    )]));
}

#[test]
fn an_edge_function_with_only_a_fetch_to_a_provider_host_arms_ai_app() {
    let content = "Deno.serve(async (req) => {\n  const r = await fetch(\"https://api.openai.com/v1/chat/completions\", { method: \"POST\" });\n  return r;\n});\n";
    assert!(arms(&[("supabase/functions/chat/index.ts", content)]));
}

// ── Negative twins and the rule binding ──────────────────────────────────────────────────────

#[test]
fn a_repo_with_no_ai_library_gets_no_ai_app() {
    assert!(!arms(&[
        ("package.json", r#"{"dependencies":{"express":"4.19.0"}}"#),
        ("src/server.js", "const express = require('express');\n"),
    ]));
    assert!(!arms(&[("README.md", "# docs only")]));
}

#[test]
fn a_repo_with_no_ai_library_gets_no_ai_app_rules() {
    let stack = detect_stack(
        "acme/api",
        &files(&[
            ("package.json", r#"{"dependencies":{"express":"4.19.0"}}"#),
            ("src/server.js", "module.exports = {};\n"),
        ]),
    );
    let domains = domains_for_stack(&stack);
    assert!(!domains.iter().any(|d| d == "ai-app"), "{domains:?}");
    let proposed = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(propose_corpus_rules(&[("acme/api".to_string(), domains)]));
    // The proposal lists the whole library, so an `ai-app` rule is there, but only as available:
    // none is recommended for a repo with no AI library.
    let ai: Vec<&str> = proposed
        .iter()
        .filter(|r| r.domain == "ai-app" && r.recommended)
        .map(|r| r.id.as_str())
        .collect();
    assert!(
        ai.is_empty(),
        "no AI library, no recommended ai-app rules: {ai:?}"
    );
    let listed = proposed
        .iter()
        .find(|r| r.id == "AI-APP-NO-BROWSER-PROVIDER-CALLS-1")
        .expect("the whole library is listed");
    assert!(!listed.recommended, "{listed:?}");
}

#[test]
fn an_ai_repo_binds_every_ai_app_rule_the_corpus_has() {
    let stack = detect_stack(
        "acme/chat",
        &files(&[("package.json", r#"{"dependencies":{"openai":"4.0.0"}}"#)]),
    );
    let domains = domains_for_stack(&stack);
    assert!(domains.iter().any(|d| d == "ai-app"), "{domains:?}");
    let proposed = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(propose_corpus_rules(&[("acme/chat".to_string(), domains)]));
    // The whole path (detect, map, bind) end to end. Not vacuous: the first `ai-app` rule
    // (#371) must be among them.
    assert!(
        proposed
            .iter()
            .any(|r| r.id == "AI-APP-NO-BROWSER-PROVIDER-CALLS-1"
                && r.recommended
                && r.repos.iter().any(|x| x == "acme/chat")),
        "the browser rule must bind to an AI repo"
    );
    let unbound: Vec<&str> = proposed
        .iter()
        .filter(|r| r.domain == "ai-app" && !r.repos.iter().any(|x| x == "acme/chat"))
        .map(|r| r.id.as_str())
        .collect();
    assert!(unbound.is_empty(), "{unbound:?}");
}

/// The rules for AI features that the reviewer judges, on by default in an app that calls a model,
/// in each language they are written for.
#[test]
fn an_ai_app_in_each_language_is_offered_every_rule_for_ai_features() {
    const RULES: &[&str] = &[
        "AI-APP-DELETED-CONTENT-LEAVES-INDEX-1",
        "AI-APP-ENDPOINT-CALLER-CHECK-1",
        "AI-APP-FAILURE-HANDLED-1",
        "AI-APP-MODEL-OUTPUT-CHECKED-1",
        "AI-APP-MODEL-USE-BOUNDED-1",
        "AI-APP-NO-DANGEROUS-SETTINGS-1",
        "AI-APP-OUTSIDE-TEXT-IS-DATA-1",
        "AI-APP-PRIVACY-NOTICE-NAMES-AI-1",
        "AI-APP-PROMPT-DATA-MINIMAL-1",
        "AI-APP-SEARCH-SCOPED-1",
        "AI-APP-THREE-RISKS-APART-1",
        "AI-APP-TOOLS-ACT-AS-USER-1",
        "AI-APP-TOOLS-ASK-FIRST-1",
    ];
    for (language, repo) in [
        (
            "JavaScript",
            files(&[
                ("package.json", r#"{"dependencies":{"openai":"6.0.0"}}"#),
                ("src/chat.js", ""),
            ]),
        ),
        (
            "TypeScript",
            files(&[
                (
                    "package.json",
                    r#"{"dependencies":{"ai":"6.0.0","@ai-sdk/openai":"3.0.0"}}"#,
                ),
                ("src/chat.ts", ""),
            ]),
        ),
        (
            "Python",
            files(&[
                ("requirements.txt", "anthropic==0.70.0\n"),
                ("app/chat.py", ""),
            ]),
        ),
    ] {
        let domains = domains_for_stack(&detect_stack("acme/chat", &repo));
        let proposed = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(propose_corpus_rules(&[("acme/chat".to_string(), domains)]));
        for id in RULES {
            let rule = proposed.iter().find(|r| r.id == *id).expect(id);
            assert!(
                rule.is_auto_recommended && rule.repos.iter().any(|x| x == "acme/chat"),
                "{id} for {language}"
            );
        }
    }
}

// ── Fixtures on disk, read the way a real inspection reads a repo ────────────────────────────

fn fixture_stack(name: &str) -> crate::onboard::RepoStack {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ai_detection")
        .join(name);
    let extracted =
        crate::onboard::read_local_repo_files(&root, &crate::onboard::scope::RepoScope::none())
            .unwrap();
    detect_stack(name, &extracted.files)
}

#[test]
fn the_edge_function_fixture_arms_ai_app_through_the_real_file_reader() {
    let stack = fixture_stack("edge_function_repo");
    assert!(stack.frameworks.iter().any(|f| f == "AI app"), "{stack:?}");
    assert!(
        stack.frameworks.iter().any(|f| f == "Supabase"),
        "{stack:?}"
    );
}

#[test]
fn the_fetch_only_edge_function_fixture_arms_ai_app_through_the_real_file_reader() {
    let stack = fixture_stack("edge_function_fetch_only_repo");
    assert!(stack.frameworks.iter().any(|f| f == "AI app"), "{stack:?}");
}

#[test]
fn the_monorepo_fixture_arms_ai_app_from_one_sub_folder() {
    let stack = fixture_stack("monorepo_repo");
    assert!(stack.frameworks.iter().any(|f| f == "AI app"), "{stack:?}");
}

#[test]
fn the_no_ai_fixture_with_look_alikes_and_comments_does_not_arm() {
    let stack = fixture_stack("no_ai_repo");
    assert!(!stack.frameworks.iter().any(|f| f == "AI app"), "{stack:?}");
}
