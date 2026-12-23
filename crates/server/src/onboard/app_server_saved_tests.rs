//! How a saved inspection carries the lists of an app and its server (#1776).

use serde_json::json;

use super::ScanReport;

#[test]
fn an_inspection_without_the_comparison_is_saved_as_before_and_an_older_one_opens() {
    let report = ScanReport::gated(&["acme/web".to_string()]);
    let saved = serde_json::to_value(&report).expect("a report is saved");
    assert!(!saved.as_object().unwrap().contains_key("app_server"));
    let read: ScanReport = serde_json::from_value(saved.clone()).expect("it opens");
    assert_eq!(read.app_server, None);
    assert_eq!(serde_json::to_value(&read).expect("saved again"), saved);
}

/// A list this build cannot read never closes the inspection around it and is never lost.
#[test]
fn an_inspection_with_a_list_from_a_newer_build_opens_and_is_saved_as_it_was() {
    let report = ScanReport::gated(&["acme/web".to_string()]);
    for block in [
        json!({ "format": 2, "streams": [] }),
        json!({ "format": 1, "entries": "in another form" }),
    ] {
        let mut saved = serde_json::to_value(&report).expect("a report is saved");
        saved["app_server"] = json!({ "repos": { "acme/web": block } });
        let read: ScanReport = serde_json::from_value(saved.clone()).expect("it opens");
        assert_eq!(read.repos, report.repos);
        let lists = read.app_server.as_ref().expect("there is a block");
        assert!(lists.repos["acme/web"].problem().is_some());
        assert_eq!(serde_json::to_value(&read).expect("saved again"), saved);
    }
}
