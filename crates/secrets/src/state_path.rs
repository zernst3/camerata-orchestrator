//! The `key` of a Terraform state backend names the state file in its bucket, such as
//! `client-portal/production.tfstate`, and opens nothing. The named-literal shape reads the word
//! `key` in front of a long text, so the path was hidden.
//!
//! A value is taken for such a path only when nothing in it reads as a random text and one of two
//! things shows what it is: it ends in `.tfstate`, or it is the `key` of a block that holds the
//! settings of a state backend.

use crate::firebase::TwinContext;
use crate::own_name::looks_like_a_key;
use crate::twins::is_name_word;

/// What a Terraform state file is called.
const STATE_ENDING: &str = ".tfstate";

/// How a line opens a block with the settings of a state backend: Terraform's own, the one that
/// reads another project's state, and Terragrunt's.
const BACKEND_BLOCKS: &[&str] = &[
    "backend \"",
    "data \"terraform_remote_state\"",
    "remote_state ",
];

/// The settings of a backend stand in an argument of this name inside the last two.
const SETTINGS_ARGUMENT: &str = "config";

/// Whether `value` is the path of a Terraform state file. The caller has checked that the name in
/// `before_value` is not a credential's.
pub(crate) fn is_state_path(value: &str, before_value: &str, context: &TwinContext<'_>) -> bool {
    // Between the name and its value stands one `=` (or `:`), so no second field is skipped.
    let assignments = before_value.matches(['=', ':']).count();
    if assignments != 1 || looks_like_a_key(value) {
        return false;
    }
    let file = value.strip_suffix(STATE_ENDING);
    let is_named_state = file.is_some_and(|file| !file.is_empty());
    is_named_state
        || (is_the_bare_name(before_value)
            && has_the_parts_of_a_path(value)
            && stands_in_a_backend_block(&context.window[..context.at]))
}

/// `key = "`, `"key": "`.
fn is_the_bare_name(before_value: &str) -> bool {
    before_value
        .split(['=', ':'])
        .next()
        .is_some_and(|name| name.trim().trim_matches(['"', '\'']) == "key")
}

/// Words with separators between them, a folder among them.
fn has_the_parts_of_a_path(value: &str) -> bool {
    value.contains('/')
        && value
            .split(['/', '_', '-', '.'])
            .all(|part| part.is_empty() || is_name_word(part))
}

/// Whether the innermost block that is still open at the end of `text` holds the settings of a
/// state backend.
fn stands_in_a_backend_block(text: &str) -> bool {
    let mut closed = 0usize;
    for (at, c) in text.char_indices().rev() {
        match c {
            '}' => closed += 1,
            '{' if closed > 0 => closed -= 1,
            '{' => {
                let opener = text[..at].rsplit(['\n', '{', '}']).next().unwrap_or("");
                let opener = opener.trim();
                if BACKEND_BLOCKS
                    .iter()
                    .any(|start| format!("{opener} ").starts_with(start))
                {
                    return true;
                }
                let is_settings = opener
                    .trim_end_matches('=')
                    .trim_end()
                    .eq(SETTINGS_ARGUMENT);
                if !is_settings {
                    return false;
                }
            }
            _ => {}
        }
    }
    false
}
