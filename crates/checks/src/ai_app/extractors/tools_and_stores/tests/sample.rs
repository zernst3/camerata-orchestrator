//! The planted cases of #460 in the keyed sample app (`acme-ai-sample`): the app is read whole
//! through the production entry point, and each case's tools, store or retrieval holds.

use std::path::Path;

use crate::ai_app::inventory::{AiInventory, CallSite, Completeness, VectorStore};
use crate::ai_app::sample_tests::{planted_cases, sample_root, Expect, PlantedCase};
use crate::arch_checker::RepoView;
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

fn site_at<'m>(map: &'m AiInventory, case: &PlantedCase) -> &'m CallSite {
    let line = marker_line(case);
    let at: Vec<&CallSite> = map
        .call_sites()
        .iter()
        .filter(|s| s.location().file.as_str() == case.file && s.location().line == line)
        .collect();
    assert_eq!(
        at.len(),
        1,
        "{}: call sites at {}:{line}",
        case.id,
        case.file
    );
    at[0]
}

fn store_at<'m>(map: &'m AiInventory, case: &PlantedCase) -> &'m VectorStore {
    let line = marker_line(case);
    let at: Vec<&VectorStore> = map
        .vector_stores()
        .iter()
        .filter(|s| s.location().file.as_str() == case.file && s.location().line == line)
        .collect();
    assert_eq!(at.len(), 1, "{}: stores at {}:{line}", case.id, case.file);
    at[0]
}

fn word<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .unwrap()
        .as_str()
        .unwrap()
        .to_string()
}

/// Every #460 case in the key holds.
#[test]
fn every_planted_460_case_holds_in_the_sample_app() {
    let files = sample_files();
    let repo = RepoView {
        spec: "acme/acme-ai-sample",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let inv = model_call_inventory(&repo, AiAppDomain::Armed).expect("armed gives a map");
    assert!(inv.unread.is_empty(), "{:?}", inv.unread);
    let map = &inv.map;
    let cases: Vec<PlantedCase> = planted_cases()
        .into_iter()
        .filter(|c| c.issue == 460)
        .collect();
    assert_eq!(cases.len(), 6, "{cases:#?}");
    for case in &cases {
        if let Some(tools) = &case.tools {
            let site = site_at(map, case);
            assert_eq!(case.expect, Expect::Entry, "{}", case.id);
            assert!(site.tools.is_complete(), "{}: {:?}", case.id, site.tools);
            let mut names: Vec<&str> = site.tools.items.iter().map(|t| t.name.as_str()).collect();
            names.sort_unstable();
            assert_eq!(names, *tools, "{}", case.id);
        } else if let Some(store) = &case.store {
            let entry = store_at(map, case);
            assert_eq!(entry.name.value(), Some(store), "{}", case.id);
            let access = case
                .access
                .as_deref()
                .expect("a store case states its access");
            assert_eq!(
                entry.access.value().map(word),
                Some(access.to_string()),
                "{}",
                case.id
            );
        } else if let Some(stores) = &case.stores {
            let site = site_at(map, case);
            let mut names: Vec<&str> = site
                .vector_stores
                .items
                .iter()
                .map(|id| {
                    let store = map
                        .vector_stores()
                        .iter()
                        .find(|s| s.id() == id)
                        .unwrap_or_else(|| panic!("{}: no store {id:?}", case.id));
                    store.name.value().map(String::as_str).unwrap_or("")
                })
                .collect();
            names.sort_unstable();
            assert_eq!(names, *stores, "{}", case.id);
        } else {
            assert_eq!(case.expect, Expect::NotDetermined, "{}", case.id);
            let words = case
                .reason
                .as_deref()
                .expect("a not determined case states its reason");
            let line = marker_line(case);
            let store = map
                .vector_stores()
                .iter()
                .find(|s| s.location().file.as_str() == case.file && s.location().line == line);
            let reason = match store {
                Some(store) => store.access.reason().map(|r| r.as_str().to_string()),
                None => match &site_at(map, case).tools.completeness {
                    Completeness::NotDetermined { reason } => Some(reason.as_str().to_string()),
                    Completeness::Complete => None,
                },
            };
            let reason = reason.unwrap_or_else(|| panic!("{}: determined", case.id));
            assert!(reason.contains(words), "{}: {reason}", case.id);
        }
    }
}
