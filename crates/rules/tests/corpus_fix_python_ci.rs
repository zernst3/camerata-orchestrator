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
            "either as the return type annotation of the function or as `response_model`",
            "A redirect, a file or a page needs no schema.",
        ],
        reported: &[
            "A `Response` class as the annotation and `response_model=None` do not count as a schema, because FastAPI filters nothing by them",
            "(a `Response` class or `response_model=None` names none)",
            "ORM objects and raw dicts are never accepted as request bodies",
            "with neither a return type annotation nor a `response_model`",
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
            "through `LoginRequiredMiddleware` (Django 5.1+)",
            "`permission_classes` that require authentication",
        ],
        reported: &[
            "A view that has none of these and is not explicitly intended to be public is a missing gate",
            "is not removed or bypassed globally",
            "exempts its own views from this middleware",
        ],
        gone: &[
            "Any view that neither declares `@login_required` / `LoginRequiredMixin` nor is explicitly intended to be public",
            "so every view that should be private must declare it explicitly",
        ],
    },
    Fix {
        rule: "PYTHON-DJANGO-SELECT-RELATED-1",
        silent: &[
            "`.fetch_mode(models.FETCH_PEERS)` on the queryset or its manager also meets this",
        ],
        reported: &[
            "It does not batch ManyToMany or reverse ForeignKey managers, which still need `prefetch_related`",
            "without any of these is the antipattern",
        ],
        gone: &[
            "without a corresponding `select_related` or `prefetch_related` is the antipattern",
        ],
    },
    Fix {
        rule: "PYTHON-FLASK-REQUEST-VALIDATION-1",
        silent: &[
            "a WTForms form (Flask-WTF included) for an HTML form",
            "an HTML form route may instead show the form again with its errors",
        ],
        reported: &[
            "passing the raw value to a service without schema validation is forbidden",
            "validate presence and type with manual `if` checks before use",
        ],
        gone: &[
            "against a marshmallow Schema or a pydantic model before any business logic runs. Deserialized",
            "title = \"Flask docs: Request.json (raw untrusted client data)\"",
        ],
    },
    Fix {
        rule: "PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1",
        silent: &[
            "(`return login_manager.unauthorized()`) or stops with `abort(401)`",
            "Alternatively, a `before_request` hook on the app or on the Blueprint that groups the protected routes",
            "needs a login only some of the time (for example only for POST) may check for it as the first statement",
        ],
        reported: &[
            "Calling `unauthorized()` without returning it does not count",
            "A `before_request` hook has to return or abort in the same way.",
            "A route that needs authentication and has none of these is treated as unintentionally public",
            "Authentication checks after business logic begins are not sufficient",
            "although the route always needs a login",
        ],
        gone: &[
            "is not registered under a Blueprint with a before_request auth hook is treated as unintentionally public",
        ],
    },
    Fix {
        rule: "PYTHON-FLASK-ERROR-HANDLERS-1",
        silent: &[
            "A backstop is registered for errors nobody planned for: a handler for `InternalServerError` (500)",
            "A single handler for `HTTPException` that keeps the status code of the error covers all HTTP errors",
            "In an app that serves pages the handlers render its error pages instead",
        ],
        reported: &[
            "otherwise it turns every 404 and 405 into a 500",
            "Ad-hoc `try/except` that reshapes an exception",
        ],
        gone: &[
            "A catch-all `@app.errorhandler(Exception)` handler is registered as the backstop, logs the exception and returns a 500 JSON envelope.",
            "The `@app.errorhandler(Exception)` catch-all is the backstop.",
        ],
    },
    Fix {
        rule: "PYTHON-SERVICE-LAYER-1",
        silent: &[
            "A business rule about one domain object may live on that object, as a method of the domain class or model",
        ],
        reported: &[
            "none of this lives in the view or handler",
            "Business rules and persistence orchestration are written inside view functions or route handlers",
        ],
        gone: &[
            "All business rules, multi-step workflows and persistence orchestration live in service functions or classes",
        ],
    },
    Fix {
        rule: "PYTHON-TESTING-MOCK-BOUNDARIES-1",
        silent: &[
            "if it contains `import lib` and calls `lib.helper()`, patch `lib.helper`",
        ],
        reported: &[
            "if mymodule.py contains `from lib import helper`, patch `mymodule.helper`, not `lib.helper`",
            "Do not mock internal functions",
        ],
        gone: &[
            "never the canonical definition path of the object",
            "The key is to do the patching in the right namespace. patch where",
        ],
    },
    Fix {
        rule: "PYTHON-TESTING-NO-FLAKY-1",
        silent: &[
            "A file under `tmp_path` and a database that a fixture creates and resets are controlled already",
            "An integration test may talk to a real service that its own setup starts",
        ],
        reported: &[
            "whose value can change the outcome of an assertion",
            "Tests must not depend on execution order",
        ],
        gone: &[
            "mocks or overrides all sources of non-determinism (datetime.now, random, uuid4, network, filesystem) before acting",
            "pytest documentation recommends running the suite with pytest-randomly",
        ],
    },
    Fix {
        rule: "PYTHON-TESTING-UNIT-LAYOUT-1",
        silent: &[
            "A project that has only one kind of test keeps them directly in tests/",
            "No test files live inside the application package unless the project explicitly chose the co-located-inline layout",
        ],
        reported: &[
            "Where a project has both unit tests and integration tests",
            "mixed with production code or at the repo root",
        ],
        gone: &[
            "or when the project has no clear unit/integration split",
            "(strongly recommended for new projects using the src/ layout)",
        ],
    },
    Fix {
        rule: "PYTHON-TESTING-FIXTURES-CONFTEST-1",
        silent: &[
            "A suite built on `unittest.TestCase` or Django `TestCase` classes keeps its setUp, tearDown and setUpTestData methods",
        ],
        reported: &[
            "in a suite that otherwise shares setup through pytest fixtures",
            "Shared state is created at module import time",
        ],
        gone: &[
            "directive = \"Tests are organized as unittest.TestCase subclasses with setUp and tearDown methods for setup and cleanup.\"",
        ],
    },
    Fix {
        rule: "PYTHON-TESTING-FILE-NAMING-1",
        silent: &[
            "A project that runs its tests with Django's own runner (`manage.py test`) may use any file name that matches that runner's pattern, `test*.py`",
        ],
        reported: &[
            "Every test file that pytest is to collect is named test_<subject>.py",
        ],
        gone: &[
            "Every test file is named test_<subject>.py",
        ],
    },
    Fix {
        rule: "PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1",
        silent: &[
            "(`--check` exists since Django 1.10 and writes no files since 4.2; add `--dry-run` on older versions)",
        ],
        reported: &[
            "failing the build if a migration was left ungenerated",
        ],
        gone: &[
            "(available since Django 3.1)",
        ],
    },
    Fix {
        rule: "PYTHON-DJANGO-ORM-PARAMETERIZED-1",
        silent: &[
            "for `.extra()` (B610, S610) and `RawSQL` (B611, S611)",
        ],
        reported: &[
            "never interpolated into the SQL string",
        ],
        gone: &[
            "Enforced by Bandit (B608), Semgrep, or Ruff (S608) scanning",
            "title = \"Ruff S608: hardcoded-sql-expression\"",
        ],
    },
    Fix {
        rule: "PYTHON-DJANGO-FAT-MODEL-SERVICE-1",
        silent: &[],
        reported: &[
            "Business rules that coordinate multiple models",
        ],
        gone: &[
            "Models include domain logic; views are simple",
        ],
    },
    Fix {
        rule: "PYTHON-FLASK-CONFIG-FROM-ENV-1",
        silent: &[
            "`app.config.from_prefixed_env()`, which reads every variable that starts with `FLASK_`",
            "`app.config.from_envvar()` loads a configuration file whose path is in the variable",
        ],
        reported: &[
            "`app.config['SECRET_KEY'] = 'some-literal-string'`",
        ],
        gone: &[
            "via a config object (class-based config pattern) or `app.config.from_envvar()`; every",
            "(os.environ.get or app.config.from_envvar())",
        ],
    },
    Fix {
        rule: "PYTHON-FLASK-SERVICE-LAYER-1",
        silent: &[],
        reported: &[
            "without delegating to a service is the pattern to eliminate",
        ],
        gone: &[
            "patterns/appfactories/",
        ],
    },
    Fix {
        rule: "PYTHON-TESTING-PARAMETRIZE-1",
        silent: &[
            "@pytest.mark.parametrize(('arg1', 'arg2'), [...])",
        ],
        reported: &[
            "Do not copy-paste the test body",
        ],
        gone: &[
            "parametrize('arg1,arg2,...', [...])",
            "scales quadratically with case count",
        ],
    },
    Fix {
        rule: "PYTHON-TYPE-HINTS-1",
        silent: &[],
        reported: &[
            "Every public function and method declares parameter and return type hints",
        ],
        gone: &[
            "missing-type-function-argument",
            "missing-return-type-undocumented-public-function",
        ],
    },
    Fix {
        rule: "CICD-SECRETS-VIA-SECRETS-STORE-1",
        silent: &[
            "A cloud deployment identity that supports OpenID Connect needs no stored credential at all",
        ],
        reported: &[
            "never as a literal value in the workflow YAML",
            "set in the `env` block of the whole workflow",
            "rather than referencing it from the platform's encrypted secrets context",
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
            "The companion, safer trigger `pull_request`",
            "with no checkout of the fork's own head ref",
        ],
        reported: &[
            "`git fetch`, `gh pr checkout`, a checkout whose `repository:` is the fork or a downloaded artifact",
            "treats that artifact as untrusted data and never executes it",
            "`allow-unsafe-pr-checkout` input of `actions/checkout` stays unset",
        ],
        gone: &[
            "that is done via a second, separate `workflow_run`-triggered job that reads the\nartifact the first job produced, rather than giving the first job secrets directly.",
        ],
    },
    Fix {
        rule: "CICD-CODEQL-SECURITY-SCAN-1",
        silent: &[
            "GitHub Code Security, which is required to use CodeQL code scanning on non-public code",
            "build mode `none`",
        ],
        reported: &[
            "The free entitlement applies ONLY to public/open-source repositories",
        ],
        gone: &[
            "requires GitHub Advanced Security",
            "through GitHub Advanced Security (GHAS)",
        ],
    },
    Fix {
        rule: "CICD-DEPENDENCY-AUDIT-1",
        silent: &[
            "actions/checkout@<full commit SHA> # v4",
            "osv-scanner scan source -r .",
        ],
        reported: &[
            "Pin an exact osv-scanner version (no ranges)",
        ],
        gone: &[
            "actions/checkout@v4",
            "osv-scanner -r .",
            "osv-scanner --format json -r .",
        ],
    },
    Fix {
        rule: "ARCH-TRIGGER-ENV-1",
        silent: &[
            "A hotfix is made on main first and then cherry-picked to the release branch, which gets a new tag",
        ],
        reported: &[
            "Tags are immutable, never moved",
        ],
        gone: &[
            "Hotfixes branch from the broken tag",
            "from the broken tag itself, not from trunk",
        ],
    },
    Fix {
        rule: "CICD-SEMGREP-SECURITY-SCAN-1",
        silent: &[
            "Semgrep Rules License",
            "allows internal business use only. It does not allow you to distribute them or to run them as part of a service for others",
        ],
        reported: &[
            "pin an exact version and run it against a pinned config",
        ],
        gone: &[
            "roughly 3,000 community rules",
            "why = \"Community Edition is free, OSS, and lightweight enough to run at the scan preview and in CI on any repo (public or private) without a license.",
        ],
    },
    Fix {
        rule: "ARCH-SERVER-CLIENT-PROJECTION-1",
        silent: &[],
        reported: &[
            "The raw query result or ORM entity is never passed through directly",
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
            "never calls a model provider with the app's key",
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
            "`aws_db_instance` and `aws_rds_cluster_instance` resources set `publicly_accessible = false` or leave it unset",
            "sets `publicly_accessible = false`, or leaves it unset on version 6 or newer of the AWS provider",
        ],
        reported: &[
            "an `aws_redshift_cluster` that leaves `publicly_accessible` unset while the project pins the AWS provider below version 6",
            "`publicly_accessible = true` on an Amazon RDS or Amazon Redshift resource",
        ],
        gone: &[
            "An unset `publicly_accessible` argument is not a fault. An Azure",
        ],
    },
    Fix {
        rule: "TESTING-DETERMINISTIC-1",
        silent: &[
            "is either fixed or taken out of the blocking suite with a bug or an issue that tracks the fix",
            "the owner and the date are our own advice",
        ],
        reported: &[
            "with no bug or issue that tracks the fix",
            "compensate with automatic retry logic",
        ],
        gone: &[
            "Never merge a test that is known to be flaky; fix the root cause before committing.",
            "outside the main suite rather than fixing them",
        ],
    },
    Fix {
        rule: "INTEGRATION-API-CONTRACT-1",
        silent: &[
            "A consumer may handle any status code, because a gateway or proxy between the two sides can answer with its own, such as 502 or 504",
        ],
        reported: &[
            "the consumer reads no response field the producer does not emit and sends none it does not accept",
        ],
        gone: &[
            "handles no status code it never returns",
            "request/response shape, status codes)",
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
            "`Response` class as the annotation and `response_model=None` do not count as a schema",
    },
    Planted {
        rule: "PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1",
        unsafe_code: include_str!("fixtures/corpus_fix_python_ci/flask_login_unsafe.py"),
        right_code: include_str!("fixtures/corpus_fix_python_ci/flask_login_right.py"),
        fault: &["login_manager.unauthorized()"],
        named: "Calling `unauthorized()` without returning it does not count",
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
    text.join("\n")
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
