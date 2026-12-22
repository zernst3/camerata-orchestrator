//! The JavaScript rules whose text reported correct code or left out a real problem, found wrong by
//! the review of 2027-Q1 (#1221, #1639). A model reads these rules, so what can be held here is the
//! text it reads: for each rule the correct case is named as conforming, the unsafe case is still
//! named as the fault and the sentence that was wrong is gone. The two halves stand side by side on
//! purpose. A later edit that widens an exception until the fault is gone fails the second half.
//!
//! The parts that code decides have their own tests: the version defaults of TypeScript and Angular
//! in `crates/server/src/version_defaults/tests.rs`, the React hooks plugin in
//! `crates/server/src/scan_tools/tests_run.rs`.

use camerata_rules::{corpus_path, load_corpus, Rule, RuleSet};

struct Correction {
    rule: &'static str,
    /// The option the project should follow, and what its directive says about the correct case.
    good: &'static str,
    correct_case: &'static str,
    /// The option that names the fault, and what its directive says.
    fault: &'static str,
    unsafe_case: &'static str,
    /// What the rule said and no page of the publisher supports.
    gone: &'static str,
}

const CORRECTIONS: &[Correction] = &[
    Correction {
        rule: "JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1",
        good: "effect-and-memo-dependency-arrays-list-every-reactive-value-the-body-reads",
        correct_case:
            "A function returned by useEffectEvent (React 19.2 and later) is never listed.",
        fault: "dependency-arrays-are-trimmed-to-control-when-ef",
        unsafe_case: "omitting values the body reads",
        gone: "moving values out of the effect or splitting it)",
    },
    Correction {
        rule: "JAVASCRIPT-REACT-RULES-OF-HOOKS-1",
        good: "hooks-are-called-only-at-the-top-level-of-components-or-other-hooks",
        correct_case:
            "it may be called inside conditionals and loops, but not inside a try/catch block",
        fault: "hooks-may-be-called-conditionally-or-inside-loop",
        unsafe_case: "hooks may be called conditionally or inside loops",
        gone: "nested functions or after an early return",
    },
    Correction {
        rule: "JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1",
        good: "the-compiler-runs-in-strict-mode",
        correct_case:
            "From TypeScript 6.0 strict is on by default, so a tsconfig without the line conforms",
        fault: "the-compiler-runs-with-strict-mode-off-or-with-i",
        unsafe_case: "\"strict\": false, or no strict line before TypeScript 6.0",
        gone: "tsconfig sets \"strict\": true at the root, enabling",
    },
    Correction {
        rule: "JAVASCRIPT-NEXT-DUAL-API-1",
        good: "two-sanctioned-api-helpers-client-vs-server-only",
        correct_case:
            "A data library such as SWR or React Query whose fetcher is that helper conforms",
        fault: "api-calls-are-made-via-raw-fetch-at-each-call-si",
        unsafe_case: "API calls are made via raw fetch at each call site",
        gone: "automatic request memoization and caching",
    },
    Correction {
        rule: "JAVASCRIPT-TESTING-DETERMINISTIC-1",
        good: "tests-are-deterministic-clocks-timers-and-randoms-are-controlled",
        correct_case:
            "Waiting for an asynchronous result with waitFor or a findBy query, as Testing Library \
                       documents it, conforms.",
        fault: "tests-use-real-timers-and-may-include-live-network-calls",
        unsafe_case: "on the real clock with fixed sleeps",
        gone: "waitFor helpers",
    },
    Correction {
        rule: "JAVASCRIPT-NO-VAR-1",
        good: "bindings-are-declared-with-const-or-let-var-is-forbidden",
        correct_case: "The one exception is a var inside declare global in TypeScript",
        fault: "var-remains-permitted-alongside-const-and-let-le",
        unsafe_case: "var remains permitted alongside const and let",
        gone: "on any var declaration. Conformance",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1",
        good: "components-use-onpush-change-detection-by-default",
        correct_case:
            "From Angular 22 OnPush is the default, so a component without the line conforms.",
        fault: "components-use-default-change-detection-for-simpli",
        unsafe_case: "components set Angular's Eager change detection strategy",
        gone: "All new components set changeDetection",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1",
        good: "components-are-standalone-with-explicit-dependenc",
        correct_case: "From Angular 19 a component is standalone by default and needs no line.",
        fault: "all-components-are-declared-in-ngmodules-with-tran",
        unsafe_case: "are declared in NgModules",
        gone: "Components use standalone: true",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1",
        good: "subscriptions-are-cleaned-up-with-takeuntildestroy",
        correct_case: "A subscription that is handled manually conforms when ngOnDestroy (or \
                       DestroyRef.onDestroy) unsubscribes from it.",
        fault: "manual-subscribe-calls-are-tracked-and-unsubscrib",
        unsafe_case: "nothing ends them when the component is destroyed",
        gone: "as the predominant pattern",
    },
    Correction {
        rule: "JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1",
        good: "props-down-events-up",
        correct_case: "so a child that assigns to its model conforms",
        fault: "direct-method-calls-and-shared-state",
        unsafe_case: "Parent and child components share and mutate the same state object.",
        gone: "Direct parent-to-child method calls (via template refs, .value.$refs, etc.)",
    },
    Correction {
        rule: "JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1",
        good: "computed-for-derived-state",
        correct_case: "one per item of a nested v-for",
        fault: "methods-for-derived-state",
        unsafe_case:
            "Derived values that a computed property could hold are computed using methods.",
        gone: "not for deriving state",
    },
    Correction {
        rule: "JAVASCRIPT-VUE-SCOPED-STYLES-1",
        good: "use-scoped-styles",
        correct_case: "through the scoped attribute, CSS modules, a class convention such as BEM",
        fault: "use-global-css",
        unsafe_case: "nothing that scopes them",
        gone: "<style> tag includes the scoped attribute",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1",
        good: "protected-routes-are-guarded-by-canactivate-guards",
        correct_case: "the server authorizes every request behind the route",
        fault: "authorization-is-checked-in-component-oninitonaf",
        unsafe_case: "authorization checks are performed inside component lifecycle hooks",
        gone: "the guard is the sole authorization boundary",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1",
        good: "templates-are-simple-and-logic-free",
        correct_case: "short expressions, such as one comparison or one ternary",
        fault: "templates-contain-complex-logic-ternary-operators",
        unsafe_case: "method calls with side effects",
        gone: "*ngIf on single boolean conditions",
    },
    Correction {
        rule: "JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1",
        good: "only-plain-serializable-values-live-in-the-store",
        correct_case:
            "An action that a middleware intercepts and stops before the reducers may carry \
                       another value.",
        fault: "non-serializable-values-such-as-dates-class-inst",
        unsafe_case: "are stored directly in the state tree",
        gone: "all action payloads contain only",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1",
        good: "inject-function-as-default",
        correct_case: "A provider factory (useFactory, or the factory option of @Service from Angular 22) may \
                       call 'new'",
        fault: "services-are-manually-instantiated-with-new-where",
        unsafe_case: "services are instantiated manually using the 'new' keyword",
        gone: "with providedIn: 'root' (or the appropriate provider)",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1",
        good: "http-requests-are-made-through-typed-services",
        correct_case: "as Observables or, for reads, as an httpResource",
        fault: "components-call-httpclient-directly-for-data-fetc",
        unsafe_case: "components inject HttpClient and make HTTP requests directly",
        gone: "expose Observables of typed domain objects",
    },
    // Answered by code since #1698 (`crates/checks/src/next_access_checker/`). The text is held all
    // the same: it said once that a check in the middleware alone is enough.
    Correction {
        rule: "JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1",
        good: "app-router-pages-live-under-the-gated-route-grou",
        correct_case: "A proxy.ts (middleware.ts before Next.js 16) may send signed out visitors to \
                       the sign in page early and never replaces that check. With Supabase, \
                       reading with the signed in user's own session while row level security is \
                       on, with policies that name the user, is that check.",
        fault: "pages-live-anywhere-under-app-that-is-convenient",
        unsafe_case: "the proxy, a layout or the name of a folder is taken as the protection",
        gone: "via middleware.ts matching the relevant route patterns, and/or",
    },
];

async fn corpus() -> RuleSet {
    load_corpus(&corpus_path()).await.expect("the corpus loads")
}

/// The directive of one option of `rule`.
fn directive<'a>(rule: &'a Rule, option: &str) -> &'a str {
    rule.options
        .iter()
        .find(|o| o.id == option)
        .unwrap_or_else(|| panic!("{:?} has no option {option}", rule.id))
        .directive
        .as_str()
}

/// Every text of `rule` a model or a client reads.
fn all_text(rule: &Rule) -> String {
    let mut text = format!("{:?}", rule.qualifies());
    text.push_str(rule.decision_why.as_deref().unwrap_or_default());
    for option in &rule.options {
        text.push_str(&option.label);
        text.push_str(&option.directive);
        text.push_str(&option.why);
        text.push_str(&format!("{:?}", option.remediation));
    }
    text
}

#[tokio::test]
async fn the_correct_case_is_named_as_conforming() {
    let set = corpus().await;
    for c in CORRECTIONS {
        let rule = set.get_by_id(c.rule).expect(c.rule);
        let text = directive(rule, c.good);
        assert!(
            text.contains(c.correct_case),
            "{}: {} is not in: {text}",
            c.rule,
            c.correct_case
        );
    }
}

#[tokio::test]
async fn the_unsafe_case_is_still_named_as_the_fault() {
    let set = corpus().await;
    for c in CORRECTIONS {
        let rule = set.get_by_id(c.rule).expect(c.rule);
        let text = directive(rule, c.fault);
        assert!(
            text.contains(c.unsafe_case),
            "{}: {} is not in: {text}",
            c.rule,
            c.unsafe_case
        );
    }
}

#[tokio::test]
async fn the_wrong_sentence_is_gone() {
    let set = corpus().await;
    for c in CORRECTIONS {
        let rule = set.get_by_id(c.rule).expect(c.rule);
        assert!(
            !all_text(rule).contains(c.gone),
            "{} still says: {}",
            c.rule,
            c.gone
        );
    }
}
