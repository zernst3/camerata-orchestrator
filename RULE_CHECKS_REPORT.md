# Automatic checks against the rewritten rule texts

> **Interim state, not ready for the merge.** The linters, Semgrep and the text search are done (sections 1 to 3).
> Still open: the review and merge of the native detectors (Supabase and Firebase; JavaScript, UI and code quality;
> AI apps, injection and layers), the server tests on the merged state, and the remaining lists of this report.

## 1. Rules whose tier claims a check while nothing runs

These rules are `mechanical` or `architectural`. In an inspection only the AI review looks at them.

| Rule | Tier | What the text or tier promises, and what happens |
| --- | --- | --- |
| CICD-LEAST-PRIVILEGE-TOKEN-1 | mechanical | Names Scorecard. The scan has no Scorecard. |
| CICD-PIN-THIRD-PARTY-ACTIONS-1 | mechanical | Names zizmor. The scan has no zizmor. |
| CICD-DEPENDENCY-AUDIT-1 | mechanical | Names osv-scanner. The inspection looks up known vulnerabilities itself, but reports them as `DEP-AUDIT-1`. Whether the project's own pipeline has such a step is not checked. |
| CICD-CODEQL-SECURITY-SCAN-1 | mechanical | Names CodeQL, which the scan leaves out on purpose (`layer3_only`). |
| CICD-SEMGREP-SECURITY-SCAN-1 | mechanical | Selecting it starts Semgrep. Its rows go to other rules. Whether the project's pipeline runs Semgrep is not checked. |
| SUPABASE-RLS-USER-METADATA-1 | mechanical | Names splinter, which needs a live database. A locator only picks the statements that the AI reads. |
| SUPABASE-AUTH-EDGE-JWT-1 | mechanical | No linter, no detector. |
| ARCH-NO-PAN-STORAGE-1 | mechanical | No linter, no detector. |
| ARCH-NO-STORE-SENSITIVE-RESPONSES-1 | mechanical | No linter, no detector. |
| PROCESS-ADO-LINK-1, PROCESS-BRANCH-NAMING-1, PROCESS-COMMIT-DOC-1, PROCESS-CONVENTIONAL-COMMIT-1 | architectural | A native check runs when Camerata's own agents commit or push, not in an inspection. commitlint is never started. |
| AGENTIC-NO-TEST-TAMPER-1 | architectural | A guard runs on the work of Camerata's own agents, not in an inspection. |
| ARCH-EXACT-DECIMALS-1, ARCH-PAYMENT-RECONCILIATION-1, ARCH-RESPONSE-FIELD-PROJECTION-1, ARCH-SERVER-COMPUTED-AMOUNT-1, ARCH-STRUCTURED-ERRORS-1 | architectural | No detector. |
| ARCH-SERVER-AUTHZ-1, ARCH-TOKEN-REFRESH-ROTATION-1 | architectural | No detector. |
| ARCH-OBSERVABILITY-CORRELATION-ID-1, ARCH-OBSERVABILITY-LOG-CONSISTENCY-1, ARCH-OBSERVABILITY-SILENT-FAILURE-1 | architectural | No detector. |
| CICD-BUILD-PROVENANCE-1, CICD-PRIVILEGED-DEPLOY-GATE-1, JAVASCRIPT-NEXT-DUAL-API-1, UI-IMAGE-COMPONENT-1 | architectural | No detector. |

## 2. The 30 mechanical rules

"Held" means that the row stays, goes to the reviewer step and says why the text calls the code correct or what is open.
Security rows are never left out. Other places left out are counted in one coverage note for each rule and tool.

### Rules with a check that runs

| Rule | Before | Now | Correct examples of the text: quiet or held | Faults that still fire | Tests |
| --- | --- | --- | --- | --- | --- |
| JAVASCRIPT-CONST-DEFAULT-1 | A row for each ESLint `prefer-const` hit | Rows only where more bindings stand under `const` than hits stand under `let` | Quiet: a destructuring in which one name changes, a first value in a later statement, Svelte `$state`/`$props`/`$derived`, generated files, a codebase whose habit is `let` | `let` for a value that never changes in a codebase that mostly writes `const` | `text_fit/tests.rs`, `rule_text_tests.rs` |
| JAVASCRIPT-NO-VAR-1 | A row for each `no-var` hit | Rows for hand-written code only | Quiet: `declare var`, pasted loader snippets, generated and copied files. Held: a file with only old syntax | `var` in code that also uses newer syntax | `text_fit/tests.rs` |
| JAVASCRIPT-STRICT-EQUALITY-1 | A row for each `eqeqeq` hit | Rows where a conversion can happen | Quiet: `== null`, two sides that certainly have one type. Held: sides of unknown type | A comparison with `0`, `''`, `true` or `false` | `text_fit/tests.rs`, `rule_text_tests.rs` |
| JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1 | A row for each message of the lint | Only "missing dependency" | Quiet: an extra value, no list at all, a value that changes on every render. Held: a left out value with a comment | A missing value without a reason, also under a bare `eslint-disable` | `text_fit/tests.rs` |
| JAVASCRIPT-REACT-RULES-OF-HOOKS-1 | A row for each hit | Rows for React code only | Quiet: `use` of a test fixture, Vue composables, `renderHook`. Held: a file without a sign of React | A hook in a condition, a loop or a callback | `text_fit/tests.rs` |
| JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1 | A row for each skipped or focused test | Rows for a skip without a reason and for every focused test | Quiet: a skip with a condition or a reason in a comment or title, a test without a body | A bare `it.skip`, any `.only` | `text_fit/tests.rs` |
| JAVASCRIPT-TYPESCRIPT-NO-EXPLICIT-ANY-1 | A row for each `any` | Rows for unexplained `any` in the app's own code | Quiet: tests, declaration and generated files, type parameters, general function types, a comment about the type. Held: any other comment beside it | `any` on a parameter, a result or parsed data | `text_fit/tests.rs`, `rule_text_tests.rs` |
| JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1 | A row for each `!` | Rows where nothing shows that the value exists | Quiet: the page's root element, a setting read at the top level, a value checked just before, a ref in an effect or handler, a comment with the reason, tests. Held: a value the file says nothing about | `!` on a lookup, a parsed value or a request value | `text_fit/tests.rs`, `rule_text_tests.rs` |
| PYTHON-NO-BARE-EXCEPT-1 | A row for each Ruff `E722` and `BLE001` | Rows for handlers that hide the error | Quiet: a handler that raises again, reports and ends the step, returns a failure or explains the drop, tests. Held: a handler that logs and goes on | `except: pass`, a bare `except` that does not raise again, a handler that claims success | `text_fit/tests.rs`, `rule_text_tests.rs` |
| PYTHON-TYPE-HINTS-1 | A row for each function without hints | No rows | Quiet: every missing hint. The text never calls one a fault | None by design | `text_fit/tests.rs`, `rule_text_tests.rs` |
| SEC-NO-HARDCODED-SECRETS-1 | A row for each hit of the text search, Ruff `S105`/`S107` and Semgrep | The same rows, some of them held | Held: labels, field names, addresses, references, placeholders, public values, invented values in tests | A value that looks issued, a short password under a secret's name, an address with a login | `tests.rs`, `tests_files.rs`, `tests_hostile.rs` |
| SEC-NO-RAW-SQL-CONCAT-1 | A row for each joined statement | The same rows, some of them held. JavaScript, TypeScript and Python are followed inside the file | Held: only constants, numbers, placeholder lists, model names, choices from a fixed list, a tag that binds. Also held: a value of unknown origin | A value from a request, a value inside quotes, every row in another language | `tests_sql.rs`, `tests_hostile.rs`, `floor_text_fit_tests.rs` |
| SEC-NO-COMMAND-INJECTION-1 | A row for each Semgrep hit | The same rows, some of them held | Held: a constant command, numbers, `shlex.quote`. Also held: scripts, a value of unknown origin | A request value in a shell command, `exec` with a parameter from outside | `tests_calls.rs`, `tests_hostile.rs` |
| SEC-NO-SENSITIVE-DATA-IN-LOGS-1 | A row for each Semgrep hit | The same rows, some of them held | Held: counts, limits, yes-or-no names, lengths, a few characters, the branch for development, the visitor's own browser | A password, token or key written to a log | `tests_calls.rs`, `tests_hostile.rs` |
| SEC-NO-UNSAFE-DESERIALIZATION-1 | A row for each hit of the text search and Semgrep | The same rows, some of them held | Held: a safe loader on another line, a fixed config file, a mention in a comment. Also held: js-yaml's `load`, data of unknown origin | `pickle.loads` or `yaml.load` on request data | `tests_calls.rs`, `tests_hostile.rs`, `floor_text_fit_tests.rs` |
| SEC-NO-DISABLED-TLS-1 | A row for each hit | The same rows, some of them held | Held: the branch for development, a fixed address of the own machine, a server that asks for client certificates, development settings, comments | `verify=False` and `rejectUnauthorized: false` everywhere else | `tests_calls.rs`, `tests_hostile.rs`, `floor_text_fit_tests.rs` |
| SEC-NO-PRIVATE-KEY-1 | A row for each key header | The same rows, some of them held | Held: a header without key text | A header with key text anywhere in the file | `tests_files.rs`, `tests_hostile.rs` |
| SEC-NO-VENDOR-TOKEN-1 | A row for each hit | The same rows, some of them held or low | Held: a Firebase web configuration, a map key, the example of the AWS documentation. Low: an access key id without its secret | Every other vendor token, a Google key used with Gemini | `tests_files.rs`, `tests_hostile.rs`, `floor_text_fit_tests.rs` |
| SEC-NO-SECRET-FILE-1 | A row for each file name | The same rows, some of them held | Held: a `.env` with only harmless, public or encrypted values, a `.pem` with certificates, a file whose content was not read | A `.env` with a secret in it | `tests_files.rs`, `tests_hostile.rs` |

## 3. Finds less than before

### Left out (no row, counted in a coverage note)

Only rules on style and habit.

| Rule | Exact code form that no longer makes a row |
| --- | --- |
| JAVASCRIPT-CONST-DEFAULT-1 | `let { a, b } = x` when `a` or `b` changes; `let a; a = 1`; `let x = $state(0)` (also `$props`, `$derived`, `$bindable`); any `let` in generated, minified or copied files; every hit when the files hold no more `const` declarations than hits |
| JAVASCRIPT-NO-VAR-1 | `declare var X: T`; any `var` in a `.d.ts`, generated, minified or copied file; `var _paq = window._paq \|\| []` and the `var` lines inside a loader function of under 3,000 letters that adds a `script` element |
| JAVASCRIPT-STRICT-EQUALITY-1 | `x == null`, `x != undefined`; `typeof x == 'string'`, `a.length == 3` and other pairs whose two sides show the same type; generated files |
| JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1 | The messages "unnecessary dependency", "Without a list of dependencies" and "change on every render" |
| JAVASCRIPT-REACT-RULES-OF-HOOKS-1 | `use(...)` in a function with a parameter named `use`; `useX()` in a file that imports another framework and no React; a hook in the callback of `renderHook` |
| JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1 | `it('x')` without a body; `test.skip(condition, 'why')`; a skip with a reason word, a ticket or a link in its title; a skip with any comment beside it |
| JAVASCRIPT-TYPESCRIPT-NO-EXPLICIT-ANY-1 | `any` in tests, `.d.ts` and generated files; in type parameters (`<T = any>`); in a general function type (`(...args: any[]) => any`); under a comment that speaks of types |
| JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1 | `getElementById('root')!` and other elements handed to `createRoot`, `hydrateRoot` or `mount`; `process.env.X!` outside a function; `m.get(k)!` after `m.has(k)`; `ref.current!` in an inner function; a comment with a word such as "always" or "because"; tests and generated files |
| PYTHON-NO-BARE-EXCEPT-1 | A handler with `raise`; one that logs and then returns, continues, exits or stands in a loop; one that returns the error or a failure; `except Exception: pass` with a comment; tests and generated files |
| PYTHON-TYPE-HINTS-1 | Every function without hints |
| TESTING-AS-DOCUMENTATION-1 | Every `jest/valid-title` message except "empty title" |

### Held instead of asserted (the row stays and goes to the reviewer)

| Rule | Exact code form |
| --- | --- |
| SEC-NO-RAW-SQL-CONCAT-1 | JavaScript, TypeScript, Python: every joined part is a constant, `int(x)`, `Number(x)`, a list of placeholders, `Model._meta.db_table`, a value checked against a fixed list, or the statement stands under a tag that binds. Also a joined name whose origin the file does not show |
| SEC-NO-COMMAND-INJECTION-1 | The same for the command text; `shlex.quote(x)` without quotes around it; command line scripts |
| SEC-NO-HARDCODED-SECRETS-1 | A value that is a label, a field name, an address without a login, a reference to a secret store, `your-key`, `changeme`, a name such as `token_type` or `client_id`; any value in a test |
| SEC-NO-SENSITIVE-DATA-IN-LOGS-1 | `token_count`, `has_password`, `len(token)`, `token[:4]`, a log line under a check for development or in browser code |
| SEC-NO-UNSAFE-DESERIALIZATION-1 | `yaml.load(..., Loader=SafeLoader)` over several lines, a fixed file of the project, a mention in a comment or text, js-yaml's `load`, data of unknown origin |
| SEC-NO-DISABLED-TLS-1 | The switch under a check for development, on a fixed `https://localhost` address, in `.env.development` and similar files, in a `dev` or `test` script, as an option of a server, in a comment; an own certificate check |
| SEC-NO-PRIVATE-KEY-1 | `-----BEGIN PRIVATE KEY-----` with no key text in the file |
| SEC-NO-VENDOR-TOKEN-1 | `AIza...` beside `authDomain` and `projectId` or a map address, any other `AIza...` key not used with Gemini, `AKIAIOSFODNN7EXAMPLE`. Low instead of the old severity: `AKIA...` without its secret |
| SEC-NO-SECRET-FILE-1 | A `.env` without a secret, `.pem` with certificates only, `debug.keystore`, a file with a private key (that has a row of its own), a file whose content was not read |
| ARCH-NO-SECRETS-IN-URL-1 | A map key, `pk.` keys, `<token>` and other examples, unsubscribe links, signed links, WebSocket addresses |
| Semgrep rows without a rule of ours | `weak-hash-*` for an etag, cache key or checksum; `path-traversal-python` on `open(path)` whose path does not come from a request; `subprocess-shell-true` on a constant command |
| Style rules | Sides of unknown type in `==`; a file with only old syntax; a comment that may be a reason beside an effect, `any` or `!`; a handler that logs and goes on |
