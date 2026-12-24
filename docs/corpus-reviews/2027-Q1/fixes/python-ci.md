# Quarterly review 2027-Q1: fixes for Python, CI/CD and the smaller areas

Areas: `python`, `ci-cd`, `iac`, `testing`, `process`, `agentic`, `ai-app`, `concurrency`, `fullstack`
and `integration` of `crates/rules/principles/` (story #1221). Every source below was opened again on
the day named, by a session that did not write the review.

How the fixes are tested:

- Most of these rules are judged by a model that reads the rule text. No paid model call was made, so
  for them the tests are checks on the text: `crates/rules/tests/corpus_fix_python_ci.rs` holds, per
  rule, the words that name the correct form (so it is not reported), the words that still name the
  unsafe form (so it is still reported) and the wrong sentence that must be gone. Each row was seen
  failing on the old text first. This shows what the model is told. It does not show what it answers.
- Two rules have a check in code and that check was fixed as well, failing test first:
  `PYTHON-TESTING-FILE-NAMING-1` (`crates/checks/src/python_testing.rs`) and
  `INTEGRATION-API-CONTRACT-1` (`crates/checks/src/integration/engine.rs`). Both have planted code
  that must be found and correct code that must stay silent.

The Product Owner ruled on the first list on 2026-12-22 (story #1221) and this file shows the state after
that ruling: 33 rules are fixed and approved, 2 were taken out again and are under "Left out". Four rules
were changed once more: PYTHON-FASTAPI-PYDANTIC-MODELS-1, PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1,
TESTING-DETERMINISTIC-1 and CICD-SEMGREP-SECURITY-SCAN-1. The first two have a planted pair of code files
in `crates/rules/tests/fixtures/corpus_fix_python_ci/`, one with the fault and one without, ready for the
run with a real model. The test beside them checks that the fault is in the one file only and that the
rule names it.

A wave holds at most 40 rules and at most 15 that change what is reported. Wave 1 has 32 rules, 15 of them
change what is reported. Wave 2 has one, for Django 6.1, which few small web apps use yet. Within a wave
the order is class 1, class 2 and class 3, each by how common the code is. The numbers in the tables are
new: the rules that the ruling calls 30, 34 and 35 are PROCESS-ADO-LINK-1, PYTHON-DJANGO-SELECT-RELATED-1
and PYTHON-FLASK-PARAMETERIZED-SQL-1.

`CORPUS_LOCK.toml` and the generated files are not in these commits. They were remade locally to run the
gates.

For the session that combines the areas: `crates/server/tests/fixtures/count_surfaces/before.json` has to be
written again together with the lock (`CAMERATA_WRITE_COUNT_SURFACES=1`, see the head of
`crates/server/src/report_export/count_surfaces_drift_tests.rs`). It holds the fingerprint of the whole rule
library, so any change to a rule makes that test fail. Every entry was compared with the same run on the old
rules. No count moved. What moved is the fingerprint (`corpus_version`) and, in the workbook of
`rehearsal_full`, three source titles that were corrected here: ARCH-SERVER-CLIENT-PROJECTION-1,
PYTHON-SERVICE-LAYER-1 and PYTHON-TYPE-HINTS-1.

## The code cases for the run with a real model

Each of the 16 rules that change what is reported has one correct and one unsafe case in
`crates/rules/tests/fixtures/corpus_fix_python_ci/`. A case with more than one file writes each path as a
comment. Any other comment is left out, so the code itself has to show why a case is correct. Put
`shared.requirements.txt` beside a Python case as `requirements.txt`: two rules depend on the version of
Django. A `.txt` case is the list of the project's files. `corpus_fix_python_ci.rs` and
`python_ci_2027_q1_code_cases.rs` hold that every unsafe case has a fault its rule names and that its
correct twin does not. **No model has judged them yet.**

PYTHON-TESTING-MOCK-BOUNDARIES-1 and PYTHON-TESTING-FILE-NAMING-1 are of the kind `decision`. Their unsafe
case breaks the option the library recommends, so it is reported when the project chose that option.
PYTHON-TESTING-FILE-NAMING-1 has a check in code as well.

| Rule | Correct case | Expected | Unsafe case | Expected |
|---|---|---|---|---|
| PYTHON-FASTAPI-PYDANTIC-MODELS-1 | `fastapi_response_right.py` | silent | `fastapi_response_unsafe.py` | reported: a `JSONResponse` and `response_model=None` filter nothing |
| PYTHON-DJANGO-CSRF-AUTH-1 | `django_login_middleware_right.py` | silent | `django_login_middleware_unsafe.py` | reported: a Django REST Framework view has no permission class |
| PYTHON-TESTING-MOCK-BOUNDARIES-1 | `mock_boundaries_right.py` | silent | `mock_boundaries_unsafe.py` | reported: the patch misses the name the module looks up |
| PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1 | `flask_login_right.py` | silent | `flask_login_unsafe.py` | reported: `unauthorized()` is called and not returned |
| PYTHON-FLASK-REQUEST-VALIDATION-1 | `flask_wtforms_right.py` | silent | `flask_wtforms_unsafe.py` | reported: the form is there and the raw fields are passed on |
| PYTHON-FLASK-ERROR-HANDLERS-1 | `flask_error_handlers_right.py` | silent | `flask_error_handlers_unsafe.py` | reported: a handler for `Exception` turns a 404 into a 500 |
| PYTHON-TESTING-NO-FLAKY-1 | `no_flaky_right.py` | silent | `no_flaky_unsafe.py` | reported: the test asserts on today's date |
| PYTHON-TESTING-FIXTURES-CONFTEST-1 | `fixtures_conftest_right.py` | silent | `fixtures_conftest_other.py` | silent under the corrected text of December 2026 |
| PYTHON-TESTING-FIXTURES-CONFTEST-1 | `leftover_state_right.py` | silent | `leftover_state_unsafe.py` | reported: a test changes a shared limit and nothing puts it back |
| PYTHON-TESTING-UNIT-LAYOUT-1 | `unit_layout_right.txt` | silent | `unit_layout_other.txt` | silent under the corrected text of December 2026 |
| CICD-SECRETS-VIA-SECRETS-STORE-1 | `ci_secrets_right.yml` | silent | `ci_secrets_unsafe.yml` | reported: the cloud key is in the `env` of the whole workflow |
| PYTHON-SERVICE-LAYER-1 | `service_layer_right.py` | silent | `service_layer_other.py` | silent under the corrected text of December 2026 |
| ARCH-WORKFLOW-ONE-PATH-1 | `second_way_to_cancel_right.py` | silent | `second_way_to_cancel_unsafe.py` | reported: a second way to cancel leaves out the return of stock |
| PYTHON-TESTING-FILE-NAMING-1 | `file_naming_right.txt` | silent | `file_naming_unsafe.txt` | reported: Django's runner never collects `checkout_checks.py` |
| TESTING-DETERMINISTIC-1 | `quarantine_right.py` | silent | `quarantine_unsafe.py` | reported: quarantine with no owner and no date |
| CICD-NO-SECRETS-ON-FORK-PR-1 | `fork_pr_right.yml` | silent | `fork_pr_unsafe.yml` | reported: `gh pr checkout` and a build next to a deploy key |
| IAC-TERRAFORM-DATABASE-EXPOSURE-1 | `redshift_public_right.tf` | silent | `redshift_public_unsafe.tf` | reported: unset on AWS provider 5 |
| PYTHON-DJANGO-SELECT-RELATED-1 | `fetch_peers_right.py` | silent | `fetch_peers_unsafe.py` | reported: a many-to-many read in a loop |

## Fixed

### Wave 1

| No. | Rule | Before | After | Source | Opened | Does it change what is reported |
|---|---|---|---|---|---|---|
| 1 | PYTHON-FASTAPI-PYDANTIC-MODELS-1 | An endpoint that returns data must declare `response_model`. | A return type annotation that names a Pydantic schema counts too, because FastAPI filters by it in the same way. A `Response` class or `response_model=None` filters nothing and does not count. | https://fastapi.tiangolo.com/tutorial/response-model/ | 2026-12-22 | 1, correct code is no longer reported |
| 2 | PYTHON-DJANGO-CSRF-AUTH-1 | Only `@login_required` and `LoginRequiredMixin` protect a view; `LoginRequiredMiddleware` covers every view. | `LoginRequiredMiddleware`, a permission gate and a Django REST Framework permission class count too; the middleware does not cover Django REST Framework views, so those still need their own permission class. | https://docs.djangoproject.com/en/6.1/ref/middleware/<br>https://docs.djangoproject.com/en/6.1/topics/auth/default/<br>https://github.com/encode/django-rest-framework/blob/main/rest_framework/views.py (read in the 3.18.3 source package on PyPI) | 2026-12-22 | 1, correct code is no longer reported |
| 3 | PYTHON-TESTING-MOCK-BOUNDARIES-1 | A patch never targets the path where the object is defined. | The patch targets the place where the code looks the name up; after `import lib` that place is `lib.helper` itself. | https://docs.python.org/3/library/unittest.mock.html | 2026-12-22 | 1, correct code is no longer reported |
| 4 | PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1 | Only a decorator or a Blueprint hook protects a route; every check in the body is a fault. | An app-wide `before_request` hook counts too, and so does a check that opens the body of a route that needs a login only some of the time, when it returns the refusal or aborts. A check that calls `unauthorized()` without returning it does not count. | https://flask.palletsprojects.com/en/stable/api/<br>https://flask-login.readthedocs.io/en/latest/ | 2026-12-22 | 1, correct code is no longer reported |
| 5 | PYTHON-FLASK-REQUEST-VALIDATION-1 | Only marshmallow or pydantic counts as validation, and a failure always returns a structured 400. | A WTForms form counts for an HTML form, and a failed HTML form may be shown again with its errors. | https://flask.palletsprojects.com/en/stable/patterns/wtforms/<br>https://cheatsheetseries.owasp.org/cheatsheets/Input_Validation_Cheat_Sheet.html | 2026-12-22 | 1, correct code is no longer reported |
| 6 | PYTHON-FLASK-ERROR-HANDLERS-1 | A catch-all handler for `Exception` that returns 500 must exist. | A handler for `HTTPException` or `InternalServerError` is a valid backstop; an `Exception` handler that turns 404 and 405 into 500 is the fault. | https://flask.palletsprojects.com/en/stable/errorhandling/ | 2026-12-22 | 1, correct code is no longer reported |
| 7 | PYTHON-TESTING-NO-FLAKY-1 | A test must mock every source of non-determinism, the filesystem and network included. | Only sources an assertion depends on need control; a `tmp_path` file or a database a fixture creates is already controlled. | https://docs.pytest.org/en/stable/explanation/flaky.html | 2026-12-22 | 1, correct code is no longer reported |
| 8 | PYTHON-TESTING-FIXTURES-CONFTEST-1 | Any `unittest.TestCase` with setUp and tearDown is a fault. | A suite of `unittest.TestCase` or Django `TestCase` classes keeps setUp and tearDown; the fault is mixing them into a suite that otherwise uses pytest fixtures. | https://docs.pytest.org/en/stable/explanation/fixtures.html<br>https://docs.pytest.org/en/stable/how-to/unittest.html | 2026-12-22 | 1, correct code is no longer reported |
| 9 | PYTHON-TESTING-UNIT-LAYOUT-1 | A project without a unit and integration split fails, and every unit test lives under tests/unit/. | The split applies only where a project has both kinds; a flat tests/ folder is fine. | https://docs.pytest.org/en/stable/explanation/goodpractices.html<br>https://docs.pytest.org/en/stable/explanation/pythonpath.html | 2026-12-22 | 1, correct code is no longer reported |
| 10 | CICD-SECRETS-VIA-SECRETS-STORE-1 | Every cloud identity is stored in the secrets store, and every job can read every secret the project has configured. | A job that signs in to the cloud through OpenID Connect stores no credential and is correct; the scope fault is a secret set in the `env` of the whole workflow, because a job reads only the secrets the workflow hands to it. | https://docs.github.com/en/actions/concepts/security/openid-connect<br>https://docs.github.com/en/actions/concepts/security/secrets<br>https://docs.github.com/en/actions/concepts/security/compromised-runners | 2026-12-22 | 1, correct code is no longer reported |
| 11 | PYTHON-SERVICE-LAYER-1 | All business rules live in service functions. | A rule about one domain object may live on that object; the service layer orchestrates. Rules in a handler stay a fault. | https://www.cosmicpython.com/book/chapter_04_service_layer<br>https://docs.djangoproject.com/en/6.1/misc/design-philosophies/ | 2026-12-22 | 1, correct code is no longer reported |
| 12 | PYTHON-TESTING-FILE-NAMING-1 | Every test file is named test_*.py or *_test.py, because pytest collects nothing else. | A project whose tests run with Django's own runner may use any name that starts with `test`, which is the pattern that runner collects. | https://docs.djangoproject.com/en/6.1/topics/testing/overview/<br>https://docs.pytest.org/en/stable/explanation/goodpractices.html<br>https://docs.pytest.org/en/stable/reference/reference.html | 2026-12-22 | 1, correct code is no longer reported |
| 13 | TESTING-DETERMINISTIC-1 | Every quarantine of a flaky test is a fault. | A flaky test may leave the blocking suite when a bug names an owner and a date, which are our own advice; quarantine without them and blind retries stay faults. | https://learn.microsoft.com/en-us/azure/devops/pipelines/test/flaky-test-management?view=azure-devops | 2026-12-22 | 1, correct code is no longer reported |
| 14 | CICD-NO-SECRETS-ON-FORK-PR-1 | Only a checkout step that names the head ref counts, and a `workflow_run` job may read the artifact without a warning. | Every way to fetch and run fork code counts (`git fetch`, `gh pr checkout`, a `repository:` set to the fork, a downloaded artifact), on every trigger that holds secrets, and a `workflow_run` job treats the artifact as untrusted data. | https://docs.github.com/en/actions/reference/security/securely-using-pull_request_target | 2026-12-22 | 2, a real problem is now reported |
| 15 | IAC-TERRAFORM-DATABASE-EXPOSURE-1 | An unset `publicly_accessible` is never a fault. | An unset value on `aws_redshift_cluster` is a fault with an AWS provider older than version 6, where the default is `true`. | https://github.com/hashicorp/terraform-provider-aws/blob/v5.100.0/website/docs/r/redshift_cluster.html.markdown (read as the raw file)<br>https://github.com/hashicorp/terraform-provider-aws/blob/main/website/docs/guides/version-6-upgrade.html.markdown (read as the raw file) | 2026-12-22 | 2, a real problem is now reported |
| 16 | PYTHON-TYPE-HINTS-1 | The rule cites PEP 484 without saying that PEP 484 keeps type hints optional. | The rule says that mandatory hints on public functions are its own stance; Ruff names are current. | https://peps.python.org/pep-0484/<br>https://docs.astral.sh/ruff/rules/unannotated-parameter/<br>https://docs.astral.sh/ruff/rules/missing-return-annotation-for-public-function/ | 2026-12-22 | 3, nothing changes |
| 17 | PYTHON-DJANGO-ORM-PARAMETERIZED-1 | Bandit B608 and Ruff S608 cover `.raw()`, `.extra()` and `cursor.execute()`. | `.extra()` and `RawSQL` have lints of their own (Bandit B610 and B611, Ruff S610 and S611), and Ruff has none of these on by default. | https://bandit.readthedocs.io/en/latest/plugins/b610_django_extra_used.html<br>https://docs.astral.sh/ruff/rules/django-extra/<br>https://docs.astral.sh/ruff/rules/django-raw-sql/<br>https://docs.astral.sh/ruff/default-rules/ | 2026-12-22 | 3, nothing changes |
| 18 | PYTHON-FLASK-CONFIG-FROM-ENV-1 | `app.config.from_envvar()` reads settings from environment variables. | `from_envvar()` loads a file whose path is in the variable; `from_prefixed_env()` reads the values themselves. | https://flask.palletsprojects.com/en/stable/config/ | 2026-12-22 | 3, nothing changes |
| 19 | PYTHON-DJANGO-FAT-MODEL-SERVICE-1 | "Fat model / thin view" is the convention, and Django says that views are simple. | Django asks for the domain logic of an object in its model; the service layer for work across models is this rule's own addition. | https://docs.djangoproject.com/en/6.1/misc/design-philosophies/ | 2026-12-22 | 3, nothing changes |
| 20 | PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1 | `makemigrations --check` exists since Django 3.1. | `makemigrations --check` exists since Django 1.10 and writes no files since 4.2; 3.1 added `migrate --check`. | https://docs.djangoproject.com/en/6.1/releases/1.10/<br>https://docs.djangoproject.com/en/6.1/releases/3.1/<br>https://docs.djangoproject.com/en/6.1/releases/4.2/ | 2026-12-22 | 3, nothing changes |
| 21 | PYTHON-FLASK-SERVICE-LAYER-1 | The source is the Flask page on application factories, which does not speak of a service layer. | The source is Cosmic Python chapter 4; the rule says that Flask itself takes no position. | https://www.cosmicpython.com/book/chapter_04_service_layer<br>https://flask.palletsprojects.com/en/stable/patterns/appfactories/ | 2026-12-22 | 3, nothing changes |
| 22 | PYTHON-TESTING-PARAMETRIZE-1 | Several parameters are written as one comma-separated string, and PT006 is only about single parameters. | Several parameters are written as a tuple of names, which is what PT006 asks for by default. | https://docs.astral.sh/ruff/rules/pytest-parametrize-names-wrong-type/<br>https://docs.astral.sh/ruff/settings/ | 2026-12-22 | 3, nothing changes |
| 23 | ARCH-SERVER-CLIENT-PROJECTION-1 | The payload never appears in the network tab as a traditional XHR. | The payload is part of the page's HTML on the first load and is fetched on client-side navigations. | https://nextjs.org/docs/app/getting-started/server-and-client-components | 2026-12-22 | 3, nothing changes |
| 24 | AI-APP-NO-BROWSER-PROVIDER-CALLS-1 | OWASP LLM02 and LLM10 (2025 edition). | OWASP LLM02:2026 and LLM06:2026 (2026 edition). | https://genai.owasp.org/llm2026/llm022026-sensitive-information-disclosure/<br>https://genai.owasp.org/llm2026/llm062026-unbounded-consumption/ | 2026-12-22 | 3, nothing changes |
| 25 | CICD-DEPENDENCY-AUDIT-1 | The sample workflows use `actions/checkout@v4` by tag, set no token permissions and call `osv-scanner -r .`. | The samples pin the action to a full commit SHA, give the token read access only and call `osv-scanner scan source -r .`. | https://docs.github.com/en/actions/reference/security/secure-use<br>osv-scanner v2.8.0 documentation in the module on proxy.golang.org (github.com/google/osv-scanner/v2, docs/usage.md) | 2026-12-22 | 3, nothing changes |
| 26 | CICD-CODEQL-SECURITY-SCAN-1 | CodeQL on private code needs GitHub Advanced Security, and CodeQL must compile the code. | The product is called GitHub Code Security (Team or Enterprise plan); several compiled languages can be analyzed without a build. | https://docs.github.com/en/get-started/learning-about-github/about-github-advanced-security<br>https://docs.github.com/en/code-security/reference/code-scanning/codeql/codeql-build-options-and-steps-for-compiled-languages | 2026-12-22 | 3, nothing changes |
| 27 | CICD-SEMGREP-SECURITY-SCAN-1 | Community Edition runs on any repository at no cost; nothing is said about the license of the registry rules. | The engine is LGPL-2.1, but the registry rules have the Semgrep Rules License, which allows internal business use only: no distribution and no service for others. | https://pypi.org/pypi/semgrep/json (engine license)<br>https://semgrep.dev/legal/rules-license/ (read for the ruling of the Product Owner; this session cannot reach it) | 2026-12-22 | 3, nothing changes |
| 28 | ARCH-TRIGGER-ENV-1 | A hotfix branches from the broken tag, never from trunk. | A hotfix is made on main first and then cherry-picked to the release branch, which gets a new tag, as the cited Release Flow does. | https://learn.microsoft.com/en-us/devops/develop/how-microsoft-develops-devops | 2026-12-22 | 3, nothing changes |
| 29 | INTEGRATION-API-CONTRACT-1 | A consumer that handles a status code the producer never returns breaks the contract. | Status codes are not compared, because a gateway or proxy between the two sides answers 502 and 504 itself. | https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/502 | 2026-12-22 | 3, nothing changes |
| 30 | ORCH-BUDGET-MONITOR-1 | OWASP LLM10:2025 Unbounded Consumption. | OWASP LLM06:2026 Unbounded Consumption. | https://genai.owasp.org/llm2026/llm062026-unbounded-consumption/ | 2026-12-22 | 3, nothing changes |
| 31 | ORCH-AUTOCALLS-LEDGER-1 | OWASP LLM06:2025 Excessive Agency. | OWASP LLM03:2026 Excessive Agency. | https://genai.owasp.org/llm2026/llm032026-excessive-agency/ | 2026-12-22 | 3, nothing changes |
| 32 | ORCH-TRAINING-CUTOFF-1 | OWASP LLM09:2025 Misinformation, with the address of the list. | OWASP LLM07:2026 Misinformation, with the address of the entry. | https://genai.owasp.org/llm2026/llm072026-misinformation/ | 2026-12-22 | 3, nothing changes |

**Wave 1 ends here: 32 rules, 15 change what is reported.**

### Wave 2

| No. | Rule | Before | After | Source | Opened | Does it change what is reported |
|---|---|---|---|---|---|---|
| 33 | PYTHON-DJANGO-SELECT-RELATED-1 | Every traversal of a related object needs `select_related` or `prefetch_related`. | `fetch_mode(models.FETCH_PEERS)` (Django 6.1) meets the rule as well, for ForeignKey and OneToOne traversals only. | https://docs.djangoproject.com/en/6.1/topics/db/fetch-modes/<br>https://docs.djangoproject.com/en/6.1/topics/db/optimization/ | 2026-12-22 | 1, correct code is no longer reported |

**Wave 2 ends here: 1 rule, it changes what is reported. Nothing of the area is left for a third wave.**

## Choices for the owner

| Rule | Question | Recommendation | Why |
|---|---|---|---|
| CICD-PRIVILEGED-DEPLOY-GATE-1 | Which controls count where the GitHub plan has no required reviewers for private repositories? | Accept protected tags or a protected branch with a review. | Otherwise a small team is told to do what its plan cannot do. It loosens a security rule, so it is not a fact fix. |
| ARCH-TRUNK-SYNC-1 | Is a fix made on trunk first or merged back from the release branch? | Make "fix trunk first" the default. | ARCH-TRIGGER-ENV-1 now says main first, as its source does, so the two rules would agree. The review found that Git's own page prefers the other direction (git-scm.com was not reached here), so both are valid. |
| AI-APP-NO-BROWSER-PROVIDER-CALLS-1 | What is reported for a Gemini client in the browser that may hold a short-lived token? | Grade it "not assessed" when the client is set to the `v1alpha` API and its key comes from the app's own endpoint. | Google documents short-lived tokens for the browser. The change makes a high severity security check report less, so the owner decides. |
| PYTHON-TYPE-HINTS-1 | Is a public function without type hints a defect? | Change the kind to `decision` or `default_with_exceptions`. | PEP 484, its first source, keeps hints optional. A changed kind changes the report. |
| PYTHON-TESTING-FIXTURES-CONFTEST-1 | Is the choice between fixtures and TestCase a defect rule at all? | Change the kind to `decision`. | pytest supports both styles. The wording fix already takes TestCase suites out. |
| TESTING-PYRAMID-1 | Is a suite with many integration tests a fault, and is a missing written policy one? | Rename the second option to "Most tests run end to end through the user interface" and take the fault off "No explicit distribution policy". | One option allows an integration-heavy suite while another calls it a fault. No source calls a missing policy a fault. |
| TESTING-ARRANGE-ACT-ASSERT-1 | Does the rule cover every kind of test? | Limit it to unit tests and make it `default_with_exceptions`. | Its sources describe a pattern and none calls another order a fault. |
| INTEGRATION-EVENT-WIRING-1 | Is an event that nobody subscribes to a failure? | Keep the failure for a subscription without an emitter and hold the other direction for a person. | Microsoft's guide on event-driven systems says that producers do not know who listens. |

### These wait until the inspection is done

The Product Owner put off everything about how our own agents work.

| Rule | Question | Recommendation | Why |
|---|---|---|---|
| ORCH-ENV-GATED-QUALITY-1 | May a person approve the step to production, or must every stage be automated? | Limit the automated gate to the stages before production and leave the last step to CICD-PRIVILEGED-DEPLOY-GATE-1. | The review found that its sources separate "can be released on demand" from "every change is deployed by itself". This is already an open question of the owner. The rule is not inspected. |
| PROC-AUTO-MERGE-1 | Should auto-merge be the default for every change with green checks? | Limit the default to dependency updates and keep a human review for code an agent wrote. | The sources speak of dependency updates. It changes a default. |
| PROC-PR-CONCURRENCY-1 | Must a pull request carry a section on concurrency? | Make it a `decision` that race detection in CI satisfies too. | No source asks for such a section. The review found that Go advises to run tests with the race detector (go.dev was not reached here). |
| ORCH-MODEL-TIERING-1 | Should the rule offer "tune the effort setting" as an answer? | Add it as a fourth option. | The cited guide now names it. A new option is a choice. |
| ORCH-TRAINING-CUTOFF-1 | May an agent read the official source before it asks a person? | Yes: read the source first, then ask with the citation. | LLM07:2026 asks for verification against evidence. It changes how the agent works. Only the source was updated here. |
| ORCH-BUDGET-MONITOR-1 | Should step and run time limits be part of the rule? | Add them to the default option. | LLM06:2026 asks for step, recursion, time and per-run cost limits. It adds a demand to a defect rule. Only the source was updated here. |
| ORCH-PRECISION-RECALL-1 | Is a default to precision a fault? | Make the rule `default_with_exceptions` and take the fault off. | The review found that Google's course names no default, it depends on which mistake costs more (developers.google.com was not reached here). |
| ORCH-PREREVIEW-1 | Is "AI review replaces human review" a fault? | Mark it as one. | The rule's own explanation calls that option unacceptable, yet it is offered as an equal answer. |

### Settled by the Product Owner

| Question | Ruling |
|---|---|
| May a client inspection run Semgrep's registry rules? | No. We run our own rules only. CICD-SEMGREP-SECURITY-SCAN-1 now cites the license. |
| Do the house rules for agents stay (AGENTIC-NO-TEST-TAMPER-1, ORCH-CLEAR-WINNER-1, ORCH-CONFLICTING-ROBUSTNESS-1, ORCH-CONTEXT-OVERRIDE-1, ORCH-NO-NATURAL-BREAK-1, ORCH-NOVELTY-1, ORCH-OUTPUT-DIGEST-1, ORCH-TIERED-ESCALATION-1, PROC-STORY-DOCS-1)? | Yes, as they are. No inspection judges them. |

## Left out

| Rule | Why | What was found |
|---|---|---|
| PROCESS-ADO-LINK-1 | Held back by the Product Owner: rule and check land together later. The new text would say that a reference in the title does nothing while our own check asks for it there. It waits in the backlog of Governed Development. | Azure Boards makes the link from the commit message or the pull request description. `crates/checks/src/vcs_action.rs` checks the title. The text is in commit 4ea3a3dc. |
| PYTHON-FLASK-PARAMETERIZED-SQL-1 | Held back by the Product Owner: rule and check land together later. The new text would allow a form that the always-on SQL check still reports, so one report would contradict itself. | `tstring(t"...")` binds each value. It needs SQLAlchemy 2.1 and Python 3.14. The pattern of SEC-NO-RAW-SQL-CONCAT-1 in `crates/gateway/src/lib.rs` reports it. The text is in commit 6fcbce0f. |
| CICD-PIN-THIRD-PARTY-ACTIONS-1 | Changed by #1679 (and part of #1673). | GitHub now has a lock file for workflow dependencies, `.github/workflows/actions.lock`, which also fixes the versions of actions. |
| CICD-LEAST-PRIVILEGE-TOKEN-1 | Changed by #1673. | Nothing to add. |
| ARCH-PARALLEL-INDEPENDENT-1 | Changed by #1642. | Nothing to add. |
| PYTHON-ORM-EAGER-LOAD-1 | In the table of #1666. | `selectinload` sends one query per 500 parents, so a test that asks for exactly two queries fails on correct code. Django 6.1 also has `FETCH_PEERS`. |
| PYTHON-DJANGO-FORMS-SERIALIZERS-VALIDATE-1 | In the table of #1666. | Its sources still say what the rule says. |
| CICD-BUILD-PROVENANCE-1 | slsa.dev could not be reached. | The review says that the cited page is retired and v1.2 is current: https://slsa.dev/spec/v1.2/build-provenance. |
| IAC-TERRAFORM-ENCRYPTION-AT-REST-1, IAC-TERRAFORM-NETWORK-EXPOSURE-1, IAC-TERRAFORM-PUBLIC-BUCKET-1, IAC-TERRAFORM-WILDCARD-IAM-POLICY-1 | docs.aws.amazon.com and www.cisecurity.org could not be reached. | Only edition numbers of the CIS benchmark (v3.0.0 to v5.0.0) and two CWE numbers are old. The advice does not change. |
| ARCH-MONOLITH-FIRST-1 | martinfowler.com could not be reached. | The review asks to mark the source as an argument for one of three equal options. The options do not change. |
| TESTING-FAST-UNIT-TESTS-1 | testing.googleblog.com could not be reached. | The review says that `why` credits Google with a limit of one second while Google's table allows 60 seconds for a small test. |
| ORCH-CONFORMANCE-1 | evolutionaryarchitecture.com and www.oreilly.com could not be reached. | Only the address of the source would change. |
| CICD-SEMGREP-SECURITY-SCAN-1 (second option) | semgrep.dev and docs.semgrep.dev could not be reached. | The review says that the hosted platform is free up to a certain size, so "paid" is out of date there. Not changed, because the price page was not read. |
| PYTHON-TESTING-FILE-NAMING-1 (custom patterns) | Older than this review and not named by it. | The checker does not read `python_files` in the pytest configuration, so a project with its own pattern is still judged by the default one. |

## Addresses that could not be reached

The network of this session refused them on 2026-12-22. No text was changed on their word, with
one exception: the Semgrep Rules License was read for the ruling of the Product Owner. Where a publisher
keeps an official copy elsewhere (PyPI, the Go module proxy, raw files of the project) that copy was read.

semgrep.dev, docs.semgrep.dev, slsa.dev, docs.aws.amazon.com, www.cisecurity.org, martinfowler.com,
testing.googleblog.com, xunitpatterns.com, web.archive.org, www.django-rest-framework.org, devblogs.microsoft.com,
codeql.github.com, securitylab.github.com, docs.zizmor.sh, google.github.io, osv.dev, dora.dev,
continuousdelivery.com, evolutionaryarchitecture.com, www.oreilly.com, www.cognitect.com, sre.google,
developers.google.com, deepmind.google, research.google, diataxis.fr, commitlint.js.org,
www.conventionalcommits.org, git-scm.com, go.dev, docs.cloud.google.com, developer.hashicorp.com,
trunkbaseddevelopment.com, nvie.com, csrc.nist.gov and www.mountaingoatsoftware.com.

## Every changed sentence in full

Sentences that did not change are not repeated. The version of each rule went up by one.

### 1. PYTHON-FASTAPI-PYDANTIC-MODELS-1

- **Decision why**
  - Before: Declaring a `response_model` does the inverse, filtering the output to exactly the declared fields.
  - After: Declaring a response schema, as the return type annotation of the function or as `response_model`, does the inverse: FastAPI filters the output to exactly the declared fields. When both are declared, `response_model` wins.
- **Decision why**
  - Before: What should be avoided is returning an ORM object with no response_model at all (or a response_model that isn't actually schema-compatible), since only then does whatever attributes the object happens to carry serialize unfiltered.
  - After: What should be avoided is returning an ORM object with no declared response schema at all (or one that isn't actually schema-compatible), since only then does whatever attributes the object happens to carry serialize unfiltered.
- **Option `explicit-pydantic-schemas`, directive**
  - Before: Every endpoint that accepts a body types it as a Pydantic model so FastAPI validates and coerces input at the boundary, and every endpoint that returns data declares a `response_model` Pydantic schema that filters the output to exactly the intended fields.
  - After: Every endpoint that accepts a body types it as a Pydantic model so FastAPI validates and coerces input at the boundary, and every endpoint that returns data declares a Pydantic response schema, either as the return type annotation of the function or as `response_model`, so FastAPI filters the output to exactly the intended fields. A `Response` class as the annotation and `response_model=None` do not count as a schema, because FastAPI filters nothing by them: a handler that returns data this way must build the body from a Pydantic schema itself. A redirect, a file or a page needs no schema.
- **Option `explicit-pydantic-schemas`, directive**
  - Before: Prefer a dedicated response schema distinct from the persistence model for anything with sensitive fields or fields that need renaming, computing or hiding: returning an ORM object directly under a compatible `response_model` (`from_attributes=True`) is an accepted, documented FastAPI pattern for simple pass-through cases, not something to blanket-forbid, but it only stays safe as long as the declared response_model schema (not the ORM model's own field set) is what's actually filtering the output.
  - After: Prefer a dedicated response schema distinct from the persistence model for anything with sensitive fields or fields that need renaming, computing or hiding: returning an ORM object directly under a compatible `response_model` (`from_attributes=True`) is an accepted, documented FastAPI pattern for simple pass-through cases, not something to blanket-forbid, but it only stays safe as long as the declared response schema (not the ORM model's own field set) is what's actually filtering the output.
- **Option `explicit-pydantic-schemas`, remediation**
  - Before: Type the endpoint's request body as an explicit Pydantic model so FastAPI validates and coerces input at the boundary, and declare a response_model that filters the output to exactly the intended fields instead of returning an ORM object or raw dict directly. Verify by sending a request with an invalid field and confirming FastAPI rejects it before the handler runs, and by confirming the response body contains only the fields the response_model declares.
  - After: Type the endpoint's request body as an explicit Pydantic model so FastAPI validates and coerces input at the boundary, and declare a Pydantic response schema, as the return type annotation or as `response_model`, that filters the output to exactly the intended fields instead of returning an unfiltered ORM object or raw dict. Verify by sending a request with an invalid field and confirming FastAPI rejects it before the handler runs, and by confirming the response body contains only the fields the response schema declares.
- **Option `explicit-pydantic-schemas`, why**
  - Before: Pydantic schemas validate input at the boundary and filter output, preventing both malformed input and accidental field leakage; a compatible response_model still provides that filtering even when the underlying returned object is an ORM instance rather than a hand-built schema instance.
  - After: Pydantic schemas validate input at the boundary and filter output, preventing both malformed input and accidental field leakage; a compatible response schema still provides that filtering even when the underlying returned object is an ORM instance rather than a hand-built schema instance.
- **Option `raw-dict-bodies`, label**
  - Before: accept raw dicts and return ORM objects directly with no response_model
  - After: accept raw dicts and return ORM objects directly with no declared response schema
- **Option `raw-dict-bodies`, directive**
  - Before: Endpoints accept untyped `dict` request bodies and return ORM model instances directly with no `response_model` declared, validating and shaping data by hand where needed.
  - After: Endpoints accept untyped `dict` request bodies and return ORM model instances directly with neither a return type annotation nor a `response_model` that names a schema (a `Response` class or `response_model=None` names none), validating and shaping data by hand where needed.
- **Option `raw-dict-bodies`, why**
  - Before: Discards FastAPI's boundary validation, risks unchecked KeyErrors and (critically, because no response_model is declared to filter the output) leaks internal ORM fields (e.g. password hashes) into responses. This is a different failure mode from returning an ORM object under a compatible, sensitive-field-free response_model, which is a supported pattern; the danger is specifically the missing (or mismatched) response_model, not the mere fact that the returned object came from the ORM.
  - After: Discards FastAPI's boundary validation, risks unchecked KeyErrors and (critically, because no response schema is declared to filter the output) leaks internal ORM fields (e.g. password hashes) into responses. This is a different failure mode from returning an ORM object under a compatible, sensitive-field-free response schema, which is a supported pattern; the danger is specifically the missing (or mismatched) response schema, not the mere fact that the returned object came from the ORM.
- **Sources**
  - Before: FastAPI: Response Model (response_model filters output; ORM objects under a compatible response_model are a documented pattern) (https://fastapi.tiangolo.com/tutorial/response-model/)
  - Before: FastAPI Tutorial: Request Body (Pydantic models for validation and type conversion) (https://fastapi.tiangolo.com/tutorial/request-body/)
  - Before: FastAPI Tutorial: Response Model (response_model filters output, prevents field leakage) (https://fastapi.tiangolo.com/tutorial/response-model/)
  - After: FastAPI: Response Model - Return Type (the return type annotation or response_model filters the output) (https://fastapi.tiangolo.com/tutorial/response-model/)

### 2. PYTHON-DJANGO-CSRF-AUTH-1

- **Title**
  - Before: Protected views use the login_required decorator or LoginRequiredMixin; CSRF middleware stays enabled globally
  - After: Protected views require a login through Django's own gates; CSRF middleware stays enabled globally
- **Decision why**
  - Before: Django makes no view require authentication by default, so every view that should be private must declare it explicitly. `@login_required` (function-based) and `LoginRequiredMixin` (class-based) redirect unauthenticated users to the login page; omitting them from a protected view silently makes it public.
  - After: Django makes no view require authentication by default, so a private view needs a gate. `@login_required` (function-based) and `LoginRequiredMixin` (class-based) redirect unauthenticated users to the login page, and `LoginRequiredMiddleware` (Django 5.1+) does the same for every Django view that is not marked `login_not_required`. Django REST Framework marks its own views as exempt from that middleware and gates them with permission classes instead. A private view that no gate covers is silently public.
- **Option `login-required-plus-csrf-middleware`, label**
  - Before: CsrfViewMiddleware globally; @login_required / LoginRequiredMixin on protected views
  - After: CsrfViewMiddleware globally; a Django login gate on protected views
- **Option `login-required-plus-csrf-middleware`, directive**
  - Before: Views that require authentication use `@login_required` (FBV) or `LoginRequiredMixin` (CBV) explicitly.
  - After: Views that require authentication are covered by one of Django's gates: `@login_required` (FBV), `LoginRequiredMixin` (CBV), a permission gate such as `@permission_required` or `PermissionRequiredMixin`, or the whole project through `LoginRequiredMiddleware` (Django 5.1+). Django REST Framework views use `permission_classes` that require authentication, on the view or in `DEFAULT_PERMISSION_CLASSES`.
- **Option `login-required-plus-csrf-middleware`, directive**
  - Before: Any view that neither declares `@login_required` / `LoginRequiredMixin` nor is explicitly intended to be public must be treated as a missing gate and corrected.
  - After: A view that has none of these and is not explicitly intended to be public is a missing gate and is corrected.
- **Option `login-required-plus-csrf-middleware`, remediation**
  - Before: Add @login_required (function-based view) or LoginRequiredMixin (class-based view) to the protected view, and confirm CsrfViewMiddleware remains in MIDDLEWARE rather than removed or globally bypassed.
  - After: Add @login_required (function-based view) or LoginRequiredMixin (class-based view) to the protected view, turn on LoginRequiredMiddleware for the whole project (Django 5.1+) or, for a Django REST Framework view, set permission_classes to IsAuthenticated. Confirm CsrfViewMiddleware remains in MIDDLEWARE rather than removed or globally bypassed.
- **Option `login-required-plus-csrf-middleware`, why**
  - Before: CSRF middleware protects all cookie-session state-changing requests globally; explicit authentication decorators/mixins make the protected vs. public distinction visible in code.
  - After: CSRF middleware protects all cookie-session state-changing requests globally; a declared gate makes the protected vs. public distinction visible in code.
- **Option `login-required-middleware-django-5-1`, directive**
  - Before: Add `django.contrib.auth.middleware.LoginRequiredMiddleware` (Django 5.1+) to `MIDDLEWARE`, which requires an authenticated session for every view by default and redirects anonymous users to the login page, inverting the default from 'public unless decorated' to 'private unless opted out.' Views that should be public are marked explicitly with the `login_not_required` decorator (or its class-based-view equivalent).
  - After: Add `django.contrib.auth.middleware.LoginRequiredMiddleware` (Django 5.1+) to `MIDDLEWARE`, which requires an authenticated session for every Django view by default and redirects anonymous users to the login page, inverting the default from 'public unless decorated' to 'private unless opted out.' Views that should be public are marked explicitly with the `login_not_required` decorator (or its class-based-view equivalent). Django REST Framework exempts its own views from this middleware, so those still need `IsAuthenticated`, set in `DEFAULT_PERMISSION_CLASSES` or on the view.
- **Sources**
  - After: Django docs: Middleware (LoginRequiredMiddleware, login_not_required) (https://docs.djangoproject.com/en/6.1/ref/middleware/)
  - After: Django REST Framework source: views.py (APIView is exempt from LoginRequiredMiddleware) (https://github.com/encode/django-rest-framework/blob/main/rest_framework/views.py)

### 3. PYTHON-TESTING-MOCK-BOUNDARIES-1

- **Title**
  - Before: Mocks replace dependencies at the boundary where the code under test imports them, not at the definition site
  - After: Mocks replace a dependency where the code under test looks it up, and only at external boundaries
- **Qualifies**
  - Before: Conformance holds when unittest.mock.patch or pytest monkeypatch targets the name as it is looked up by the code under test (e.g., patch('mymodule.requests.get') when mymodule does import requests), never the canonical definition path of the object; and when mocks are applied at external boundaries only (I/O, network, database, time, randomness) rather than to implementation details inside the unit.
  - After: Conformance holds when unittest.mock.patch or pytest monkeypatch targets the name as it is looked up by the code under test (e.g., patch('mymodule.get') when mymodule does `from requests import get`, patch('requests.get') when it does `import requests`); and when mocks are applied at external boundaries only (I/O, network, database, time, randomness) rather than to implementation details inside the unit.
- **Decision why**
  - Before: Python's unittest.mock documentation states explicitly: 'The key is to do the patching in the right namespace. patch where an object is looked up, which is not necessarily the same place as where it is defined.' When a module does `from requests import get` and you patch `requests.get`, the module's local name `get` still points to the real function.
  - After: Python's unittest.mock documentation states explicitly: 'The basic principle is that you patch where an object is looked up, which is not necessarily the same place as where it is defined.' When a module does `from requests import get` and you patch `requests.get`, the module's local name `get` still points to the real function.
- **Decision why**
  - Before: Beyond the namespace rule, mocks should only replace external dependencies: network calls, file I/O, database queries, system time and random sources.
  - After: When the module does `import requests` and calls `requests.get`, the lookup happens on the `requests` module, so patching `requests.get` works. Beyond the namespace rule, this rule adds its own advice, which the Python documentation does not state: mocks should only replace external dependencies: network calls, file I/O, database queries, system time and random sources.
- **Option `patch-at-usage-namespace`, label**
  - Before: patch at the import namespace of the module under test; mock only external I/O boundaries
  - After: patch the name where the module under test looks it up; mock only external I/O boundaries
- **Option `patch-at-usage-namespace`, directive**
  - Before: When using unittest.mock.patch, target the fully-qualified path of the name as it appears in the module under test: if mymodule.py contains `from lib import helper`, patch `mymodule.helper`, not `lib.helper`.
  - After: When using unittest.mock.patch, target the place where the module under test looks the name up: if mymodule.py contains `from lib import helper`, patch `mymodule.helper`, not `lib.helper`; if it contains `import lib` and calls `lib.helper()`, patch `lib.helper`.
- **Option `patch-at-usage-namespace`, remediation**
  - Before: Change the unittest.mock.patch target from the canonical definition path to the fully-qualified name as it appears in the module under test (patch mymodule.helper, not lib.helper, when mymodule does `from lib import helper`).
  - After: Change the unittest.mock.patch target to the place where the module under test looks the name up (patch mymodule.helper, not lib.helper, when mymodule does `from lib import helper`; patch lib.helper when it does `import lib`).

### 4. PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1

- **Title**
  - Before: Protected routes declare their authentication requirement explicitly via a decorator or Blueprint before_request hook
  - After: Protected routes declare their authentication requirement explicitly via a decorator or a before_request hook
- **Decision why**
  - Before: A Blueprint-level `before_request` hook that enforces authentication on all routes in a blueprint eliminates per-route repetition for blueprint members, with explicit `@no_auth_required` opt-outs for public routes in the blueprint.
  - After: A `before_request` hook that enforces authentication eliminates per-route repetition: registered on a Blueprint it runs before the routes of that blueprint, registered on the app it runs before every request, in both cases with explicit opt-outs for public routes.
- **Option `decorator-or-before-request-hook`, label**
  - Before: @login_required / @jwt_required on each route, or a Blueprint before_request hook
  - After: @login_required / @jwt_required on each route, or a before_request hook on the Blueprint or app
- **Option `decorator-or-before-request-hook`, directive**
  - Before: Alternatively, a Blueprint that groups protected routes registers a `before_request` hook that enforces authentication for all routes in the blueprint, with public sub-routes within the blueprint explicitly exempted. A route that lacks an auth decorator and is not registered under a Blueprint with a before_request auth hook is treated as unintentionally public and must be corrected. Authentication checks inside the route body (after business logic begins) are not sufficient.
  - After: Alternatively, a `before_request` hook on the app or on the Blueprint that groups the protected routes enforces authentication for all routes it covers, with public routes explicitly exempted. A route that needs a login only some of the time (for example only for POST) may check for it as the first statement of its body, but only when the check returns the refusal from the view (`return login_manager.unauthorized()`) or stops with `abort(401)`. Calling `unauthorized()` without returning it does not count: the redirect to the login page has no effect and the body goes on. A `before_request` hook has to return or abort in the same way. A route that needs authentication and has none of these is treated as unintentionally public and must be corrected. Authentication checks after business logic begins are not sufficient.
- **Option `decorator-or-before-request-hook`, remediation**
  - Before: Add an explicit auth decorator (@login_required, @jwt_required() or equivalent) immediately before the protected route function or move the route into a Blueprint with a before_request hook that enforces authentication for the whole group.
  - After: Add an explicit auth decorator (@login_required, @jwt_required() or equivalent) immediately before the protected route function or cover the route with a before_request hook, on its Blueprint or on the app, that enforces authentication.
- **Option `decorator-or-before-request-hook`, why**
  - Before: Explicit decorators or Blueprint hooks make authentication requirements visible at the route definition and reviewable in code, rather than being a runtime assumption.
  - After: Explicit decorators or before_request hooks make authentication requirements visible at the route definition and reviewable in code, rather than being a runtime assumption.
- **Option `manual-check-in-route-body`, directive**
  - Before: Route functions check `current_user.is_authenticated` or decode the token manually inside the function body before performing any protected action.
  - After: Route functions check `current_user.is_authenticated` or decode the token manually inside the function body, although the route always needs a login and a decorator or hook would do.
- **Sources**
  - After: Flask docs: Flask.before_request (runs before each request) (https://flask.palletsprojects.com/en/stable/api/#flask.Flask.before_request)

### 5. PYTHON-FLASK-REQUEST-VALIDATION-1

- **Title**
  - Before: Request input is validated through marshmallow or pydantic schemas before reaching business logic
  - After: Request input is validated through a declared schema (marshmallow, pydantic or WTForms) before reaching business logic
- **Decision why**
  - After: For server-rendered pages, the Flask documentation shows WTForms: a form class declares the fields and validators, and the template shows the errors.
- **Option `schema-validation-marshmallow-or-pydantic`, label**
  - Before: marshmallow Schema or pydantic model validates and deserializes all inbound data
  - After: a declared schema (marshmallow, pydantic or WTForms) validates and deserializes all inbound data
- **Option `schema-validation-marshmallow-or-pydantic`, directive**
  - Before: Every route that accepts state-changing input (POST, PUT, PATCH) validates `request.json` (or `request.form`) against a marshmallow Schema or a pydantic model before any business logic runs.
  - After: Every route that accepts state-changing input (POST, PUT, PATCH) validates its input against a declared schema before any business logic runs: a marshmallow Schema or a pydantic model for `request.json`, and either of those or a WTForms form (Flask-WTF included) for an HTML form.
- **Option `schema-validation-marshmallow-or-pydantic`, directive**
  - Before: Routes return a structured 400 response (with field-level error details) when validation fails.
  - After: When validation fails, an API route returns a structured 400 response with field-level error details; an HTML form route may instead show the form again with its errors.
- **Option `schema-validation-marshmallow-or-pydantic`, directive**
  - Before: Accessing `request.json.get('field')` or `request.json['field']` and passing the raw string to a service without schema validation is forbidden.
  - After: Accessing `request.json.get('field')` or `request.json['field']` and passing the raw value to a service without schema validation is forbidden.
- **Option `schema-validation-marshmallow-or-pydantic`, remediation**
  - Before: Add a marshmallow Schema or pydantic model that validates request.json (or request.form) before any business logic runs, and pass only the validated, deserialized data downstream.
  - After: Add a marshmallow Schema or pydantic model that validates request.json, or a WTForms form that validates an HTML form, before any business logic runs, and pass only the validated, deserialized data downstream.
- **Option `schema-validation-marshmallow-or-pydantic`, why**
  - Before: Marshmallow/pydantic schemas run a declared contract, produce typed Python objects and generate structured error responses; manual dict access duplicates this incompletely.
  - After: A declared schema runs one contract, produces typed Python objects and collects field-level errors; manual dict access duplicates this incompletely.
- **Sources**
  - Before: Flask docs: Request.json (raw untrusted client data) (https://flask.palletsprojects.com/en/stable/api/#flask.Request.json)
  - After: Flask docs: Request.json (the parsed JSON data of the request) (https://flask.palletsprojects.com/en/stable/api/#flask.Request.json)
  - After: Flask docs: Form Validation with WTForms (https://flask.palletsprojects.com/en/stable/patterns/wtforms/)
  - After: OWASP Input Validation Cheat Sheet (https://cheatsheetseries.owasp.org/cheatsheets/Input_Validation_Cheat_Sheet.html)

### 6. PYTHON-FLASK-ERROR-HANDLERS-1

- **Decision why**
  - Before: The `@app.errorhandler(Exception)` catch-all is the backstop.
  - After: A handler for `InternalServerError` is the backstop: Flask passes it every uncaught exception, with the original error as `e.original_exception`. A handler for `Exception` also catches the HTTP errors Flask raises itself, such as 404 and 405 during routing, unless a handler for `HTTPException` is registered or the function passes them through.
- **Option `registered-error-handlers`, directive**
  - Before: A catch-all `@app.errorhandler(Exception)` handler is registered as the backstop, logs the exception and returns a 500 JSON envelope.
  - After: A single handler for `HTTPException` that keeps the status code of the error covers all HTTP errors at once. In an app that serves pages the handlers render its error pages instead. A backstop is registered for errors nobody planned for: a handler for `InternalServerError` (500) that logs `e.original_exception`. A handler for `Exception` works too if it passes `HTTPException` instances through or a separate handler covers them; otherwise it turns every 404 and 405 into a 500.

### 7. PYTHON-TESTING-NO-FLAKY-1

- **Qualifies**
  - Before: Conformance holds when every test either (a) mocks or overrides all sources of non-determinism (datetime.now, random, uuid4, network, filesystem) before acting, or (b) uses deterministic seeding/fakes so the same inputs always produce the same assertions.
  - After: Conformance holds when every test controls every source of non-determinism its assertions depend on (datetime.now, random, uuid4, network, shared files), by a mock, a seed, a fake or state that a fixture creates, so the same inputs always produce the same assertions. A `tmp_path` file, a fixture-made database and a generated value no assertion looks at are fine.
- **Decision why**
  - Before: Non-deterministic inputs (wall-clock time via datetime.now(), random.random(), uuid4(), network responses and filesystem contents) are by definition uncontrolled external state.
  - After: Non-deterministic inputs (wall-clock time via datetime.now(), random.random(), uuid4(), network responses and the contents of shared files) are uncontrolled external state unless the test sets them up itself.
- **Decision why**
  - Before: Test ordering is a separate axis: pytest documentation recommends running the suite with pytest-randomly to expose tests that accidentally depend on execution order, indicating hidden shared state.
  - After: Test ordering is a separate axis: pytest documentation lists pytest-randomly as a plugin that can help expose tests that accidentally depend on execution order, indicating hidden shared state.
- **Option `mock-nondeterminism`, label**
  - Before: mock or inject all non-deterministic sources; tests must pass in any order
  - After: control every non-deterministic source an assertion depends on; tests must pass in any order
- **Option `mock-nondeterminism`, directive**
  - Before: Do not call datetime.datetime.now(), time.time(), random.random(), uuid.uuid4() or any network or filesystem API directly inside the production code under test without making it injectable. In tests, replace these sources: use monkeypatch or unittest.mock.patch to freeze time, seed random with a fixed value, provide deterministic UUIDs and stub external I/O.
  - After: Every source of non-determinism (datetime.datetime.now(), time.time(), random.random(), uuid.uuid4(), a remote service) whose value can change the outcome of an assertion is controlled by the test: use monkeypatch or unittest.mock.patch to freeze time, seed random with a fixed value, provide deterministic UUIDs and stub remote calls. A value that no assertion depends on may stay live. A file under `tmp_path` and a database that a fixture creates and resets are controlled already. An integration test may talk to a real service that its own setup starts, such as a database in a container.
- **Option `mock-nondeterminism`, remediation**
  - Before: Make the production code's non-deterministic call (datetime.now(), random.random(), uuid.uuid4() or a network/filesystem call) injectable and replace it in the test with monkeypatch or unittest.mock.patch so the test controls the value.
  - After: Find the non-deterministic value the assertion depends on (datetime.now(), random.random(), uuid.uuid4() or a remote call) and control it in the test with monkeypatch, unittest.mock.patch, a seed or a fixture that creates the state.
- **Option `allow-nondeterminism`, directive**
  - Before: Tests may call datetime.now(), random or real network endpoints directly; flaky failures are investigated only when they recur frequently.
  - After: Tests assert on values that depend on datetime.now(), random or remote network endpoints nobody controls; flaky failures are investigated only when they recur frequently.

### 8. PYTHON-TESTING-FIXTURES-CONFTEST-1

- **Title**
  - Before: Shared test setup lives in conftest.py fixtures, not in setUp helpers or module-level globals
  - After: Shared pytest setup lives in conftest.py fixtures, not in copied setup code or module-level globals
- **Qualifies**
  - After: A suite built on unittest.TestCase or Django TestCase classes, with setUp and tearDown, conforms too: pytest runs it and supports both styles.
- **Decision why**
  - Before: pytest's fixture system is designed to replace both the manual setUp/tearDown methods of unittest.TestCase and ad-hoc module-level helper functions.
  - After: pytest's fixture system offers an alternative to the setUp/tearDown methods of unittest.TestCase and to ad-hoc module-level helper functions. pytest keeps supporting the xunit style and says both styles can be mixed, so a TestCase suite is a valid choice.
- **Option `fixtures-in-conftest`, directive**
  - Before: All reusable test setup is written as @pytest.fixture functions.
  - After: In a suite written for pytest, all reusable test setup is written as @pytest.fixture functions. A suite built on `unittest.TestCase` or Django `TestCase` classes keeps its setUp, tearDown and setUpTestData methods.
- **Option `fixtures-in-conftest`, remediation**
  - Before: Convert the setUp/tearDown method or module-level global into a @pytest.fixture function, using yield for teardown and move it into a conftest.py at the lowest directory level shared by all the tests that use it.
  - After: Convert the copied setup code or module-level global into a @pytest.fixture function, using yield for teardown and move it into a conftest.py at the lowest directory level shared by all the tests that use it.
- **Option `setup-teardown-methods`, label**
  - Before: setUp / tearDown methods on TestCase classes
  - After: new setUp / tearDown classes inside a pytest fixture suite
- **Option `setup-teardown-methods`, directive**
  - Before: Tests are organized as unittest.TestCase subclasses with setUp and tearDown methods for setup and cleanup.
  - After: New tests are written as unittest.TestCase subclasses with setUp and tearDown methods in a suite that otherwise shares setup through pytest fixtures.
- **Sources**
  - After: pytest: How to use unittest-based tests with pytest (https://docs.pytest.org/en/stable/how-to/unittest.html)

### 9. PYTHON-TESTING-UNIT-LAYOUT-1

- **Qualifies**
  - Before: Conformance holds when unit tests live in a top-level tests/ (or src/-sibling tests/) directory whose layout mirrors the application package hierarchy; it fails when test files are scattered inside production modules without a dedicated tests/ root, or when the project has no clear unit/integration split.
  - After: Conformance holds when unit tests live in a top-level tests/ (or src/-sibling tests/) directory whose layout mirrors the application package hierarchy; it fails when test files are scattered inside production modules without a dedicated tests/ root and without a chosen inline layout.
- **Decision why**
  - Before: pytest's own good-integration-practices guide documents two canonical layouts: a separate top-level tests/ directory (strongly recommended for new projects using the src/ layout) and inline tests co-located with application code.
  - After: pytest's own good-integration-practices guide documents two canonical layouts: a separate top-level tests/ directory and inline tests co-located with application code. For new projects it recommends the `importlib` import mode, and it strongly suggests a src/ layout, especially with the default import mode.
- **Decision why**
  - Before: Within tests/, unit tests are further separated from integration tests (e.g. tests/unit/ vs tests/integration/) so that fast, isolated tests can be run without triggering network or database access.
  - After: Where a project has both unit and integration tests, separating them within tests/ (e.g. tests/unit/ vs tests/integration/) is this rule's own advice: fast, isolated tests can then be run without triggering network or database access.
- **Option `top-level-tests-dir`, directive**
  - Before: The directory tree within tests/ mirrors the application package structure: a module at src/mypkg/foo.py has its unit tests in tests/unit/test_foo.py. Unit tests (no I/O, no network, no database) go under tests/unit/; integration tests that touch external systems go under tests/integration/.
  - After: The directory tree within tests/ mirrors the application package structure: a module at src/mypkg/foo.py has its unit tests in tests/test_foo.py. A project that has only one kind of test keeps them directly in tests/. Where a project has both unit tests and integration tests that touch external systems, the two are told apart by a folder (tests/unit/ and tests/integration/) or a marker. Test files that share a name in different folders need `--import-mode=importlib` or an `__init__.py` file in each folder.
- **Option `top-level-tests-dir`, remediation**
  - Before: Verify by confirming a module at src/mypkg/foo.py has its corresponding test at tests/unit/test_foo.py, matching the source tree's shape.
  - After: Verify by confirming a module at src/mypkg/foo.py has its corresponding test at tests/test_foo.py (or tests/unit/test_foo.py where the project splits by kind), matching the source tree's shape.

### 10. CICD-SECRETS-VIA-SECRETS-STORE-1

- **Qualifies**
  - Before: Conformance holds when every credential used in CI flows through the platform's secrets store and each job references only the secrets its own steps actually use; it fails when a credential is a literal in the workflow file, or when a job's access to a secret is broader than what its own steps require.
  - After: A job that signs in to a cloud provider through OpenID Connect holds no stored credential and conforms. Conformance holds when every stored credential used in CI flows through the platform's secrets store and each job references only the secrets its own steps actually use; it fails when a credential is a literal in the workflow file, or when a job's access to a secret is broader than what its own steps require.
- **Decision why**
  - Before: Scoping each secret to only the job(s) whose steps actually consume it means a compromise of one job exposes only what that job was scoped to, not every credential the project owns.
  - After: Scoping each secret to only the job(s) whose steps actually consume it means a compromise of one job exposes only what that job was scoped to. On GitHub Actions a job can read only the secrets the workflow explicitly hands to it, so the usual way to over-share one is a secret in the `env` block of the whole workflow, which reaches the steps of every job. The strongest form stores nothing: with OpenID Connect a job asks the cloud provider for a short-lived token that is valid for that job only, so there is no long-lived cloud credential to leak or to rotate.
- **Option `secrets-store-reference-scoped-to-needing-jobs`, directive**
  - Before: Every CI credential (an API key, a cloud deployment identity, a database password, a signing key) is stored in the CI platform's encrypted secrets store (GitHub Actions repository/environment secrets, or the equivalent on the project's CI platform) and referenced in the workflow only via the platform's secrets-context syntax (`${{ secrets.NAME }}` on GitHub Actions), never as a literal value in the workflow YAML, a committed script or an inline command.
  - After: Every CI credential (an API key, a database password, a signing key, a long-lived cloud key) is stored in the CI platform's encrypted secrets store (GitHub Actions repository/environment secrets, or the equivalent on the project's CI platform) and referenced in the workflow only via the platform's secrets-context syntax (`${{ secrets.NAME }}` on GitHub Actions), never as a literal value in the workflow YAML, a committed script or an inline command. A cloud deployment identity that supports OpenID Connect needs no stored credential at all: the job requests a short-lived token (`permissions: id-token: write` on GitHub Actions), which is the preferred form.
- **Option `secrets-store-reference-scoped-to-needing-jobs`, remediation**
  - After: Where the cloud provider supports OpenID Connect, use a short-lived token instead of a stored key.
- **Option `secrets-store-reference-but-unscoped-workflow-wide`, label**
  - Before: Reference every secret from the platform's secrets store correctly, but make all secrets available workflow-wide rather than scoping each to the job(s) that need it
  - After: Reference every secret from the platform's secrets store correctly, but set secrets for the whole workflow rather than scoping each to the job(s) that need it
- **Option `secrets-store-reference-but-unscoped-workflow-wide`, directive**
  - Before: Every credential is correctly referenced via the CI platform's secrets context rather than a literal value, but no job-level or environment-level scoping is applied: every job in the workflow can reference every secret the repository has configured, regardless of whether that job's own steps use it.
  - After: Every credential is correctly referenced via the CI platform's secrets context rather than a literal value, but a secret is set in the `env` block of the whole workflow, or handed to a job whose steps do not use it, so jobs that have no need for the secret receive it.
- **Option `secrets-store-reference-but-unscoped-workflow-wide`, why**
  - Before: Rejected as incomplete: this closes the literal-value disclosure risk but leaves the blast-radius problem open: a single compromised job (a malicious transitive dependency executing arbitrary code during a build or test step, for example) can read and exfiltrate every secret the project has configured, not just the ones its own task legitimately needed.
  - After: Rejected as incomplete: this closes the literal-value disclosure risk but leaves the blast-radius problem open: a single compromised job (a malicious transitive dependency executing arbitrary code during a build or test step, for example) can read and exfiltrate every secret the workflow handed to it, not just the ones its own task legitimately needed.
- **Sources**
  - Before: GitHub docs: Using secrets in GitHub Actions: secrets are encrypted and only exposed to the jobs/steps that explicitly reference them (https://docs.github.com/en/actions/security-guides/using-secrets-in-github-actions)
  - After: GitHub docs: Secrets: GitHub Actions can only read a secret if you explicitly include the secret in a workflow (https://docs.github.com/en/actions/concepts/security/secrets)
  - After: GitHub docs: OpenID Connect: short-lived tokens from the cloud provider instead of stored cloud secrets (https://docs.github.com/en/actions/concepts/security/openid-connect)

### 11. PYTHON-SERVICE-LAYER-1

- **Title**
  - Before: Business logic lives in a service layer, not in views or route handlers
  - After: Business logic lives in a service layer or the domain model, not in views or route handlers
- **Decision why**
  - After: The service layer is for orchestration: Cosmic Python, the source of this rule, keeps the domain logic itself in the domain model, so a rule about one object can sit on that object.
- **Option `service-layer`, label**
  - Before: keep handlers thin; business logic in a service layer
  - After: keep handlers thin; business logic in a service layer or on the domain object it concerns
- **Option `service-layer`, directive**
  - Before: All business rules, multi-step workflows and persistence orchestration live in service functions or classes that take plain arguments (not request objects) and return plain values or domain objects, so they are callable from commands, tasks and other endpoints and unit-testable without the web stack.
  - After: Multi-step workflows, rules that span several objects and persistence orchestration live in service functions or classes that take plain arguments (not request objects) and return plain values or domain objects, so they are callable from commands, tasks and other endpoints and unit-testable without the web stack. A business rule about one domain object may live on that object, as a method of the domain class or model, and the service calls it; none of this lives in the view or handler.
- **Sources**
  - Before: Django Design Philosophies: Simplicity; models contain domain logic (https://docs.djangoproject.com/en/6.0/misc/design-philosophies/)
  - After: Django Design Philosophies: Include all relevant domain logic (models) (https://docs.djangoproject.com/en/6.0/misc/design-philosophies/)

### 12. PYTHON-TESTING-FILE-NAMING-1

- **Title**
  - Before: Test files follow test_*.py naming so pytest auto-discovers them
  - After: Test files follow the naming pattern their test runner collects (test_*.py for pytest)
- **Qualifies**
  - Before: Deterministically checkable, but no off-the-shelf linter rule enforces it: pytest's default discovery globs test_*.py (or *_test.py) and collects test_-prefixed functions and Test-prefixed classes, but a misnamed file is SILENTLY SKIPPED rather than failing the build, and flake8-pytest-style (Ruff PT rules) has no rule for test-file naming (confirmed: astral-sh/ruff#8145, #8796).
  - After: Deterministically checkable, but no off-the-shelf linter rule enforces it: pytest's default discovery globs test_*.py (or *_test.py) and collects test-prefixed functions and Test-prefixed classes, but a misnamed file is SILENTLY SKIPPED rather than failing the build, and flake8-pytest-style (Ruff PT rules) has no rule for test-file naming (confirmed: astral-sh/ruff#8145, #8796).
- **Decision why**
  - Before: pytest's test-collection algorithm relies on naming conventions: it searches for files matching test_*.py or *_test.py, then within those files collects functions prefixed test_ and classes prefixed Test (without __init__).
  - After: pytest's test-collection algorithm relies on naming conventions: it searches for files matching test_*.py or *_test.py, then within those files collects functions whose name starts with test and classes prefixed Test (without __init__).
- **Decision why**
  - After: Django's own test runner is wider: it collects every file under the working directory whose name matches test*.py.
- **Option `test-prefix-convention`, directive**
  - Before: Every test file is named test_<subject>.py (e.g. test_user_service.py).
  - After: Every test file that pytest is to collect is named test_<subject>.py (e.g. test_user_service.py). A project that runs its tests with Django's own runner (`manage.py test`) may use any file name that matches that runner's pattern, `test*.py`.
- **Sources**
  - After: Django docs: Writing and running tests (the default file pattern is test*.py) (https://docs.djangoproject.com/en/6.1/topics/testing/overview/)

### 13. TESTING-DETERMINISTIC-1

- **Option `always-deterministic-no-flaky`, directive**
  - Before: Never merge a test that is known to be flaky; fix the root cause before committing.
  - After: Never merge a new test that is known to be flaky. A test found to be flaky later is either fixed or taken out of the blocking suite with a bug that names an owner and a date. The owner and the date are our own advice.
- **Option `always-deterministic-no-flaky`, remediation**
  - Before: Remove the retry-on-failure logic or quarantine exemption for this test, and instead fix its actual source of non-determinism: inject a clock and random-number generator the test controls, and replace real I/O with an in-process fake.
  - After: Remove the retry-on-failure logic or open-ended quarantine for this test, and instead fix its actual source of non-determinism: inject a clock and random-number generator the test controls, and replace real I/O with an in-process fake.
- **Option `quarantine-flaky`, label**
  - Before: Quarantine known-flaky tests outside the main suite rather than fixing them
  - After: Quarantine known-flaky tests outside the main suite with no owner and no date for the fix
- **Option `quarantine-flaky`, directive**
  - Before: Tag or move tests known to be flaky into a separate quarantine suite that does not block CI; run it separately with relaxed expectations.
  - After: Tag or move tests known to be flaky into a separate quarantine suite that does not block CI, with no owner and no date for the fix.
- **Option `quarantine-flaky`, why**
  - Before: Quarantine is useful only as short-term triage.
  - After: Quarantine is useful as short-term triage, with a bug that names who fixes the test and by when. The cited Microsoft page describes the mark and the bug and asks for neither a name nor a date: both are our own advice.
- **Sources**
  - After: Microsoft: Manage flaky tests (marking a test as flaky so it does not fail the pipeline, with a bug to resolve it) (https://learn.microsoft.com/en-us/azure/devops/pipelines/test/flaky-test-management?view=azure-devops)

### 14. CICD-NO-SECRETS-ON-FORK-PR-1

- **Qualifies**
  - Before: Enforced by a scan over workflows triggered on `pull_request_target` (or, on platforms with an equivalent 'runs with base-repo context/secrets even for fork PRs' trigger) for a checkout step that checks out the PR's HEAD ref (`ref: ${{ github.event.pull_request.head.sha }}` or equivalent) followed by a build/test/install step that executes code from that checkout, in a workflow that also has repository/environment secrets available to it.
  - After: Enforced by a scan over workflows triggered on `pull_request_target` (or, on platforms with an equivalent 'runs with base-repo context/secrets even for fork PRs' trigger) for a checkout step that checks out the PR's HEAD ref (`ref: ${{ github.event.pull_request.head.sha }}` or equivalent) or that fetches the fork's code another way (`git fetch`, `gh pr checkout`, a checkout whose `repository:` is the fork, a downloaded artifact), followed by a build/test/install step that executes that code, in a workflow that also has repository/environment secrets available to it. The same combination under another trigger that holds secrets, such as `issue_comment` or `workflow_run`, is the same fault.
- **Decision why**
  - After: GitHub now adds protections of its own: a default event policy blocks `pull_request_target` in public repositories, and `actions/checkout` refuses a fork's head ref unless `allow-unsafe-pr-checkout` is set. They do not cover code fetched with `git fetch` or `gh pr checkout`, nor a downloaded artifact, so the rule still has work to do.
- **Option `never-combine-fork-checkout-with-secrets-on-pull-request-target`, directive**
  - Before: If a build/test result from the fork's code genuinely needs to trigger a privileged action (posting a status comment with results, for example), that is done via a second, separate `workflow_run`-triggered job that reads the artifact the first job produced, rather than giving the first job secrets directly.
  - After: If a build/test result from the fork's code genuinely needs to trigger a privileged action (posting a status comment with results, for example), that is done via a second, separate `workflow_run`-triggered job, which reads the artifact the first job produced, treats that artifact as untrusted data and never executes it, rather than giving the first job secrets directly. The `allow-unsafe-pr-checkout` input of `actions/checkout` stays unset.
- **Option `never-combine-fork-checkout-with-secrets-on-pull-request-target`, remediation**
  - Before: If a privileged follow-up action needs to depend on the build/test result, use a workflow_run-triggered job that reads the artifact rather than giving the build job secrets directly.
  - After: If a privileged follow-up action needs to depend on the build/test result, use a workflow_run-triggered job that reads the artifact as untrusted data, never runs it, and holds the secrets the build job does not get. Remove any allow-unsafe-pr-checkout: true.
- **Option `pull-request-target-checks-out-and-executes-fork-head-with-secrets`, directive**
  - Before: A workflow triggered on pull_request_target checks out the incoming PR's head ref (rather than only the base branch) and runs build, test or lint steps against that checked-out code, in a job that also has repository/environment secrets available to it.
  - After: A workflow triggered on pull_request_target fetches the incoming PR's own code (a checkout of its head ref, `git fetch`, `gh pr checkout`, a checkout whose `repository:` is the fork or a downloaded artifact) and runs build, test or lint steps against it, in a job that also has repository/environment secrets available to it.
- **Sources**
  - After: GitHub docs: Securely using pull_request_target (other ways to fetch untrusted code, artifacts as untrusted data) (https://docs.github.com/en/actions/reference/security/securely-using-pull_request_target)

### 15. IAC-TERRAFORM-DATABASE-EXPOSURE-1

- **Qualifies**
  - Before: An unset `publicly_accessible` argument is not a fault.
  - After: An unset `publicly_accessible` argument is not a fault, with one exception: on `aws_redshift_cluster` it is `true` by default before version 6 of the AWS provider, so there an unset value is a fault when the provider constraint or the lock file selects a version below 6.
- **Option `databases-reachable-only-from-private-networks`, directive**
  - Before: For Amazon RDS and Amazon Redshift, `aws_db_instance`, `aws_rds_cluster_instance` and `aws_redshift_cluster` resources set `publicly_accessible = false` or leave it unset.
  - After: For Amazon RDS, `aws_db_instance` and `aws_rds_cluster_instance` resources set `publicly_accessible = false` or leave it unset. For Amazon Redshift, `aws_redshift_cluster` sets `publicly_accessible = false`, or leaves it unset on version 6 or newer of the AWS provider, because older versions default to `true`.
- **Option `database-has-a-public-address`, directive**
  - Before: The forms are `publicly_accessible = true` on an Amazon RDS or Amazon Redshift resource, a Google Cloud SQL public IPv4 address with an authorized network of `0.0.0.0/0` and an Azure server with public network access enabled together with a firewall rule open to every address.
  - After: The forms are `publicly_accessible = true` on an Amazon RDS or Amazon Redshift resource, an `aws_redshift_cluster` that leaves `publicly_accessible` unset while the project pins the AWS provider below version 6, a Google Cloud SQL public IPv4 address with an authorized network of `0.0.0.0/0` and an Azure server with public network access enabled together with a firewall rule open to every address.
- **Sources**
  - After: Terraform AWS provider 5.100.0: aws_redshift_cluster (publicly_accessible defaults to true) (https://github.com/hashicorp/terraform-provider-aws/blob/v5.100.0/website/docs/r/redshift_cluster.html.markdown)
  - After: Terraform AWS provider: version 6 upgrade guide (publicly_accessible on aws_redshift_cluster now defaults to false) (https://github.com/hashicorp/terraform-provider-aws/blob/main/website/docs/guides/version-6-upgrade.html.markdown)

### 16. PYTHON-TYPE-HINTS-1

- **Decision why**
  - After: PEP 484 keeps type hints optional and states that its authors have no desire to make them mandatory, even by convention, so asking for them on public functions is this rule's own stance.
- **Sources**
  - Before: Ruff ANN001: missing-type-function-argument (https://docs.astral.sh/ruff/rules/missing-type-function-argument/)
  - Before: Ruff ANN201: missing-return-type-undocumented-public-function (https://docs.astral.sh/ruff/rules/missing-return-type-undocumented-public-function/)
  - After: Ruff ANN001: unannotated-parameter (https://docs.astral.sh/ruff/rules/unannotated-parameter/)
  - After: Ruff ANN201: missing-return-annotation-for-public-function (https://docs.astral.sh/ruff/rules/missing-return-annotation-for-public-function/)

### 17. PYTHON-DJANGO-ORM-PARAMETERIZED-1

- **Qualifies**
  - Before: Enforced by Bandit (B608), Semgrep, or Ruff (S608) scanning for f-strings, `%`-formatting, `.format()`, or string concatenation feeding a value into `.raw(...)`, `.extra(...)` or `cursor.execute(...)`.
  - After: Enforced by Bandit, Ruff or Semgrep looking for f-strings, `%`-formatting, `.format()` or string concatenation that builds SQL (Bandit B608, Ruff S608), with separate lints for `.extra()` (B610, S610) and `RawSQL` (B611, S611). Ruff has none of its three on by default, so the project selects them.
- **Sources**
  - Before: Ruff S608: hardcoded-sql-expression (https://docs.astral.sh/ruff/rules/hardcoded-sql-expression/)
  - After: Ruff S608: suspicious-sql-string-construction (https://docs.astral.sh/ruff/rules/suspicious-sql-string-construction/)
  - After: Ruff S610: django-extra (https://docs.astral.sh/ruff/rules/django-extra/)
  - After: Ruff S611: django-raw-sql (https://docs.astral.sh/ruff/rules/django-raw-sql/)
  - After: Bandit B610: django_extra_used (https://bandit.readthedocs.io/en/latest/plugins/b610_django_extra_used.html)

### 18. PYTHON-FLASK-CONFIG-FROM-ENV-1

- **Decision why**
  - Before: Flask configuration is typically set on `app.config` from a Python config object or `app.config.from_envvar`.
  - After: Flask configuration is typically set on `app.config` from a Python config object, from environment variables (`app.config.from_prefixed_env()`) or from a file whose path an environment variable holds (`app.config.from_envvar()`).
- **Option `env-vars-or-config-object-from-env`, directive**
  - Before: Flask configuration is applied via a config object (class-based config pattern) or `app.config.from_envvar()`; every sensitive field (SECRET_KEY, SQLALCHEMY_DATABASE_URI, API keys, MAIL_PASSWORD, OAuth secrets) is read from environment variables using `os.environ.get(...)` or equivalent.
  - After: Flask configuration is applied via a config object (class-based config pattern) or `app.config.from_prefixed_env()`, which reads every variable that starts with `FLASK_`; every sensitive field (SECRET_KEY, SQLALCHEMY_DATABASE_URI, API keys, MAIL_PASSWORD, OAuth secrets) is read from environment variables this way or using `os.environ.get(...)` or equivalent. `app.config.from_envvar()` loads a configuration file whose path is in the variable, so a file with secrets that it loads stays out of git.
- **Option `env-vars-or-config-object-from-env`, remediation**
  - Before: Move the hardcoded secret or committed .env value out of source and into an environment variable read through the config object (os.environ.get or app.config.from_envvar()).
  - After: Move the hardcoded secret or committed .env value out of source and into an environment variable read through the config object (os.environ.get or app.config.from_prefixed_env()).

### 19. PYTHON-DJANGO-FAT-MODEL-SERVICE-1

- **Decision why**
  - Before: The Django community convention is the 'fat model / thin view' pattern: domain logic for a single model lives as model methods; cross-model orchestration that does not belong to one model lives in a service layer (`services/`, plain Python modules or classes with no HTTP dependencies).
  - After: Django's own design philosophy asks for models that encapsulate every aspect of an object, domain logic included, so the logic of a single model lives as model methods. Django says nothing about work that spans several models; this rule adds a service layer for it (`services/`, plain Python modules or classes with no HTTP dependencies).
- **Sources**
  - Before: Django Design Philosophies: Models include domain logic; views are simple (https://docs.djangoproject.com/en/6.0/misc/design-philosophies/)
  - After: Django Design Philosophies: Include all relevant domain logic (models) (https://docs.djangoproject.com/en/6.0/misc/design-philosophies/)

### 20. PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1

- **Decision why**
  - Before: CI verifies no migration was left ungenerated by running `python manage.py makemigrations --check --dry-run`, which exits nonzero if Django detects model changes that do not yet have a corresponding migration file; this is distinct from `migrate --check`, which instead detects migrations that exist but have not yet been applied to the target database.
  - After: CI verifies no migration was left ungenerated by running `python manage.py makemigrations --check --dry-run`, which exits nonzero if Django detects model changes that do not yet have a corresponding migration file; this is distinct from `migrate --check` (Django 3.1+), which instead detects migrations that exist but have not yet been applied to the target database.
- **Option `makemigrations-committed`, directive**
  - Before: CI runs `python manage.py makemigrations --check --dry-run` (available since Django 3.1), which exits nonzero if any model change would produce a new migration, failing the build if a migration was left ungenerated.
  - After: CI runs `python manage.py makemigrations --check` (`--check` exists since Django 1.10 and writes no files since 4.2; add `--dry-run` on older versions), which exits nonzero if any model change would produce a new migration, failing the build if a migration was left ungenerated.
- **Sources**
  - Before: Django docs: Migrations (makemigrations, migrate --check, commit migration files) (https://docs.djangoproject.com/en/6.0/topics/migrations/)
  - After: Django docs: Migrations (makemigrations, migrate, commit migration files) (https://docs.djangoproject.com/en/6.0/topics/migrations/)
  - After: Django docs: django-admin (makemigrations --check, migrate --check) (https://docs.djangoproject.com/en/6.1/ref/django-admin/#cmdoption-makemigrations-check)

### 21. PYTHON-FLASK-SERVICE-LAYER-1

- **Decision why**
  - After: Flask itself takes no position on where business logic goes; the split comes from the service layer pattern, which Cosmic Python shows on a Flask application.
- **Sources**
  - Before: Flask docs: Application Factories (separating concerns, testability) (https://flask.palletsprojects.com/en/stable/patterns/appfactories/)
  - After: Cosmic Python (Percival & Gregory): Chapter 4 (Our First Use Case: Flask API and Service Layer) (https://www.cosmicpython.com/book/chapter_04_service_layer.html)

### 22. PYTHON-TESTING-PARAMETRIZE-1

- **Qualifies**
  - Before: PT006 flags a wrong argnames type (a tuple used where a plain string is expected for a single parameter) and PT007 flags a wrong values-list element type.
  - After: PT006 flags a wrong argnames type (by default it expects a plain string for a single parameter and a tuple of names for several, so a comma-separated string is flagged) and PT007 flags a wrong values-list element type.
- **Decision why**
  - Before: Ruff's PT006 rule flags the common mistake of wrapping a single-parameter argnames in a tuple (use a string instead), and PT007 flags wrong value types, keeping parametrize calls idiomatic. The alternative, copy-pasting test functions with hardcoded values, scales quadratically with case count, diverges over time as one copy is updated but not others, and adds noise to test output without adding diagnostic signal.
  - After: Ruff's PT006 rule flags a single parameter name wrapped in a tuple (use a string instead) and, by default, several names in one comma-separated string (use a tuple of names instead), and PT007 flags wrong value types, keeping parametrize calls idiomatic. The alternative, copy-pasting test functions with hardcoded values, grows with every case, diverges over time as one copy is updated but not others, and adds noise to test output without adding diagnostic signal.
- **Option `parametrize-decorator`, directive**
  - Before: When the same test logic must run with multiple different inputs and expected outputs, express it as a single test function decorated with @pytest.mark.parametrize('arg1,arg2,...', [...]) where each element of the list is a (input, expected) tuple or a pytest.param().
  - After: When the same test logic must run with multiple different inputs and expected outputs, express it as a single test function decorated with @pytest.mark.parametrize(('arg1', 'arg2'), [...]) where each element of the list is a (input, expected) tuple or a pytest.param().

### 23. ARCH-SERVER-CLIENT-PROJECTION-1

- **Decision why**
  - Before: This is the same discipline ARCH-API-DTOS-1 and ARCH-RESPONSE-FIELD-PROJECTION-1 apply to a conventional JSON API response, generalized to the SSR/RSC hydration channel, which carries data to the browser just as surely as a fetch response does even though it never appears in the network tab as a traditional XHR.
  - After: This is the same discipline ARCH-API-DTOS-1 and ARCH-RESPONSE-FIELD-PROJECTION-1 apply to a conventional JSON API response, generalized to the SSR/RSC hydration channel, which carries data to the browser just as surely as a fetch response does: in Next.js the payload is inlined in the page's HTML on the first load and fetched on client-side navigations.
- **Sources**
  - Before: Next.js docs: Server and Client Components: props passed from a Server Component to a Client Component must be serializable, and are included in the client bundle's hydration payload (https://nextjs.org/docs/app/getting-started/server-and-client-components#how-do-server-and-client-components-work-in-nextjs)
  - After: Next.js docs: Server and Client Components: props passed from a Server Component to a Client Component are serialized into the RSC Payload, which is inlined in the page's HTML on the initial load (https://nextjs.org/docs/app/getting-started/server-and-client-components#how-do-server-and-client-components-work-in-nextjs)

### 24. AI-APP-NO-BROWSER-PROVIDER-CALLS-1

- **Decision why**
  - Before: A model provider key used from the browser is readable by anyone who opens the developer tools, and with it a visitor can spend on the app's account, run up usage until the provider cuts the app off or call the model as the app (OWASP LLM02 and LLM10).
  - After: A model provider key used from the browser is readable by anyone who opens the developer tools, and with it a visitor can spend on the app's account, run up usage until the provider cuts the app off or call the model as the app (OWASP LLM02:2026 and LLM06:2026).
- **Sources**
  - Before: OWASP Top 10 for LLM Applications: LLM02:2025 Sensitive Information Disclosure (https://genai.owasp.org/llmrisk/llm022025-sensitive-information-disclosure/)
  - Before: OWASP Top 10 for LLM Applications: LLM10:2025 Unbounded Consumption (Denial of Wallet) (https://genai.owasp.org/llmrisk/llm102025-unbounded-consumption/)
  - After: OWASP Top 10 for LLM Applications: LLM02:2026 Sensitive Information Disclosure (https://genai.owasp.org/llm2026/llm022026-sensitive-information-disclosure/)
  - After: OWASP Top 10 for LLM Applications: LLM06:2026 Unbounded Consumption (Denial of Wallet) (https://genai.owasp.org/llm2026/llm062026-unbounded-consumption/)

### 25. CICD-DEPENDENCY-AUDIT-1

- **Qualifies**
  - Before: No ranges install = "curl -sSfL https://github.com/google/osv-scanner/releases/download/v<x.y.z>/osv-scanner_linux_amd64 -o osv-scanner && chmod +x osv-scanner && sudo mv osv-scanner /usr/local/bin/" command = "osv-scanner -r ." severity = "high" in_loop = false # CI-only cadences (weekly, per-PR, manual); set true for the every-pass option
  - After: No ranges install = "curl -sSfL https://github.com/google/osv-scanner/releases/download/v<x.y.z>/osv-scanner_linux_amd64 -o osv-scanner && chmod +x osv-scanner && sudo mv osv-scanner /usr/local/bin/" command = "osv-scanner scan source -r ." severity = "high" in_loop = false # CI-only cadences (weekly, per-PR, manual); set true for the every-pass option
- **Option `dep-audit-weekly-ci`, directive**
  - After: permissions: contents: read
- **Option `dep-audit-weekly-ci`, directive**
  - Before: - uses: actions/checkout@v4 - name:
  - After: - uses: actions/checkout@<full commit SHA> # v4 - name:
- **Option `dep-audit-weekly-ci`, directive**
  - Before: Scan dependencies run: osv-scanner --format json -r . | tee osv-results.json - name: Fail on vulnerabilities run: osv-scanner -r . 2>&1 || exit 1 ``` Replace `<x.y.z>` with an exact pinned osv-scanner version.
  - After: Scan dependencies run: osv-scanner scan source --format json -r . | tee osv-results.json - name: Fail on vulnerabilities run: osv-scanner scan source -r . 2>&1 || exit 1 ``` Replace `<x.y.z>` with an exact pinned osv-scanner version and `<full commit SHA>` with the commit of the actions/checkout release.
- **Option `dep-audit-per-pr`, directive**
  - After: permissions: contents: read
- **Option `dep-audit-per-pr`, directive**
  - Before: - uses: actions/checkout@v4 - name:
  - After: - uses: actions/checkout@<full commit SHA> # v4 - name:
- **Option `dep-audit-per-pr`, directive**
  - Before: Scan dependencies run: osv-scanner -r . 2>&1 || exit 1 ``` Replace `<x.y.z>` with an exact pinned osv-scanner version.
  - After: Scan dependencies run: osv-scanner scan source -r . 2>&1 || exit 1 ``` Replace `<x.y.z>` with an exact pinned osv-scanner version and `<full commit SHA>` with the commit of the actions/checkout release.
- **Option `dep-audit-manual`, directive**
  - After: permissions: contents: read
- **Option `dep-audit-manual`, directive**
  - Before: - uses: actions/checkout@v4 - name:
  - After: - uses: actions/checkout@<full commit SHA> # v4 - name:
- **Option `dep-audit-manual`, directive**
  - Before: Scan dependencies run: osv-scanner -r . 2>&1 || exit 1 ``` Replace `<x.y.z>` with an exact pinned osv-scanner version.
  - After: Scan dependencies run: osv-scanner scan source -r . 2>&1 || exit 1 ``` Replace `<x.y.z>` with an exact pinned osv-scanner version and `<full commit SHA>` with the commit of the actions/checkout release.

### 26. CICD-CODEQL-SECURITY-SCAN-1

- **Decision question**
  - Before: How does the project run the CodeQL security suite in CI: on a public/open-source repository where CodeQL is free, or via paid GitHub Advanced Security for a private/closed-source repository?
  - After: How does the project run the CodeQL security suite in CI: on a public/open-source repository where CodeQL is free, or via paid GitHub Code Security for a private/closed-source repository?
- **Decision why**
  - Before: CodeQL is free ONLY on public/open-source repositories; running it on private code requires GitHub Advanced Security, which is paid per active committer.
  - After: CodeQL is free ONLY on public/open-source repositories; running CodeQL code scanning on private code requires GitHub Code Security (one of the GitHub Advanced Security products), which needs a GitHub Team or Enterprise plan and is paid per active committer.
- **Option `codeql-public-free`, directive**
  - Before: (1) The free entitlement applies ONLY to public/open-source repositories: running CodeQL against a private or closed-source repo requires GitHub Advanced Security (a paid, per-active-committer license; see the paid option). (2) CodeQL builds a whole-program database (it must extract/compile the codebase before querying), which is expensive in time and memory, so it runs in CI / layer-3 ONLY and must NEVER be run at the local scan preview or inside the agent loop.
  - After: (1) The free entitlement applies ONLY to public/open-source repositories: running CodeQL against a private or closed-source repo requires GitHub Code Security (a paid, per-active-committer license; see the paid option). (2) CodeQL builds a whole-program database (it extracts the codebase before querying and, for some compiled languages, builds it; C/C++, C#, Java and Rust also have the build mode `none`), which is expensive in time and memory, so it runs in CI / layer-3 ONLY and must NEVER be run at the local scan preview or inside the agent loop.
- **Option `codeql-public-free`, remediation**
  - Before: Confirm the workflow builds the language(s) CodeQL needs and runs on a schedule or on pull requests.
  - After: Confirm the workflow covers the project's languages, with a build only where CodeQL needs one, and runs on a schedule or on pull requests.
- **Option `codeql-public-free`, why**
  - Before: CodeQL is free on public/open-source repos, but only there: private code needs paid GHAS.
  - After: CodeQL is free on public/open-source repos, but only there: private code needs paid GitHub Code Security.
- **Option `codeql-ghas-paid`, label**
  - Before: CodeQL via GitHub Advanced Security for a private repo (paid, per-committer)
  - After: CodeQL via GitHub Code Security for a private repo (paid, per-committer)
- **Option `codeql-ghas-paid`, directive**
  - Before: For a PRIVATE / closed-source repository, run CodeQL through GitHub Advanced Security (GHAS), which is required to use CodeQL code scanning on non-public code. GHAS is a PAID add-on licensed per ACTIVE COMMITTER (a unique committer counts once across the org regardless of how many repos they touch), so wiring this commits the project to that recurring per-seat cost. Enable GHAS / code security on the repo or org, then wire the same `github/codeql-action` workflow (`init` → build → `analyze`) or the `codeql` CLI with a pinned query suite (e.g.
  - After: For a PRIVATE / closed-source repository, run CodeQL through GitHub Code Security, which is required to use CodeQL code scanning on non-public code. It is a PAID add-on to a GitHub Team or Enterprise plan, licensed per ACTIVE COMMITTER (a unique committer counts once across the org regardless of how many repos they touch), so wiring this commits the project to that recurring per-seat cost. Enable Code Security on the repo or org, then wire the same `github/codeql-action` workflow (`init` → build → `analyze`) or the `codeql` CLI with a pinned query suite (e.g.
- **Option `codeql-ghas-paid`, remediation**
  - Before: Enable GitHub Advanced Security on this private repository and turn on CodeQL code scanning through it, understanding this is a paid per-active-committer license. Wire the CodeQL workflow into CI the same way as the public case, now that GHAS is active. Verify by checking the repository's Security tab for completed CodeQL scan results and confirming GHAS is listed as enabled in repository settings.
  - After: Enable GitHub Code Security on this private repository and turn on CodeQL code scanning through it, understanding this is a paid per-active-committer license. Wire the CodeQL workflow into CI the same way as the public case, now that Code Security is active. Verify by checking the repository's Security tab for completed CodeQL scan results and confirming Code Security is listed as enabled in repository settings.
- **Option `codeql-ghas-paid`, why**
  - Before: Private/closed-source repos cannot use CodeQL for free; GitHub Advanced Security is required and is billed per active committer.
  - After: Private/closed-source repos cannot use CodeQL for free; GitHub Code Security is required and is billed per active committer.
- **Sources**
  - Before: GitHub docs: About GitHub Advanced Security (GHAS, per-active-committer) (https://docs.github.com/en/get-started/learning-about-github/about-github-advanced-security)
  - After: GitHub docs: About GitHub Advanced Security (GitHub Code Security and GitHub Secret Protection) (https://docs.github.com/en/get-started/learning-about-github/about-github-advanced-security)
  - After: GitHub docs: CodeQL build options and steps for compiled languages (build modes none, autobuild and manual) (https://docs.github.com/en/code-security/reference/code-scanning/codeql/codeql-build-options-and-steps-for-compiled-languages)

### 27. CICD-SEMGREP-SECURITY-SCAN-1

- **Option `semgrep-community-edition`, directive**
  - Before: Install the CLI (`pip install semgrep` or the official container/binary), pin an exact version and run it against a pinned config, typically `--config p/ci` or the curated community rule packs (the registry ships roughly 3,000 community rules across languages).
  - After: Install the CLI (`pip install semgrep` or the official container/binary), pin an exact version and run it against a pinned config, typically `--config p/ci` or the curated community rule packs (the registry holds community rules for many languages). The engine and the rules have different licenses: the registry rules that Semgrep maintains are under the Semgrep Rules License, which allows internal business use only. It does not allow you to distribute them or to run them as part of a service for others; write your own rules for that.
- **Option `semgrep-community-edition`, why**
  - Before: Community Edition is free, OSS, and lightweight enough to run at the scan preview and in CI on any repo (public or private) without a license.
  - After: Community Edition is free, OSS, and lightweight enough to run at the scan preview and in CI on any repo (public or private) at no cost, with the registry rules limited to internal business use by the Semgrep Rules License.
- **Sources**
  - After: Semgrep Rules License (registry rules: internal business use only) (https://semgrep.dev/legal/rules-license/)

### 28. ARCH-TRIGGER-ENV-1

- **Option `git-ref-environment-immutable-prod-tags`, directive**
  - Before: Hotfixes branch from the broken tag.
  - After: A hotfix is made on main first and then cherry-picked to the release branch, which gets a new tag.
- **Option `git-ref-environment-immutable-prod-tags`, remediation**
  - Before: Route any hotfix from the broken tag itself, not from trunk.
  - After: Make any hotfix on main first, cherry-pick it to the release branch and tag that branch again, so the next release cannot lose the fix.
- **Sources**
  - After: Microsoft: How Microsoft develops with DevOps (release hotfixes start in main and are cherry-picked) (https://learn.microsoft.com/en-us/devops/develop/how-microsoft-develops-devops)

### 29. INTEGRATION-API-CONTRACT-1

- **Qualifies**
  - Before: Checked across the whole assembled system rather than per-component: a per-stack extractor normalizes each repo into produced routes (method, normalized path, request/response shape, status codes) and consumed calls, matched by method and normalized path with field names compared case-insensitively so only genuine drift fails; a stack with no extractor is reported review-tier for human QA, never a faked pass.
  - After: Checked across the whole assembled system rather than per-component: a per-stack extractor normalizes each repo into produced routes (method, normalized path, request/response shape) and consumed calls, matched by method and normalized path with field names compared case-insensitively so only genuine drift fails; a stack with no extractor is reported review-tier for human QA, never a faked pass.
- **Option `reconcile-consumer-calls-against-producer-routes`, directive**
  - Before: Every endpoint a consumer calls resolves to a route the producer actually exposes, with a matching HTTP method and path and compatible request and response shapes: the consumer reads no response field the producer does not emit, sends none it does not accept and handles no status code it never returns.
  - After: Every endpoint a consumer calls resolves to a route the producer actually exposes, with a matching HTTP method and path and compatible request and response shapes: the consumer reads no response field the producer does not emit and sends none it does not accept. A consumer may handle any status code, because a gateway or proxy between the two sides can answer with its own, such as 502 or 504.
- **Sources**
  - After: MDN: 502 Bad Gateway (sent by a server that acts as a gateway or proxy) (https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/502)

### 30. ORCH-BUDGET-MONITOR-1

- **Sources**
  - Before: OWASP Top 10 for LLM Applications, LLM10:2025 Unbounded Consumption (quotas, resource limits and timeouts keep model use from running up unbounded cost) (https://genai.owasp.org/llmrisk/llm102025-unbounded-consumption/)
  - After: OWASP Top 10 for LLM Applications, LLM06:2026 Unbounded Consumption (budget ceilings that halt inference; step, time and per-run cost limits on agents) (https://genai.owasp.org/llm2026/llm062026-unbounded-consumption/)

### 31. ORCH-AUTOCALLS-LEDGER-1

- **Sources**
  - Before: OWASP Top 10 for LLM Applications, LLM06:2025 Excessive Agency (log and monitor what an agent does, and require human approval for high-impact actions) (https://genai.owasp.org/llmrisk/llm062025-excessive-agency/)
  - After: OWASP Top 10 for LLM Applications, LLM03:2026 Excessive Agency (log and monitor what an agent does, and require human approval for high-impact actions) (https://genai.owasp.org/llm2026/llm032026-excessive-agency/)

### 32. ORCH-TRAINING-CUTOFF-1

- **Sources**
  - Before: OWASP Top 10 for LLM Applications: LLM09:2025 Misinformation (https://genai.owasp.org/llm-top-10/)
  - After: OWASP Top 10 for LLM Applications: LLM07:2026 Misinformation (https://genai.owasp.org/llm2026/llm072026-misinformation/)

### 33. PYTHON-DJANGO-SELECT-RELATED-1

- **Title**
  - Before: select_related and prefetch_related are used to avoid N+1 queries on related objects
  - After: Related objects are loaded in batches (select_related, prefetch_related) to avoid N+1 queries
- **Decision why**
  - Before: Django's lazy-loading default means that accessing `order.customer.name` inside a loop fires one query per loop iteration.
  - After: Django's default fetch mode loads a missing related object for one instance at a time, which means that accessing `order.customer.name` inside a loop fires one query per loop iteration.
- **Decision why**
  - After: Django 6.1 adds fetch modes: `fetch_mode(models.FETCH_PEERS)` fetches a missing ForeignKey or OneToOne object for all instances of the queryset in one query, but does not affect the queries of related managers.
- **Option `select-related-or-prefetch-related`, directive**
  - After: On Django 6.1 or newer, `.fetch_mode(models.FETCH_PEERS)` on the queryset or its manager also meets this for ForeignKey and OneToOne traversals (and their reverse OneToOne accessors), because the related objects of the whole queryset are fetched in one query. It does not batch ManyToMany or reverse ForeignKey managers, which still need `prefetch_related`.
- **Option `select-related-or-prefetch-related`, directive**
  - Before: Accessing a related object attribute on each item in a queryset loop without a corresponding `select_related` or `prefetch_related` is the antipattern.
  - After: Accessing a related object attribute on each item in a queryset loop without any of these is the antipattern.
- **Option `lazy-loading-accepted`, directive**
  - Before: Related objects are accessed via attribute traversal as needed, with no `select_related` or `prefetch_related`; the resulting N+1 queries are accepted.
  - After: Related objects are accessed via attribute traversal as needed, with no `select_related`, `prefetch_related` or batching fetch mode; the resulting N+1 queries are accepted.
- **Sources**
  - After: Django docs: Fetch modes (FETCH_ONE, FETCH_PEERS and the fields they apply to) (https://docs.djangoproject.com/en/6.1/topics/db/fetch-modes/)
