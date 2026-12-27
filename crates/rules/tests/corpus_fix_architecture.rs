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
    one_line(&format!("{} {}", r.title, option.directive))
}

/// The texts wrap their lines, so a phrase is looked for with one space between two words.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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
            "a PUT or a DELETE that leaves the same state",
            "A missing header is no fault by itself",
            "a unique constraint that lets one order or invoice have one payment",
            "a contact form, a password reset, a login code or another message that a person asks for",
        ],
        still_a_fault: &[
            "an endpoint with such an effect where nothing on the server recognizes the repeat, so the customer pays twice",
            "Neither does a key that the server makes anew for each request",
            "an `Idempotency-Key` header, or a key in the body or in a form field, that the server saves under a unique constraint",
            "when the code itself repeats a charge, an order or an email after a failure without a key, at low for an email",
        ],
        gone: &["POST, PUT, PATCH and DELETE", "Non-GET"],
    }])
    .await;
}

#[tokio::test]
async fn money_as_a_whole_number_of_cents_is_exact() {
    check(&[
        Case {
        rule: "ARCH-EXACT-DECIMALS-1",
        correct_code: &[
            "money as a whole number of the currency's minor unit, also in a JavaScript `Number`, which is exact for whole numbers up to 2^53 - 1",
            "How many decimals each currency has belongs to ARCH-CURRENCY-CONSISTENCY-1",
            "a whole number of cents multiplied by a rate and rounded to whole cents at once",
        ],
        still_a_fault: &[
            "such a value kept as a floating-point number with a fraction, in code (a JavaScript `Number` that holds 19.99, a Python `float`)",
            "(`real`, `float4`, `float8`, `double precision`, `float`",
            "when amounts are added, compared or sorted while they are text",
            "ARCH-CURRENCY-CONSISTENCY-1, which alone reports code that multiplies every currency by 100",
        ],
        gone: &[
            "integer-cents representations are not substitutes",
            "the currency's minor unit (such as cents)",
        ],
    },
        // The minor unit isn't a hundredth in every currency: 500 yen is 500.
        Case {
            rule: "ARCH-CURRENCY-CONSISTENCY-1",
            correct_code: &[
                "a factor of 100 where every currency that the code allows has two decimals",
            ],
            still_a_fault: &[
                "an amount multiplied or divided by 100 for a currency without decimals (JPY, KRW) or with three (KWD)",
            ],
            gone: &[],
        },
    ])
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
        correct_code: &[
            "data loaded on the server, such as in a Server Component or a route loader",
            "These are correct and outside of this",
            "loads its data by hand in one consistent way has chosen another way and has no fault",
        ],
        still_a_fault: &[
            "the same kind of data loaded by hand (`useEffect`, `fetch` and `useState`) in some components and through the library in others",
        ],
        gone: &["All UI data fetches"],
    }])
    .await;
}

#[tokio::test]
async fn an_appointment_keeps_its_local_time_and_zone_name() {
    check(&[
        Case {
            rule: "UI-UTC-DATES-1",
            correct_code: &[
                "a future appointment that is stored as its local time with the name of its zone",
                "a time that belongs to a place, such as a departure or opening hours, shown on the clock of that place with the zone named",
            ],
            still_a_fault: &[
                "is sent with its zone, in UTC or with an offset",
                "A time is sent or read without its zone",
                "A plain date is moved by a time zone",
                "The same kind of time formatted differently on several screens is low severity",
                "Text is formatted on the server with no time zone given, so people see the server's clock",
            ],
            gone: &["UTC everywhere"],
        },
        Case {
            rule: "ARCH-UTC-TIMESTAMPS-1",
            correct_code: &[
                "a local time kept with its zone name for an appointment or opening hours",
                "a time with another offset than UTC, because it names the same moment",
            ],
            still_a_fault: &[
                "a time without a zone that one part writes in one zone and another part reads in another",
            ],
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
            "model validations that this write runs, behind a list of permitted fields as in Rails",
            "a check in a service or an entry function that every caller goes through",
            "the same check made again further down",
            "a header or a field that the code doesn't use",
        ],
        still_a_fault: &[
            "a request value that reaches a write, an outside call or a decision with no check of its type, shape or range",
            "A type assertion such as `req.body as Transfer` and a TypeScript type check nothing at run time",
            "(`update_column` and `insert_all` skip them)",
        ],
        gone: &["never re-validate", "All HTTP input", "do not repeat those checks"],
    }])
    .await;
}

#[tokio::test]
async fn an_rfc_9457_problem_body_is_a_structured_error() {
    check(&[Case {
        rule: "ARCH-STRUCTURED-ERRORS-1",
        correct_code: &[
            "problem details as in RFC 9457",
            "an app whose endpoints answer `{ error: 'Not found' }` or another plain message with a fitting status",
            "These are correct and not a fault",
        ],
        still_a_fault: &[
            "a caller decides by the wording of an error message from the project's own API",
            "endpoints of one API put the error in different places and the code that reads it expects only one of them",
        ],
        gone: &[],
    }])
    .await;

    // RFC 9457 makes every member optional; no option may call them required.
    let corpus = corpus().await;
    let rule = corpus.get_by_id("ARCH-STRUCTURED-ERRORS-1").expect("rule");
    let form = rule
        .options
        .iter()
        .find(|o| o.id == "rfc9457-problem-details")
        .expect("the option");
    assert!(!form.violates);
    for words in [
        "use the `application/problem+json` form of RFC 9457",
        "all of them optional",
    ] {
        assert!(one_line(&form.directive).contains(words), "{words}");
    }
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
                "only product_id can need an index of its own",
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
        correct_code: &[
            "`no-store` set anywhere on the way, in the route, in shared middleware",
            "ordinary account data such as a name, an email address or settings sent with `private`, with `no-cache`",
        ],
        still_a_fault: &[
            "one with a secret is kept by no cache",
            "a GET response with a secret, or with especially sensitive data such as health, bank or identity document data, that the browser may keep because nothing marks it `no-store`",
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
        correct_code: &["`yaml.safe_load()` and `yaml.load()` with one of these four loaders"],
        still_a_fault: &[
            "PyYAML's `yaml.load()` with any loader but `SafeLoader`, `CSafeLoader`, `BaseLoader` or `CBaseLoader`",
            "as grave as the others before PyYAML 5.4 and medium from 5.4 on",
            "FullLoader on data from outside, also where PyYAML 5 takes it because no loader is named, is a fault too",
            "`yaml.unsafe_load()`",
            "`pickle.load()` or `pickle.loads()` or a library that uses pickle underneath",
            "PHP's `unserialize()`",
            "Ruby's `Marshal.load`",
            ".NET's BinaryFormatter and its relatives",
            "Data that users or other systems can change is never loaded with a deserializer that can run code",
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
            correct_code: &["a few repeated lines, such as one useState call"],
            still_a_fault: &[
                "the same mechanism with the same behavior written out again in two or more components",
            ],
            gone: &[],
        },
        Case {
            rule: "SEC-NO-VENDOR-TOKEN-1",
            correct_code: &["Firebase web configuration"],
            still_a_fault: &[
                "a Google key used on a server, such as one for Gemini",
                "never stands in a committed file",
            ],
            gone: &[],
        },
        Case {
            rule: "ARCH-MULTI-WRITE-ATOMIC-1",
            correct_code: &[
                "held in the surrounding context",
                "in one database function",
                "a repository method that opens a transaction for its own writes",
            ],
            still_a_fault: &[
                "such as several Supabase client calls in a row or separate commits",
                "A call on the pool or the base client while the others use the transaction runs outside it",
            ],
            gone: &["is forbidden", "is not used"],
        },
    ])
    .await;
}

/// The four rules about a layer for the database, in the order in which one of them speaks.
const LAYER_RULES: [&str; 4] = [
    "ARCH-STRICT-LAYERING-1",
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
     "an app that calls the database directly from its pages and handlers everywhere, because it has no layer",
     "an app organized by feature, where each feature's folder holds its own handler, logic and database calls",
     "pages, handlers and actions that call one data module or a query function directly, with no services between",
     "a service or a handler that opens the transaction or receives the session and only hands it to the layer",
 ],
 still_a_fault: &[
     "at least two thirds of its database calls go through it",
     "a page, a route handler, a controller, a server action, a job or other code of such an app that reads or writes the app's tables directly, past the layer",
     "are one problem, not one each",
     "Whether the caller may see or change the data is a separate question",
 ],
 gone: &["Strict layering: services orchestrate", "Handlers never touch the database directly"],
 },
        Case {
 rule: LAYER_RULES[1],
 correct_code: &[
     "An app that calls the database directly has no repositories and breaks nothing here",
     "one shared data module for the whole app",
 ],
 still_a_fault: &[
     "the same query with its conditions, or the same write, written out in two or more repositories",
     "A call that goes around the repositories is covered by the convention on an app's database layer",
 ],
 gone: &[],
 },
        Case {
 rule: LAYER_RULES[2],
 correct_code: &[
     "an ORM class, with or without a base class of the library",
     "An app without repositories breaks nothing here",
 ],
 still_a_fault: &["a result that still needs a session or a connection that is already closed"],
 gone: &[],
 },
        Case {
 rule: LAYER_RULES[3],
 correct_code: &[
     "they import one shared client or repository module",
     "a service that depends on a class or a module and not on an interface",
 ],
 still_a_fault: &[
     "opens a connection pool, an engine or another long-lived connection of its own",
     "to the same database for which the app already has one",
 ],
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
        (
            LAYER_RULES[1],
            "the-domain-layer-declares-no-repository-abstract",
        ),
    ] {
        assert!(!violates(rule, option), "{rule}: {option} is no fault");
    }
    assert!(violates(LAYER_RULES[0], "has-layers-and-goes-around-them"));
    assert_eq!(
        corpus.get_by_id(LAYER_RULES[0]).expect("the rule").kind,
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
        (
            LAYER_RULES[1],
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

/// The label is what the conventions part prints as what the code does, so one of these rules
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
                "Firebase Authentication (`getAuth`)",
                "any other auth library whose documentation says so",
                "a login lasts until the account is changed, disabled or deleted, and that the server can end it (`revokeRefreshTokens`)",
                "a script that gets into the page can read the login",
                "no unsafe HTML and a content security policy",
                "Sending the token along with a request is not storing it",
                "are made for the browser and are not secret keys",
            ],
            still_a_fault: &[
                "No code of the app calls localStorage.setItem, sessionStorage.setItem",
                "document.cookie, which cannot carry HttpOnly",
                "`supabase.auth.getSession()` or `user.getIdToken()`",
                "the serious case above",
                "A setting that moves the login out of memory into a place that scripts can read is the app's own choice and is the serious case",
                "Whether requests are protected against forgery is covered by SEC-CSRF-SERVER-RENDERED-FORMS-1",
                "No secret key",
                "Breaking this is high severity",
                "cookies of @supabase/ssr are not HttpOnly either",
            ],
            gone: &["Session and auth tokens never live in JS-accessible storage"],
        },
        Case {
            rule: "ARCH-TOKEN-REFRESH-ROTATION-1",
            correct_code: &[
                "an access token lasts one hour by default",
                "A project that doesn't mention these settings is not at fault",
                "Firebase Authentication is another: its tokens last an hour and its refresh token ends when the account is changed, disabled or deleted",
                "All Supabase settings for tokens belong to SUPABASE-AUTH-SESSION-LIFETIME-1 alone where that rule is in your list",
            ],
            still_a_fault: &[
                "`enable_refresh_token_rotation = false`",
                "is a fault, high at least, because the same refresh token can then be used again and again",
                "when a refresh token that a browser or a mobile app holds has no end, or when the server can't end it",
                "an access token for a person's login that lives for days or longer and that the server accepts by its signature alone",
            ],
            gone: &["not hours or days"],
        },
        Case {
            rule: "SEC-CSRF-SERVER-RENDERED-FORMS-1",
            correct_code: &[
                "a comparison of the Origin or Referer header with the app's own origin",
                "an anti-forgery token that the server verifies",
            ],
            still_a_fault: &[
                "a handler that changes data, identifies the user by a cookie and has none of the protections below",
            ],
            gone: &[],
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
        .and_then(|o| o.remediation.as_deref().map(one_line))
        .expect("a fix");
    let cookie = fix.find("Set-Cookie response header").expect("the cookie");
    let next = fix
        .find(
            "In the same step check the origin or a token on every request that changes something",
        )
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
        .and_then(|o| o.remediation.as_deref().map(one_line))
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
