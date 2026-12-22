//! The API key check before a paid inspection (#575): does the key every model call of the run would
//! use work? One free call ([`camerata_llm::llm::check_anthropic_key`]), asked by the app's starts
//! (`start_audit_job`: Start, a resume, "Start again on this build" and the changes rescan), by
//! `camerata inspect` and by **Test key** in Settings (`POST /api/credentials/:name/test`).

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;

pub use camerata_api_types::credentials::{
    KeyCheck, KeyCheckResp, StartAgain, KEY_CHECK_NOT_STARTED, NO_KEY_TO_CHECK,
};
#[cfg(any(test, feature = "test-support"))]
pub use camerata_llm::llm::{key_check_server_in_scope, with_key_check_server};

use crate::credentials::{anthropic_api_key, CredentialStore, ANTHROPIC_API_KEY};

/// Ask Anthropic about the key in `creds` (the one every model call would use), or `None` when
/// there is no key to ask about.
pub async fn check_saved_key(creds: &dyn CredentialStore) -> Option<KeyCheck> {
    let key = anthropic_api_key(creds)?;
    Some(camerata_llm::llm::check_anthropic_key(&key).await)
}

/// Why a start that will call Anthropic with the key in `creds` must not go ahead: the check's
/// answer, for any but [`KeyCheck::Works`]. No answer in time refuses too (fail closed). `None`
/// when the key works, and when there is no key: that has its own refusal.
pub async fn start_refusal(creds: &dyn CredentialStore) -> Option<KeyCheck> {
    // TEST SUPPORT: a test's key is made up, so without a stand-in to ask there is nobody to ask
    // about it, and no test calls the real Anthropic.
    #[cfg(any(test, feature = "test-support"))]
    key_check_server_in_scope()?;
    check_saved_key(creds)
        .await
        .filter(|answer| *answer != KeyCheck::Works)
}

/// `POST /api/credentials/:name/test`: **Test key**. Checks the saved key, never one from the
/// request, and answers `{ "answer": "works", "message": "The key works." }` with one of the four
/// answers. Only the Anthropic key has a check; with none saved there is nothing to ask.
pub(crate) async fn test_credential(
    State(state): State<crate::AppState>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> axum::response::Response {
    let refused = |status: StatusCode, message: &str| {
        (status, Json(serde_json::json!({ "message": message }))).into_response()
    };
    if name != ANTHROPIC_API_KEY {
        return refused(
            StatusCode::BAD_REQUEST,
            "Only the Anthropic API key can be tested.",
        );
    }
    match check_saved_key(state.credential_store.as_ref()).await {
        Some(answer) => Json(KeyCheckResp::from(answer)).into_response(),
        None => refused(StatusCode::CONFLICT, NO_KEY_TO_CHECK),
    }
}

#[cfg(test)]
#[path = "key_check_tests.rs"]
mod tests;
