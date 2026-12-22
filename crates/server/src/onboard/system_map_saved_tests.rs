//! How a saved inspection carries the system map and the architecture review (#1674).

use serde_json::{json, Value};

use super::ScanReport;
use camerata_api_types::system_map::{ArchitectureReview, SystemMap};

#[test]
fn an_inspection_from_before_the_map_opens_with_none_and_is_saved_as_it_was() {
    let report = ScanReport::gated(&["acme/shop".to_string()]);
    let saved = serde_json::to_value(&report).expect("a report is saved");
    let keys = saved.as_object().expect("a report is an object");
    assert!(!keys.contains_key("system_map"));
    assert!(!keys.contains_key("architecture_review"));
    let read: ScanReport = serde_json::from_value(saved.clone()).expect("it opens");
    assert_eq!(read.system_map, None);
    assert_eq!(read.architecture_review, None);
    assert_eq!(serde_json::to_value(&read).expect("saved again"), saved);
}

#[test]
fn an_empty_map_and_an_empty_review_stay_apart_from_none() {
    let mut report = ScanReport::gated(&["acme/shop".to_string()]);
    let map = SystemMap::new(vec![], vec![], vec![], vec![]).expect("an empty map holds");
    report.system_map = Some(map.clone());
    report.architecture_review = Some(ArchitectureReview::default());
    let saved = serde_json::to_string(&report).expect("a report is saved");
    let read: ScanReport = serde_json::from_str(&saved).expect("it opens");
    assert_eq!(read.system_map, Some(map));
    assert_eq!(
        read.architecture_review,
        Some(ArchitectureReview::default())
    );
}

/// A saved map or review that this build cannot read must never close the inspection around it.
#[test]
fn an_inspection_with_a_map_and_a_review_from_a_newer_build_opens_and_is_saved_as_it_was() {
    let report = ScanReport::gated(&["acme/shop".to_string()]);
    let part = |at: Value| json!({ "id": "store-1", "kind": "store", "name": "orders", "repository": "acme/shop", "at": at });
    let link = |kind: Value, place: &str| json!({ "from": "store-1", "to": "store-1", "kind": kind, "certainty": "exact", place: { "path": "a.ts", "line": 1 } });
    let maps = [
        json!({ "schema_version": 2, "links": [link(json!("calls"), "place")] }),
        json!({ "schema_version": 2, "parts": [part(Value::Null)] }),
        json!({ "schema_version": 2, "parts": [part(json!({ "path": "a.ts", "line": [1, 2] }))] }),
        json!({ "schema_version": 2, "links": [link(json!({ "verb": "calls" }), "at")] }),
    ];
    for map in maps {
        let mut saved = serde_json::to_value(&report).expect("a report is saved");
        saved["system_map"] = map;
        saved["architecture_review"] = json!({ "schema_version": 2, "flows": "in another form" });
        let read: ScanReport = serde_json::from_value(saved.clone()).expect("it opens");
        assert_eq!(read.repos, report.repos);
        let map = read.system_map.as_ref().expect("there is a map");
        assert!(map.is_from_a_newer_build() && map.not_determined_total() > 0);
        let review = read
            .architecture_review
            .as_ref()
            .expect("there is a review");
        assert!(review.is_from_a_newer_build() && !review.not_followed.is_empty());
        assert_eq!(serde_json::to_value(&read).expect("saved again"), saved);
    }
}
