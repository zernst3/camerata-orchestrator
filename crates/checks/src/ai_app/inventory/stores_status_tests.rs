//! Saved map version 6 (#460): the store list says whether it was extracted, and a tool says
//! what kind it is. A map from before version 6 never reads as "no stores".

use super::*;

/// `map` as JSON with `field` removed and the schema version set to `version`.
fn written_before(map: &AiInventory, field: &str, version: u32) -> String {
    let mut value: serde_json::Value = serde_json::from_str(&map.to_json().unwrap()).unwrap();
    let object = value.as_object_mut().unwrap();
    object.remove(field);
    object.insert("schema_version".into(), serde_json::json!(version));
    serde_json::to_string(&value).unwrap()
}

#[test]
fn the_schema_version_is_7() {
    // 6 was #459 and #460; 7 is the coverage statement (#1132, `saved_maps_tests.rs`).
    assert_eq!(SCHEMA_VERSION, 7);
    assert_eq!(AiInventory::build(Found::default()).schema_version(), 7);
}

#[test]
fn a_new_map_starts_with_its_stores_not_extracted() {
    let map = AiInventory::build(Found::default());
    match map.vector_stores_status() {
        Completeness::NotDetermined { reason } => assert_eq!(reason.as_str(), NOT_EXTRACTED),
        Completeness::Complete => panic!("a map nobody scanned claims a whole store list"),
    }
}

#[test]
fn a_map_from_before_version_6_reads_its_stores_as_not_extracted() {
    let mut map = AiInventory::build(Found::default());
    map.set_vector_stores_status(Completeness::Complete);
    let old = written_before(&map, "vector_stores_status", 5);
    let back = AiInventory::from_json(&old).unwrap();
    assert!(back.vector_stores().is_empty());
    assert!(
        matches!(back.vector_stores_status(), Completeness::NotDetermined { reason } if reason.as_str() == NOT_EXTRACTED),
        "{:?}",
        back.vector_stores_status()
    );
}

#[test]
fn twin_a_version_6_map_keeps_its_status() {
    let mut map = AiInventory::build(Found::default());
    map.set_vector_stores_status(Completeness::Complete);
    let back = AiInventory::from_json(&map.to_json().unwrap()).unwrap();
    assert_eq!(back.vector_stores_status(), &Completeness::Complete);
    assert_eq!(back, map);
}
