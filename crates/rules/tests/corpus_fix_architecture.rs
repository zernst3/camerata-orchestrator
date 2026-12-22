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
            "Money may also be an integer count of the minor unit of that currency, which isn't always a hundredth",
            "500 yen is 500",
            "An app that only handles currencies with cents may use 100",
            "a JavaScript Number that only ever holds whole minor units",
        ],
        still_a_fault: &[
            "never by binary floating-point",
            "not REAL or DOUBLE",
            "A string is not a substitute",
            "ARCH-CURRENCY-CONSISTENCY-1: that rule, and not this one, reports code that multiplies or divides every currency by 100",
        ],
        gone: &[
            "integer-cents representations are not substitutes",
            "the currency's minor unit (such as cents)",
        ],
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
            "`process.env.NODE_ENV === 'development'`",
            "the message of the app's own error class or of a framework's HTTP exception, when the app wrote it",
            "the field errors of a validation library",
            "a missing correlation id",
        ],
        still_a_fault: &[
            "The fault is the raw text of a caught error in an HTTP response",
            "`new AppError(dbError.message)`",
            "`NODE_ENV !== 'production'`",
            "staging",
        ],
        gone: &[
            "This holds in every environment, not only production",
            "never by forwarding the exception's own",
        ],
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
        correct_code: &[
            "enforces its own business rules when it is created or changed",
            "model validations behind a list of permitted fields, as in Rails",
            "a check in a service or an entry function that every caller goes through",
            "the same check made again further down",
            "a header or a field that the code doesn't use",
        ],
        still_a_fault: &[
            "a request value that reaches a write, an outside call or a decision with no check of its type, shape or range",
            "A type assertion such as `req.body as Transfer` checks nothing at run time.",
            "(`update_column` and `insert_all` don't)",
        ],
        gone: &["never re-validate", "All HTTP input", "do not repeat those checks"],
    }])
    .await;
}

#[tokio::test]
async fn an_rfc_9457_problem_body_is_a_structured_error() {
    check(&[Case {
        rule: "ARCH-STRUCTURED-ERRORS-1",
        correct_code: &["RFC 9457", "application/problem+json", "is accepted too"],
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
            correct_code: &[
                "primary key, unique constraint or index whose first column is the foreign key",
                "an index that another migration adds, also a later one",
                "an index that the framework or the database makes on its own",
                "a small table that doesn't grow",
                "a column that no query uses and whose parent rows are never deleted",
            ],
            still_a_fault: &[
                "a foreign-key column with no index in the final schema",
                "only product_id needs an index of its own",
            ],
            gone: &["the same migration adds an index on it"],
        },
        Case {
            rule: "SQL-DB-INDEX-2",
            correct_code: &[
                "most efficient when the query constrains its leading columns",
                "a query that runs rarely, such as a report or an admin search",
                "an index that a later migration adds",
            ],
            still_a_fault: &[
                "frequently queried AND selective",
                "picks few rows out of a growing table by a column that no index in the final schema serves",
            ],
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
            correct_code: &[
                "a transaction that the framework or the context holds",
                "a database function that does all the writes",
                "a repository method that opens a transaction for its own writes",
            ],
            still_a_fault: &[
                "repository calls that belong together each open and commit a transaction of their own",
                "one of them runs on the pool or the base client while the others use the transaction",
            ],
            gone: &["is forbidden", "is not used"],
        },
    ])
    .await;
}

/// The five rules about a layer for the database, in the order in which one of them speaks.
const LAYER_RULES: [&str; 5] = [
    "ARCH-STRICT-LAYERING-1",
    "ARCH-HANDLER-NO-DB-1",
    "ARCH-REPO-PER-AGGREGATE-1",
    "ARCH-REPO-RETURNS-DOMAIN-1",
    "ARCH-SERVICE-DI-1",
];

/// Owner's ruling of 2026-12-22 (#1221), answer 1.
#[tokio::test]
async fn an_app_without_a_layer_for_its_database_breaks_no_layer_rule() {
    check(&[
        Case {
            rule: LAYER_RULES[0],
            correct_code: &[
                "calls the database directly from its pages and handlers everywhere has no such layer and breaks nothing here",
                "An app organized by feature",
                "transaction flow control belongs in services",
            ],
            still_a_fault: &[
                "at least two thirds of its database calls go through it",
                "goes around the layer, and that is a fault",
                "are one problem, not one each",
                "Whether the caller may see or change the data is a separate question",
            ],
            gone: &["Strict layering: services orchestrate"],
        },
        Case {
            rule: LAYER_RULES[1],
            correct_code: &["has no such layer and breaks nothing here"],
            still_a_fault: &[
                "at least two thirds of its database calls go through it",
                "contain no direct database-handle calls",
                "a place that breaks both is one problem, under that rule",
                "Whether the caller may see or change the data is a separate question",
            ],
            gone: &["Handlers never touch the database directly"],
        },
        Case {
            rule: LAYER_RULES[2],
            correct_code: &["an app without repositories breaks nothing here"],
            still_a_fault: &["Each domain aggregate has its own repository abstraction"],
            gone: &[],
        },
        Case {
            rule: LAYER_RULES[3],
            correct_code: &[
                "A plain class that an ORM saves counts as a domain type",
                "calls the database directly and has none breaks nothing here",
            ],
            still_a_fault: &["Repository methods take and return domain types only"],
            gone: &[],
        },
        Case {
            rule: LAYER_RULES[4],
            correct_code: &["has nothing to inject and breaks nothing here"],
            still_a_fault: &["never on concrete persistence implementations"],
            gone: &[],
        },
    ])
    .await;
}

#[tokio::test]
async fn having_no_layer_is_an_equal_option_and_going_around_one_is_the_fault() {
    let corpus = corpus().await;
    let violates = |rule: &str, option: &str| {
        let r = corpus.get_by_id(rule).expect("the rule");
        r.options
            .iter()
            .find(|o| o.id == option)
            .unwrap_or_else(|| panic!("{rule} must offer {option}"))
            .violates
    };
    for (rule, option) in [
        (
            LAYER_RULES[0],
            "controllers-services-and-repositories-are-not-se",
        ),
        (
            LAYER_RULES[0],
            "vertical-slice-architecture-organize-by-feature",
        ),
        (LAYER_RULES[1], "handlers-may-query-the-database-directly"),
        (
            LAYER_RULES[2],
            "the-domain-layer-declares-no-repository-abstract",
        ),
    ] {
        assert!(!violates(rule, option), "{rule}: {option} is no fault");
    }
    assert!(violates(LAYER_RULES[0], "has-layers-and-goes-around-them"));
    assert!(violates(
        LAYER_RULES[1],
        "some-handlers-go-around-the-layer"
    ));
    assert_eq!(
        corpus.get_by_id(LAYER_RULES[1]).expect("the rule").kind,
        Some(camerata_rules::RuleKind::DefaultWithExceptions)
    );
}

/// The text of an option that lost its fault mark is advice from then on: whoever follows it must
/// still check access and pass values as parameters.
#[tokio::test]
async fn the_option_without_a_layer_still_asks_for_the_access_check() {
    let corpus = corpus().await;
    for (rule, option) in [
        (
            LAYER_RULES[0],
            "controllers-services-and-repositories-are-not-se",
        ),
        (LAYER_RULES[1], "handlers-may-query-the-database-directly"),
        (
            LAYER_RULES[2],
            "the-domain-layer-declares-no-repository-abstract",
        ),
    ] {
        let r = corpus.get_by_id(rule).expect("the rule");
        let o = r
            .options
            .iter()
            .find(|o| o.id == option)
            .expect("the option");
        for words in [
            "checks who may see or change the record itself",
            "passes values as parameters",
        ] {
            assert!(o.directive.contains(words), "{rule}: missing `{words}`");
        }
    }
}

/// The label is what the conventions part prints as what the code does, so one rule of the five
/// carries the owner's sentence, and only one.
#[tokio::test]
async fn one_rule_describes_the_small_app_in_the_owners_words() {
    const SENTENCE: &str = "Pages and handlers call the database directly. That is fine for a small app. As it grows, a change to a table touches more places.";
    let corpus = corpus().await;
    let with_it: Vec<&str> = LAYER_RULES
        .into_iter()
        .filter(|rule| {
            let r = corpus.get_by_id(rule).expect("the rule");
            r.options.iter().any(|o| o.label == SENTENCE && !o.violates)
        })
        .collect();
    assert_eq!(with_it, vec!["ARCH-REPO-PER-AGGREGATE-1"]);
}

/// Owner's ruling of 2026-12-22 (#1221), answer 2.
#[tokio::test]
async fn a_librarys_default_place_for_the_login_is_one_low_problem() {
    check(&[
        Case {
            rule: "UI-AUTH-TOKEN-STORAGE-1",
            correct_code: &[
                "one low severity problem for the whole app and not one for each place",
                "`createClient` from @supabase/supabase-js",
                "Firebase\nAuthentication (`getAuth`)",
                "any other auth library whose documentation says so",
                "a login lasts\nuntil the account is changed, disabled or deleted, and that the server can end it (`revokeRefreshTokens`)",
                "a script\nthat gets into the page can read the login",
                "no unsafe HTML and a content security policy",
                "Sending the token along with a request is not storing it",
                "are made for the browser and are not secret keys",
            ],
            still_a_fault: &[
                "No code of the app calls localStorage.setItem, sessionStorage.setItem",
                "document.cookie, which cannot carry HttpOnly",
                "`supabase.auth.getSession()` or `user.getIdToken()`",
                "the serious case above",
                "A setting that moves the login to a less safe place than the library's\ndefault is the app's own choice and is the serious case",
                "checks the origin or a token on every request that changes something",
                "No secret key",
                "usually high severity",
                "cookies of @supabase/ssr are not HttpOnly either",
            ],
            gone: &["Session and auth tokens never live in JS-accessible storage"],
        },
        Case {
            rule: "ARCH-TOKEN-REFRESH-ROTATION-1",
            correct_code: &[
                "at most an hour",
                "leaves these settings alone or does not mention them is not at fault",
                "The app can't change that, so it is no fault here",
                "that rule reports the setting and this one stays silent about it",
            ],
            still_a_fault: &[
                "`enable_refresh_token_rotation = false`",
                "where it isn't, this rule reports it",
                "revokes every token in that token's family",
            ],
            gone: &["not hours or days"],
        },
    ])
    .await;
}

/// The browser attaches a cookie by itself, so whoever follows the fix needs the next step in the
/// same text (B3 of PR 1708).
#[tokio::test]
async fn the_fix_that_sends_to_a_cookie_names_the_step_against_forged_requests() {
    let corpus = corpus().await;
    let fix = corpus
        .get_by_id("UI-AUTH-TOKEN-STORAGE-1")
        .and_then(|r| r.resolved_option(None))
        .and_then(|o| o.remediation.clone())
        .expect("a fix");
    let cookie = fix.find("Set-Cookie response header").expect("the cookie");
    let next = fix
        .find("Then check the origin or a token on\nevery request that changes something.")
        .expect("the next step");
    assert!(cookie < next, "{fix}");
}

/// MITRE deprecated CWE-613 and prohibits it for a finding. The two Supabase rules that still
/// name it here are corrected on their own branch.
#[tokio::test]
async fn the_rotation_rule_cites_the_two_entries_that_replaced_cwe_613() {
    let corpus = corpus().await;
    let r = corpus
        .get_by_id("ARCH-TOKEN-REFRESH-ROTATION-1")
        .expect("the rule");
    let urls: Vec<&str> = r.sources.iter().map(|s| s.url.as_str()).collect();
    for id in ["1463", "1464"] {
        let url = format!("https://cwe.mitre.org/data/definitions/{id}.html");
        assert!(urls.contains(&url.as_str()), "{urls:?}");
    }
    assert!(!urls.iter().any(|u| u.contains("/613.")), "{urls:?}");
}

/// Supabase's cookies are not HttpOnly, so no text may sell them as the cure.
#[tokio::test]
async fn the_advice_never_says_that_library_cookies_make_the_login_safe() {
    let corpus = corpus().await;
    let r = corpus
        .get_by_id("UI-AUTH-TOKEN-STORAGE-1")
        .expect("the rule");
    let fix = r
        .resolved_option(None)
        .and_then(|o| o.remediation.clone())
        .expect("a fix");
    assert!(fix.contains("its cookies are not HttpOnly"), "{fix}");
    assert!(fix.contains("can still read them"), "{fix}");
}

/// A correct and an unsafe file, and the lines of the unsafe one that the rule's text names.
struct Planted {
    rule: &'static str,
    right_code: &'static str,
    unsafe_code: &'static str,
    /// The call as it stands in the unsafe file and the words of the rule that name it.
    fault: &'static [(&'static str, &'static str)],
}

const PLANTED: &[Planted] = &[
    Planted {
        rule: "UI-AUTH-TOKEN-STORAGE-1",
        right_code: include_str!("fixtures/corpus_fix_architecture/login_library_default_right.ts"),
        unsafe_code: include_str!("fixtures/corpus_fix_architecture/login_own_copy_unsafe.ts"),
        fault: &[
            ("localStorage.setItem(", "localStorage.setItem"),
            ("sessionStorage.setItem(", "sessionStorage.setItem"),
            ("document.cookie =", "document.cookie"),
        ],
    },
    Planted {
        rule: "UI-AUTH-TOKEN-STORAGE-1",
        right_code: include_str!(
            "fixtures/corpus_fix_architecture/login_other_library_default_right.ts"
        ),
        unsafe_code: include_str!(
            "fixtures/corpus_fix_architecture/login_less_safe_setting_unsafe.ts"
        ),
        fault: &[(
            "cacheLocation: \"localstorage\"",
            "cacheLocation: \"localstorage\"",
        )],
    },
    Planted {
        rule: "ARCH-TOKEN-REFRESH-ROTATION-1",
        right_code: include_str!("fixtures/corpus_fix_architecture/rotation_default_right.toml"),
        unsafe_code: include_str!("fixtures/corpus_fix_architecture/rotation_off_unsafe.toml"),
        fault: &[(
            "enable_refresh_token_rotation = false",
            "enable_refresh_token_rotation = false",
        )],
    },
    Planted {
        rule: "ARCH-CURRENCY-CONSISTENCY-1",
        right_code: include_str!("fixtures/corpus_fix_architecture/yen_right.ts"),
        unsafe_code: include_str!("fixtures/corpus_fix_architecture/yen_unsafe.ts"),
        fault: &[
            (
                "amount * 100",
                "multiplied or divided by 100 for a currency without decimals (JPY, KRW)",
            ),
            (
                "amount / 100",
                "multiplied or divided by 100 for a currency without decimals (JPY, KRW)",
            ),
        ],
    },
];

/// The planted files are for the runs with a real model. Here they are only held to the text: the
/// unsafe file does what the rule names, and the correct one does not.
#[tokio::test]
async fn planted_unsafe_files_do_what_the_text_names_and_their_twins_do_not() {
    let corpus = corpus().await;
    for p in PLANTED {
        let text = sent_to_the_finder(&corpus, p.rule);
        for (code, words) in p.fault {
            assert!(p.unsafe_code.contains(code), "{}: no `{code}`", p.rule);
            assert!(!p.right_code.contains(code), "{}: `{code}`", p.rule);
            assert!(text.contains(words), "{}: `{words}` not named", p.rule);
        }
    }
}
