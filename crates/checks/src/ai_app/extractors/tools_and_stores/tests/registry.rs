//! The extractor on the AI map's registry path (#835): [`build_map`] with the registered
//! extractors, as [`model_call_inventory`] runs them. A store file the scan could not read is in
//! the map's own `unread` list, and the scan `locate` keeps for `enrich` never fills the map of
//! another repository.

use super::links::{too_deep, CHAT_PY, CHAT_TS};
use super::*;
use crate::ai_app::extractors::tools_and_stores::ToolsAndStoresExtractor;
use crate::ai_app::inventory::{AiInventory, Found};
use crate::ai_app::registry::{build_map, registered_extractors, AiExtractor};
use crate::model_calls::ModelCallExtractor;

fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

/// The map the registered extractors build for `files`.
fn registry_map(files: &[(&str, &str)]) -> AiInventory {
    let files = owned(files);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    build_map(&repo, &registered_extractors()).expect("the registry builds the map")
}

fn unread_files(map: &AiInventory) -> Vec<&str> {
    map.unread().iter().map(|u| u.file.as_str()).collect()
}

/// The store file is in the map's own unread list, with the store scan's reason. The file
/// imports a store library and no model SDK, so only the store scan reads it.
#[track_caller]
fn store_file_unread(files: &[(&str, &str)], store_file: &str) {
    let map = registry_map(files);
    let unread = map
        .unread()
        .iter()
        .find(|u| u.file.as_str() == store_file)
        .unwrap_or_else(|| panic!("{store_file} is not in the map's unread list"));
    assert!(
        unread
            .reason
            .as_str()
            .contains("vector stores were not extracted"),
        "{:?}",
        unread.reason
    );
}

#[test]
fn the_map_lists_an_unread_store_file_on_the_registry_path_py() {
    let store = format!("import chromadb\n\nx = {}\n", too_deep());
    store_file_unread(
        &[("app/chat.py", CHAT_PY), ("app/store.py", &store)],
        "app/store.py",
    );
}

#[test]
fn the_map_lists_an_unread_store_file_on_the_registry_path_ts() {
    let store = format!(
        "import {{ ChromaClient }} from \"chromadb\";\nexport const x = {};\n",
        too_deep()
    );
    store_file_unread(
        &[("src/chat.ts", CHAT_TS), ("src/store.ts", &store)],
        "src/store.ts",
    );
}

#[test]
fn the_map_lists_an_unread_store_file_on_the_registry_path_js() {
    let store = format!(
        "import {{ Pinecone }} from \"@pinecone-database/pinecone\";\nexport const x = {};\n",
        too_deep()
    );
    store_file_unread(
        &[("src/chat.ts", CHAT_TS), ("src/store.js", &store)],
        "src/store.js",
    );
}

#[test]
fn twin_a_readable_store_file_is_not_unread_on_the_registry_path_py() {
    let map = registry_map(&[
        ("app/chat.py", CHAT_PY),
        (
            "app/store.py",
            "import chromadb\n\nfaq = chromadb.PersistentClient().get_collection(\"acme-faq\")\n",
        ),
    ]);
    assert!(unread_files(&map).is_empty(), "{:?}", unread_files(&map));
    assert_eq!(map.vector_stores().len(), 1);
}

#[test]
fn twin_a_readable_store_file_is_not_unread_on_the_registry_path_ts() {
    let map = registry_map(&[
        ("src/chat.ts", CHAT_TS),
        (
            "src/store.js",
            "import { Pinecone } from \"@pinecone-database/pinecone\";\nexport const faq = new Pinecone().index(\"acme-faq\");\n",
        ),
    ]);
    assert!(unread_files(&map).is_empty(), "{:?}", unread_files(&map));
    assert_eq!(map.vector_stores().len(), 1);
}

// ── The scan `locate` keeps for `enrich` ────────────────────────────────────────────────────

/// `enrich` of `extractor` on the call sites of `files`, after its `locate` ran on `located`.
fn enriched_after(
    extractor: &ToolsAndStoresExtractor,
    located: &[(String, String)],
    files: &[(String, String)],
) -> AiInventory {
    let first = RepoView {
        spec: "acme/acme-shop",
        files: located,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    extractor.locate(&first, &mut Found::default());
    let repo = RepoView {
        spec: "acme/acme-shop",
        files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let call_sites: Vec<Box<dyn AiExtractor>> = vec![Box::new(ModelCallExtractor)];
    let mut map = build_map(&repo, &call_sites).expect("the call sites build");
    extractor.enrich(&repo, &mut map);
    map
}

#[track_caller]
fn another_repository_scan_is_not_used(with_store: &[(&str, &str)], without: &[(&str, &str)]) {
    let with_store = owned(with_store);
    let without = owned(without);
    let map = enriched_after(&ToolsAndStoresExtractor::default(), &with_store, &without);
    assert_eq!(map.vector_stores_status(), &Completeness::Complete);
    let site = &map.call_sites()[0];
    assert!(site.vector_stores.items.is_empty());
    assert!(
        site.vector_stores.is_complete(),
        "the other repository's store reached this map: {:?}",
        site.vector_stores
    );
}

/// The kept scan named a store file unread; the other repository has no such file, so its store
/// list is whole.
#[test]
fn a_kept_scan_never_fills_another_repositorys_map_py() {
    let store = format!("import chromadb\n\nx = {}\n", too_deep());
    another_repository_scan_is_not_used(
        &[("app/chat.py", CHAT_PY), ("app/store.py", &store)],
        &[("app/chat.py", CHAT_PY)],
    );
}

#[test]
fn a_kept_scan_never_fills_another_repositorys_map_ts() {
    let store = format!(
        "import {{ Pinecone }} from \"@pinecone-database/pinecone\";\nexport const x = {};\n",
        too_deep()
    );
    another_repository_scan_is_not_used(
        &[("src/chat.ts", CHAT_TS), ("src/store.js", &store)],
        &[("src/chat.ts", CHAT_TS)],
    );
}

#[test]
fn twin_the_same_repository_fills_from_its_kept_scan_as_from_a_fresh_one() {
    let files = owned(&[
        ("app/chat.py", CHAT_PY),
        (
            "app/store.py",
            "import chromadb\n\nfaq = chromadb.PersistentClient().get_collection(\"acme-faq\")\n",
        ),
    ]);
    let kept = enriched_after(&ToolsAndStoresExtractor::default(), &files, &files);
    let fresh = {
        let repo = RepoView {
            spec: "acme/acme-shop",
            files: &files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        };
        let call_sites: Vec<Box<dyn AiExtractor>> = vec![Box::new(ModelCallExtractor)];
        let mut map = build_map(&repo, &call_sites).expect("the call sites build");
        ToolsAndStoresExtractor::default().enrich(&repo, &mut map);
        map
    };
    assert_eq!(kept.call_sites(), fresh.call_sites());
    assert_eq!(kept.vector_stores_status(), fresh.vector_stores_status());
}
