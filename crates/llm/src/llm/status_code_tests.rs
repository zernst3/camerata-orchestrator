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
