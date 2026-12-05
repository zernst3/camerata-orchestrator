//! AI detection through the server's stack detection (#370, #723): the signal list `detect_stack`
//! returns with the stack (file, library and kind), how it orders and serializes, the fixtures and
//! the sample app through the real file reader and the `AI app` label set exactly when a file
//! gives a signal. The detection itself (every table row and edge case) is tested in the
//! `camerata-ai-detect` crate, against `ai_signals`.

use super::{detect_frameworks, detect_stack, detect_stack_with_ai_manifests, domains_for_stack};
use crate::onboard::{AiSignal, AiSignalKind, RepoStack};

use AiSignalKind::{DenoImport, Dependency, DevDependency, ProviderHost};

fn stack(pairs: &[(&str, &str)]) -> RepoStack {
    let files: Vec<(String, String)> = pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    detect_stack("acme/app", &files)
}

fn signal(file: &str, library: &str, kind: AiSignalKind) -> AiSignal {
    AiSignal {
        file: file.to_string(),
        library: library.to_string(),
        kind,
    }
}

/// The signals of a repo, after checking that they agree with the `AI app` label and the
/// `ai-app` domain: signals exactly when the label is there.
fn signals(pairs: &[(&str, &str)]) -> Vec<AiSignal> {
    let stack = stack(pairs);
    let labelled = stack.frameworks.iter().any(|f| f == "AI app");
    let domain = domains_for_stack(&stack).iter().any(|d| d == "ai-app");
    assert_eq!(labelled, domain, "label and domain disagree: {stack:?}");
    assert_eq!(
        labelled,
        !stack.ai_signals.is_empty(),
        "label and signals disagree: {stack:?}"
    );
    stack.ai_signals
}

// ── The signal list (the PO's criteria, 2026-12-04) ──────────────────────────────────────────

#[test]
fn detect_stack_returns_each_ai_signal_with_its_file_library_and_kind() {
    let got = signals(&[
        (
            "package.json",
            r#"{"dependencies":{"express":"4","openai":"4.52.0"},"devDependencies":{"@anthropic-ai/sdk":"0.30.0"}}"#,
        ),
        (
            "supabase/functions/chat/index.ts",
            "import OpenAI from \"npm:openai@4.52.0\";\n\
             const r = await fetch(\"https://api.openai.com/v1/chat/completions\");\n",
        ),
        (
            "README.md",
            "We call https://api.anthropic.com from the backend.",
        ),
    ]);
    assert_eq!(
        got,
        vec![
            signal("package.json", "openai", Dependency),
            signal("package.json", "@anthropic-ai/sdk", DevDependency),
            signal("supabase/functions/chat/index.ts", "npm:openai", DenoImport),
            signal(
                "supabase/functions/chat/index.ts",
                "api.openai.com",
                ProviderHost
            ),
        ]
    );
}

#[test]
fn a_repo_with_no_ai_signal_has_an_empty_list_and_serializes_as_before() {
    let stack = stack(&[
        (
            "package.json",
            r#"{"dependencies":{"express":"4","openai-notes":"1"}}"#,
        ),
        (
            "src/server.js",
            "// fetch('https://api.openai.com') one day\n",
        ),
    ]);
    assert!(stack.ai_signals.is_empty(), "{stack:?}");
    let json = serde_json::to_value(&stack).unwrap();
    assert!(json.get("ai_signals").is_none(), "{json}");
    // A stack saved before the field existed reads back with no signals.
    let old: RepoStack =
        serde_json::from_str(r#"{"repo":"acme/app","languages":[],"frameworks":["AI app"]}"#)
            .unwrap();
    assert!(old.ai_signals.is_empty());
}

#[test]
fn the_signals_serialize_with_file_library_and_a_snake_case_kind() {
    let stack = stack(&[("package.json", r#"{"devDependencies":{"openai":"4"}}"#)]);
    let json = serde_json::to_value(&stack).unwrap();
    assert_eq!(
        json["ai_signals"],
        serde_json::json!([{"file": "package.json", "library": "openai", "kind": "dev_dependency"}])
    );
}

#[test]
fn signals_are_listed_by_kind_then_file_and_each_appears_once() {
    let got = signals(&[
        (
            "z/ai.ts",
            "fetch(\"https://api.openai.com/v1\");\nfetch(\"https://api.openai.com/v2\");\n",
        ),
        ("b/package.json", r#"{"dependencies":{"openai":"4"}}"#),
        ("a/package.json", r#"{"dependencies":{"openai":"4"}}"#),
        ("a/index.ts", "import x from \"npm:openai\";\n"),
    ]);
    assert_eq!(
        got,
        vec![
            signal("a/package.json", "openai", Dependency),
            signal("b/package.json", "openai", Dependency),
            signal("a/index.ts", "npm:openai", DenoImport),
            signal("z/ai.ts", "api.openai.com", ProviderHost),
        ]
    );
}

#[test]
fn the_edge_function_fixture_lists_its_signals_through_the_real_file_reader() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ai_detection/edge_function_fetch_only_repo");
    let extracted =
        crate::onboard::read_local_repo_files(&root, &crate::onboard::scope::RepoScope::none())
            .unwrap();
    let stack = detect_stack("acme/edge", &extracted.files);
    assert_eq!(
        stack.ai_signals,
        vec![signal(
            "supabase/functions/chat/index.ts",
            "api.openai.com",
            ProviderHost
        )],
        "{stack:?}"
    );
}

/// #723's edge function case in the keyed sample app (`acme-ai-sample`, case
/// `edge-function-provider-fetch`): a Supabase edge function that calls a model API over plain
/// HTTP, with no SDK import and no dependency entry, arms the family through the real file reader
/// and names its file. Other stories add their own files to the sample, so this asserts only this
/// case's signal.
#[test]
fn the_sample_apps_edge_function_arms_ai_app_by_its_provider_call() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../checks/tests/fixtures/acme-ai-sample");
    let extracted =
        crate::onboard::read_local_repo_files(&root, &crate::onboard::scope::RepoScope::none())
            .unwrap();
    let manifests =
        crate::onboard::files::read_for_ai_detection(&root, &extracted.ai_detection_only);
    let stack =
        super::detect_stack_with_ai_manifests("acme/acme-ai-sample", &extracted.files, &manifests);
    let case = signal(
        "supabase/functions/greeting/index.ts",
        "api.openai.com",
        ProviderHost,
    );
    assert!(stack.ai_signals.contains(&case), "{stack:?}");
    assert!(stack.frameworks.iter().any(|f| f == "AI app"), "{stack:?}");
}

// ── The branches that set the label (the mutation run's targeted check) ─────────────────────

fn labels(names: &[&str]) -> std::collections::BTreeSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

/// `detect_frameworks` adds `AI app` exactly when the file gives a signal, beside the labels the
/// file gives anyway.
#[test]
fn detect_frameworks_adds_ai_app_only_for_a_file_with_a_signal() {
    let mut with = std::collections::BTreeSet::new();
    detect_frameworks(
        "package.json",
        r#"{"dependencies":{"react":"18","openai":"4"}}"#,
        &mut with,
    );
    assert_eq!(with, labels(&["AI app", "React"]));
    let mut without = std::collections::BTreeSet::new();
    detect_frameworks(
        "package.json",
        r#"{"dependencies":{"react":"18","openai-notes":"4"}}"#,
        &mut without,
    );
    assert_eq!(without, labels(&["React"]));
}

/// A dependency file the inspection does not read adds `AI app` and its signals when it names an
/// AI library, and nothing at all (no language, no other framework) when it does not.
#[test]
fn an_unread_manifest_adds_ai_app_and_its_signals_only_when_it_names_an_ai_library() {
    let files = vec![("src/main.rs".to_string(), "fn main() {}\n".to_string())];
    let base = detect_stack("acme/app", &files);
    let manifest = |content: &str| vec![("Gemfile".to_string(), content.to_string())];
    let plain = detect_stack_with_ai_manifests(
        "acme/app",
        &files,
        &manifest("gem 'rails'\ngem 'ruby-openai-notes'\n"),
    );
    assert_eq!(plain, base);
    let ai = detect_stack_with_ai_manifests("acme/app", &files, &manifest("gem 'ruby-openai'\n"));
    assert_eq!(ai.languages, base.languages);
    let mut frameworks = base.frameworks.clone();
    frameworks.push("AI app".to_string());
    frameworks.sort();
    assert_eq!(ai.frameworks, frameworks);
    assert_eq!(
        ai.ai_signals,
        vec![signal("Gemfile", "ruby-openai", Dependency)]
    );
}
