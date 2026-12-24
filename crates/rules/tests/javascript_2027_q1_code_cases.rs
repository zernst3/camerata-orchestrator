//! One correct and one unsafe piece of code for each JavaScript rule whose correction changes what
//! is reported (#1221, #1639). They are the input of the run with a real model that decides whether
//! a rule lands. No model runs here: this test holds that each unsafe case has a fault the rule
//! names, that the correct case has the form that was reported before and not the fault, and that no
//! case is left out. `versions.package.json` is the `package.json` both cases of a pair stand next
//! to, because three rules depend on the version of TypeScript or Angular.
//!
//! The pairs in `SILENT` hold no fault and end in `_right` and `_other`. They show code that a rule
//! leaves alone.

use camerata_rules::{corpus_path, load_corpus, Rule};
use std::path::PathBuf;

struct Case {
    rule: &'static str,
    /// The files are `<name>_right.<ext>` and `<name>_unsafe.<ext>`.
    name: &'static str,
    ext: &'static str,
    /// Code only the correct case has: the form the old text reported.
    allowed: &'static str,
    /// Code only the unsafe case has.
    fault: &'static str,
    /// What the rule says about that fault.
    named: &'static str,
}

const CASES: &[Case] = &[
    Case {
        rule: "JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1",
        name: "exhaustive_deps",
        ext: "tsx",
        allowed: "}, [roomId]);",
        fault: "}, []);",
        named: "The fault is such a value that is read and not listed",
    },
    Case {
        rule: "JAVASCRIPT-REACT-RULES-OF-HOOKS-1",
        name: "rules_of_hooks",
        ext: "tsx",
        allowed: "if (visible) {\n    const theme = use(ThemeContext);",
        fault: "try {\n      const theme = use(ThemeContext);",
        named: "in a condition or a loop, though not inside try or catch",
    },
    Case {
        rule: "JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1",
        name: "strict_mode",
        ext: "tsconfig.json",
        allowed: "\"module\": \"nodenext\",\n    \"noEmit\"",
        fault: "\"strict\": false",
        named: "(`\"strict\": false`, or no strict line anywhere before TypeScript 6.0)",
    },
    Case {
        rule: "TESTING-DETERMINISTIC-1",
        name: "testing_deterministic",
        ext: "tsx",
        allowed: "await waitFor(",
        fault: "setTimeout(resolve, 500)",
        named: "a promise around `setTimeout`, in place of waiting for the result",
    },
    Case {
        rule: "JAVASCRIPT-NO-VAR-1",
        name: "no_var",
        ext: "ts",
        allowed: "export const database",
        fault: "\nvar database",
        named: "The app's own code declares bindings with var",
    },
    Case {
        rule: "JAVASCRIPT-VUE-SCOPED-STYLES-1",
        name: "vue_scoped_styles",
        ext: "vue",
        allowed: "<style module>",
        fault: "<style>",
        named: "a `<style>` block with neither `scoped` nor `module`",
    },
    Case {
        rule: "JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1",
        name: "vue_computed",
        ext: "vue",
        allowed: "const total = computed(",
        fault: "function total() {",
        named: "A method without arguments that the template calls derives its result from a list that grows with the data",
    },
    Case {
        rule: "JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1",
        name: "vue_props_down",
        ext: "vue",
        allowed: "defineProps<{ product: { name: string } }>();",
        fault: "props.product.reserved += 1;",
        named: "a child that changes a field or a list inside an object it got as a prop",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1",
        name: "angular_subscription",
        ext: "ts",
        allowed: "this.updates.unsubscribe();",
        fault: "constructor() {\n    this.feed.prices$.subscribe(",
        named: "and nothing ends the subscription",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1",
        name: "angular_route_guard",
        ext: "ts",
        allowed: "canActivate: [signedIn]",
        fault: "ngOnInit() {",
        named: "by reading the user in its constructor, in ngOnInit or in another method and redirecting to the login page",
    },
    Case {
        rule: "ARCH-SERVER-AUTHZ-1",
        name: "angular_route_guard_server",
        ext: "ts",
        allowed: "if (!session) return Response.json({ error: \"sign in\" }, { status: 401 });",
        fault: "return Response.json(await everyInvoice());",
        named: "an endpoint that changes or returns private data asks for no login at all",
    },
    Case {
        rule: "JAVASCRIPT-NEXT-DUAL-API-1",
        name: "repeated_login_header",
        ext: "tsx",
        allowed: "useSWR(\"/api/orders\", apiGet<Order[]>)",
        fault: "useSWR(\"/api/orders\", async (path: string) => {",
        named: "the same login, address or error handling is written by hand in three or more places",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1",
        name: "angular_onpush_unnoticed",
        ext: "ts",
        allowed: "this.loading.set(false);",
        fault: "this.loading = false;",
        named: "That is a plain field set or changed in a `subscribe` callback, a timer, a promise or after an `await`",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1",
        name: "angular_template_request",
        ext: "ts",
        allowed: "plans$ | async",
        fault: "loadPlans() | async",
        named: "`getUser(id) | async` where each call builds a new HTTP observable",
    },
    Case {
        rule: "JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1",
        name: "redux_saved_date",
        ext: "ts",
        allowed: "reservedUntil: number | null",
        fault: "reservedUntil: Date | null",
        named: "that is saved and restored (redux-persist, localStorage) or sent from the server to the browser: after a reload the Date is a text",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1",
        name: "angular_second_cart",
        ext: "ts",
        allowed: "cart: Cart = inject(Cart);",
        fault: "cart: Cart = new Cart();",
        named: "for example `private cart = new CartService()` in a component. That creates a second instance with its own state beside the shared one",
    },
];

/// A pair that holds no fault: the rule accepts the code of the `_other` file too, or that file alone
/// doesn't show enough to judge it. Neither file may be reported.
struct Silent {
    rule: &'static str,
    /// The files are `<name>_right.<ext>` and `<name>_other.<ext>`.
    name: &'static str,
    ext: &'static str,
    /// Code only the `_right` file has.
    allowed: &'static str,
    /// Code only the `_other` file has.
    other: &'static str,
    /// The words by which the rule leaves the `_other` file alone.
    accepted: &'static str,
    /// What the rule still reports beside it.
    still_a_fault: &'static str,
}

const SILENT: &[Silent] = &[
    // One plain call to the app's own route repeats nothing.
    Silent {
        rule: "JAVASCRIPT-NEXT-DUAL-API-1",
        name: "next_dual_api",
        ext: "tsx",
        allowed: "useSWR(\"/api/orders\", apiGet<Order[]>)",
        other: "fetch(url, { credentials: \"include\" })",
        accepted: "a plain `fetch` to a route of the same app, because the browser sends the cookies by itself",
        still_a_fault: "each build the login header, the base address or the handling of an expired login themselves",
    },
    // Which strategy a component uses is a choice.
    Silent {
        rule: "JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1",
        name: "angular_onpush",
        ext: "ts",
        allowed: "selector: \"app-total\",\n  template:",
        other: "changeDetection: ChangeDetectionStrategy.Eager",
        accepted: "`ChangeDetectionStrategy.Eager` or `Default` written out, also in every component",
        still_a_fault: "sets or changes a plain field its template shows in a `subscribe` callback",
    },
    // Both ways are supported.
    Silent {
        rule: "JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1",
        name: "angular_standalone",
        ext: "ts",
        allowed: "imports: [DatePipe]",
        other: "declarations: [Shipped]",
        accepted: "This is a supported choice and no fault, also when some components of the same app are standalone",
        still_a_fault: "Worth a low note is only a new component declared in an NgModule when all others of the same app are standalone",
    },
    // The length of an expression is a style.
    Silent {
        rule: "JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1",
        name: "angular_template_logic",
        ext: "ts",
        allowed: "{{ order().paid ? \"Paid\" : \"Open\" }}",
        other: "&& !order().paid && (",
        accepted: "a condition of several parts; a nested ternary",
        still_a_fault: "a template expression that sends a request or changes data while the page is drawn",
    },
    // The Date is never saved and never sent.
    Silent {
        rule: "JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1",
        name: "redux_serializable",
        ext: "ts",
        allowed: "if (!isLater(action)) return next(action);",
        other: "initialState: { loadedAt: null as Date | null }",
        accepted: "A Date or another such value in state that stays in memory is a habit",
        still_a_fault: "is saved and restored (redux-persist, localStorage) or sent from the server to the browser",
    },
    // The class that is created with `new` isn't there.
    Silent {
        rule: "JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1",
        name: "angular_di",
        ext: "ts",
        allowed: "useFactory: () => new PriceClient(",
        other: "prices = new PriceClient(",
        accepted: "When the code doesn't show whether Angular manages the class, the answer is \"not determined\"",
        still_a_fault: "a service that Angular manages (a class with @Injectable or @Service, or one listed in `providers`) created with `new` in application code",
    },
    // The one component that needs the request makes it.
    Silent {
        rule: "JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1",
        name: "angular_http",
        ext: "ts",
        allowed: "readonly orders = httpResource<Order[]>(",
        other: "private readonly http = inject(HttpClient);",
        accepted: "Components inject `HttpClient` and make the requests they need. Angular allows this and it is no fault",
        still_a_fault: "a component that repeats a request to an address for which the app already has a service method",
    },
];

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus_fix_javascript")
}

fn read(file: &str) -> String {
    std::fs::read_to_string(folder().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// Everything of `rule` that an inspection hands to the model.
fn judged_text(rule: &Rule) -> String {
    let mut text = vec![rule.title.clone()];
    text.extend(rule.qualifies().map(str::to_string));
    for option in &rule.options {
        text.push(option.label.clone());
        text.push(option.directive.clone());
    }
    // The texts wrap their lines, so a phrase is looked for with one space between two words.
    text.join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[tokio::test]
async fn each_unsafe_case_has_a_fault_its_rule_names_and_the_correct_case_does_not() {
    let corpus = load_corpus(&corpus_path()).await.expect("the corpus loads");
    for case in CASES {
        let rule = corpus.get_by_id(case.rule).expect(case.rule);
        assert!(
            judged_text(rule).contains(case.named),
            "{}: does not say `{}`",
            case.rule,
            case.named
        );
        let right = read(&format!("{}_right.{}", case.name, case.ext));
        let faulty = read(&format!("{}_unsafe.{}", case.name, case.ext));
        assert!(right.contains(case.allowed), "{}: right", case.name);
        assert!(!right.contains(case.fault), "{}: right", case.name);
        assert!(faulty.contains(case.fault), "{}: unsafe", case.name);
        assert!(!faulty.contains(case.allowed), "{}: unsafe", case.name);
    }
}

#[tokio::test]
async fn each_pair_without_a_fault_is_accepted_and_its_rule_still_names_one() {
    let corpus = load_corpus(&corpus_path()).await.expect("the corpus loads");
    for pair in SILENT {
        let rule = corpus.get_by_id(pair.rule).expect(pair.rule);
        for words in [pair.accepted, pair.still_a_fault] {
            assert!(
                judged_text(rule).contains(words),
                "{}: does not say `{words}`",
                pair.rule
            );
        }
        let right = read(&format!("{}_right.{}", pair.name, pair.ext));
        let other = read(&format!("{}_other.{}", pair.name, pair.ext));
        assert!(right.contains(pair.allowed), "{}: right", pair.name);
        assert!(!right.contains(pair.other), "{}: right", pair.name);
        assert!(other.contains(pair.other), "{}: other", pair.name);
        assert!(!other.contains(pair.allowed), "{}: other", pair.name);
    }
}

#[test]
fn every_file_belongs_to_a_case() {
    let mut wanted = vec!["versions.package.json".to_string()];
    for case in CASES {
        wanted.push(format!("{}_right.{}", case.name, case.ext));
        wanted.push(format!("{}_unsafe.{}", case.name, case.ext));
    }
    for pair in SILENT {
        wanted.push(format!("{}_right.{}", pair.name, pair.ext));
        wanted.push(format!("{}_other.{}", pair.name, pair.ext));
    }
    let mut found: Vec<String> = std::fs::read_dir(folder())
        .expect("the folder")
        .map(|e| e.expect("an entry").file_name().into_string().unwrap())
        .collect();
    wanted.sort();
    found.sort();
    assert_eq!(found, wanted);
}

/// The code has to show why a case is correct. A comment may only name the file that comes next, so
/// that a model never takes the answer from a sentence no code holds.
#[test]
fn a_comment_in_a_case_only_names_a_file() {
    for entry in std::fs::read_dir(folder()).expect("the folder") {
        let file = entry.expect("an entry").file_name().into_string().unwrap();
        for line in read(&file).lines() {
            let line = format!(" {}", line.trim());
            for sign in [" // ", " # ", " -- ", " /*", " {/*", " <!--"] {
                if let Some((_, comment)) = line.split_once(sign) {
                    let names_a_file = comment.contains('.') && !comment.contains(' ');
                    assert!(names_a_file, "{file}: `{}`", line.trim());
                }
            }
        }
    }
}
