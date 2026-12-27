//! Quarterly review 2027-Q1 (#1221), rules for Python, CI/CD, infrastructure code, tests,
//! process, agents and integrations: the corrected texts stay corrected.
//!
//! Most of these rules are judged by a model that reads the rule text, so the text IS the check
//! and no unit test can run it without a paid model call. What can be pinned is what the text
//! tells the model. For each corrected rule:
//!
//! - `silent`: the text names the correct form that was reported before (or states the corrected
//!   fact), so the model has the words to stay silent on it;
//! - `reported`: the text still names the unsafe form, so the correction did not open a hole;
//! - `gone`: the wrong sentence is not in the file anymore.
//!
//! `silent` and `reported` are looked up in what the model is given (title, `qualifies`, option
//! labels, directives and remediation), `gone` in the whole file. The sources behind each row are
//! in `docs/corpus-reviews/2027-Q1/fixes/python-ci.md`.

use camerata_rules::{corpus_path, load_corpus_lenient, Rule};

struct Fix {
    rule: &'static str,
    silent: &'static [&'static str],
    reported: &'static [&'static str],
    gone: &'static [&'static str],
}

const FIXES: &[Fix] = &[
    Fix {
        rule: "PYTHON-FASTAPI-PYDANTIC-MODELS-1",
        silent: &[
            "a schema as the return type or as `response_model`",
            "a redirect, a file, a stream, a page and an answer with status 204",
        ],
        reported: &[
            "The annotation `Response`, `response_model=None` and a schema that contains the secret field itself leave nothing out",
            "takes an untyped body (`dict`, `Any`, `await request.json()`) and uses its values with no check",
            "It is the same fault when the body is the database model itself and has such a field",
            "returns a whole database object or row that has a field the caller shouldn't see",
        ],
        gone: &[
            "every endpoint that returns data declares a `response_model` Pydantic schema",
            "directly with no response_model\"",
            "https://fastapi.tiangolo.com/tutorial/request-body/",
        ],
    },
    Fix {
        rule: "PYTHON-DJANGO-CSRF-AUTH-1",
        silent: &[
            "`LoginRequiredMiddleware` for the whole project",
            "Django REST Framework views with `permission_classes`, on the view or in `DEFAULT_PERMISSION_CLASSES`",
        ],
        reported: &[
            "a private view with no check on any way to it",
            "`CsrfViewMiddleware` was taken out of `MIDDLEWARE`, the view carries `@csrf_exempt`, or it is a Django Ninja operation",
            "except for the views of Django REST Framework 3.16 and newer, which it leaves out and which keep their own permission classes",
        ],
        gone: &[
            "Any view that neither declares `@login_required` / `LoginRequiredMixin` nor is explicitly intended to be public",
            "so every view that should be private must declare it explicitly",
        ],
    },
    Fix {
        rule: "SQL-DB-NPLUSONE-1",
        silent: &[
            "for the whole batch when the first one is touched (`FETCH_PEERS` in Django 6.1, which works for a foreign key",
        ],
        reported: &[
            "not for a many-to-many or a reverse relation, which still need `prefetch_related`",
            "a lazy relationship that is touched for each item (`order.customer.name` in SQLAlchemy or Django)",
        ],
        gone: &[
            "without a corresponding `select_related` or `prefetch_related` is the antipattern",
        ],
    },
    Fix {
        rule: "ARCH-BOUNDARY-VALIDATION-1",
        silent: &[
            "a form class",
            "a form shown again with its errors",
        ],
        reported: &[
            "a request value that reaches a write, an outside call or a decision with no check of its type, shape or range",
            "or with one that lets through a value the code can't handle",
        ],
        gone: &[
            "against a marshmallow Schema or a pydantic model before any business logic runs. Deserialized",
            "title = \"Flask docs: Request.json (raw untrusted client data)\"",
        ],
    },
    Fix {
        rule: "PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1",
        silent: &[
            "a check at the start of the route's body that returns or aborts, whether the route needs it always or only for some methods",
            "a `before_request` function on the app or the Blueprint with a list of public routes",
        ],
        reported: &[
            "`login_manager.unauthorized()` called without `return` where a login page is set",
            "a `before_request` function that finds no user and neither returns nor aborts",
            "The fault is such a route with no check on any way to it",
            "a check that comes after the work is done",
        ],
        gone: &[
            "is not registered under a Blueprint with a before_request auth hook is treated as unintentionally public",
        ],
    },
    Fix {
        rule: "PYTHON-FLASK-ERROR-HANDLERS-1",
        silent: &[
            "a handler for `HTTPException` with one for `InternalServerError`",
            "one for `Exception` that passes `HTTPException` through",
            "An app that serves pages may use Flask's own error pages",
        ],
        reported: &[
            "A handler for `Exception` also catches Flask's own HTTP errors and turns every 404 and 405 into a 500",
            "Routes of one API answer the same sort of error in different shapes",
        ],
        gone: &[
            "A catch-all `@app.errorhandler(Exception)` handler is registered as the backstop, logs the exception and returns a 500 JSON envelope.",
            "The `@app.errorhandler(Exception)` catch-all is the backstop.",
        ],
    },
    Fix {
        rule: "ARCH-WORKFLOW-ONE-PATH-1",
        silent: &[
            "logic in models, managers, forms, signals",
            "an app that keeps its logic and its queries in the handlers everywhere",
        ],
        reported: &[
            "does the same work with steps of its own and leaves out or changes something the function does",
        ],
        gone: &[
            "All business rules, multi-step workflows and persistence orchestration live in service functions or classes",
        ],
    },
    Fix {
        rule: "PYTHON-TESTING-MOCK-BOUNDARIES-1",
        silent: &[
            "`patch(\"mailer.send\")` when the code says `import mailer` and calls `mailer.send()`",
        ],
        reported: &[
            "`orders.py` contains `from mailer import send`, and the test patches `mailer.send`",
            "this rule advises to mock outside services, the clock and chance and to run your own code for real",
        ],
        gone: &[
            "never the canonical definition path of the object",
            "The key is to do the patching in the right namespace. patch where",
        ],
    },
    Fix {
        rule: "TESTING-DETERMINISTIC-1",
        silent: &[
            "a file in a temporary folder or a fixture file",
            "a test database, a container or an in-memory database whose data belongs to the test",
        ],
        reported: &[
            "a test whose check depends on something that it doesn't control",
            "data that another test left or changes at the same time; the order of the tests",
        ],
        gone: &[
            "mocks or overrides all sources of non-determinism (datetime.now, random, uuid4, network, filesystem) before acting",
            "pytest documentation recommends running the suite with pytest-randomly",
        ],
    },
    Fix {
        rule: "PYTHON-TESTING-UNIT-LAYOUT-1",
        silent: &[
            "test files next to the code they test or in the root of a small project",
            "unit and integration tests in one folder, in separate folders or told apart by a marker",
        ],
        reported: &[
            "A finding at low severity is due when the project's own documents name one place for its unit tests and some of them stand elsewhere with no exception named there",
            "A test file that the runner doesn't find is covered by PYTHON-TESTING-FILE-NAMING-1",
        ],
        gone: &[
            "or when the project has no clear unit/integration split",
            "(strongly recommended for new projects using the src/ layout)",
        ],
    },
    Fix {
        rule: "PYTHON-TESTING-FIXTURES-CONFTEST-1",
        silent: &[
            "`setUp`, `tearDown` and `setUpTestData` in `unittest.TestCase` or Django's `TestCase`, also beside fixtures in one suite",
        ],
        reported: &[
            "tests change a module-level object, a class attribute, an environment variable",
            "It is the same fault when the clean-up stands at the end of the test body, where a failed assertion skips it",
        ],
        gone: &[
            "directive = \"Tests are organized as unittest.TestCase subclasses with setUp and tearDown methods for setup and cleanup.\"",
        ],
    },
    Fix {
        rule: "PYTHON-TESTING-FILE-NAMING-1",
        silent: &[
            "for Django's own runner each file that matches `test*.py`",
        ],
        reported: &[
            "The fault is a test that never runs because of its name while everyone believes that it passes",
        ],
        gone: &[
            "Every test file is named test_<subject>.py",
        ],
    },
    Fix {
        rule: "PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1",
        silent: &[
            "A missing check in the build (`makemigrations --check`) is a useful addition and no fault",
            "add `--dry-run`",
        ],
        reported: &[
            "A model has a field or a table that no migration creates",
        ],
        gone: &[
            "(available since Django 3.1)",
        ],
    },
    Fix {
        rule: "SEC-NO-RAW-SQL-CONCAT-1",
        silent: &[
            "`.extra()` with fixed text",
        ],
        reported: &[
            "Django's `raw()`, `RawSQL`, `.extra()` or a `Func` template",
            "A value from outside the code never becomes part of the text of a SQL statement",
        ],
        gone: &[
            "Enforced by Bandit (B608), Semgrep, or Ruff (S608) scanning",
            "title = \"Ruff S608: hardcoded-sql-expression\"",
        ],
    },
    Fix {
        rule: "ARCH-WORKFLOW-ONE-PATH-1",
        silent: &[
            "Rules about one record are methods of its model",
        ],
        reported: &[
            "Work that spans several models is easier to follow in a function outside them",
        ],
        gone: &[
            "Models include domain logic; views are simple",
        ],
    },
    Fix {
        rule: "SEC-NO-HARDCODED-SECRETS-1",
        silent: &[
            "an environment variable read in any way, a settings object, a secrets manager entry, a mounted file, a file outside the repository",
        ],
        reported: &[
            "A signing key such as Django's or Flask's `SECRET_KEY` counts too",
            "a short invented one such as `\"secret\"` when nothing replaces it for the live app",
        ],
        gone: &[
            "via a config object (class-based config pattern) or `app.config.from_envvar()`; every",
            "(os.environ.get or app.config.from_envvar())",
        ],
    },
    Fix {
        rule: "ARCH-WORKFLOW-ONE-PATH-1",
        silent: &[
            "a handler that reads, creates, changes or deletes a record itself, or holds a short business rule, when the app has no function for that same task",
        ],
        reported: &[
            "does the same work itself and leaves out or changes a step that matters",
        ],
        gone: &[
            "patterns/appfactories/",
        ],
    },
    Fix {
        rule: "PYTHON-TESTING-PARAMETRIZE-1",
        silent: &[
            "parameter names as a tuple, a list or one string with commas",
            "Report nothing by this rule",
        ],
        reported: &[],
        gone: &[
            "At most a remark is due",
            "parametrize('arg1,arg2,...', [...])",
            "scales quadratically with case count",
        ],
    },
    Fix {
        rule: "PYTHON-TYPE-HINTS-1",
        silent: &[],
        reported: &[
            "New public functions and methods get type hints for their parameters and their return value",
            "where a hint plainly contradicts the code",
        ],
        gone: &[
            "missing-type-function-argument",
            "missing-return-type-undocumented-public-function",
        ],
    },
    Fix {
        rule: "CICD-SECRETS-VIA-SECRETS-STORE-1",
        silent: &[
            "A cloud sign-in with OpenID Connect stores no key and is the strongest way",
        ],
        reported: &[
            "a real credential written into a workflow file or a script it calls",
            "a secret in the `env` block of the whole workflow, or in a job, where some job that receives it doesn't use it",
            "comes from the platform's secrets store (`${{ secrets.NAME }}` on GitHub Actions)",
        ],
        gone: &[
            "can read and exfiltrate every secret the project has configured",
            "every job in the workflow can reference every secret the repository has configured",
            "(an API key, a cloud deployment identity, a database password, a signing key)",
        ],
    },
    Fix {
        rule: "CICD-NO-SECRETS-ON-FORK-PR-1",
        silent: &[
            "`pull_request`, also with tests, because a fork's run gets no secrets there",
            "`pull_request_target` or `issue_comment` with no checkout",
        ],
        reported: &[
            "`git fetch`, `gh pr checkout`",
            "reads an artifact as text and runs nothing from it",
            "`allow-unsafe-pr-checkout: true` is the same fault",
        ],
        gone: &[
            "that is done via a second, separate `workflow_run`-triggered job that reads the\nartifact the first job produced, rather than giving the first job secrets directly.",
        ],
    },
    Fix {
        rule: "CICD-CODEQL-SECURITY-SCAN-1",
        silent: &[
            "For a private repository it needs GitHub Code Security",
            "no build step for JavaScript, TypeScript and Python, which need none",
        ],
        reported: &[
            "free on GitHub for public repositories",
            "CodeQL's command line tool used elsewhere is free only for code under an open source license",
        ],
        gone: &[
            "requires GitHub Advanced Security",
            "through GitHub Advanced Security (GHAS)",
        ],
    },
    Fix {
        rule: "CICD-DEPENDENCY-AUDIT-1",
        silent: &[
            "Any tool that compares the project's exact versions with a list of known problems counts",
        ],
        reported: &[
            "osv-scanner for several languages, in a fixed version",
            "`npm audit || true` with no later step that passes the result on",
        ],
        gone: &[
            "actions/checkout@v4",
            "osv-scanner -r .",
            "osv-scanner --format json -r .",
        ],
    },
    Fix {
        rule: "ARCH-TRIGGER-ENV-1",
        silent: &[],
        reported: &[
            "moves an exact version tag or uses it again for other code",
        ],
        gone: &[
            "Hotfixes branch from the broken tag",
            "from the broken tag itself, not from trunk",
        ],
    },
    // Where a hotfix is made.
    Fix {
        rule: "ARCH-TRUNK-SYNC-1",
        silent: &["a fix made on main first and copied to the release branch"],
        reported: &["make a fix on a release or hotfix branch and leave it there for good"],
        gone: &[],
    },
    Fix {
        rule: "ARCH-APP-SERVER-AGREE-1",
        silent: &[
            "handling of a status that the route itself never sends, such as 502 or 504, because a gateway or proxy in between can send it",
        ],
        reported: &["code that needs a field of the answer which the route never sends"],
        gone: &[],
    },
    Fix {
        rule: "CICD-SEMGREP-SECURITY-SCAN-1",
        silent: &[
            "may be used inside the company and not be passed on or offered to others as a service",
        ],
        reported: &[
            "in a fixed version and with a set of rules that the repository names",
        ],
        gone: &[
            "roughly 3,000 community rules",
            "why = \"Community Edition is free, OSS, and lightweight enough to run at the scan preview and in CI on any repo (public or private) without a license.",
        ],
    },
    Fix {
        rule: "ARCH-RESPONSE-FIELD-PROJECTION-1",
        silent: &[],
        reported: &[
            "a whole record of a model that holds such a field is returned with nothing that leaves the field out",
        ],
        gone: &[
            "never appears in the network tab as a traditional XHR",
            "included in the client bundle's hydration payload",
        ],
    },
    Fix {
        rule: "AI-APP-NO-BROWSER-PROVIDER-CALLS-1",
        silent: &[],
        reported: &[
            "never holds the app's key for a model provider",
        ],
        gone: &[
            "LLM02 and LLM10",
            "LLM10:2025",
            "LLM02:2025",
        ],
    },
    Fix {
        rule: "IAC-TERRAFORM-DATABASE-EXPOSURE-1",
        silent: &[
            "`publicly_accessible = false`, or not set on RDS and Aurora",
        ],
        reported: &[
            "`publicly_accessible` not set on `aws_redshift_cluster` with an AWS provider below version 6",
            "`publicly_accessible = true` on `aws_db_instance` or",
        ],
        gone: &[
            "An unset `publicly_accessible` argument is not a fault. An Azure",
        ],
    },
    Fix {
        rule: "TESTING-DETERMINISTIC-1",
        silent: &[
            "a flaky test that was taken out with a comment or an issue that says why",
            "The name of an owner and a date for a test that was taken out are good advice and not demanded",
        ],
        reported: &[
            "neither a comment nor an issue says why or what is planned",
            "is kept with retries, such as `jest.retryTimes(5)`",
        ],
        gone: &[
            "Never merge a test that is known to be flaky; fix the root cause before committing.",
            "outside the main suite rather than fixing them",
        ],
    },
    Fix {
        rule: "ORCH-BUDGET-MONITOR-1",
        silent: &[],
        reported: &[
            "A wrapper enforces hard limits before invoking the model",
        ],
        gone: &[
            "LLM10:2025",
            "llm102025",
        ],
    },
    Fix {
        rule: "ORCH-AUTOCALLS-LEDGER-1",
        silent: &[],
        reported: &[
            "Every self-made clear-winner call is logged",
        ],
        gone: &[
            "LLM06:2025",
            "llm062025",
        ],
    },
    Fix {
        rule: "ORCH-TRAINING-CUTOFF-1",
        silent: &[],
        reported: &[
            "The trigger is the CATEGORY of question",
        ],
        gone: &[
            "LLM09:2025",
            "https://genai.owasp.org/llm-top-10/",
        ],
    },
];

/// Code for a rule that reports correct code less often now: the unsafe file must still be
/// reported and the right one must not. A model has to answer that, so here the pair is only
/// kept honest: the fault is in the first file, it is not in the second one and the rule names it.
struct Planted {
    rule: &'static str,
    unsafe_code: &'static str,
    right_code: &'static str,
    fault: &'static [&'static str],
    named: &'static str,
}

const PLANTED: &[Planted] = &[
    Planted {
        rule: "PYTHON-FASTAPI-PYDANTIC-MODELS-1",
        unsafe_code: include_str!("fixtures/corpus_fix_python_ci/fastapi_response_unsafe.py"),
        right_code: include_str!("fixtures/corpus_fix_python_ci/fastapi_response_right.py"),
        fault: &[
            "return JSONResponse(jsonable_encoder(customer))",
            "@app.get(\"/customers\", response_model=None)",
        ],
        named:
            "The annotation `Response`, `response_model=None` and a schema that contains the secret field itself leave nothing out",
    },
    Planted {
        rule: "PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1",
        unsafe_code: include_str!("fixtures/corpus_fix_python_ci/flask_login_unsafe.py"),
        right_code: include_str!("fixtures/corpus_fix_python_ci/flask_login_right.py"),
        fault: &["login_manager.unauthorized()"],
        named: "`login_manager.unauthorized()` called without `return`",
    },
];

/// Everything of `rule` that an inspection hands to the model.
fn judged_text(rule: &Rule) -> String {
    let mut text = vec![rule.title.clone()];
    text.extend(rule.qualifies().map(str::to_string));
    for option in &rule.options {
        text.push(option.label.clone());
        text.push(option.directive.clone());
        text.extend(option.remediation.clone());
    }
    // The texts wrap their lines, so a phrase is looked for with one space between two words.
    text.join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The raw rule file that declares `rule_id`.
fn raw_file(rule_id: &str) -> String {
    let wanted = format!("id = \"{rule_id}\"");
    let mut folders = vec![corpus_path()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("a readable corpus folder") {
            let path = entry.expect("a readable corpus entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "toml") {
                let text = std::fs::read_to_string(&path).expect("a readable rule file");
                if text.lines().any(|line| line == wanted) {
                    return text;
                }
            }
        }
    }
    panic!("no rule file declares {rule_id}");
}

#[tokio::test]
async fn corrected_rules_name_the_correct_form_and_keep_the_unsafe_one() {
    let corpus = load_corpus_lenient(&corpus_path()).await.0;
    let mut wrong: Vec<String> = Vec::new();
    for fix in FIXES {
        let Some(rule) = corpus.get_by_id(fix.rule) else {
            wrong.push(format!("{}: not in the corpus", fix.rule));
            continue;
        };
        let judged = judged_text(rule);
        for text in fix.silent {
            if !judged.contains(text) {
                wrong.push(format!("{}: does not say `{text}`", fix.rule));
            }
        }
        for text in fix.reported {
            if !judged.contains(text) {
                wrong.push(format!("{}: no longer reports `{text}`", fix.rule));
            }
        }
        let raw = raw_file(fix.rule);
        for text in fix.gone {
            if raw.contains(text) {
                wrong.push(format!("{}: still says `{text}`", fix.rule));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
async fn each_planted_fault_is_named_by_its_rule_and_absent_from_the_right_code() {
    let corpus = load_corpus_lenient(&corpus_path()).await.0;
    for case in PLANTED {
        let rule = corpus
            .get_by_id(case.rule)
            .expect("the rule is in the corpus");
        assert!(
            judged_text(rule).contains(case.named),
            "{}: does not name its planted fault",
            case.rule
        );
        let has = |code: &str, line: &str| code.lines().any(|l| l.trim() == line);
        for line in case.fault {
            assert!(has(case.unsafe_code, line), "{}: `{line}`", case.rule);
            assert!(!has(case.right_code, line), "{}: `{line}`", case.rule);
        }
    }
}
