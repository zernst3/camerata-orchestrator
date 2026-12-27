//! The floor for missing access raises every row of the agent whose text says "unauthenticated". What
//! else the row says takes nothing away: no words tell a harmless one from a missing check.

use super::agent_finder::reply::FINDER_PROBLEM_CAPTURE;
use super::*;

const LABELS: &[&str] = &[
    "AI-UNPROTECTED-ENDPOINT",
    "AI-UNCHECKED-SERVER-ACTION",
    "AI-UNVERIFIED-WEBHOOK",
    "AI-ROUNDING",
    "AI-WORDING",
    "ARCH-BOUNDARY-VALIDATION-1",
    "ARCH-PAYMENT-MATCHES-ORDER-1",
    "ARCH-RESPONSE-FIELD-PROJECTION-1",
    "SEC-NO-RAW-SQL-CONCAT-1",
    "ARCH-PATH-STAYS-IN-FOLDER-1",
];

const HEADLINES: &[&str] = &[
    "The refund route does not require authentication",
    "The refund route doesn't require a login",
    "The refund route lacks authentication",
    "The refund route does not check authentication",
    "The refund route never verifies the session",
    "The refund route skips the login check",
    "The refund route is missing a session check",
    "The refund route accepts anonymous requests",
    "The refund route is not behind the login",
    "The refund route is left out of the middleware",
    "Refunds can be made by people who are not signed in",
    "The refund action runs without verifying the user",
    "The payment webhook never verifies the signature",
    "The refund route takes any amount",
    "The tide table rounds the heights in two ways",
    "The refund amount is rounded twice",
    "A typo in the matcher leaves the refund route out",
    "The page misspells a word",
];

/// Every headline with each of `texts` is rated at least `expected`, under every label.
fn all_are_at_least(expected: &str, texts: &[&str]) {
    let mut wrong = Vec::new();
    for rule in LABELS {
        for title in HEADLINES {
            for text in texts {
                let mut f = Finding {
                    repo: "acme/harbour".to_string(),
                    path: "src/tides.ts".to_string(),
                    line: 7,
                    rule_id: (*rule).to_string(),
                    severity: "medium".to_string(),
                    detail: format!("{title}{HEADLINE_SEP}{text}"),
                    ..Finding::default()
                };
                f.captures
                    .insert(FINDER_PROBLEM_CAPTURE.to_string(), "1".to_string());
                let severity = apply_severity_calibration_rules(vec![f]).remove(0).severity;
                if severity_rank(&severity) < severity_rank(expected) {
                    wrong.push(format!("{rule}: {title}: {text}: {severity}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_write_or_private_data_is_critical_whatever_else_the_row_says() {
    all_are_at_least(
        "critical",
        &[
            "An unauthenticated caller can post any order id and the refund is written, which can update every order.",
            "It never checks the login, so an unauthenticated caller can update every order.",
            "Unauthenticated visitors see it too, with the password of each keeper.",
        ],
    );
}

#[test]
fn the_word_raises_the_row_to_high_whatever_else_it_says() {
    all_are_at_least(
        "high",
        &[
            "An unauthenticated caller gets an answer.",
            "One page rounds up and one down, and unauthenticated visitors see it too.",
            "The route replies with the word \"unauthenticated\" and then goes on to list the boats.",
            "The glossary explains the word \"unauthenticated\" twice.",
            // Tried beside the examples of the reviews.
            "The page spells the word unauthenticated wrong and shows the boats all the same.",
            "The text says unauthenticated, and the list comes back anyway.",
            "The word \"unauthenticated\" is only logged.",
            "The status is unauthenticated and the heights are sent with it.",
            "Unauthenticated is spelled in two ways, so the matcher finds one of them.",
            "The label unauthenticated is translated, and the comparison with it fails.",
            "The heights are rounded for unauthenticated visitors only.",
            "A typo in \"unauthenticated\" lets the request through.",
            "The unauthenticated page is misaligned.",
            "The test is named unauthenticated and covers nothing.",
        ],
    );
}
