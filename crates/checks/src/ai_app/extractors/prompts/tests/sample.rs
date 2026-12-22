//! The #459 planted cases in the keyed sample app: an inline prompt with input, a template file
//! prompt and a runtime-loaded prompt. The app is read whole, the way an inspection reads it.

use std::path::Path;

use super::*;
use crate::ai_app::sample_tests::{planted_cases, sample_root, PlantedCase};

/// Every file of the sample app except its key and its READMEs.
pub(crate) fn sample_files() -> Vec<(String, String)> {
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

/// The sample app's map.
pub(crate) fn sample_inventory() -> ModelCallInventory {
    let files = sample_files();
    let repo = RepoView {
        spec: "acme/sample",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    model_call_inventory(&repo, AiAppDomain::Armed).unwrap()
}

/// The 1-based line of a case's marker.
pub(crate) fn marker_line(case: &PlantedCase) -> u32 {
    let source = std::fs::read_to_string(sample_root().join(&case.file)).unwrap();
    line_of(&source, &case.marker)
}

/// The one call site whose span holds `line` of `file` (the marker of a prompt case sits on a
/// line inside the call).
pub(crate) fn site_around(inv: &ModelCallInventory, file: &str, line: u32) -> CallSite {
    let found: Vec<&CallSite> = inv
        .map
        .call_sites()
        .iter()
        .filter(|s| s.location().file.as_str() == file && s.location().line <= line)
        .collect();
    found
        .last()
        .map(|s| (*s).clone())
        .unwrap_or_else(|| panic!("no call site at or above {file}:{line}"))
}

pub(crate) fn cases_of(issue: u32) -> Vec<PlantedCase> {
    planted_cases()
        .into_iter()
        .filter(|c| c.issue == issue)
        .collect()
}

#[test]
fn every_planted_459_case_holds_in_the_sample_app() {
    let inv = sample_inventory();
    assert!(inv.unread.is_empty(), "{:?}", inv.unread);
    let cases = cases_of(459);
    let ids: Vec<&str> = cases.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "prompt-inline-with-input",
            "prompt-loaded-at-runtime",
            "prompt-template-file"
        ]
    );
    for case in &cases {
        let line = marker_line(case);
        let site = site_around(&inv, &case.file, line);
        let at: Vec<&PromptRef> = site
            .prompts
            .items
            .iter()
            .filter(|p| p.span.start_line <= line && line <= p.span.end_line)
            .collect();
        assert_eq!(at.len(), 1, "{}: prompts {:#?}", case.id, site.prompts);
        let prompt = at[0];
        match case.id.as_str() {
            "prompt-inline-with-input" => {
                assert_eq!(kind(prompt), PromptKind::InlineLiteral);
                assert_eq!(includes_input(prompt), Some(true));
            }
            "prompt-template-file" => {
                assert_eq!(kind(prompt), template("js-service/prompts/summarize.txt"));
                assert_eq!(includes_input(prompt), Some(false));
                assert_eq!(size(prompt), Some(PromptSize::Short));
            }
            "prompt-loaded-at-runtime" => {
                assert_eq!(kind(prompt), PromptKind::LoadedAtRuntime);
                assert_eq!(prompt.role, PromptRole::Instruction);
            }
            other => panic!("{other}: no expectation written for this case"),
        }
    }
}
