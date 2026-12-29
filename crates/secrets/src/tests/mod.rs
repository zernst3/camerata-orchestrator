//! Unit tests for the detector and redactor (spec section 8.1). Every secret value is built at
//! runtime by [`crate::fixtures`]; this crate's source contains no secret-shaped literal.

mod client_masking;
mod client_twins;
mod client_twins_r1;
mod code_places;
mod detection;
mod detector_edges;
mod false_alarms;
mod firebase_spans;
mod host_and_model;
mod json_walk;
mod key_material;
mod key_material_round2;
mod key_values;
mod model_input;
mod own_name;
mod prose_credentials;
mod redaction;
mod rules;
mod source_hygiene;
mod state_paths;
mod twin_boundaries;
mod twins;
mod vendors;

use crate::{detect_all, SecretMatch, SecretShape};

/// The single match in `text`, panicking with the shape list (never the text) otherwise.
fn only_match(text: &str) -> SecretMatch {
    let mut matches = detect_all(text);
    assert_eq!(
        matches.len(),
        1,
        "expected exactly one match, found shapes {:?}",
        matches.iter().map(|m| m.shape).collect::<Vec<_>>()
    );
    matches.remove(0)
}

/// The last four chars of `value`.
fn tail(value: &str) -> String {
    value
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

fn count(value: &str) -> usize {
    value.chars().count()
}

fn all_shapes() -> &'static [SecretShape] {
    SecretShape::ALL
}
