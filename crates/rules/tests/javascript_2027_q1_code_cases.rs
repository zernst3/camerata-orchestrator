//! One correct and one unsafe piece of code for each JavaScript rule whose correction changes what
//! is reported (#1221, #1639). They are the input of the run with a real model that decides whether
//! a rule lands. No model runs here: this test holds that each unsafe case has a fault the rule
//! names, that the correct case has the form that was reported before and not the fault, and that no
//! case is left out. `versions.package.json` is the `package.json` both cases of a pair stand next
//! to, because three rules depend on the version of TypeScript or Angular.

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
        named: "omitting values the body reads",
    },
    Case {
        rule: "JAVASCRIPT-REACT-RULES-OF-HOOKS-1",
        name: "rules_of_hooks",
        ext: "tsx",
        allowed: "if (visible) {\n    const theme = use(ThemeContext);",
        fault: "try {\n      const theme = use(ThemeContext);",
        named: "but not inside a try/catch block",
    },
    Case {
        rule: "JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1",
        name: "strict_mode",
        ext: "tsconfig.json",
        allowed: "\"module\": \"nodenext\",\n    \"noEmit\"",
        fault: "\"strict\": false",
        named: "strict mode off (\"strict\": false",
    },
    Case {
        rule: "JAVASCRIPT-NEXT-DUAL-API-1",
        name: "next_dual_api",
        ext: "tsx",
        allowed: "useSWR(\"/api/orders\", apiGet<Order[]>)",
        fault: "fetch(url, { credentials: \"include\" })",
        named: "Direct fetch calls in client components are forbidden",
    },
    Case {
        rule: "JAVASCRIPT-TESTING-DETERMINISTIC-1",
        name: "testing_deterministic",
        ext: "tsx",
        allowed: "await waitFor(",
        fault: "setTimeout(resolve, 500)",
        named: "await a setTimeout of a guessed length, then assert",
    },
    Case {
        rule: "JAVASCRIPT-NO-VAR-1",
        name: "no_var",
        ext: "ts",
        allowed: "export const database",
        fault: "\nvar database",
        named: "The var keyword is forbidden everywhere",
    },
    Case {
        rule: "JAVASCRIPT-VUE-SCOPED-STYLES-1",
        name: "vue_scoped_styles",
        ext: "vue",
        allowed: "<style module>",
        fault: "<style>",
        named: "no CSS modules, no class convention",
    },
    Case {
        rule: "JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1",
        name: "vue_computed",
        ext: "vue",
        allowed: "const total = computed(",
        fault: "function total() {",
        named: "The method takes no argument and has no reason to skip the cache",
    },
    Case {
        rule: "JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1",
        name: "vue_props_down",
        ext: "vue",
        allowed: "defineProps<{ product: { name: string } }>();",
        fault: "props.product.reserved += 1;",
        named: "A child never changes a prop or an object it received as a prop",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1",
        name: "angular_subscription",
        ext: "ts",
        allowed: "this.updates.unsubscribe();",
        fault: "constructor() {\n    this.feed.prices$.subscribe(",
        named: "nothing ends them when the component is destroyed",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1",
        name: "angular_onpush",
        ext: "ts",
        allowed: "selector: \"app-total\",\n  template:",
        fault: "changeDetection: ChangeDetectionStrategy.Eager",
        named: "Switching a component to ChangeDetectionStrategy.Eager",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1",
        name: "angular_standalone",
        ext: "ts",
        allowed: "imports: [DatePipe]",
        fault: "declarations: [Shipped]",
        named: "are declared in NgModules",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1",
        name: "angular_template_logic",
        ext: "ts",
        allowed: "{{ order().paid ? \"Paid\" : \"Open\" }}",
        fault: "&& !order().paid && (",
        named: "Conditions that chain several operators",
    },
    Case {
        rule: "JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1",
        name: "redux_serializable",
        ext: "ts",
        allowed: "if (!isLater(action)) return next(action);",
        fault: "initialState: { loadedAt: null as Date | null }",
        named: "non-serializable values such as Dates",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1",
        name: "angular_route_guard",
        ext: "ts",
        allowed: "canActivate: [signedIn]",
        fault: "ngOnInit() {",
        named: "performed inside component lifecycle hooks (ngOnInit)",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1",
        name: "angular_route_guard_server",
        ext: "ts",
        allowed: "if (!session) return Response.json({ error: \"sign in\" }, { status: 401 });",
        fault: "return Response.json(await everyInvoice());",
        named: "is never the sole access control",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1",
        name: "angular_di",
        ext: "ts",
        allowed: "useFactory: () => new PriceClient(",
        fault: "prices = new PriceClient(",
        named: "Manually instantiating a service with 'new' is forbidden",
    },
    Case {
        rule: "JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1",
        name: "angular_http",
        ext: "ts",
        allowed: "readonly orders = httpResource<Order[]>(",
        fault: "private readonly http = inject(HttpClient);",
        named: "components inject HttpClient and make HTTP requests directly",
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
    text.join("\n")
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

#[test]
fn every_file_belongs_to_a_case() {
    let mut wanted = vec!["versions.package.json".to_string()];
    for case in CASES {
        wanted.push(format!("{}_right.{}", case.name, case.ext));
        wanted.push(format!("{}_unsafe.{}", case.name, case.ext));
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
