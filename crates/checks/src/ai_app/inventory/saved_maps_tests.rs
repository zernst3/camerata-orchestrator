//! Maps written by earlier builds still load (#835). The PO's condition on PR 1020: once the map
//! is wired in, a saved schema version 3 map must still read. The saved map is the sample app's
//! map as the version 3 build wrote it (`tests/fixtures/ai-map/`, generated, never edited).

use super::*;
use crate::ai_app::sample_tests::sample_files;
use crate::arch_checker::RepoView;
use crate::model_calls::{model_call_inventory, AiAppDomain};

fn saved_v3() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ai-map/schema-v3-acme-ai-sample.json");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn a_saved_schema_version_3_map_still_loads() {
    let text = saved_v3();
    let map = AiInventory::from_json(&text)
        .unwrap_or_else(|e| panic!("a saved version 3 map must load: {e}"));
    assert_eq!(
        map.schema_version(),
        3,
        "the map keeps the version it was written with"
    );
    assert_eq!(map.identity_version(), IDENTITY_VERSION);
    assert_eq!(map.call_sites().len(), 29);
    assert!(
        map.unread().is_empty(),
        "a map written before the unread list existed reads as having no unread file"
    );
    assert_eq!(
        map.coverage(),
        &Coverage::NotStated,
        "a map written before the coverage statement existed says nothing about what it did not \
         read, never that everything was read (#1132)"
    );
    let reread = AiInventory::from_json(&map.to_json().unwrap()).unwrap();
    assert_eq!(reread, map, "it writes back and reads again unchanged");
}

/// A saved map is only useful if its ids still name the same calls: every call site of the
/// saved version 3 map has the same id, in the same file and scope, in the map this build makes
/// of the same app (the monthly diff, #731, matches on these ids). Lines may move (the sample app
/// gained its no-entry twins since); an id never holds a line.
#[test]
fn a_saved_schema_version_3_maps_ids_match_this_builds_map() {
    let saved = AiInventory::from_json(&saved_v3()).unwrap();
    let files = sample_files();
    let repo = RepoView {
        spec: "acme/acme-ai-sample",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let now = model_call_inventory(&repo, AiAppDomain::Armed).unwrap().map;
    assert!(saved.ids_comparable_with(&now));
    for old in saved.call_sites() {
        let same = now.call_site(old.id()).unwrap_or_else(|| {
            panic!(
                "{} ({}:{}) is not in this build's map",
                old.id(),
                old.location().file,
                old.location().line
            )
        });
        assert_eq!(same.location().file, old.location().file, "{}", old.id());
        assert_eq!(same.location().scope, old.location().scope, "{}", old.id());
        assert_eq!(same.library, old.library, "{}", old.id());
    }
}

/// A map this build writes always carries the unread key, empty or not.
#[test]
fn a_new_map_writes_its_unread_list_even_when_empty() {
    let map = AiInventory::build(Found::default());
    let value: serde_json::Value = serde_json::from_str(&map.to_json().unwrap()).unwrap();
    assert_eq!(value["unread"], serde_json::json!([]));
    assert_eq!(value["schema_version"], SCHEMA_VERSION);
}

/// The owner's ruling on PR 1044: the unread list reads as "every file was read" when it is
/// missing, so a build from before it (schema version 4) would read a map with unread files as
/// complete. The list bumped the schema to 5, and a reader pinned to version 4 refuses the map.
/// #459 and #460 moved it to 6, which `stores_status_tests.rs` pins.
#[test]
fn a_version_4_reader_refuses_a_map_this_build_writes() {
    const { assert!(SCHEMA_VERSION >= 5, "the unread list is version 5 (#835)") };
    let map = AiInventory::build(Found {
        unread: vec![UnreadFile {
            file: "src/deep.ts".to_string(),
            reason: Reason::new("acme test reason").unwrap(),
        }],
        ..Found::default()
    });
    let json = map.to_json().unwrap();

    let wire: AiInventoryWire = serde_json::from_str(&json).unwrap();
    assert_eq!(
        read_wire(wire, 4).unwrap_err(),
        MapReadError::NewerSchema {
            found: SCHEMA_VERSION,
            known: 4
        },
        "a version 4 reader must refuse a map that may list unread files"
    );

    let read = AiInventory::from_json(&json).expect("this build reads its own map");
    assert_eq!(read.unread(), map.unread());
}

/// Owner ruling on #1132: the coverage statement is inside the map, and adding it bumped the
/// schema to 7. An older reader drops a key it does not know, so a version 6 reader would read a
/// map that states what it did not read as one that says nothing. It refuses the map instead.
#[test]
fn a_version_6_reader_refuses_a_map_this_build_writes() {
    assert_eq!(
        SCHEMA_VERSION, 7,
        "the coverage statement is version 7 (#1132)"
    );
    let map = AiInventory::build(Found::default()).with_coverage(MapCoverage {
        not_read: vec![NotReadKind {
            kind: ".vue".to_string(),
            files: 1,
        }],
        walk_skipped_files: 0,
    });
    let json = map.to_json().unwrap();

    let wire: AiInventoryWire = serde_json::from_str(&json).unwrap();
    assert_eq!(
        read_wire(wire, 6).unwrap_err(),
        MapReadError::NewerSchema { found: 7, known: 6 },
        "a version 6 reader must refuse a map that carries a coverage statement"
    );

    let read = AiInventory::from_json(&json).expect("this build reads its own map");
    assert_eq!(read.coverage(), map.coverage());
}

/// A version 6 map has no `coverage` key. It still loads, and says nothing about what it did not
/// read: never that everything was read.
#[test]
fn a_version_6_map_loads_with_coverage_not_stated() {
    let map = AiInventory::build(Found::default());
    let mut value: serde_json::Value = serde_json::from_str(&map.to_json().unwrap()).unwrap();
    let object = value.as_object_mut().unwrap();
    object.insert("schema_version".to_string(), serde_json::json!(6));
    assert!(
        object.remove("coverage").is_some(),
        "this build writes the key"
    );

    let read = AiInventory::from_json(&value.to_string()).expect("a version 6 map still loads");
    assert_eq!(
        read.schema_version(),
        6,
        "it keeps the version it was written with"
    );
    assert_eq!(read.coverage(), &Coverage::NotStated);
    assert!(
        read.coverage()
            .statement()
            .contains("does not mean no call was made"),
        "{}",
        read.coverage().statement()
    );
}
