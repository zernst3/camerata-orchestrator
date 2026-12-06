//! Why a part of a run failed, and what each attempt at it said.
//!
//! Run to completion (Zach, 2026-10-28): a client deliverable must never contain a failed or
//! unfinished part, so every failure needs a reason the run can act on. One enum, [`FailureClass`],
//! says what kind of failure it was (and so what the run does next: retry at the end, count toward
//! an outage stop, or stop at once). [`AttemptRecord`] keeps what ONE attempt got back, so the
//! operator can diagnose it without reading logs. [`LlmCallFailure`] is the typed error the
//! transport returns: its text is exactly what the transport said before, and the trail rides on
//! it for the audit to pick up.

use serde::{Deserialize, Serialize};

/// Why a part failed. The class decides what the run does with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureClass {
    /// The provider could not be reached: a dropped connection, a timeout or a 5xx (500 to 504)
    /// that outlasted the retries. Retried once at the end of the run; a
    /// streak of these stops the run.
    Transport,
    /// A credential or the account is the problem: a 401 or 403, a missing CLI binary, exhausted
    /// credit or quota. Waiting does not fix it, so one of these stops the run.
    AuthOrBilling,
    /// The provider answered but the answer was unusable after the in-call retries: cut off,
    /// malformed, or refused. NOT retried at the end of the run: sending the same request again
    /// pays twice for the same answer. A part that retries after a content failure changes the
    /// request (a higher cap, a smaller batch, a feedback line) inside its own rounds. Never
    /// counts toward an outage.
    #[default]
    Content,
    /// The spend limit stopped the part. Not a fault; raising the limit and resuming runs it.
    SpendLimit,
    /// The run stopped after a streak of transport failures (or an auth or billing failure)
    /// before this part was sent. It was never tried.
    OutageStop,
    /// A file could not be read for a reason other than being binary or not UTF-8.
    Io,
    /// The provider said to slow down or that it is busy (a 429 or `rate_limit_error`, a 529 or
    /// `overloaded_error`) and kept saying it past the transport's retries. A pause, not an
    /// outage: it never counts toward the outage streak, and the batch runner waits the provider's `retry-after`, shrinks its concurrency and sends the
    /// part again until its wall-clock deadline. The end-of-run second try covers it like a
    /// transport failure. A connection failure, a timeout and a 500 to 504 stay [`Self::Transport`]
    /// and still trip the outage stop.
    RateLimited,
}

impl FailureClass {
    /// `SpendLimit`, for a serde default on a record that only ever held spend-limit refusals
    /// before the class existed.
    pub fn spend_limit() -> Self {
        Self::SpendLimit
    }

    /// A short stable name for logs and the failure report.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Transport => "transport",
            Self::AuthOrBilling => "auth_or_billing",
            Self::Content => "content",
            Self::SpendLimit => "spend_limit",
            Self::OutageStop => "outage_stop",
            Self::Io => "io",
            Self::RateLimited => "rate_limited",
        }
    }

    /// True for the classes the end-of-run second try covers: transport trouble (a dropped
    /// connection, a timeout, a 5xx) and a rate limit or overload that outlasted the retries. The
    /// second try re-sends the SAME request, which is right when the provider could not be reached
    /// or asked us to wait, and wrong when it answered.
    pub fn is_retried_at_end(self) -> bool {
        matches!(self, Self::Transport | Self::RateLimited)
    }

    /// True for the one class that counts toward the outage stop's streak. A rate limit does not: a
    /// streak of 429s is the provider asking for a slower pace, so it is a pause and not an outage.
    pub fn counts_toward_outage(self) -> bool {
        self == Self::Transport
    }

    /// True for the class that stops the run on the first occurrence.
    pub fn stops_run(self) -> bool {
        self == Self::AuthOrBilling
    }
}

/// What one attempt at a call got back. Everything the operator needs to diagnose a failure
/// without the logs; never the prompt, never client code, secrets scrubbed, each message capped.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AttemptRecord {
    /// RFC3339 UTC time of the attempt.
    #[serde(default)]
    pub at: String,
    /// `api` or `cli`.
    #[serde(default)]
    pub backend: String,
    /// The model the attempt asked for.
    #[serde(default)]
    pub model: String,
    /// The HTTP status, for the API backend.
    #[serde(default)]
    pub http_status: Option<u16>,
    /// The provider's error type from the response body (`overloaded_error`, ...).
    #[serde(default)]
    pub error_type: Option<String>,
    /// The provider's error message, or the transport's own message, scrubbed and capped.
    #[serde(default)]
    pub message: String,
    /// The `request-id` response header.
    #[serde(default)]
    pub request_id: Option<String>,
    /// The `retry-after` the provider sent, in seconds.
    #[serde(default)]
    pub retry_after_secs: Option<u64>,
    /// How long the transport waited before the next attempt; `None` on the last attempt.
    #[serde(default)]
    pub wait_secs: Option<u64>,
    /// The CLI's exit code, for the CLI backend.
    #[serde(default)]
    pub exit_code: Option<i32>,
    /// The last lines of the CLI's stderr, scrubbed and capped.
    #[serde(default)]
    pub stderr_tail: Option<String>,
    /// True for an attempt made by the end-of-run second try.
    #[serde(default)]
    pub second_try: bool,
    /// For a part whose replies came back and were turned down: why each one was (a fix that
    /// named something not in the evidence, a detail that dropped a name, a reply cut off at the
    /// output limit), scrubbed and capped, and never client code beyond the name that was wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rejections: Vec<String>,
    /// True when the attempt failed before any connection to the provider was made (a refused
    /// connection, a DNS failure, a connect timeout): the provider provably never saw the
    /// request. Read by kind (`reqwest::Error::is_connect`), never from the message.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_sent: bool,
    /// True when the attempt was a stream that went silent with nothing usable delivered. The
    /// request reached the provider and may be billed, so the long network wait never sends it
    /// again (#582). Read by kind, never from the message.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stalled: bool,
    /// True when the request was sent and its reply did not come in time (a timeout after the
    /// connection was made). It may be billed, so the long network wait never sends it again
    /// (#582). Read by kind (`reqwest::Error::is_timeout` on a connected request).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reply_timeout: bool,
}

/// The longest message an attempt record keeps.
pub const MAX_RECORD_MESSAGE_CHARS: usize = 400;

impl AttemptRecord {
    /// A record for an attempt on `backend` with `model`, stamped now.
    pub fn new(backend: &str, model: &str) -> Self {
        Self {
            at: crate::session_sink::now_rfc3339(),
            backend: backend.to_string(),
            model: model.to_string(),
            ..Self::default()
        }
    }
}

/// Redact credentials from a diagnostic string, collapse it onto one line and cap it at
/// `max_chars`. Errors from a provider or a CLI can echo a key or a token; the failure report
/// must never carry one.
pub fn scrub_message(text: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_chars * 2));
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    for word in flat.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&scrub_word(word));
    }
    if out.chars().count() > max_chars {
        let cut: String = out.chars().take(max_chars).collect();
        return format!("{cut}...");
    }
    out
}

/// Redact one whitespace-free word when it looks like a credential.
fn scrub_word(word: &str) -> String {
    let trimmed = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_');
    // `key=value` style: keep the name, drop the value.
    if let Some((name, value)) = word.split_once('=') {
        let lower = name.to_ascii_lowercase();
        if !value.is_empty()
            && ["key", "token", "secret", "password", "auth", "bearer"]
                .iter()
                .any(|k| lower.contains(k))
        {
            return format!("{name}=[REDACTED]");
        }
    }
    let lower = trimmed.to_ascii_lowercase();
    let prefixed = [
        "sk-",
        "ghp_",
        "gho_",
        "github_pat_",
        "xox",
        "akia",
        "asia",
        "ya29.",
    ]
    .iter()
    .any(|p| lower.starts_with(p));
    let long_opaque = trimmed.len() >= 32
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '+' || c == '/')
        && trimmed.chars().any(|c| c.is_ascii_digit())
        && trimmed.chars().any(|c| c.is_ascii_alphabetic());
    if (prefixed && trimmed.len() >= 12) || (long_opaque && !is_rule_id(trimmed)) {
        return word.replace(trimmed, "[REDACTED]");
    }
    word.to_string()
}

/// Rule ids the loaded corpus knows, so a long one is never mistaken for a credential. Filled by
/// the server when it loads a corpus; the shape test in [`has_rule_id_shape`] covers ids that
/// were never registered.
fn known_rule_ids() -> &'static std::sync::RwLock<std::collections::HashSet<String>> {
    static IDS: std::sync::OnceLock<std::sync::RwLock<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    IDS.get_or_init(Default::default)
}

/// Tell the scrubber which rule ids exist, so an operator message that names one keeps it.
pub fn register_rule_ids<I, S>(ids: I)
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    if let Ok(mut set) = known_rule_ids().write() {
        set.extend(ids.into_iter().map(Into::into));
    }
}

/// The shape every Camerata rule id has: upper-case words joined by hyphens and ending in a
/// number (`SUPABASE-FN-SEARCH-PATH-PINNED-1`). A credential has lower-case letters or no such
/// structure, so this never exempts one.
fn has_rule_id_shape(token: &str) -> bool {
    let mut parts = token.split('-');
    let Some(last) = parts.next_back() else {
        return false;
    };
    let words: Vec<&str> = parts.collect();
    words.len() >= 2
        && !last.is_empty()
        && last.len() <= 4
        && last.chars().all(|c| c.is_ascii_digit())
        && words.iter().all(|w| {
            w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                && w.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                && w.len() <= 16
        })
}

/// True for a word that is a rule id: one the corpus registered, or one with a rule id's shape.
fn is_rule_id(word: &str) -> bool {
    has_rule_id_shape(word) || known_rule_ids().read().is_ok_and(|set| set.contains(word))
}

/// The typed error the transport returns. `Display` is exactly the message the transport used to
/// return as a plain string, so every caller that read the text still does; the class, the
/// attempt trail and the retry decision ride along for the audit.
#[derive(Debug, Clone)]
pub struct LlmCallFailure {
    pub class: FailureClass,
    /// The message, as before.
    pub message: String,
    /// Every attempt that failed, oldest first, the last one included.
    pub attempts: Vec<AttemptRecord>,
    /// Whether the transport judged another attempt could help. Used by the CLI retry loop.
    pub retryable: bool,
    /// The final HTTP status and body, when the failure was an HTTP answer. Lets a caller that
    /// formats its own message keep doing so.
    pub http: Option<(u16, String)>,
    /// Milliseconds the failed call took (set where the backend call returns), so a failed
    /// call's wait still counts toward the stage's run figures. `None` when not timed.
    pub elapsed_ms: Option<u64>,
}

impl LlmCallFailure {
    pub fn new(class: FailureClass, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
            attempts: Vec::new(),
            retryable: false,
            http: None,
            elapsed_ms: None,
        }
    }
}

impl std::fmt::Display for LlmCallFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LlmCallFailure {}

/// The typed failure inside `e`, if the transport produced one.
pub fn call_failure_of(e: &anyhow::Error) -> Option<&LlmCallFailure> {
    e.downcast_ref::<LlmCallFailure>()
}

/// Whether a Message Batches result row's error says its batch never ran the row: the batch was
/// canceled or expired first (the API's result type stands in as the error), so nothing was
/// billed. Such a row is sent again by a resume, never a second time while the run lives.
pub fn is_unrun_batch_row(error: &str) -> bool {
    matches!(error.trim(), "canceled" | "expired")
}

/// Whether the call that failed with `e` provably never reached the provider: every attempt it
/// made failed before a connection was made (a typed trail whose every record is
/// [`AttemptRecord::not_sent`]), or the error is a `reqwest` connect failure. A timeout after the
/// request went out, an interrupted reply, an HTTP answer, or an error with no trail could each
/// have been received (a batch accepted, then the reply lost), so none of them counts.
pub fn never_reached_provider(e: &anyhow::Error) -> bool {
    if let Some(f) = call_failure_of(e) {
        return !f.attempts.is_empty() && f.attempts.iter().all(|a| a.not_sent);
    }
    e.chain().any(|c| {
        c.downcast_ref::<reqwest::Error>()
            .is_some_and(reqwest::Error::is_connect)
    })
}

/// How long the provider asked the caller to wait: the `retry-after` of the LAST attempt on the
/// typed failure inside `e`. `None` when the error carries no trail or the provider sent none.
/// A caller that pauses on a rate limit waits this long (the transport already waited it, capped,
/// between its own attempts).
pub fn retry_after_of(e: &anyhow::Error) -> Option<std::time::Duration> {
    call_failure_of(e)?
        .attempts
        .last()?
        .retry_after_secs
        .map(std::time::Duration::from_secs)
}

/// True when the provider answered that it is overloaded (a 529, or an `overloaded_error`), read
/// from the typed failure's status and trail or, for an untyped error, from its text. Such an
/// answer classifies as [`FailureClass::RateLimited`]; this reads the signal off an error whose
/// class a caller built by hand.
pub fn is_overloaded(e: &anyhow::Error) -> bool {
    if let Some(f) = call_failure_of(e) {
        return f.http.as_ref().is_some_and(|(status, _)| *status == 529)
            || f.attempts.iter().any(|a| {
                a.http_status == Some(529) || a.error_type.as_deref() == Some("overloaded_error")
            })
            || text_says_overloaded(&f.message);
    }
    text_says_overloaded(&e.to_string())
}

fn text_says_overloaded(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("overloaded") || mentions_status(&lower, &["529"])
}

/// The text the provider put in an error response body: `(error type, message)`.
pub fn provider_error_of(body: &str) -> (Option<String>, Option<String>) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return (None, None);
    };
    let err = v.get("error").unwrap_or(&v);
    (
        err.get("type").and_then(|t| t.as_str()).map(str::to_string),
        err.get("message")
            .and_then(|m| m.as_str())
            .map(str::to_string),
    )
}

/// True when `text` says the account is out of credit, quota or usage rather than briefly busy.
fn mentions_exhausted_account(lower: &str) -> bool {
    [
        "credit balance",
        "usage limit",
        "quota",
        "billing",
        "insufficient funds",
        "payment required",
    ]
    .iter()
    .any(|p| lower.contains(p))
}

/// True when `text` says the account is out of credit, quota or usage (a billing stop), as
/// opposed to a bad credential.
pub fn is_exhausted_account_text(text: &str) -> bool {
    mentions_exhausted_account(&text.to_ascii_lowercase())
}

/// True when `text` says the credential is missing or wrong.
fn mentions_bad_credential(lower: &str) -> bool {
    [
        "invalid x-api-key",
        "invalid api key",
        "authentication",
        "unauthorized",
        "not logged in",
        "/login",
        "permission_error",
        "forbidden",
        "oauth token",
    ]
    .iter()
    .any(|p| lower.contains(p))
}

/// Classify an HTTP answer: `(class, whether another attempt could help)`.
pub fn classify_http(status: u16, error_type: Option<&str>, message: &str) -> (FailureClass, bool) {
    let lower = message.to_ascii_lowercase();
    let etype = error_type.unwrap_or("");
    if matches!(
        etype,
        "authentication_error" | "permission_error" | "billing_error"
    ) || matches!(status, 401..=403)
    {
        return (FailureClass::AuthOrBilling, false);
    }
    if mentions_exhausted_account(&lower) {
        return (FailureClass::AuthOrBilling, false);
    }
    // A 429 is the provider asking for a slower pace: a pause, not an outage.
    // An overload (529) is the provider being busy: the same kind of pause.
    if status == 429 || status == 529 || matches!(etype, "rate_limit_error" | "overloaded_error") {
        return (FailureClass::RateLimited, true);
    }
    if status == 408 || (500..600).contains(&status) {
        return (FailureClass::Transport, true);
    }
    if etype == "api_error" {
        return (FailureClass::Transport, true);
    }
    (FailureClass::Content, false)
}

/// `text` with every URL (`http://` or `https://` up to the next whitespace or closing bracket)
/// blanked out, so a port or a path in a URL is never read as an HTTP status.
pub fn without_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let http = rest.find("http://");
        let https = rest.find("https://");
        let start = match (http, https) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => break,
        };
        out.push_str(&rest[..start]);
        out.push(' ');
        let url = &rest[start..];
        // An IPv6 host (`http://[::1]:8080/`) keeps its brackets: skip past the `]` first.
        let scheme = if url.starts_with("https://") { 8 } else { 7 };
        let host_from = if url[scheme..].starts_with('[') {
            url.find(']').map_or(scheme, |i| i + 1)
        } else {
            scheme
        };
        let end = url[host_from..]
            .find(|c: char| {
                c.is_whitespace() || matches!(c, ')' | ']' | '}' | '>' | '"' | '\'' | ',')
            })
            .map_or(url.len(), |i| host_from + i);
        rest = &url[end..];
    }
    out.push_str(rest);
    out
}

/// Whether `text` carries `code` as a whole number outside every URL: no ASCII digit right before
/// or after it. A port (`:40311`), a request id or a byte count that merely contains the digits
/// is not a status. Case is the caller's business (the digits have none). The classifiers read
/// a status with [`mentions_status`], which also asks for the status position: a request id or
/// a byte count that equals a status is a whole number too.
pub fn mentions_code(text: &str, code: &str) -> bool {
    whole_number_at(&without_urls(text), code).next().is_some()
}

/// Where `code` stands as a whole number in `text`: no digit right before or after it, and not
/// a decimal ("took 1.403s", "403.5") or a measured count ("after 401 ms").
fn whole_number_at<'a>(text: &'a str, code: &'a str) -> impl Iterator<Item = usize> + 'a {
    let bytes = text.as_bytes();
    text.match_indices(code).map(|(i, _)| i).filter(move |&i| {
        let before = i.checked_sub(1).map(|j| bytes[j]);
        let after = bytes.get(i + code.len()).copied();
        if before.is_some_and(|b| b.is_ascii_digit()) || after.is_some_and(|b| b.is_ascii_digit()) {
            return false;
        }
        let digit_at =
            |j: Option<usize>| j.and_then(|j| bytes.get(j)).is_some_and(u8::is_ascii_digit);
        if before == Some(b'.') && digit_at(i.checked_sub(2)) {
            return false;
        }
        let tail = &text[i + code.len()..];
        if tail.starts_with('.') && digit_at(Some(i + code.len() + 1)) {
            return false;
        }
        let unit = tail.trim_start_matches(' ');
        let word_end = |w: &str| {
            unit.strip_prefix(w)
                .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric()))
        };
        !(word_end("ms") || word_end("s"))
    })
}

/// Words that put the number right after them in the status position.
const STATUS_PREFIXES: [&str; 17] = [
    "http ",
    "http/1.0 ",
    "http/1.1 ",
    "http/2 ",
    "status ",
    "status: ",
    "status=",
    "status code ",
    "status code: ",
    "error ",
    "error: ",
    "error code ",
    "error code: ",
    "\"status\":",
    "\"status\": ",
    "\"code\":",
    "\"code\": ",
];

/// Reason phrases that put the number right before them in the status position.
const STATUS_PHRASES: [&str; 12] = [
    " unauthorized",
    " forbidden",
    " payment required",
    " request timeout",
    " too many",
    " internal",
    " bad gateway",
    " service unavailable",
    " gateway timeout",
    " overloaded",
    " server error",
    " rate limit",
];

/// Whether `lower` (lowercase text) carries one of `codes` as an HTTP status: a whole number,
/// outside every URL, in the status position. That is right after "HTTP", "status" or "error"
/// (or a JSON `"status"` or `"code"` key), right before a reason phrase ("403 forbidden") or as
/// a whole colon-separated part of the message ("403: ...", "...: 503"). A port, a request id or
/// a byte count holding the digits (`:40379`, "request id 403", "read 429 bytes") is not one
/// (#732, #684). Where the error carries the typed status, read that instead.
pub(crate) fn mentions_status(lower: &str, codes: &[&str]) -> bool {
    let text = without_urls(lower);
    codes.iter().any(|code| {
        whole_number_at(&text, code).any(|i| {
            let head = &text[..i];
            let tail = &text[i + code.len()..];
            let after_label = STATUS_PREFIXES.iter().any(|p| head.ends_with(p));
            let before_phrase = STATUS_PHRASES.iter().any(|p| {
                tail.strip_prefix(p)
                    .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric()))
            });
            let head = head.trim_end_matches(' ');
            let tail = tail.trim_start_matches(' ');
            let whole_part = (head.is_empty() || head.ends_with(':'))
                && (tail.is_empty() || tail.starts_with(':'));
            after_label || before_phrase || whole_part
        })
    })
}

/// Classify the text a CLI or a stub reported: `(class, whether another attempt could help)`.
/// Used for a CLI's stderr and in-band error text, and as the fallback for an error that carries
/// no typed failure (a stub in a test, a provider without a typed transport).
pub fn classify_text(text: &str) -> (FailureClass, bool) {
    let lower = text.to_ascii_lowercase();
    if mentions_exhausted_account(&lower) || mentions_bad_credential(&lower) {
        return (FailureClass::AuthOrBilling, false);
    }
    // Checked before the transport words. An overload is the same kind of pause as a 429.
    // The fallback reads a whole error chain, so a bare number would match a token count or an
    // id inside wrapped text: a status counts only in a status-shaped phrase.
    if [
        "rate limit",
        "rate_limit",
        "too many requests",
        "overloaded",
    ]
    .iter()
    .any(|p| lower.contains(p))
        || mentions_status(&lower, &["429", "529"])
    {
        return (FailureClass::RateLimited, true);
    }
    let transport = [
        "timed out",
        "gateway timeout",
        "request timeout",
        "read timeout",
        "connect timeout",
        "connection refused",
        "connection reset",
        "connection closed",
        "connection error",
        "connection aborted",
        "network error",
        "network is unreachable",
        "network unreachable",
        "econnreset",
        "produced no model output",
        "backstop",
        "temporarily unavailable",
        "service unavailable",
        "bad gateway",
        "api_error",
    ];
    if transport.iter().any(|p| lower.contains(p))
        || mentions_status(&lower, &["500", "502", "503"])
    {
        return (FailureClass::Transport, true);
    }
    (FailureClass::Content, false)
}

/// The class of any error: the typed failure's own class, else the text classifier. A model
/// refusal, a cut-off reply and a malformed reply are content by construction (the audit marks
/// them); an error nobody can place is content, so it never counts toward an outage stop.
pub fn classify_error(e: &anyhow::Error) -> FailureClass {
    match call_failure_of(e) {
        Some(f) => f.class,
        None => {
            // A typed `reqwest` timeout or connect failure anywhere in the chain is transport:
            // its `Display` omits the cause, so the text alone would read as content.
            let transport = e.chain().any(|c| {
                c.downcast_ref::<reqwest::Error>()
                    .is_some_and(|r| r.is_timeout() || r.is_connect())
            });
            if transport {
                FailureClass::Transport
            } else {
                classify_text(&format!("{e:#}")).0
            }
        }
    }
}

/// True when `e` is a dropped connection: the last attempt failed to connect or lost its
/// connection, with no HTTP answer, and it was neither a stream that stalled nor a reply that
/// timed out after sending (both reached the provider and may be billed). The one test the long
/// network wait asks before it sends a request again (#582). Read by kind:
/// the typed failure's last attempt record, else a `reqwest` error in the chain; an error with
/// neither (a CLI backend failure, an untyped reset) is read as a dropped connection.
pub fn is_dropped_connection(e: &anyhow::Error) -> bool {
    if let Some(last) = call_failure_of(e).and_then(|f| f.attempts.last()) {
        return last.http_status.is_none() && !last.stalled && !last.reply_timeout;
    }
    for c in e.chain() {
        if let Some(r) = c.downcast_ref::<reqwest::Error>() {
            if r.is_connect() {
                return true;
            }
            if r.is_timeout() || r.status().is_some() {
                return false;
            }
        }
    }
    true
}

/// How long the failed call inside `e` took, when it is a typed transport failure that was timed.
pub fn elapsed_ms_of(e: &anyhow::Error) -> Option<u64> {
    call_failure_of(e).and_then(|f| f.elapsed_ms)
}

/// The attempt trail inside `e`, empty when the error is not a typed transport failure.
pub fn attempts_of(e: &anyhow::Error) -> Vec<AttemptRecord> {
    call_failure_of(e)
        .map(|f| f.attempts.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_counts_only_as_a_whole_number_outside_a_url() {
        assert!(mentions_code("http 403", "403"));
        assert!(mentions_code("403", "403"));
        assert!(mentions_code("(403)", "403"));
        assert!(!mentions_code("port 40311", "403"));
        assert!(!mentions_code("id 1403", "403"));
        assert!(!mentions_code("see http://127.0.0.1:403/x here", "403"));
        assert!(!mentions_code("see (https://h/403) here", "403"));
        assert!(mentions_code("see http://h/x then 403", "403"));
        assert_eq!(without_urls("a http://h:1/x b"), "a   b");
    }

    #[test]
    fn a_url_in_a_json_body_ends_at_its_quote_or_comma() {
        for code in ["403", "429"] {
            let body = format!(r#"{{"url":"https://x/y","status":{code}}}"#);
            assert!(mentions_code(&body, code), "{body}");
            let body = format!("{{'url':'http://x/y','status':{code}}}");
            assert!(mentions_code(&body, code), "{body}");
            let body = format!("see http://x/y, then {code}");
            assert!(mentions_code(&body, code), "{body}");
        }
    }

    #[test]
    fn an_ipv6_url_is_one_url_with_its_path() {
        assert!(!mentions_code("failed http://[::1]:8080/v1/403 now", "403"));
        assert!(!mentions_code("failed (http://[::1]:403/) now", "403"));
        assert!(mentions_code("failed http://[::1]:8080/ with 403", "403"));
    }

    #[test]
    fn a_decimal_or_a_measured_count_is_not_a_status() {
        for t in [
            "took 1.403s",
            "took 403.5 s",
            "after 401 ms",
            "after 429ms",
            "waited 503 s",
        ] {
            let code = t
                .chars()
                .filter(char::is_ascii_digit)
                .take(3)
                .collect::<String>();
            assert!(!mentions_code(t, &code), "{t}");
        }
        assert!(mentions_code("HTTP 403 seen", "403"));
        assert!(mentions_code("status 503 sorry", "503"));
        assert!(mentions_code("error 429.", "429"));
        assert!(mentions_code("got 403 so stop", "403"));
    }

    #[test]
    fn classes_serialize_as_snake_case_and_default_to_content() {
        assert_eq!(
            serde_json::to_string(&FailureClass::AuthOrBilling).unwrap(),
            "\"auth_or_billing\""
        );
        assert_eq!(
            serde_json::from_str::<FailureClass>("\"outage_stop\"").unwrap(),
            FailureClass::OutageStop
        );
        assert_eq!(FailureClass::default(), FailureClass::Content);
    }

    #[test]
    fn only_transport_counts_toward_an_outage_and_only_auth_stops_at_once() {
        for c in [
            FailureClass::Content,
            FailureClass::SpendLimit,
            FailureClass::OutageStop,
            FailureClass::Io,
            FailureClass::AuthOrBilling,
            FailureClass::RateLimited,
        ] {
            assert!(!c.counts_toward_outage(), "{c:?}");
        }
        assert!(FailureClass::Transport.counts_toward_outage());
        assert!(FailureClass::AuthOrBilling.stops_run());
        assert!(!FailureClass::Transport.stops_run());
        assert!(FailureClass::Transport.is_retried_at_end());
        // A content failure is not sent again unchanged: the provider answered.
        assert!(!FailureClass::Content.is_retried_at_end());
        assert!(!FailureClass::AuthOrBilling.is_retried_at_end());
        assert!(!FailureClass::SpendLimit.is_retried_at_end());
        assert!(!FailureClass::OutageStop.is_retried_at_end());
        assert!(!FailureClass::Io.is_retried_at_end());
    }

    #[test]
    fn http_statuses_classify_by_what_waiting_can_fix() {
        for s in [500, 502, 503, 504, 408] {
            assert_eq!(classify_http(s, None, "").0, FailureClass::Transport, "{s}");
        }
        assert_eq!(classify_http(529, None, "").0, FailureClass::RateLimited);
        for s in [401, 402, 403] {
            assert_eq!(
                classify_http(s, None, "").0,
                FailureClass::AuthOrBilling,
                "{s}"
            );
        }
        assert_eq!(
            classify_http(400, None, "bad shape").0,
            FailureClass::Content
        );
        // A 400 that says the credit is gone is billing, not a bad request.
        assert_eq!(
            classify_http(
                400,
                Some("invalid_request_error"),
                "Your credit balance is too low"
            )
            .0,
            FailureClass::AuthOrBilling
        );
        // A 429 that says the usage limit is reached will not clear by waiting.
        let (c, retry) = classify_http(
            429,
            Some("rate_limit_error"),
            "You have reached your specified API usage limits.",
        );
        assert_eq!(c, FailureClass::AuthOrBilling);
        assert!(!retry);
        assert_eq!(
            classify_http(200, Some("billing_error"), "").0,
            FailureClass::AuthOrBilling
        );
    }

    /// A 429 is the provider saying slow down, which is a pause and not an outage: its own class,
    /// so the run's outage streak can leave it out while the end-of-run second try still covers it.
    #[test]
    fn a_429_and_an_overload_are_both_rate_limited_and_server_errors_are_transport() {
        assert_eq!(
            classify_http(429, None, "").0,
            FailureClass::RateLimited,
            "a bare 429"
        );
        let (class, retry) = classify_http(429, Some("rate_limit_error"), "Number of requests");
        assert_eq!(class, FailureClass::RateLimited);
        assert!(retry, "waiting clears a rate limit");
        assert_eq!(
            classify_http(200, Some("rate_limit_error"), "").0,
            FailureClass::RateLimited,
            "the provider's own error type counts without the status"
        );
        // An overload (Fable wave 3, within run to completion) is a pause like a 429: the provider
        // is busy, and waiting clears it.
        let (class, retry) = classify_http(529, None, "");
        assert_eq!(class, FailureClass::RateLimited);
        assert!(retry);
        assert_eq!(
            classify_http(200, Some("overloaded_error"), "Overloaded").0,
            FailureClass::RateLimited,
            "the provider's own error type counts without the status"
        );
        // A server error or a timeout is still the provider being unreachable: an outage.
        for s in [500, 502, 503, 504, 408] {
            assert_eq!(classify_http(s, None, "").0, FailureClass::Transport, "{s}");
        }
        assert_eq!(
            classify_http(500, Some("api_error"), "Internal").0,
            FailureClass::Transport
        );
        assert_eq!(
            classify_http(
                429,
                Some("rate_limit_error"),
                "You have reached your usage limit"
            )
            .0,
            FailureClass::AuthOrBilling,
            "a 429 that says the account is out is still billing"
        );
    }

    #[test]
    fn rate_limited_is_retried_at_the_end_but_never_counts_toward_an_outage() {
        let c = FailureClass::RateLimited;
        assert!(!c.counts_toward_outage());
        assert!(!c.stops_run());
        assert!(c.is_retried_at_end(), "the end-of-run second try covers it");
        assert_eq!(c.as_str(), "rate_limited");
        assert_eq!(serde_json::to_string(&c).unwrap(), "\"rate_limited\"");
    }

    #[test]
    fn cli_text_that_says_rate_limited_or_overloaded_is_rate_limited_and_connection_trouble_is_transport(
    ) {
        for t in [
            "API Error: 429 Too Many Requests",
            "rate limit exceeded, retry later",
            "rate_limit_error: slow down",
        ] {
            assert_eq!(classify_text(t).0, FailureClass::RateLimited, "{t}");
        }
        for t in ["API Error: 529 overloaded_error", "Overloaded"] {
            assert_eq!(classify_text(t).0, FailureClass::RateLimited, "{t}");
        }
        for t in [
            "connection reset by peer",
            "request timed out",
            "API Error: 500 internal",
            "502 bad gateway",
            "503 service unavailable",
            "504 gateway timeout",
        ] {
            assert_eq!(classify_text(t).0, FailureClass::Transport, "{t}");
        }
    }

    #[test]
    fn the_retry_after_the_provider_sent_is_read_off_the_last_attempt() {
        let mut first = AttemptRecord::new("api", "m");
        first.retry_after_secs = Some(5);
        let mut last = AttemptRecord::new("api", "m");
        last.retry_after_secs = Some(45);
        let mut f = LlmCallFailure::new(FailureClass::RateLimited, "HTTP 429");
        f.attempts = vec![first, last];
        let e = anyhow::Error::new(f).context("while calibrating");
        assert_eq!(
            retry_after_of(&e),
            Some(std::time::Duration::from_secs(45)),
            "the last attempt's value, through context"
        );
        assert_eq!(retry_after_of(&anyhow::anyhow!("boom")), None);
        let none = LlmCallFailure::new(FailureClass::RateLimited, "HTTP 429");
        assert_eq!(retry_after_of(&anyhow::Error::new(none)), None);
    }

    #[test]
    fn an_overloaded_answer_is_recognised_from_the_status_the_type_or_the_text() {
        let mut f = LlmCallFailure::new(FailureClass::Transport, "Message Batches API HTTP 529");
        f.http = Some((529, "{}".to_string()));
        assert!(is_overloaded(&anyhow::Error::new(f)));
        let mut rec = AttemptRecord::new("api", "m");
        rec.error_type = Some("overloaded_error".to_string());
        let mut g = LlmCallFailure::new(FailureClass::Transport, "stream error");
        g.attempts = vec![rec];
        assert!(is_overloaded(&anyhow::Error::new(g)));
        assert!(is_overloaded(&anyhow::anyhow!(
            "API Error: 529 overloaded_error"
        )));
        assert!(!is_overloaded(&anyhow::anyhow!("connection reset by peer")));
        let h = LlmCallFailure::new(FailureClass::RateLimited, "HTTP 429");
        assert!(
            !is_overloaded(&anyhow::Error::new(h)),
            "a 429 is not an overload"
        );
    }

    #[test]
    fn cli_text_classifies_overload_as_rate_limited_and_login_as_auth() {
        assert_eq!(
            classify_text("API Error: 529 overloaded_error").0,
            FailureClass::RateLimited
        );
        assert_eq!(
            classify_text("Claude AI usage limit reached").0,
            FailureClass::AuthOrBilling
        );
        assert_eq!(
            classify_text("Not logged in. Please run /login").0,
            FailureClass::AuthOrBilling
        );
        assert_eq!(classify_text("boom").0, FailureClass::Content);
    }

    #[test]
    fn an_untyped_error_is_classified_from_its_text() {
        let e = anyhow::anyhow!("connection reset by peer");
        assert_eq!(classify_error(&e), FailureClass::Transport);
        let typed = anyhow::Error::new(LlmCallFailure::new(FailureClass::Io, "unreadable"));
        assert_eq!(classify_error(&typed), FailureClass::Io);
        // Context wrapped around a typed failure still finds it.
        let wrapped = typed.context("while scanning");
        assert_eq!(classify_error(&wrapped), FailureClass::Io);
    }

    /// The fallback reads the whole chain, so a wrapped content error that merely mentions a
    /// number or a word must not read as a transport failure.
    #[test]
    fn a_wrapped_400_that_mentions_a_token_count_is_content_and_real_transport_text_is_not() {
        let inner = anyhow::anyhow!(
            "HTTP 400 invalid_request_error: prompt is too long: 215000 tokens > 200000 maximum"
        );
        let wrapped = inner.context("while reviewing the group");
        assert_eq!(classify_error(&wrapped), FailureClass::Content);
        for t in [
            "HTTP 500 internal server error",
            "status 503 from the provider",
            "request timed out",
            "operation timed out",
            "connection refused",
        ] {
            let e = anyhow::anyhow!("{t}").context("while reviewing the group");
            assert_eq!(classify_error(&e), FailureClass::Transport, "{t}");
        }
        // A wrapped 400 that talks about a timeout setting or a connection pool is still content.
        let e = anyhow::anyhow!("HTTP 400 bad request: field timeout_seconds must be positive");
        assert_eq!(classify_error(&e), FailureClass::Content);
    }

    #[test]
    fn scrub_redacts_keys_collapses_lines_and_caps_length() {
        let s = scrub_message(
            "bad key sk-ant-api03-AAAAAAAAAAAAAAAA1234 sent\nin x-api-key=hunter2value here",
            400,
        );
        assert!(!s.contains("AAAAAAAA"), "{s}");
        assert!(!s.contains("hunter2value"), "{s}");
        assert!(!s.contains('\n'));
        assert!(s.contains("[REDACTED]"));
        let long = scrub_message(&"word ".repeat(500), 100);
        assert!(long.chars().count() <= 103, "{}", long.chars().count());
    }

    #[test]
    fn a_long_rule_id_survives_the_scrub_and_a_credential_does_not() {
        // The shape of a rule id keeps it, even at 32 characters or more with a digit.
        let id = "SUPABASE-FN-SEARCH-PATH-PINNED-1";
        assert!(id.len() >= 32);
        let s = scrub_message(&format!("rule {id} did not run"), 400);
        assert!(s.contains(id), "{s}");
        // A registered id that does not have the shape is kept too.
        register_rule_ids(["Odd_registered_rule_identifier_number_7x"]);
        let s = scrub_message("see Odd_registered_rule_identifier_number_7x now", 400);
        assert!(
            s.contains("Odd_registered_rule_identifier_number_7x"),
            "{s}"
        );
        // Credential-like words are still redacted: opaque, mixed case, or shaped like an id
        // only in part.
        for secret in [
            "k9Zx2LmQ8vB7nR4tY6uW1eP3aS5dF0gH",
            "ABCDEFGH12345678ABCDEFGH12345678",
            "ABCDEFGH-ABCDEFGH-12345678-ABCDEFGH-ABCDEFGH123",
            "abcdef0123456789abcdef0123456789-1",
        ] {
            let s = scrub_message(&format!("value {secret} rejected"), 400);
            assert!(!s.contains(secret), "{secret} survived: {s}");
            assert!(s.contains("[REDACTED]"), "{s}");
        }
    }

    #[test]
    fn provider_error_body_gives_type_and_message() {
        let (t, m) = provider_error_of(
            r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
        );
        assert_eq!(t.as_deref(), Some("overloaded_error"));
        assert_eq!(m.as_deref(), Some("Overloaded"));
        assert_eq!(provider_error_of("<html>502</html>"), (None, None));
    }

    #[test]
    fn display_is_the_message_unchanged() {
        let f = LlmCallFailure::new(FailureClass::Transport, "Anthropic API HTTP 529: x");
        assert_eq!(f.to_string(), "Anthropic API HTTP 529: x");
    }

    #[test]
    fn never_reached_provider_holds_only_when_every_attempt_failed_before_connecting() {
        let failure = |not_sent: &[bool]| {
            let mut f = LlmCallFailure::new(FailureClass::Transport, "request failed");
            f.attempts = not_sent
                .iter()
                .map(|&n| AttemptRecord {
                    not_sent: n,
                    ..AttemptRecord::default()
                })
                .collect();
            anyhow::Error::new(f)
        };
        assert!(never_reached_provider(&failure(&[true, true, true])));
        // One attempt that may have reached the provider (a timeout after sending) is enough to
        // make a resend unsafe for a batch submit.
        assert!(!never_reached_provider(&failure(&[true, false, true])));
        // No trail: nothing proves it.
        assert!(!never_reached_provider(&failure(&[])));
        assert!(!never_reached_provider(&anyhow::anyhow!(
            "connection refused (a message, not a kind)"
        )));
    }
}
