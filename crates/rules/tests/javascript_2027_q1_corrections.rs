//! The JavaScript rules whose text reported correct code or left out a real problem, found wrong by
//! the review of 2027-Q1 (#1221, #1639). A model reads these rules, so what can be held here is the
//! text it reads: for each rule the correct case is named as conforming, the unsafe case is still
//! named as the fault and the sentence that was wrong is gone. The two halves stand side by side on
//! purpose. A later edit that widens an exception until the fault is gone fails the second half.
//!
//! The parts that code decides have their own tests: the version defaults of TypeScript and Angular
//! in `crates/server/src/version_defaults/tests.rs`, the React hooks plugin in
//! `crates/server/src/scan_tools/tests_run.rs`.

use camerata_rules::{corpus_path, load_corpus, Rule, RuleOption, RuleSet};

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
        correct_case: "a function returned by useEffectEvent (React 19.2 and later), which is never listed",
        fault: "dependency-arrays-are-trimmed-to-control-when-ef",
        unsafe_case: "leave out values that the code reads and that can change",
        gone: "moving values out of the effect or splitting it)",
    },
    Correction {
        rule: "JAVASCRIPT-REACT-RULES-OF-HOOKS-1",
        good: "hooks-are-called-only-at-the-top-level-of-components-or-other-hooks",
        correct_case: "the `use` API (React 19 and later) in a condition or a loop, though not inside try or catch",
        fault: "hooks-may-be-called-conditionally-or-inside-loop",
        unsafe_case: "inside a condition, a loop or a nested function or after an early return",
        gone: "Hooks are never called inside conditionals, loops, nested functions or after an early return.",
    },
    Correction {
        rule: "JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1",
        good: "the-compiler-runs-in-strict-mode",
        correct_case: "From TypeScript 6.0 strict is the default, so a missing line is fine",
        fault: "the-compiler-runs-with-strict-mode-off-or-with-i",
        unsafe_case: "`\"strict\": false`, or no strict line anywhere before TypeScript 6.0",
        gone: "tsconfig sets \"strict\": true at the root, enabling",
    },
    Correction {
        rule: "JAVASCRIPT-NEXT-DUAL-API-1",
        good: "two-sanctioned-api-helpers-client-vs-server-only",
        correct_case: "a fetcher passed to SWR or React Query",
        fault: "api-calls-are-made-via-raw-fetch-at-each-call-si",
        unsafe_case: "each build the login header, the base address or the handling of an expired login themselves",
        gone: "automatic request memoization and caching",
    },
    Correction {
        rule: "TESTING-DETERMINISTIC-1",
        good: "always-deterministic-no-flaky",
        correct_case: "a wait for a result with a time limit, such as `findBy`, `waitFor` or `expect(...).toBeVisible()`",
        fault: "tests-depend-on-something-they-do-not-control",
        unsafe_case: "a guessed wait or a live service, and the test controls none of it",
        gone: "waitFor helpers",
    },
    Correction {
        rule: "JAVASCRIPT-NO-VAR-1",
        good: "bindings-are-declared-with-const-or-let-var-is-forbidden",
        correct_case: "an ambient `declare var` in TypeScript (inside `declare global` or in a declaration file)",
        fault: "var-remains-permitted-alongside-const-and-let-le",
        unsafe_case: "var stands beside const and let in the app's own code",
        gone: "on any var declaration. Conformance",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1",
        good: "components-use-onpush-change-detection-by-default",
        correct_case: "from Angular 22 without a line because it is the default",
        fault: "onpush-component-changes-a-value-angular-does-not-notice",
        unsafe_case: "sets or changes a plain field its template shows in a `subscribe` callback",
        gone: "All new components set changeDetection",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1",
        good: "subscriptions-are-cleaned-up-with-takeuntildestroy",
        correct_case: "unsubscribe() in ngOnDestroy or in DestroyRef.onDestroy",
        fault: "manual-subscribe-calls-are-tracked-and-unsubscrib",
        unsafe_case: "subscribes to a stream that goes on after it is destroyed, and nothing ends the subscription",
        gone: "as the predominant pattern",
    },
    Correction {
        rule: "JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1",
        good: "props-down-events-up",
        correct_case: "v-model and defineModel (Vue 3.4 and later), also when the child assigns to its model",
        fault: "direct-method-calls-and-shared-state",
        unsafe_case: "A child assigns to a prop or changes fields of an object it got as a prop",
        gone: "Direct parent-to-child method calls (via template refs, .value.$refs, etc.)",
    },
    Correction {
        rule: "JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1",
        good: "computed-for-derived-state",
        correct_case: "a method that takes an argument, such as one per row of a list",
        fault: "methods-for-derived-state",
        unsafe_case: "A method without arguments that the template calls derives its result from a list that grows with the data",
        gone: "not for deriving state",
    },
    Correction {
        rule: "JAVASCRIPT-VUE-SCOPED-STYLES-1",
        good: "use-scoped-styles",
        correct_case: "the scoped attribute; CSS modules; class names of their own, such as BEM",
        fault: "use-global-css",
        unsafe_case: "has a style block with neither scoped nor module",
        gone: "<style> tag includes the scoped attribute",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1",
        good: "protected-routes-are-guarded-by-canactivate-guards",
        correct_case: "A guard only controls navigation in the browser and doesn't protect the data. A missing check on the server belongs to ARCH-SERVER-AUTHZ-1",
        fault: "authorization-is-checked-in-component-oninitonaf",
        unsafe_case: "reads the user or the role in its constructor, in ngOnInit or in another method and redirects",
        gone: "the guard is the sole authorization boundary",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1",
        good: "templates-are-simple-and-logic-free",
        correct_case: "a condition of several parts; a nested ternary",
        fault: "template-expression-sends-requests-or-changes-data",
        unsafe_case: "calls a method that sends a request",
        gone: "*ngIf on single boolean conditions",
    },
    Correction {
        rule: "JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1",
        good: "only-plain-serializable-values-live-in-the-store",
        correct_case: "actions that a middleware takes before they reach a reducer, such as thunks",
        fault: "non-serializable-values-such-as-dates-class-inst",
        unsafe_case: "because it is saved and restored or comes from the server, holds a Date, a Map, a Set",
        gone: "all action payloads contain only",
    },
    Correction {
        rule: "JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1",
        good: "inject-function-as-default",
        correct_case: "`new` in a provider factory (`useFactory`, the `factory` of an InjectionToken or of @Service)",
        fault: "services-are-manually-instantiated-with-new-where",
        unsafe_case: "creates a service that Angular manages (a class with @Injectable or @Service, or one listed in `providers`) with `new`",
        gone: "with providedIn: 'root' (or the appropriate provider)",
    },
    // A check in the middleware or in a layout alone is not enough.
    Correction {
        rule: "JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1",
        good: "app-router-pages-live-under-the-gated-route-grou",
        correct_case: "a check in a layout or in `proxy.ts` (`middleware.ts` before Next.js 16) in addition to one of these",
        fault: "private-pages-are-protected-only-by-a-layout-or-folder",
        unsafe_case: "the only thing between that data and a visitor who isn't signed in is a check in a layout or the name of the route group",
        gone: "via middleware.ts matching the relevant route patterns, and/or",
    },
];

/// A rule whose ways are all right. It reports none of them.
struct Choice {
    rule: &'static str,
    /// The options, and what the directive of each says about its way.
    ways: &'static [(&'static str, &'static str)],
    /// What the rule said and no page of the publisher supports.
    gone: &'static str,
}

const CHOICES: &[Choice] = &[
    Choice {
        rule: "JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1",
        ways: &[
            (
                "components-are-standalone-with-explicit-dependenc",
                "from Angular 19 without a line, before that with `standalone: true`",
            ),
            (
                "all-components-are-declared-in-ngmodules-with-tran",
                "This is a supported choice and no fault",
            ),
        ],
        gone: "Components use standalone: true",
    },
    Choice {
        rule: "JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1",
        ways: &[
            (
                "http-requests-are-made-through-typed-services",
                "results given as an observable, a promise or a signal",
            ),
            (
                "components-call-httpclient-directly-for-data-fetc",
                "Angular allows this and it is no fault",
            ),
        ],
        gone: "expose Observables of typed domain objects",
    },
];

async fn corpus() -> RuleSet {
    load_corpus(&corpus_path()).await.expect("the corpus loads")
}

fn option<'a>(rule: &'a Rule, id: &str) -> &'a RuleOption {
    rule.options
        .iter()
        .find(|o| o.id == id)
        .unwrap_or_else(|| panic!("{:?} has no option {id}", rule.id))
}

/// The texts wrap their lines, so a phrase is looked for with one space between two words.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every text of `rule` a model or a client reads.
fn all_text(rule: &Rule) -> String {
    let mut text = format!("{} ", rule.qualifies().unwrap_or_default());
    text.push_str(rule.decision_why.as_deref().unwrap_or_default());
    for option in &rule.options {
        text.push(' ');
        text.push_str(&option.label);
        text.push(' ');
        text.push_str(&option.directive);
        text.push(' ');
        text.push_str(&option.why);
        text.push(' ');
        text.push_str(option.remediation.as_deref().unwrap_or_default());
    }
    one_line(&text)
}

#[tokio::test]
async fn the_correct_case_is_named_as_conforming() {
    let set = corpus().await;
    for c in CORRECTIONS {
        let rule = set.get_by_id(c.rule).expect(c.rule);
        let good = option(rule, c.good);
        assert!(!good.violates, "{}: {}", c.rule, c.good);
        let text = one_line(&good.directive);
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
        let fault = option(rule, c.fault);
        assert!(fault.violates, "{}: {}", c.rule, c.fault);
        let text = one_line(&fault.directive);
        assert!(
            text.contains(c.unsafe_case),
            "{}: {} is not in: {text}",
            c.rule,
            c.unsafe_case
        );
    }
}

#[tokio::test]
async fn a_choice_calls_each_of_its_ways_right() {
    let set = corpus().await;
    for c in CHOICES {
        let rule = set.get_by_id(c.rule).expect(c.rule);
        for (id, words) in c.ways {
            let text = one_line(&option(rule, id).directive);
            assert!(
                text.contains(words),
                "{}: {words} is not in: {text}",
                c.rule
            );
        }
        assert!(rule.options.iter().all(|o| !o.violates), "{}", c.rule);
    }
}

#[tokio::test]
async fn the_wrong_sentence_is_gone() {
    let set = corpus().await;
    let corrections = CORRECTIONS.iter().map(|c| (c.rule, c.gone));
    let choices = CHOICES.iter().map(|c| (c.rule, c.gone));
    for (id, gone) in corrections.chain(choices) {
        let rule = set.get_by_id(id).expect(id);
        assert!(!all_text(rule).contains(gone), "{id} still says: {gone}");
    }
}
