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
    };
    let inv = model_call_inventory(&repo, AiAppDomain::Armed).unwrap();
    let mut map = inv.map;
    fill_context(&repo, &mut map);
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
