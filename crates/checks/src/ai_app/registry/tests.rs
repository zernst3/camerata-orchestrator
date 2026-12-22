//! Tests for the registration slots: a check and an extractor register themselves from their
//! own file, and every slot file is wired.

mod demo_slot;

use super::*;
use crate::ai_app::inventory::{
    CallSite, Language, Location, RepoPath, Scope, VectorStore, NOT_EXTRACTED,
};
use std::collections::BTreeSet;

fn files(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

fn demo_repo() -> Vec<(String, String)> {
    files(&[
        (
            "src/chat.js",
            "const a = 1;\nacme.generate({ model: \"acme-large-latest\" });\n",
        ),
        (
            "src/pinned.js",
            "acme.generate({ model: \"acme-large-2025-01-01\" });\nacme.generate(opts);\n",
        ),
    ])
}

#[test]
fn a_check_registers_itself_through_its_own_slot() {
    let slots = [CheckSlot {
        file: "demo_slot",
        issue: 0,
        register: demo_slot::register_check,
    }];
    let checks = collect_checks(&slots);
    assert_eq!(checks.len(), 1, "the filled slot must register its check");
    assert_eq!(checks[0].rule_ids(), &[demo_slot::DEMO_RULE]);

    let extractors = collect_extractors(&[ExtractorSlot {
        file: "demo_slot",
        issue: 0,
        register: demo_slot::register_extractor,
    }]);
    let files = demo_repo();
    let repo = RepoView {
        spec: "acme/demo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let map = build_map(&repo, &extractors).unwrap();
    let report = run_checks(&map, &repo, &checks);

    assert_eq!(report.violations.len(), 1, "{report:?}");
    let v = &report.violations[0];
    assert_eq!((v.file.as_str(), v.line), ("src/chat.js", 2));
    assert_eq!(v.object.as_deref(), Some(map.call_sites()[0].id().as_str()));

    // The call with no literal is not determined: a coverage note, never a finding.
    assert_eq!(report.coverage_notes.len(), 1, "{report:?}");
    let note = &report.coverage_notes[0];
    assert_eq!(note.reason.as_str(), NOT_EXTRACTED);
    let noted = map.call_site(note.entry.as_ref().unwrap()).unwrap();
    assert_eq!(
        (noted.location().file.as_str(), noted.location().line),
        ("src/pinned.js", 2)
    );
}

#[test]
fn an_extractor_registers_itself_and_its_entries_get_ids_before_enriching() {
    let extractors = collect_extractors(&[ExtractorSlot {
        file: "demo_slot",
        issue: 0,
        register: demo_slot::register_extractor,
    }]);
    assert_eq!(extractors.len(), 1);
    let files = demo_repo();
    let repo = RepoView {
        spec: "acme/demo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let map = build_map(&repo, &extractors).unwrap();
    assert_eq!(map.call_sites().len(), 3);
    for site in map.call_sites() {
        assert!(site.id().as_str().starts_with("call-"), "{}", site.id());
        assert_eq!(site.provider.value().map(String::as_str), Some("acme"));
    }
    assert_eq!(map.call_sites()[0].model.value(), Some("acme-large-latest"));
}

#[test]
fn an_empty_slot_registers_nothing() {
    fn empty() -> Option<Box<dyn AiMapCheck>> {
        None
    }
    let slots = [CheckSlot {
        file: "empty",
        issue: 0,
        register: empty,
    }];
    assert!(collect_checks(&slots).is_empty());
    let files = demo_repo();
    let repo = RepoView {
        spec: "acme/demo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let map = build_map(&repo, &[]).unwrap();
    assert!(map.call_sites().is_empty());
    assert_eq!(run_checks(&map, &repo, &[]), AiCheckReport::default());
}

#[test]
fn check_order_never_changes_the_report() {
    let files = demo_repo();
    let repo = RepoView {
        spec: "acme/demo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let extractors = collect_extractors(&[ExtractorSlot {
        file: "demo_slot",
        issue: 0,
        register: demo_slot::register_extractor,
    }]);
    let map = build_map(&repo, &extractors).unwrap();
    let one = run_checks(
        &map,
        &repo,
        &[
            Box::new(demo_slot::DemoCheck),
            Box::new(demo_slot::DemoCheck),
        ],
    );
    let reversed_files: Vec<(String, String)> = files.iter().rev().cloned().collect();
    let reversed_repo = RepoView {
        spec: "acme/demo",
        files: &reversed_files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let other_map = build_map(&reversed_repo, &extractors).unwrap();
    assert_eq!(map, other_map, "file order must not change the map");
    let two = run_checks(
        &other_map,
        &reversed_repo,
        &[
            Box::new(demo_slot::DemoCheck),
            Box::new(demo_slot::DemoCheck),
        ],
    );
    assert_eq!(one, two);
}

/// Something an extractor does to the built map while enriching.
type MapEdit = fn(&mut AiInventory);

/// An extractor that finds one store, then runs its edit on the built map while enriching.
struct Misbehaving(MapEdit);

impl AiExtractor for Misbehaving {
    fn locate(&self, _repo: &RepoView<'_>, found: &mut Found) {
        let at = Location {
            file: RepoPath::new("src/chat.js").unwrap(),
            line: 1,
            column: 1,
            scope: Scope::Module,
        };
        found
            .vector_stores
            .push(VectorStore::new(at, "acme-vectors"));
    }

    fn enrich(&self, _repo: &RepoView<'_>, map: &mut AiInventory) {
        (self.0)(map)
    }
}

/// `enrich` gets the entries as a mutable slice, so the type alone cannot stop an extractor
/// replacing or reordering them. `build_map` checks, because the ids are the key a later
/// inspection matches on.
#[test]
fn an_extractor_that_replaces_or_reorders_entries_while_enriching_is_refused() {
    let files = demo_repo();
    let repo = RepoView {
        spec: "acme/demo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let cases: [(&str, MapEdit); 3] = [
        ("replaced a call site", |map| {
            let at = map.call_sites()[0].location().clone();
            map.call_sites_mut()[0] = CallSite::new(at, Language::JavaScript, "acme-ai");
        }),
        ("swapped two call sites", |map| {
            map.call_sites_mut().swap(0, 1)
        }),
        ("replaced a store", |map| {
            let at = map.vector_stores()[0].location().clone();
            map.vector_stores_mut()[0] = VectorStore::new(at, "acme-vectors");
        }),
    ];
    for (what, act) in cases {
        let extractors: Vec<Box<dyn AiExtractor>> = vec![
            Box::new(demo_slot::DemoExtractor),
            Box::new(Misbehaving(act)),
        ];
        let result = build_map(&repo, &extractors);
        assert_eq!(
            result.err(),
            Some(MapBuildError::EntriesChanged { extractor: 1 }),
            "{what} must be refused"
        );
    }

    let fills_only: Vec<Box<dyn AiExtractor>> = vec![
        Box::new(demo_slot::DemoExtractor),
        Box::new(Misbehaving(|map| {
            for site in map.call_sites_mut() {
                site.library = "acme-ai-2".into();
            }
        })),
    ];
    let map = build_map(&repo, &fills_only).expect("filling sections is allowed");
    assert!(map.call_sites().iter().all(|s| s.library == "acme-ai-2"));
}

/// The `.rs` files of one slot folder, without `mod.rs`.
fn slot_files(folder: &str) -> BTreeSet<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/ai_app")
        .join(folder);
    std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.strip_suffix(".rs")
                .filter(|stem| *stem != "mod")
                .map(str::to_string)
        })
        .collect()
}

#[test]
fn every_slot_file_has_a_slot_and_every_slot_has_a_file() {
    let check_slots: BTreeSet<String> = CHECK_SLOTS.iter().map(|s| s.file.to_string()).collect();
    assert_eq!(
        check_slots.len(),
        CHECK_SLOTS.len(),
        "a check slot is listed twice"
    );
    assert_eq!(slot_files("checks"), check_slots);

    let extractor_slots: BTreeSet<String> =
        EXTRACTOR_SLOTS.iter().map(|s| s.file.to_string()).collect();
    assert_eq!(
        extractor_slots.len(),
        EXTRACTOR_SLOTS.len(),
        "an extractor slot is listed twice"
    );
    assert_eq!(slot_files("extractors"), extractor_slots);

    let issues: BTreeSet<u32> = CHECK_SLOTS
        .iter()
        .map(|s| s.issue)
        .chain(EXTRACTOR_SLOTS.iter().map(|s| s.issue))
        .collect();
    assert_eq!(issues.len(), CHECK_SLOTS.len() + EXTRACTOR_SLOTS.len());
    assert_eq!(
        EXTRACTOR_SLOTS[0].file, "call_sites",
        "call sites run first"
    );
}

#[test]
fn the_shipped_slots_load_without_panicking() {
    let files = demo_repo();
    let repo = RepoView {
        spec: "acme/demo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let map = build_map(&repo, &registered_extractors()).unwrap();
    let _ = run_checks(&map, &repo, &registered_checks());
}
