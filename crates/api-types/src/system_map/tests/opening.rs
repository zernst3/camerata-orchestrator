//! Whatever is saved, the inspection opens and nothing is lost.

use super::*;

/// A saved inspection with this map and this review, opened and saved again.
fn opened(map: Value, review: Value) -> (Inspection, Value) {
    let saved = json!({ "repos": [REPO], "system_map": map, "architecture_review": review });
    let read: Inspection = serde_json::from_value(saved.clone()).expect("the inspection opens");
    assert_eq!(read.repos, [REPO]);
    let again = serde_json::to_value(&read).unwrap();
    assert_eq!(again, saved, "nothing is lost");
    let text = serde_json::to_string(&read).unwrap();
    assert_eq!(serde_json::from_str::<Inspection>(&text).unwrap(), read);
    (read, again)
}

fn newer(saved: impl Serialize, change: impl Fn(&mut Value)) -> Value {
    let mut saved = serde_json::to_value(saved).unwrap();
    saved["schema_version"] = json!(2);
    change(&mut saved);
    saved
}

#[test]
fn a_newer_map_that_cannot_be_read_opens_as_one_that_says_so() {
    let changes: [fn(&mut Value); 7] = [
        // A field gets another name.
        |m| m["links"][0] = json!({ "from": "a", "to": "b", "kind": "calls", "place": 1 }),
        |m| m["parts"][0]["at"] = Value::Null,
        // A line becomes a range.
        |m| m["parts"][0]["at"]["line"] = json!([4, 9]),
        // A word becomes an object.
        |m| m["links"][0]["kind"] = json!({ "verb": "calls", "how": "http" }),
        |m| m["services"] = json!({ "web": {} }),
        |m| m["id_version"] = json!("2.1"),
        // A number that does not fit is a newer version too.
        |m| m["schema_version"] = json!(u64::MAX),
    ];
    for (i, change) in changes.iter().enumerate() {
        let (read, _) = opened(newer(shop(), change), Value::Null);
        let map = read.system_map.expect("there is a map");
        assert!(map.is_from_a_newer_build(), "{i}");
        let said: Vec<_> = map.not_determined.iter().map(|n| &n.reason).collect();
        assert!(said.contains(&&NotDeterminedReason::NewerVersion), "{i}");
        assert!(map.parts.is_empty() && map.links.is_empty(), "{i}");
    }
}

#[test]
fn a_newer_map_that_can_be_read_shows_its_parts_and_keeps_what_is_not_known() {
    let saved = newer(shop(), |m| {
        m["caches"] = json!(["redis"]);
        m["parts"][0]["owner"] = json!("team");
    });
    let (read, again) = opened(saved, Value::Null);
    assert_eq!(read.system_map.expect("there is a map").parts, shop().parts);
    assert_eq!(again["system_map"]["caches"], json!(["redis"]));
}

#[test]
fn a_newer_review_opens_and_is_never_read_as_whole() {
    let readable = newer(review(), |r| r["flows"][0]["answers"] = json!(["yes"]));
    let unreadable = newer(review(), |r| r["flows"][0]["steps"] = json!("all"));
    for (saved, flows) in [(readable, 1), (unreadable, 0)] {
        let (read, _) = opened(Value::Null, saved);
        let review = read.architecture_review.expect("there is a review");
        assert!(review.is_from_a_newer_build());
        assert_eq!(review.flows.len(), flows);
        let last = review.not_followed.last().expect("it is said");
        assert_eq!(last.reason, NotFollowedReason::NewerVersion);
    }
}

#[test]
fn a_damaged_map_or_review_does_not_close_the_inspection() {
    let mut no_line = serde_json::to_value(shop()).unwrap();
    no_line["parts"][0]["at"] = json!({ "path": "a.ts" });
    let mut no_steps = serde_json::to_value(review()).unwrap();
    no_steps["flows"][0]["steps"] = json!(7);
    let damaged = [
        (no_line, no_steps),
        (json!({}), json!({})),
        (json!([]), json!("x")),
        (
            json!({ "schema_version": -1 }),
            json!({ "schema_version": "1" }),
        ),
    ];
    for (map, review) in damaged {
        let (read, _) = opened(map, review);
        let map = read.system_map.expect("there is a map");
        assert_eq!(map.not_determined.len(), 1);
        assert_eq!(
            map.not_determined[0].reason,
            NotDeterminedReason::MapNotRead
        );
        let review = read.architecture_review.expect("there is a review");
        assert_eq!(review.not_followed.len(), 1);
        assert_eq!(
            review.not_followed[0].reason,
            NotFollowedReason::ReviewNotRead
        );
    }
}

#[test]
fn a_kind_the_map_did_not_look_for_is_never_read_as_absent() {
    // As a build saved it that did not know outside services and messages yet.
    let mut saved = serde_json::to_value(shop()).unwrap();
    saved["looked_for"] = json!({
        "parts": ["screen", "endpoint", "job", "store", "bucket"],
        "links": ["calls", "reads", "writes"]
    });
    let read: SystemMap = serde_json::from_value(saved).unwrap();
    let missing = |map: &SystemMap| -> Vec<String> {
        let of = |n: &&NotDetermined| n.reason == NotDeterminedReason::NotLookedFor;
        let entries = map.not_determined.iter().filter(of);
        entries
            .map(|n| {
                let part = n.part_kind.as_ref().map(ToString::to_string);
                part.or(n.link_kind.as_ref().map(ToString::to_string))
                    .unwrap_or_default()
            })
            .collect()
    };
    assert_eq!(
        missing(&read),
        ["sends", "handles", "message", "outside_service"]
    );
    // Said once, however often it is saved and read.
    let again: SystemMap = serde_json::from_value(serde_json::to_value(&read).unwrap()).unwrap();
    assert_eq!(again, read);
    // A map of this build looked for everything it knows, unless it says otherwise.
    assert!(missing(&shop()).is_empty());
    let only = LookedFor {
        parts: vec![PartKind::Store],
        links: LinkKind::KNOWN.to_vec(),
    };
    assert_eq!(missing(&shop().looking_only_for(only)).len(), 6);
}

#[test]
fn a_review_from_before_something_was_looked_at_says_so() {
    let mut saved = serde_json::to_value(review()).unwrap();
    saved["schema_version"] = json!(REVIEW_COMPLETE_SINCE - 1);
    let read: ArchitectureReview = serde_json::from_value(saved).unwrap();
    let last = read.not_followed.last().expect("it is said");
    assert_eq!(last.reason, NotFollowedReason::OlderVersion);
    assert_eq!(read.flows, review().flows);
}
