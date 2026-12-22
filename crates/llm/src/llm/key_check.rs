//! Does the Anthropic API key work (#575)? One token count call, which Anthropic does not bill,
//! asked before a paid inspection starts, by **Test key** in Settings and by `camerata key check`.
//!
//! The answer is one of four words ([`KeyCheck`]). The provider's reply is never read past its
//! status, so nothing it says (an error that repeats the key, say) can reach a person or a log.

use std::time::Duration;

pub use camerata_api_types::credentials::KeyCheck;

/// How long the whole check may take. Past it the answer is [`KeyCheck::Unreachable`].
pub const KEY_CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// The one word whose tokens are counted. Nothing of a project is ever sent.
const KEY_CHECK_TEXT: &str = "Hello";

/// Ask Anthropic once, with no retry, whether `key` works.
pub async fn check_anthropic_key(key: &str) -> KeyCheck {
    check_within(key, KEY_CHECK_TIMEOUT).await
}

/// [`check_anthropic_key`] with its time limit given (a test gives a short one).
async fn check_within(key: &str, limit: Duration) -> KeyCheck {
    // A value no header can carry is no key Anthropic gave out, and no call can be made with it.
    let Ok(mut key) = reqwest::header::HeaderValue::from_str(key) else {
        return KeyCheck::Rejected;
    };
    key.set_sensitive(true);
    let body = super::http::count_tokens_body(
        &super::LlmRequest::new(KEY_CHECK_TEXT),
        super::DEFAULT_MODEL,
    );
    let reply = key_check_client()
        .post(count_url())
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .timeout(limit)
        .send()
        .await;
    // Only the status is read. An error (its text, its URL) is dropped, never logged.
    match reply.map(|r| r.status().as_u16()) {
        Ok(200..=299) => KeyCheck::Works,
        Ok(401) => KeyCheck::Rejected,
        Ok(403) => KeyCheck::NoPermission,
        Ok(_) | Err(_) => KeyCheck::Unreachable,
    }
}

/// The check's own client: it follows no redirect, so the key goes to Anthropic and nowhere else,
/// and one check is one call.
fn key_check_client() -> reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let build = |builder: reqwest::ClientBuilder| {
        builder
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("failed to build the key check's reqwest::Client")
    };
    // A test's stand-in is on this machine: no proxy a test rig sets stands between.
    #[cfg(any(test, feature = "test-support"))]
    if key_check_server_in_scope().is_some() {
        return build(reqwest::Client::builder().no_proxy());
    }
    CLIENT
        .get_or_init(|| build(reqwest::Client::builder()))
        .clone()
}

/// The token count's address, or a test's stand-in for it.
fn count_url() -> String {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(base) = key_check_server_in_scope() {
        return format!("{base}{}", super::http::COUNT_TOKENS_PATH);
    }
    crate::api_base::anthropic_url(super::http::COUNT_TOKENS_PATH)
}

/// TEST SUPPORT: a stand-in for Anthropic that only the key check asks. A task-local, so tests
/// that run at the same time never meet each other's.
#[cfg(any(test, feature = "test-support"))]
mod stand_in {
    tokio::task_local! {
        static SERVER: String;
    }

    /// Run `fut` with every key check it makes sent to the server at `base`.
    pub async fn with_key_check_server<F: std::future::Future>(
        base: impl Into<String>,
        fut: F,
    ) -> F::Output {
        SERVER.scope(base.into(), fut).await
    }

    /// The server [`with_key_check_server`] put in scope here, if any.
    pub fn key_check_server_in_scope() -> Option<String> {
        SERVER.try_with(Clone::clone).ok()
    }
}
#[cfg(any(test, feature = "test-support"))]
pub use stand_in::{key_check_server_in_scope, with_key_check_server};

#[cfg(test)]
#[path = "key_check_tests.rs"]
mod tests;
