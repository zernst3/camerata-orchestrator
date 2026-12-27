//! One correct and one unsafe piece of code for each rule of the areas Python and CI/CD whose
//! correction changes what is reported (#1221). They are the input of the run with a real model that
//! decides whether a rule lands. No model runs here: this test holds that each unsafe case has a
//! fault the rule names, that the correct case has the form that was reported before and not the
//! fault, and that no case is left out. The pairs for PYTHON-FASTAPI-PYDANTIC-MODELS-1 and
//! PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1 are held by `corpus_fix_python_ci.rs`.
//!
//! A case with more than one file writes each path as a comment. A `.txt` case is the list of the
//! project's files, because its rule judges where a file stands and what it is called.
//! `shared.requirements.txt` is the `requirements.txt` of every Python case, because two rules depend on
//! the version of Django.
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
        rule: "PYTHON-DJANGO-CSRF-AUTH-1",
        name: "django_login_middleware",
        ext: "py",
        allowed: "def order_list(request):",
        fault: "class OrderList(ListAPIView):",
        named: "except for the views of Django REST Framework 3.16 and newer, which it leaves out and which keep their own permission classes",
    },
    Case {
        rule: "PYTHON-TESTING-MOCK-BOUNDARIES-1",
        name: "mock_boundaries",
        ext: "py",
        allowed: "reply = httpx.get(",
        fault: "from httpx import get",
        named: "The name `send` in `orders.py` still points to the real function",
    },
    Case {
        rule: "ARCH-BOUNDARY-VALIDATION-1",
        name: "flask_wtforms",
        ext: "py",
        allowed: "if form.validate_on_submit():",
        fault: "add_review(request.form[\"text\"], request.form[\"stars\"])",
        named: "a request value that reaches a write, an outside call or a decision with no check of its type, shape or range",
    },
    Case {
        rule: "PYTHON-FLASK-ERROR-HANDLERS-1",
        name: "flask_error_handlers",
        ext: "py",
        allowed: "@app.errorhandler(HTTPException)",
        fault: "@app.errorhandler(Exception)",
        named: "A handler for `Exception` also catches Flask's own HTTP errors and turns every 404 and 405 into a 500",
    },
    Case {
        rule: "TESTING-DETERMINISTIC-1",
        name: "no_flaky",
        ext: "py",
        allowed: "path = save_invoice(invoice, tmp_path)",
        fault: "assert invoice.due_date.year == date.today().year",
        named: "the real time or date, such as a check that fails at midnight or in another month",
    },
    Case {
        rule: "CICD-SECRETS-VIA-SECRETS-STORE-1",
        name: "ci_secrets",
        ext: "yml",
        allowed: "id-token: write",
        fault: "AWS_SECRET_ACCESS_KEY: ${{ secrets.AWS_SECRET_ACCESS_KEY }}\njobs:",
        named: "a secret in the `env` block of the whole workflow",
    },
    Case {
        rule: "PYTHON-TESTING-FILE-NAMING-1",
        name: "file_naming",
        ext: "txt",
        allowed: "orders/tests/tests_checkout.py",
        fault: "orders/tests/checkout_checks.py",
        named: "A file, a function or a class with tests has a name that the runner doesn't collect with the project's settings",
    },
    Case {
        rule: "TESTING-DETERMINISTIC-1",
        name: "quarantine",
        ext: "py",
        allowed: "owner=\"search team\", fix_by=\"2031-01-31\"",
        fault: "@pytest.mark.quarantine\n",
        named: "neither a comment nor an issue says why or what is planned",
    },
    Case {
        rule: "CICD-NO-SECRETS-ON-FORK-PR-1",
        name: "fork_pr",
        ext: "yml",
        allowed: "workflow_run:",
        fault: "gh pr checkout ${{ github.event.pull_request.number }}",
        named: "`gh pr checkout`",
    },
    Case {
        rule: "IAC-TERRAFORM-DATABASE-EXPOSURE-1",
        name: "redshift_public",
        ext: "tf",
        allowed: "\"~> 6.0\"",
        fault: "\"~> 5.100\"",
        named: "`publicly_accessible` not set on `aws_redshift_cluster` with an AWS provider below version 6",
    },
    Case {
        rule: "SQL-DB-NPLUSONE-1",
        name: "fetch_peers",
        ext: "py",
        allowed: "\"customer\": order.customer.name",
        fault: "for tag in order.tags.all()",
        named: "not for a many-to-many or a reverse relation, which still need `prefetch_related`",
    },
    Case {
        rule: "PYTHON-TESTING-FIXTURES-CONFTEST-1",
        name: "leftover_state",
        ext: "py",
        allowed: "monkeypatch.setitem(plans.SEATS, \"free\", 1)",
        fault: " plans.SEATS[\"free\"] = 1",
        named: "tests change a module-level object, a class attribute, an environment variable, a setting or rows in a shared database, nothing puts it back and other tests use it",
    },
    Case {
        rule: "ARCH-WORKFLOW-ONE-PATH-1",
        name: "second_way_to_cancel",
        ext: "py",
        allowed: "order = cancel_order(order_id, request.user)",
        fault: "    @transaction.atomic
    def post(",
        named: "leaves out or changes something the function does, such as checking a limit or a state, taking stock or writing a second record",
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
    // One suite uses fixtures and test classes, and each cleans up after itself.
    Silent {
        rule: "PYTHON-TESTING-FIXTURES-CONFTEST-1",
        name: "fixtures_conftest",
        ext: "py",
        allowed: "class OrderTests(TestCase):",
        other: "@pytest.fixture",
        accepted: "`setUp`, `tearDown` and `setUpTestData` in `unittest.TestCase` or Django's `TestCase`, also beside fixtures in one suite",
        still_a_fault: "nothing puts it back and other tests use it",
    },
    // The place of a test file is a habit.
    Silent {
        rule: "PYTHON-TESTING-UNIT-LAYOUT-1",
        name: "unit_layout",
        ext: "txt",
        allowed: "tests/test_orders.py\ntests/test_prices.py",
        other: "src/shop/test_orders.py",
        accepted: "test files next to the code they test or in the root of a small project",
        still_a_fault: "A finding at low severity is due when the project's own documents name one place for its unit tests and some of them stand elsewhere with no exception named there",
    },
    // The view does the work, and the app has no function for it.
    Silent {
        rule: "ARCH-WORKFLOW-ONE-PATH-1",
        name: "service_layer",
        ext: "py",
        allowed: "    def cancel(self):",
        other: "return JsonResponse({\"error\": \"a shipped order cannot be cancelled\"}, status=409)",
        accepted: "or holds a short business rule, when the app has no function for that same task",
        still_a_fault: "does the same work with steps of its own and leaves out or changes something the function does",
    },
];

/// The pairs `corpus_fix_python_ci.rs` holds.
const HELD_ELSEWHERE: &[&str] = &["fastapi_response", "flask_login"];

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus_fix_python_ci")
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
    let mut wanted = vec!["shared.requirements.txt".to_string()];
    for case in CASES {
        wanted.push(format!("{}_right.{}", case.name, case.ext));
        wanted.push(format!("{}_unsafe.{}", case.name, case.ext));
    }
    for pair in SILENT {
        wanted.push(format!("{}_right.{}", pair.name, pair.ext));
        wanted.push(format!("{}_other.{}", pair.name, pair.ext));
    }
    for name in HELD_ELSEWHERE {
        wanted.push(format!("{name}_right.py"));
        wanted.push(format!("{name}_unsafe.py"));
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
