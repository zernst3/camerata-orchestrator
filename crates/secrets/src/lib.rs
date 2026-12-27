//! The ONE secret-shape detector and redactor.
//!
//! The governing law (docs/design/2026-10-23_secret-redaction-and-release-gate.md): a value that
//! matches a secret shape never appears in full in anything a client receives, and never reaches a
//! model when we can avoid it. This leaf crate owns the shapes ([`SecretShape`]), the safe twins
//! that stay readable ([`Twin`]), the redacted form (`prefix…tail (N chars)`), and the JSON-tree
//! walkers the release gate uses. It depends on no other camerata crate, so the gateway SEC arms,
//! the scan floor, the chat scrubber, the clone judge and the export release gate all share it.
//!
//! Source rule: no secret-shaped literal appears in this crate. Test values are built at runtime
//! (see [`fixtures`]); published documentation keys are stored as digests ([`published`]).

#![forbid(unsafe_code)]

mod detect;
mod firebase;
pub mod fixtures;
mod json;
mod key_material;
pub mod key_values;
pub mod model_input;
mod own_name;
pub mod published;
mod redact;
mod shapes;
mod state_path;
mod twins;

pub use detect::{
    detect_all, detect_client_secrets, detect_for_rule, detect_for_rule_in_file, detect_secrets,
    detect_shapes, first_secret, is_key_body_line, match_lines, match_lines_for_rule,
    match_lines_for_rule_in_file, SecretMatch,
};
pub use json::{find_secret_hits_in_json, find_secrets_in_json, redact_json_values, JsonHit};
pub use key_values::{KeyValueHit, KeyValueSet, KeyValueSetError, ValueForm, ValueOrigin};
pub use redact::{
    has_real_redaction_marker, is_published_example_mask, redact, redact_for_client,
    redact_fragment, redact_fragment_for_client, redact_str, redact_str_for_client, Redacted,
    Redaction,
};
pub use shapes::{is_supabase_dsn, shapes_for_rule, SecretShape, URL_SECRET_PARAMS};
pub use twins::{Twin, PLACEHOLDER_WORDS};

#[cfg(test)]
mod tests;
