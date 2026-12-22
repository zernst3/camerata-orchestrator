//! How a saved inspection carries the system map and the architecture review (#1674).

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
