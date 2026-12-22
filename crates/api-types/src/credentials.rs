//! Pure, serde-only credential wire shapes + the known-credential-name constants,
//! relocated here (Phase A of the DTO extraction) from `camerata_server::credentials`,
//! which re-exports every name below so `crate::credentials::X` call sites resolve
//! unchanged.
//!
//! The `CredentialStore` trait, `KeyringCredentialStore`, `MemoryCredentialStore`, and
//! the `resolve` fn all STAY in `camerata_server::credentials` (a later phase relocates
//! them) — they are behavior, not pure data.

use thiserror::Error;

// ── Error ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Error)]
pub enum CredentialError {
    #[error("keychain error: {0}")]
    Keychain(String),
    #[error("credential name '{0}' is not in the known-credential allowlist")]
    UnknownName(String),
}

// ── Known credential names ────────────────────────────────────────────────────

/// OpenRouter API key (model discovery + API driver).
pub const OPENROUTER_API_KEY: &str = "openrouter_api_key";
/// GitHub PAT (issues / PRs / push).  Replaces `CAMERATA_GITHUB_TOKEN` env var,
/// which remains supported as a back-compat fallback.
pub const GITHUB_TOKEN: &str = "github_token";
/// Anthropic API key for the `api` Claude backend.  Read through
/// `camerata_llm::credentials::anthropic_api_key` whenever a client is built (never copied
/// into process env); the `ANTHROPIC_API_KEY` env var is only the fallback.
pub const ANTHROPIC_API_KEY: &str = "anthropic_api_key";

/// Canonical set of all known credential names. Used by the list endpoint and as an
/// allowlist in the set endpoint (rejects arbitrary names).
pub const ALL_CREDENTIALS: &[&str] = &[OPENROUTER_API_KEY, GITHUB_TOKEN, ANTHROPIC_API_KEY];

// ── HTTP request/response shapes ──────────────────────────────────────────────

/// Response item for `GET /api/credentials`.
#[derive(serde::Serialize)]
pub struct CredentialListItem {
    pub name: String,
    pub is_set: bool,
    /// Masked form (first 4 chars + `••••`), or `None` when not set.
    pub masked: Option<String>,
}

/// Body for `POST /api/credentials/:name`.
#[derive(serde::Deserialize)]
pub struct SetCredentialReq {
    pub value: String,
}

/// Response for `POST /api/credentials/:name`.
#[derive(serde::Serialize)]
pub struct SetCredentialResp {
    pub ok: bool,
    pub masked: String,
}

// ── The key check (#575) ──────────────────────────────────────────────────────

/// What one free call to Anthropic said about the saved API key. The app's **Test key**, every
/// app start of a paid inspection, `camerata key check` and `camerata inspect` all answer with
/// one of these four and in these words. It never carries the key or anything the provider sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyCheck {
    /// The provider accepted the key.
    Works,
    /// The provider refused the key itself (401).
    Rejected,
    /// The key is real and may not do this (403).
    NoPermission,
    /// No usable answer: no network, no reply in time or any other status.
    Unreachable,
}

/// What a start that the key check refused says before the check's own sentence.
pub const KEY_CHECK_NOT_STARTED: &str = "The inspection did not start.";

/// What **Test key** and `camerata key check` say when there is no key to check.
pub const NO_KEY_TO_CHECK: &str = "No Anthropic API key is saved.";

impl KeyCheck {
    pub const ALL: [Self; 4] = [
        Self::Works,
        Self::Rejected,
        Self::NoPermission,
        Self::Unreachable,
    ];

    /// The answer in the words a person reads.
    #[must_use]
    pub fn sentence(self) -> &'static str {
        match self {
            Self::Works => "The key works.",
            Self::Rejected => "The key was rejected. Replace it in Settings, Credentials.",
            Self::NoPermission => {
                "The key is valid but has no permission for this. Check it in the Anthropic console."
            }
            Self::Unreachable => {
                "Could not reach Anthropic. Check your connection and try again."
            }
        }
    }

    /// What a paid start refused on this answer says, or `None` when the start may go ahead.
    #[must_use]
    pub fn start_refusal(self) -> Option<String> {
        (self != Self::Works).then(|| format!("{KEY_CHECK_NOT_STARTED} {}", self.sentence()))
    }
}

/// The answer of `POST /api/credentials/anthropic_api_key/test`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeyCheckResp {
    pub answer: KeyCheck,
    /// [`KeyCheck::sentence`].
    pub message: String,
}

impl From<KeyCheck> for KeyCheckResp {
    fn from(answer: KeyCheck) -> Self {
        Self {
            answer,
            message: answer.sentence().to_string(),
        }
    }
}

/// How to ask for the same start again: the request the app sent. Kept on a job whose start was
/// refused because Anthropic could not be reached, for the screen's **Try again**.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StartAgain {
    /// The server path the start was posted to, with its query.
    pub path: String,
    /// The start's JSON body, `None` for a start that has none (a resume, a restart).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<serde_json::Value>,
}

#[cfg(test)]
mod key_check_tests {
    use super::*;

    /// The exact words of #575, on the answer alone and on a refused start.
    #[test]
    fn each_answer_has_its_exact_words_and_only_a_working_key_lets_a_start_go_ahead() {
        let words = [
            "The key works.",
            "The key was rejected. Replace it in Settings, Credentials.",
            "The key is valid but has no permission for this. Check it in the Anthropic console.",
            "Could not reach Anthropic. Check your connection and try again.",
        ];
        assert_eq!(KeyCheck::ALL.map(KeyCheck::sentence), words);
        assert_eq!(KeyCheck::Works.start_refusal(), None);
        for (answer, sentence) in KeyCheck::ALL.into_iter().zip(words).skip(1) {
            assert_eq!(
                answer.start_refusal().unwrap(),
                format!("The inspection did not start. {sentence}")
            );
        }
        assert_eq!(
            serde_json::to_value(KeyCheck::ALL).unwrap(),
            serde_json::json!(["works", "rejected", "no_permission", "unreachable"])
        );
    }
}
