//! The JSON-tree walkers: every string, not a field list.

use serde_json::json;

use crate::fixtures::planted;
use crate::{find_secrets_in_json, redact_json_values, SecretShape};

#[test]
fn finds_a_secret_in_a_field_nobody_listed_with_its_path() {
    let key = planted(SecretShape::SupabaseSecretKey).value;
    let value = json!({
        "findings": [
            {"snippet": "clean"},
            {"also_locations": [{"snippet": "clean"}, {"snippet": format!("KEY={key}")}]},
        ],
        "a_field_added_tomorrow": {"nested": [format!("x {key} y")]},
    });
    let found = find_secrets_in_json(&value);
    // Object key order depends on whether serde_json's `preserve_order` feature is unified in by
    // another crate of the build, so compare as a sorted set.
    let mut paths: Vec<&str> = found.iter().map(|(path, _)| path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        vec![
            "a_field_added_tomorrow.nested[0]",
            "findings[1].also_locations[1].snippet",
        ]
    );
}

#[test]
fn a_root_string_is_reported_at_the_root_path() {
    let key = planted(SecretShape::GitHubToken).value;
    let found = find_secrets_in_json(&json!(key));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "$");
}

#[test]
fn a_secret_used_as_an_object_key_is_found_and_never_echoed_in_the_path() {
    let key = planted(SecretShape::StripeLiveSecretKey).value;
    let mut map = serde_json::Map::new();
    map.insert(key.clone(), json!("value"));
    let found = find_secrets_in_json(&serde_json::Value::Object(map));
    assert_eq!(found.len(), 1);
    assert!(!found[0].0.contains(&key), "the path must not echo the key");
}

#[test]
fn twins_and_numbers_are_ignored() {
    let value = json!({"n": 42, "b": true, "z": null, "k": "sb_secret_your_key_here"});
    assert!(find_secrets_in_json(&value).is_empty());
}

#[test]
fn redact_json_values_rewrites_every_string_and_counts() {
    let a = planted(SecretShape::StripeLiveSecretKey).value;
    let b = planted(SecretShape::SupabaseSecretKey).value;
    let mut value = json!({
        "list": [format!("a {a}"), "clean", {"deep": format!("{b} and {a}")}],
        "number": 7,
    });
    let count = redact_json_values(&mut value);
    assert_eq!(count, 3);
    let text = value.to_string();
    assert!(!text.contains(&a) && !text.contains(&b));
    assert!(text.contains("sk_live_…") && text.contains("sb_secret_…"));
    assert!(find_secrets_in_json(&value).is_empty());
    assert_eq!(redact_json_values(&mut value), 0, "idempotent");
}

#[test]
fn redact_json_values_redacts_object_keys_too() {
    let key = planted(SecretShape::StripeLiveSecretKey).value;
    let mut map = serde_json::Map::new();
    map.insert(key.clone(), json!("v"));
    let mut value = serde_json::Value::Object(map);
    assert_eq!(redact_json_values(&mut value), 1);
    assert!(!value.to_string().contains(&key));
}

#[test]
fn a_secret_key_and_a_secret_value_in_one_object_are_both_counted() {
    let key = planted(SecretShape::StripeLiveSecretKey).value;
    let inner = planted(SecretShape::GitHubToken).value;
    let mut map = serde_json::Map::new();
    map.insert(key.clone(), json!(format!("token {inner}")));
    let mut value = serde_json::Value::Object(map);
    assert_eq!(redact_json_values(&mut value), 2);
    let text = value.to_string();
    assert!(!text.contains(&key) && !text.contains(&inner));
}

#[test]
fn secret_hits_carry_the_path_shape_and_redacted_form_never_the_value() {
    let key = planted(SecretShape::StripeLiveSecretKey).value;
    let value = json!({"findings": [{"snippet": format!("STRIPE={key}")}]});
    let hits = crate::find_secret_hits_in_json(&value);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, "findings[0].snippet");
    assert_eq!(hits[0].shape, SecretShape::StripeLiveSecretKey);
    assert!(
        hits[0].form.starts_with("sk_live_\u{2026}"),
        "{}",
        hits[0].form
    );
    assert!(!hits[0].form.contains(&key));
    assert_eq!(
        SecretShape::StripeLiveSecretKey.display_name(),
        "Stripe live secret key"
    );
}

/// Object keys repeat from row to row, so a clean key is searched once. A key that is itself a
/// secret is still reported at every place it stands, and never echoed in a path.
#[test]
fn a_secret_used_as_a_key_is_found_in_every_row_that_repeats_it() {
    let key = planted(SecretShape::StripeLiveSecretKey).value;
    let mut row = serde_json::Map::new();
    row.insert("title".to_string(), json!("plain"));
    row.insert(key.clone(), json!({ "title": key }));
    let value = json!([row.clone(), { "title": "plain" }, row]);
    for paths in [
        find_secrets_in_json(&value)
            .into_iter()
            .map(|(path, _)| path)
            .collect::<Vec<_>>(),
        crate::find_secret_hits_in_json(&value)
            .into_iter()
            .map(|hit| hit.path)
            .collect(),
    ] {
        assert_eq!(
            paths,
            [
                "$[0].<redacted key>",
                "$[0].<redacted key>.title",
                "$[2].<redacted key>",
                "$[2].<redacted key>.title",
            ]
        );
    }
}
