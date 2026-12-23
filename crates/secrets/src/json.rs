//! JSON-tree helpers: redact every string, and find every secret in every string. Both walk the
//! WHOLE tree (values and object keys), never a field list, so a field added tomorrow is covered.

use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::detect::{detect_client_secrets, detect_secrets, SecretMatch};
use crate::redact::{redact, redact_str};

/// Redact every string value (and object key) in a JSON tree in place; returns the number of
/// replaced matches.
pub fn redact_json_values(value: &mut Value) -> usize {
    match value {
        Value::String(text) => {
            let redacted = redact(text);
            let count = redacted.redactions.len();
            if count > 0 {
                *text = redacted.text;
            }
            count
        }
        Value::Array(items) => items.iter_mut().map(redact_json_values).sum(),
        Value::Object(map) => redact_object(map),
        Value::Null | Value::Bool(_) | Value::Number(_) => 0,
    }
}

fn redact_object(map: &mut Map<String, Value>) -> usize {
    let mut count = 0;
    let key_needs_redaction = map.keys().any(|key| !detect_secrets(key).is_empty());
    if key_needs_redaction {
        let entries = std::mem::take(map);
        for (key, mut value) in entries {
            count += redact_json_values(&mut value);
            let new_key = redact_str(&key).into_owned();
            if new_key != key {
                count += 1;
            }
            map.insert(new_key, value);
        }
    } else {
        for value in map.values_mut() {
            count += redact_json_values(value);
        }
    }
    count
}

/// A path segment for an object key. A key that is itself a secret is never echoed.
fn key_segment(key: &str) -> String {
    if detect_client_secrets(key).is_empty() {
        key.to_string()
    } else {
        "<redacted key>".to_string()
    }
}

/// Walk every string in a JSON tree and report non-twin matches with a JSON-pointer-style path
/// (`findings[0].also_locations[1].snippet`; the root is `$`). The release gate's JSON check.
pub fn find_secrets_in_json(value: &Value) -> Vec<(String, SecretMatch)> {
    let mut found = Vec::new();
    walk(
        value,
        "$",
        &mut Keys::new(detect_secrets),
        &mut |path, _text, m| {
            found.push((path.to_string(), m));
        },
    );
    found
}

/// One secret found in a JSON tree, in REDACTED form: where it is, which shape, and what it
/// looks like once redacted. Never the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonHit {
    pub path: String,
    pub shape: crate::SecretShape,
    /// Why the match is not an ordinary secret, when it is a published documentation key.
    pub twin: Option<crate::Twin>,
    pub form: String,
}

/// [`find_secrets_in_json`] for a CLIENT-bound document (the export release gate): also finds a
/// published documentation key left unmasked ([`detect_client_secrets`]). Each match is already
/// rendered to its redacted form, so a caller building a message never has to hold the matched
/// text.
pub fn find_secret_hits_in_json(value: &Value) -> Vec<JsonHit> {
    let mut hits = Vec::new();
    walk(
        value,
        "$",
        &mut Keys::new(detect_client_secrets),
        &mut |path, text, m| {
            hits.push(JsonHit {
                path: path.to_string(),
                shape: m.shape,
                twin: m.twin.clone(),
                form: m.redacted_form(text),
            });
        },
    );
    hits
}

type Detector = fn(&str) -> Vec<SecretMatch>;

/// The detector of a walk, and the object keys it found nothing in. The rows of a document repeat
/// the same few keys, so each key is searched once and not once per row.
struct Keys {
    detect: Detector,
    clean: HashSet<String>,
}

impl Keys {
    fn new(detect: Detector) -> Self {
        Self {
            detect,
            clean: HashSet::new(),
        }
    }

    /// The segment and the matches of `key`; a clean key is its own segment.
    fn read(&mut self, key: &str) -> (String, Vec<SecretMatch>) {
        if self.clean.contains(key) {
            return (key.to_string(), Vec::new());
        }
        let segment = key_segment(key);
        let matches = (self.detect)(key);
        if matches.is_empty() && segment == key {
            self.clean.insert(key.to_string());
        }
        (segment, matches)
    }
}

fn walk(
    value: &Value,
    path: &str,
    keys: &mut Keys,
    found: &mut dyn FnMut(&str, &str, SecretMatch),
) {
    match value {
        Value::String(text) => {
            for m in (keys.detect)(text) {
                found(path, text, m);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                walk(item, &format!("{path}[{index}]"), keys, found);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                let (segment, matches) = keys.read(key);
                let child = if path == "$" {
                    segment
                } else {
                    format!("{path}.{segment}")
                };
                for m in matches {
                    found(&child, key, m);
                }
                walk(item, &child, keys, found);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}
