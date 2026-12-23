//! The planted runtime cases of #786 in the keyed sample app (`acme-ai-sample`): the app is read
//! whole, its call sites found by the #458 extractor, and their runtimes filled here.

use std::path::Path;

use super::*;
use crate::ai_app::inventory::{CallSite, Runtime};
use crate::ai_app::sample_tests::{planted_cases, sample_root, Expect, PlantedCase};
use crate::model_calls::{model_call_inventory, AiAppDomain};

fn sample_files() -> Vec<(String, String)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                if rel != "planted" {
                    walk(root, &path, out);
                }
            } else if !rel.ends_with(".md") {
                out.push((rel, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    let root = sample_root();
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out.sort();
    out
}

fn marker_line(case: &PlantedCase) -> u32 {
    let source = std::fs::read_to_string(sample_root().join(&case.file)).unwrap();
    let line = source
        .lines()
        .position(|l| l.contains(&case.marker))
        .unwrap_or_else(|| panic!("{}: marker not found", case.id));
    u32::try_from(line + 1).unwrap()
}

fn runtime_word(runtime: Runtime) -> String {
    serde_json::to_value(runtime)
        .unwrap()
        .as_str()
        .unwrap()
        .to_string()
}

/// Every #786 runtime case in the key holds: the call site at the planted line carries the
/// planted runtime, or "not determined" with a reason that names why.
#[test]
fn every_planted_786_runtime_case_holds_in_the_sample_app() {
    let files = sample_files();
    let repo = RepoView {
        spec: "acme/acme-ai-sample",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let map = model_call_inventory(&repo, AiAppDomain::Armed).unwrap().map;
    let cases: Vec<PlantedCase> = planted_cases()
        .into_iter()
        .filter(|c| c.issue == 786)
        .collect();
    assert_eq!(cases.len(), 12, "{cases:#?}");
    let mut failures = Vec::new();
    for case in &cases {
        let line = marker_line(case);
        let at: Vec<&CallSite> = map
            .call_sites()
            .iter()
            .filter(|s| s.location().file.as_str() == case.file && s.location().line == line)
            .collect();
        assert_eq!(at.len(), 1, "{}: entries at {}:{line}", case.id, case.file);
        let runtime = &at[0].context.runtime;
        match case.expect {
            Expect::Entry => {
                let want = case
                    .runtime
                    .as_deref()
                    .expect("an entry case names its runtime");
                let got = runtime.value().map(|r| runtime_word(*r));
                if got.as_deref() != Some(want) {
                    failures.push(format!("{}: want {want}, got {runtime:?}", case.id));
                }
            }
            Expect::NotDetermined => {
                let want = case
                    .reason
                    .as_deref()
                    .expect("a not determined case names its reason");
                let ok = runtime.reason().is_some_and(|r| {
                    r.as_str().contains(want)
                        && r.as_str() != crate::ai_app::inventory::NOT_EXTRACTED
                });
                if !ok {
                    failures.push(format!(
                        "{}: want not determined ({want}), got {runtime:?}",
                        case.id
                    ));
                }
            }
            other => panic!(
                "{}: a #786 case expects an entry or not determined, not {other:?}",
                case.id
            ),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn repo_of(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

const CALL: &str = "import OpenAI from \"openai\";\nconst c = new OpenAI();\nc.chat.completions.create({ model: \"acme-1\" });\n";

#[test]
fn the_slot_registers_the_extractor() {
    assert!(register().is_some());
    let slot = crate::ai_app::registry::EXTRACTOR_SLOTS
        .iter()
        .find(|s| s.file == "call_context")
        .expect("the #786 slot");
    assert_eq!(slot.issue, 786);
    // It enriches what the call-site extractor found, so it runs after it.
    let position = |file: &str| {
        crate::ai_app::registry::EXTRACTOR_SLOTS
            .iter()
            .position(|s| s.file == file)
    };
    assert!(position("call_context") > position("call_sites"));
}

#[test]
fn the_runtime_is_filled_and_the_rest_stays_not_extracted() {
    let files = repo_of(&[
        ("web/src/components/Ask.tsx", CALL),
        ("web/pages/api/ask.ts", CALL),
        ("lib/helper.ts", CALL),
    ]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let map = model_call_inventory(&repo, AiAppDomain::Armed).unwrap().map;
    let runtime_of = |file: &str| {
        map.call_sites()
            .iter()
            .find(|s| s.location().file.as_str() == file)
            .map(|s| s.context.runtime.clone())
            .unwrap()
    };
    assert_eq!(
        runtime_of("web/src/components/Ask.tsx").value(),
        Some(&Runtime::Browser)
    );
    assert_eq!(
        runtime_of("web/pages/api/ask.ts").value(),
        Some(&Runtime::Server)
    );
    assert_eq!(
        runtime_of("lib/helper.ts").reason().map(|r| r.as_str()),
        Some(crate::ai_app::patterns::runtime::NOT_SHOWN)
    );
    for site in map.call_sites() {
        assert!(!site.context.entrypoint.is_complete());
        assert_eq!(
            site.limits,
            crate::ai_app::inventory::CallLimits::default(),
            "the limits are a later part of #786"
        );
    }
    let json = map.to_json().unwrap();
    assert!(json.contains("\"value\": \"browser\""), "{json}");
    let version = format!(
        "\"schema_version\": {}",
        crate::ai_app::inventory::SCHEMA_VERSION
    );
    assert!(json.contains(&version), "{json}");
}

#[test]
fn the_registry_shape_fills_the_same_runtime_and_a_map_with_no_call_site_is_left_alone() {
    let files = repo_of(&[("src/components/Ask.tsx", CALL)]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let entry = model_call_inventory(&repo, AiAppDomain::Armed).unwrap().map;
    let mut again = entry.clone();
    CallContextExtractor.enrich(&repo, &mut again);
    assert_eq!(again, entry, "filling twice changes nothing");

    let mut empty = crate::ai_app::inventory::AiInventory::build(Default::default());
    let before = empty.clone();
    fill_context(&repo, &mut empty);
    assert_eq!(empty, before);
}

/// Mutation kill: the registry shape fills a map that has no runtime yet (built without the
/// entry point's own fill).
#[test]
fn the_registry_shape_fills_a_map_built_without_it() {
    use crate::ai_app::inventory::{AiInventory, Found, Language, Location, RepoPath, Scope};
    let files = repo_of(&[("src/components/Ask.tsx", CALL)]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let site = CallSite::new(
        Location {
            file: RepoPath::new("src/components/Ask.tsx").unwrap(),
            line: 3,
            column: 1,
            scope: Scope::Module,
        },
        Language::TypeScript,
        "openai",
    );
    let mut map = AiInventory::build(Found {
        call_sites: vec![site],
        vector_stores: Vec::new(),
        unread: Vec::new(),
    });
    assert!(!map.call_sites()[0].context.runtime.is_determined());
    CallContextExtractor.enrich(&repo, &mut map);
    assert_eq!(
        map.call_sites()[0].context.runtime.value(),
        Some(&Runtime::Browser)
    );
}
