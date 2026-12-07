use super::*;
use crate::failure::{classify_text, FailureClass};

/// Every status the classifiers read, as it could appear inside a port or an id.
const CODES: [&str; 8] = ["401", "402", "403", "429", "500", "502", "503", "504"];

#[test]
fn the_exact_ci_timeout_text_is_retryable() {
    let text = "error sending request for url (http://127.0.0.1:40311/): operation timed out";
    assert!(is_retryable_for_chain(text), "{text}");
    assert_eq!(classify_text(text).0, FailureClass::Transport, "{text}");
}

#[test]
fn a_timeout_classifies_by_its_words_whatever_digits_the_port_or_id_holds() {
    for code in CODES {
        for text in [
            format!(
                "error sending request for url (http://127.0.0.1:{code}1/): operation timed out"
            ),
            format!(
                "error sending request for url (http://127.0.0.1:1{code}/): operation timed out"
            ),
            format!("request id 7{code}9 operation timed out"),
            format!("https://api.example.com/v1/{code}7/chat failed: connection reset"),
        ] {
            assert!(is_retryable_for_chain(&text), "{text}");
        }
        // The same digits as a real status in a URL-free text still decide it.
        let ok = format!("HTTP {code}: x");
        assert_eq!(
            is_retryable_for_chain(&ok),
            !matches!(code, "401" | "403"),
            "{ok}"
        );
    }
}

#[test]
fn a_status_digit_run_inside_a_non_retryable_text_does_not_make_it_retryable() {
    // No word and no whole-number status: the digits alone must not retry or stop anything.
    for code in CODES {
        let text = format!("bad request: field id {code}12 is not valid");
        assert!(!is_retryable_for_chain(&text), "{text}");
    }
}

#[test]
fn a_real_401_and_a_real_403_are_still_not_retried() {
    for text in [
        "HTTP 401: invalid key",
        "OpenRouter API error 403: nope",
        "status 403",
        "error sending request for url (http://127.0.0.1:9/): 403",
    ] {
        assert!(!is_retryable_for_chain(text), "{text}");
    }
}

#[test]
fn a_real_429_and_a_real_503_are_still_retried() {
    for text in [
        "HTTP 429: slow down",
        "OpenRouter API error 503: down",
        "status 429",
        "error sending request for url (http://127.0.0.1:9/): 503",
    ] {
        assert!(is_retryable_for_chain(text), "{text}");
    }
}

#[test]
fn the_real_status_of_a_typed_failure_wins_over_digits_in_its_text() {
    let typed = |status: u16, text: &str| {
        let mut f = crate::failure::LlmCallFailure::new(FailureClass::Content, text);
        f.http = Some((status, String::new()));
        anyhow::Error::new(f)
    };
    let e = typed(503, "upstream said port 40311 refused");
    assert!(is_retryable_for_chain_error(&e, &format!("{e:#}")));
    let e = typed(403, "upstream timed out");
    assert!(!is_retryable_for_chain_error(&e, &format!("{e:#}")));
    let e = typed(429, "x");
    assert!(is_retryable_for_chain_error(&e, &format!("{e:#}")));
    let e = typed(401, "x");
    assert!(!is_retryable_for_chain_error(&e, &format!("{e:#}")));
    // An untyped error falls back to its text.
    let e = anyhow::anyhow!("operation timed out at http://127.0.0.1:40311/");
    assert!(is_retryable_for_chain_error(&e, &format!("{e:#}")));
}

#[test]
fn the_other_text_classifiers_ignore_digits_in_a_port_or_id_too() {
    for code in ["429", "529", "500", "502", "503"] {
        let text = format!("connection failed for http://127.0.0.1:{code}/ because disk full");
        assert_ne!(classify_text(&text).0, FailureClass::RateLimited, "{text}");
        let text = format!("status {code}7 weird");
        assert_eq!(classify_text(&text).0, FailureClass::Content, "{text}");
        let text = format!("error {code}7 weird");
        assert_eq!(classify_text(&text).0, FailureClass::Content, "{text}");
    }
    assert!(!crate::usage_ledger::is_rate_limit_signal(
        "failed at http://127.0.0.1:4290/ with a parse error"
    ));
    assert!(!crate::usage_ledger::is_rate_limit_signal(
        "request 14291 failed"
    ));
    assert!(crate::usage_ledger::is_rate_limit_signal("HTTP 429: slow"));
    let e = anyhow::anyhow!("failed at http://127.0.0.1:5290/ with a parse error");
    assert!(!crate::failure::is_overloaded(&e));
    let e = anyhow::anyhow!("API Error: 529 overloaded_error");
    assert!(crate::failure::is_overloaded(&e));
    // Whole-number statuses still classify.
    assert_eq!(
        classify_text("HTTP 503 from upstream").0,
        FailureClass::Transport
    );
    assert_eq!(classify_text("status 429").0, FailureClass::RateLimited);
}

#[test]
fn a_stalled_peer_error_classifies_the_same_on_every_port() {
    for code in CODES {
        for port in [format!("{code}1"), format!("1{code}"), code.to_string()] {
            let text = format!(
                "error sending request for url (http://127.0.0.1:{port}/chat): operation timed out"
            );
            assert!(is_retryable_for_chain(&text), "{text}");
            assert_eq!(classify_text(&text).0, FailureClass::Transport, "{text}");
        }
    }
}

#[test]
fn the_cli_retry_reason_reads_words_and_whole_number_statuses_only() {
    use crate::llm::cli_run::retry_reason_of;
    use crate::retry::RetryReason::{Network, Overloaded};
    assert_eq!(
        retry_reason_of("API Error: 529 overloaded_error"),
        Overloaded
    );
    assert_eq!(retry_reason_of("Overloaded"), Overloaded);
    assert_eq!(retry_reason_of("HTTP 503 from upstream"), Overloaded);
    assert_eq!(
        retry_reason_of("connect to http://127.0.0.1:50329/ refused"),
        Network
    );
    assert_eq!(retry_reason_of("request 15031 reset"), Network);
    assert_eq!(retry_reason_of("connection reset"), Network);
}

/// #684: the retry decision for each error text. A status counts only in the status position
/// (after "HTTP", "status" or "error", as a whole colon-separated part or before its reason
/// phrase); a port, a request id or a byte count holding the same digits changes nothing.
const RETRY_TABLE: &[(&str, bool)] = &[
    // Ports, from the CI failures.
    (
        "error sending request for url (http://127.0.0.1:40379/): operation timed out",
        true,
    ),
    (
        "OpenRouter API request failed: error sending request for url (http://127.0.0.1:40379/chat): operation timed out",
        true,
    ),
    (
        "error sending request for url (http://127.0.0.1:14290/): operation timed out",
        true,
    ),
    (
        "error sending request for url (http://localhost:14290/v1/chat): connection refused",
        true,
    ),
    // Request ids holding 500 (and other status digits).
    ("request id 500 failed: operation timed out", true),
    ("request id req_5001 failed: connection reset", true),
    ("request id abc-500-def failed: operation timed out", true),
    ("request id 403 failed: operation timed out", true),
    ("request id 401 failed: connection reset", true),
    ("bad request: request id 500 rejected", false),
    ("bad request: request id 429 rejected", false),
    // Byte counts and other numbers.
    ("read 403 bytes then timed out", true),
    ("read 40379 bytes then timed out", true),
    ("job 503 of 900: bad request", false),
    ("body was 401 bytes; bad request", false),
    // Real statuses.
    ("HTTP 401: invalid key", false),
    ("OpenRouter API HTTP 401 Unauthorized: {}", false),
    ("HTTP 403: forbidden", false),
    ("OpenRouter API error 403: nope", false),
    ("API Error: 403 {\"type\":\"permission_error\"}", false),
    ("HTTP 429: slow down", true),
    ("Anthropic API HTTP 429: x", true),
    ("status 429", true),
    ("HTTP 503: x", true),
    ("OpenRouter API HTTP 503 Service Unavailable: {}", true),
    ("API Error: 503 upstream", true),
    ("503: x", true),
    // Accepted false positive: a key-value id as the last colon-separated part reads as a bare
    // status, the shape an error chain ends in ("...: 403", #732). Kept on purpose; a change
    // here must be deliberate.
    ("operation timed out: request id: 403", false),
    // A real status next to a URL with a status-shaped port.
    ("HTTP 401 for http://127.0.0.1:40379/ then timed out", false),
    ("HTTP 503 for http://127.0.0.1:14290/", true),
];

#[test]
fn the_retry_decision_reads_a_status_only_in_the_status_position() {
    let wrong: Vec<String> = RETRY_TABLE
        .iter()
        .filter(|(text, want)| is_retryable_for_chain(text) != *want)
        .map(|(text, want)| format!("want {want}: {text}"))
        .collect();
    assert!(
        wrong.is_empty(),
        "wrong retry decisions:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn a_typed_status_decides_whatever_numbers_the_text_holds() {
    let typed = |status: u16| {
        let mut f = crate::failure::LlmCallFailure::new(
            FailureClass::Content,
            "request id 500 on http://127.0.0.1:40379/ read 403 bytes",
        );
        f.http = Some((status, String::new()));
        anyhow::Error::new(f)
    };
    for (status, want) in [(401, false), (403, false), (429, true), (503, true)] {
        let e = typed(status);
        assert_eq!(
            is_retryable_for_chain_error(&e, &format!("{e:#}")),
            want,
            "{status}"
        );
    }
}

#[test]
fn the_other_classifiers_read_a_status_only_in_the_status_position() {
    use crate::llm::cli_run::retry_reason_of;
    use crate::retry::RetryReason::{Network, Overloaded};
    use crate::usage_ledger::is_rate_limit_signal;
    // An id or a count equal to a status is not one.
    assert!(!is_rate_limit_signal(
        "request 429 failed with a parse error"
    ));
    assert!(!is_rate_limit_signal("read 429 bytes, then a parse error"));
    assert!(is_rate_limit_signal("Anthropic API HTTP 429: x"));
    assert!(is_rate_limit_signal("API Error: 429 {}"));
    assert_eq!(retry_reason_of("request id 503 reset"), Network);
    assert_eq!(retry_reason_of("read 529 bytes then reset"), Network);
    assert_eq!(retry_reason_of("API Error: 529 {}"), Overloaded);
    assert_eq!(retry_reason_of("HTTP 503: x"), Overloaded);
    let e = anyhow::anyhow!("job 529 failed with a parse error");
    assert!(!crate::failure::is_overloaded(&e));
    let e = anyhow::anyhow!("API Error: 529 {{}}");
    assert!(crate::failure::is_overloaded(&e));
}
