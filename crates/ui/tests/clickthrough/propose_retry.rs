//! #1187 (A4): a failed Propose rules says why and offers Retry, and what the operator chose
//! before the failure is still chosen after it and after the retry.
//!
//! Propose rules reads the repositories and calls no model, so the failure is forced where the
//! desktop meets the server: the app server's `ScanFaults` answers the next `POST
//! /api/onboard/scan` with a status or a report that names no repository (see `app_server.rs`).
//! Everything else is the real app: the real server, the real page, a real click on Propose rules
//! and on Retry. No model is called.

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{Seed, Stack};

/// A forced failure and what the operator must read for it.
struct Case {
    status: u16,
    body: &'static str,
    cause: &'static str,
    says: &'static str,
}

const CASES: [Case; 6] = [
    Case {
        status: 401,
        body: "{}",
        cause: "no_key",
        says: "no model key",
    },
    Case {
        status: 422,
        body: "{}",
        cause: "model_refused",
        says: "model refused",
    },
    Case {
        status: 503,
        body: "{}",
        cause: "network",
        says: "could not be reached",
    },
    Case {
        status: 504,
        body: "{}",
        cause: "timeout",
        says: "took too long",
    },
    Case {
        status: 200,
        body: r#"{"repos":[],"files_scanned":0,"findings":[],"proposed_rules":[],"gated":false,"message":"acme/portal: scan failed (the repository folder could not be read: it is not a folder on this machine)"}"#,
        cause: "repo_unreadable",
        says: "could not be read",
    },
    Case {
        status: 500,
        body: "disk on fire",
        cause: "unknown",
        says: "disk on fire",
    },
];

/// Open the seeded project on its Inspection screen and browse to its repository, as a person does.
fn with_the_repository_added() -> Stack {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack
}

/// What the page shows for a failed attempt: the cause the notice carries and its sentence.
fn notice(stack: &Stack) -> (String, String) {
    (
        stack.js_string("document.querySelector('.propose-failure').dataset.cause"),
        stack.text(".propose-failure-text"),
    )
}

#[test]
fn each_failed_propose_says_why_and_retry_proposes_the_rules() {
    let stack = with_the_repository_added();
    let faults = &stack.app_server().scan_faults;

    for case in &CASES {
        faults.fail_next(case.status, case.body);
        stack.click(".onboard-cta", "Propose rules");
        stack.wait_text(".propose-failure-text", case.says);
        let (cause, text) = notice(&stack);
        assert_eq!(cause, case.cause, "{text}");
        assert!(
            text.to_lowercase().contains("retry") && !text.to_lowercase().contains("scan"),
            "a plain sentence with a next step, in the word inspection: {text}"
        );
        // Nothing was proposed, and the button is not stuck on Proposing.
        stack.wait_text(".onboard-cta", "Propose rules");
        assert_eq!(
            stack.js_string("String(T.count('[data-tour=\"run-inspection\"]'))"),
            "0"
        );
        assert_eq!(faults.pending(), 0, "the forced answer was used");
    }

    // Retry, with the server answering for real now: the failure goes and the rules are proposed.
    stack.click(".propose-retry", "Retry");
    stack.wait_for(
        "the proposed rules",
        "T.count('[data-tour=\"run-inspection\"]') > 0",
    );
    assert_eq!(
        stack.js_string("String(T.count('.propose-failure'))"),
        "0",
        "a successful retry clears the failure"
    );
    stack.assert_no_model_calls();
}
