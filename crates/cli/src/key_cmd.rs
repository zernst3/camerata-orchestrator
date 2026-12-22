//! `camerata key check`: does the Anthropic API key an inspection would use work (#575)?
//!
//! The key is the one saved in the app's Settings, with `ANTHROPIC_API_KEY` as the fallback: the
//! one every other command uses. One free call asks Anthropic and the answer is the sentence
//! **Test key** shows in the app. Only a key that works exits 0. The key itself is never printed,
//! and neither is anything Anthropic sent back.

use std::io::Write;

use camerata_server::credentials::{CredentialStore, API_KEY_FIX_HINT};
use camerata_server::key_check::{check_saved_key, KeyCheck, NO_KEY_TO_CHECK};

/// Check the key in `store`, print the answer to `out` and return the exit code: 0 only when the
/// key works.
pub async fn run_key_check(
    store: &dyn CredentialStore,
    out: &mut impl Write,
) -> std::io::Result<i32> {
    let answer = check_saved_key(store).await;
    match answer {
        Some(answer) => writeln!(out, "{}", answer.sentence())?,
        None => writeln!(out, "{NO_KEY_TO_CHECK} {API_KEY_FIX_HINT}")?,
    }
    Ok(i32::from(answer != Some(KeyCheck::Works)))
}
