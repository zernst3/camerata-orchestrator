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
        named: "exempts its own views from this middleware, so those still need `IsAuthenticated`",
    },
    Case {
        rule: "PYTHON-TESTING-MOCK-BOUNDARIES-1",
        name: "mock_boundaries",
        ext: "py",
        allowed: "reply = httpx.get(",
        fault: "from httpx import get",
        named: "patch `mymodule.helper`, not `lib.helper`",
    },
    Case {
        rule: "PYTHON-FLASK-REQUEST-VALIDATION-1",
        name: "flask_wtforms",
        ext: "py",
        allowed: "if form.validate_on_submit():",
        fault: "add_review(request.form[\"text\"], request.form[\"stars\"])",
        named: "validates its input against a declared schema before any business logic runs",
    },
    Case {
        rule: "PYTHON-FLASK-ERROR-HANDLERS-1",
        name: "flask_error_handlers",
        ext: "py",
        allowed: "@app.errorhandler(HTTPException)",
        fault: "@app.errorhandler(Exception)",
        named: "otherwise it turns every 404 and 405 into a 500",
    },
    Case {
        rule: "PYTHON-TESTING-NO-FLAKY-1",
        name: "no_flaky",
        ext: "py",
        allowed: "path = save_invoice(invoice, tmp_path)",
        fault: "assert invoice.due_date.year == date.today().year",
        named: "Tests assert on values that depend on datetime.now()",
    },
    Case {
        rule: "PYTHON-TESTING-FIXTURES-CONFTEST-1",
        name: "fixtures_conftest",
        ext: "py",
        allowed: "class OrderTests(TestCase):",
        fault: "@pytest.fixture",
        named: "in a suite that otherwise shares setup through pytest fixtures",
    },
    Case {
        rule: "PYTHON-TESTING-UNIT-LAYOUT-1",
        name: "unit_layout",
        ext: "txt",
        allowed: "tests/test_orders.py\ntests/test_prices.py",
        fault: "src/shop/test_orders.py",
        named: "mixed with production code or at the repo root",
    },
    Case {
        rule: "CICD-SECRETS-VIA-SECRETS-STORE-1",
        name: "ci_secrets",
        ext: "yml",
        allowed: "id-token: write",
        fault: "AWS_SECRET_ACCESS_KEY: ${{ secrets.AWS_SECRET_ACCESS_KEY }}\njobs:",
        named: "a secret is set in the `env` block of the whole workflow",
    },
    Case {
        rule: "PYTHON-SERVICE-LAYER-1",
        name: "service_layer",
        ext: "py",
        allowed: "    def cancel(self):",
        fault: "return JsonResponse({\"error\": \"a shipped order cannot be cancelled\"}, status=409)",
        named: "Business rules and persistence orchestration are written inside view functions",
    },
    Case {
        rule: "PYTHON-TESTING-FILE-NAMING-1",
        name: "file_naming",
        ext: "txt",
        allowed: "orders/tests/tests_checkout.py",
        fault: "orders/tests/checkout_checks.py",
        named: "any file name that matches that runner's pattern, `test*.py`",
    },
    Case {
        rule: "TESTING-DETERMINISTIC-1",
        name: "quarantine",
        ext: "py",
        allowed: "owner=\"search team\", fix_by=\"2027-01-31\"",
        fault: "@pytest.mark.quarantine\n",
        named: "with no owner and no date for the fix",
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
        named: "leaves `publicly_accessible` unset while the project pins the AWS provider below version 6",
    },
    Case {
        rule: "PYTHON-DJANGO-SELECT-RELATED-1",
        name: "fetch_peers",
        ext: "py",
        allowed: "\"customer\": order.customer.name",
        fault: "for tag in order.tags.all()",
        named: "It does not batch ManyToMany",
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
    let mut wanted = vec!["shared.requirements.txt".to_string()];
    for case in CASES {
        wanted.push(format!("{}_right.{}", case.name, case.ext));
        wanted.push(format!("{}_unsafe.{}", case.name, case.ext));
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
