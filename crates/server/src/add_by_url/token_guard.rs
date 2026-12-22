//! The GitHub token, held so that it cannot be printed by accident, and the scrub that removes
//! it from any text before the text is shown, logged or returned.
//!
//! How the token reaches GitHub is in `clone.rs`: in memory, as the answer to GitHub's request
//! for credentials. It is never part of a URL, an argument, an environment variable or a file.
//! This module is the second line: whatever text an error or a log line is made of is passed
//! through [`scrub`] first, so a token that did leak into a library's message still never leaves
//! the process.

use base64::Engine as _;

/// The token. `Debug` prints a fixed placeholder; there is no `Display`.
#[derive(Clone)]
pub struct Token(String);

impl Token {
    /// `None` for an empty or blank token (a saved-but-empty value counts as no token).
    pub fn new(value: &str) -> Option<Self> {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| Self(trimmed.to_string()))
    }

    /// The secret itself, for the one place that hands it to git.
    pub(super) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token([hidden])")
    }
}

/// The forms the token can take inside text: itself, percent-encoded, and the base64 of the
/// `user:token` pair an `Authorization: Basic` header carries.
fn forms(token: &str) -> Vec<String> {
    let engine = base64::engine::general_purpose::STANDARD;
    let mut forms = vec![
        token.to_string(),
        percent_encode(token),
        engine.encode(format!("x-access-token:{token}")),
        engine.encode(format!(":{token}")),
        engine.encode(token),
    ];
    forms.retain(|form| !form.is_empty());
    forms.sort();
    forms.dedup();
    // Longest first, so a form that contains a shorter one is masked whole.
    forms.sort_by_key(|form| std::cmp::Reverse(form.len()));
    forms
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `text` with the token (in every form it can take) and anything shaped like a secret masked.
pub fn scrub(text: &str, token: Option<&Token>) -> String {
    let mut out = text.to_string();
    if let Some(token) = token {
        for form in forms(token.expose()) {
            out = out.replace(&form, "[token]");
        }
    }
    camerata_secrets::redact_str(&out).into_owned()
}

/// Whether `bytes` holds the token in any form (used to search what a clone left on disk).
pub fn contains_token(bytes: &[u8], token: &Token) -> bool {
    let text = String::from_utf8_lossy(bytes);
    forms(token.expose())
        .iter()
        .any(|form| text.contains(form.as_str()))
}
