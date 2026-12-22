//! The 2027-Q1 corpus review found universal, api-layer, sql and ui rules whose text called
//! correct code a fault, or let a real fault pass.
//!
//! The AI finder is sent the title and the DEFAULT option's directive, so that text decides what
//! gets reported. No model runs here. Each case pins three things about the text that is sent:
//! - `correct_code`: the words that keep correct code silent;
//! - `still_a_fault`: the words that keep the unsafe case reported, so an exception cannot
//!   quietly grow into a hole;
//! - `gone`: the wrong statement, which must not come back.
//!
//! The reasons and the sources are in `docs/corpus-reviews/2027-Q1/fixes/architecture.md`.

use camerata_rules::{corpus_path, load_corpus_lenient, RuleSet};

struct Case {
    rule: &'static str,
    correct_code: &'static [&'static str],
    still_a_fault: &'static [&'static str],
    gone: &'static [&'static str],
}

async fn corpus() -> RuleSet {
    let (corpus, errors) = load_corpus_lenient(&corpus_path()).await;
    assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
    corpus
}

/// The title and the default directive of `rule`: what the finder is sent.
fn sent_to_the_finder(corpus: &RuleSet, rule: &str) -> String {
    let r = corpus
        .get_by_id(rule)
        .unwrap_or_else(|| panic!("{rule} must be in the corpus"));
    let option = r
        .resolved_option(None)
        .or_else(|| r.options.first())
        .unwrap_or_else(|| panic!("{rule} must have an option"));
    format!("{}\n{}", r.title, option.directive)
}

async fn check(cases: &[Case]) {
    let corpus = corpus().await;
    let mut wrong: Vec<String> = Vec::new();
    for case in cases {
        let text = sent_to_the_finder(&corpus, case.rule);
        for (what, words) in [
            ("correct code is not named as correct", case.correct_code),
            ("the unsafe case is no longer named", case.still_a_fault),
        ] {
            for w in words.iter().filter(|w| !text.contains(**w)) {
                wrong.push(format!("{}: {what}: missing `{w}`", case.rule));
            }
        }
        for w in case.gone.iter().filter(|w| text.contains(**w)) {
            wrong.push(format!("{}: the wrong statement is back: `{w}`", case.rule));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
async fn a_put_or_delete_that_repeats_safely_needs_no_idempotency_key() {
    check(&[Case {
        rule: "ARCH-IDEMPOTENCY-KEYS-1",
        correct_code: &[
            "PUT and DELETE are idempotent by definition",
            "needs a key only when each repeated call triggers a new external effect",
        ],
        still_a_fault: &[
            "POST and PATCH endpoints that produce external side effects",
            "require an Idempotency-Key header",
            "such as another charge, email or job",
        ],
        gone: &["POST, PUT, PATCH and DELETE", "Non-GET"],
    }])
    .await;
}

#[tokio::test]
async fn money_as_a_whole_number_of_cents_is_exact() {
    check(&[Case {
        rule: "ARCH-EXACT-DECIMALS-1",
        correct_code: &[
            "Money may also be an integer count of the currency's minor unit",
            "a JavaScript Number that only ever holds whole minor units",
        ],
        still_a_fault: &[
            "never by binary floating-point",
            "not REAL or DOUBLE",
            "A string is not a substitute",
        ],
        gone: &["integer-cents representations are not substitutes"],
    }])
    .await;
}

#[tokio::test]
async fn a_framework_error_page_limited_to_development_is_no_leak() {
    check(&[Case {
        rule: "ARCH-NO-LEAKY-ERROR-DETAILS-1",
        correct_code: &[
            "own developer error page",
            "only when the environment is explicitly set to development",
        ],
        still_a_fault: &[
            "never by forwarding the exception's own `.message`, `.stack`, `.detail` or `.hint`",
            "`NODE_ENV !== 'production'`",
            "staging",
        ],
        gone: &["This holds in every environment, not only production"],
    }])
    .await;
}

#[tokio::test]
async fn data_loaded_on_the_server_needs_no_query_library() {
    check(&[Case {
        rule: "UI-QUERY-LIBRARY-1",
        correct_code: &["React Server Component", "outside this rule"],
        still_a_fault: &["manual useState plus useEffect plus fetch"],
        gone: &["All UI data fetches"],
    }])
    .await;
}

#[tokio::test]
async fn an_appointment_keeps_its_local_time_and_zone_name() {
    check(&[
        Case {
            rule: "UI-UTC-DATES-1",
            correct_code: &["A future event agreed in local time", "time zone name"],
            still_a_fault: &[
                "Timestamps are stored and transmitted in UTC",
                "goes through one project-level helper",
                "Direct calls to the platform's locale-aware formatting",
            ],
            gone: &["UTC everywhere"],
        },
        Case {
            rule: "ARCH-UTC-TIMESTAMPS-1",
            correct_code: &["a future event agreed in local time", "time zone name"],
            still_a_fault: &["never an offset-bearing or naive type"],
            gone: &[],
        },
    ])
    .await;
}

#[tokio::test]
async fn a_domain_type_that_guards_its_own_rules_is_no_second_validation() {
    check(&[Case {
        rule: "ARCH-BOUNDARY-VALIDATION-1",
        correct_code: &["enforces its own business rules when it is created or changed"],
        still_a_fault: &[
            "All HTTP input (body, query, path, headers) is parsed and validated",
            "do not repeat those checks",
        ],
        gone: &["never re-validate"],
    }])
    .await;
}

#[tokio::test]
async fn an_rfc_9457_problem_body_is_a_structured_error() {
    check(&[Case {
        rule: "ARCH-STRUCTURED-ERRORS-1",
        correct_code: &["RFC 9457", "application/problem+json", "conforms too"],
        still_a_fault: &["Every 4xx and 5xx response uses the same shape"],
        gone: &[],
    }])
    .await;

    // RFC 9457 makes every member optional; no option may call them required.
    let corpus = corpus().await;
    let rule = corpus.get_by_id("ARCH-STRUCTURED-ERRORS-1").expect("rule");
    for option in &rule.options {
        assert!(
            !option.directive.contains("required members"),
            "{}: {}",
            option.id,
            option.directive
        );
    }
}

#[tokio::test]
async fn a_composite_key_that_starts_with_the_foreign_key_is_its_index() {
    check(&[
        Case {
            rule: "SQL-DB-INDEX-1",
            correct_code: &["primary key or index whose first column is the foreign key"],
            still_a_fault: &["the same migration adds an index on it"],
            gone: &[],
        },
        Case {
            rule: "SQL-DB-INDEX-2",
            correct_code: &["most efficient when the query constrains its leading columns"],
            still_a_fault: &["frequently queried AND selective"],
            gone: &["for the index to be used at all"],
        },
    ])
    .await;
}

#[tokio::test]
async fn only_no_store_keeps_a_token_out_of_a_cache() {
    check(&[Case {
        rule: "ARCH-NO-STORE-SENSITIVE-RESPONSES-1",
        correct_code: &["sets Cache-Control: no-store explicitly"],
        still_a_fault: &[
            "private, no-cache or max-age=0 without no-store is not enough",
            "not merely omitting a caching header",
        ],
        gone: &["equivalent"],
    }])
    .await;

    let corpus = corpus().await;
    let rule = corpus
        .get_by_id("ARCH-NO-STORE-SENSITIVE-RESPONSES-1")
        .expect("rule");
    let applies_when = rule.qualifies().unwrap_or_default();
    assert!(!applies_when.contains("equivalent"), "{applies_when}");
}

#[tokio::test]
async fn full_loader_is_not_called_safe() {
    check(&[Case {
        rule: "SEC-NO-UNSAFE-DESERIALIZATION-1",
        correct_code: &["yaml.safe_load() or yaml.load(Loader=SafeLoader)"],
        still_a_fault: &[
            "yaml.load without SafeLoader",
            "PyYAML version older than 5.4",
            "FullLoader is not a recommended loader for untrusted input in any version",
            "yaml.unsafe_load",
            "pickle/cPickle/_pickle .load/.loads",
            "PHP unserialize()",
            "Ruby Marshal.load/restore",
            "BinaryFormatter/NetDataContractSerializer/LosFormatter/ObjectStateFormatter",
            "never called on data whose origin is not fully trusted",
        ],
        gone: &["SafeLoader/FullLoader"],
    }])
    .await;
}

#[tokio::test]
async fn small_exceptions_the_sources_state_are_in_the_text() {
    check(&[
        Case {
            rule: "UI-SHARED-PRIMITIVE-1",
            correct_code: &["A few repeated lines"],
            still_a_fault: &["Do not hand-write the same mechanism again"],
            gone: &[],
        },
        Case {
            rule: "SEC-NO-VENDOR-TOKEN-1",
            correct_code: &["Firebase web configuration"],
            still_a_fault: &["Google API keys", "are never written into source files"],
            gone: &[],
        },
        Case {
            rule: "ARCH-EXPLICIT-TX-1",
            correct_code: &["is not used"],
            still_a_fault: &["Repositories never open or close transactions"],
            gone: &["is forbidden"],
        },
    ])
    .await;
}
