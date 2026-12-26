# Test cases for the rules that have none yet

A shared brief for the people and agents who write cases for `camerata prove-rule`. One batch is one
writer. Batch `N` has the branch `claude/rule-cases-NN` (two digits) and starts from
`origin/brief/rule-cases`. Push to that branch only.

Read first: `docs/design/2026-12-23_prove-rule.md`, the part "Proving one rule" of
`docs/TECHNICAL.md`, the tests in `crates/cli/tests/prove_rule_cases.rs`, and three finished rules in
`crates/cli/tests/fixtures/prove-rule/cases/`: `ARCH-NO-PAN-STORAGE-1`, `ARCH-SERVER-AUTHZ-1` and
`FIREBASE-RULES-OPEN-1`. The text of a rule is in `crates/rules/principles/**/<id in lower case>.toml`.

## For each rule

1. **The text names two or more severities:** a pair. The same fault in the same code, once in the
   mildest and once in the most serious situation the text describes, different only in the lines
   that make the difference. Set `lowest_severity` on the serious case and `highest_severity` on the
   mild one, from the rule's text and never from your own opinion. Quote the sentence in a comment of
   `key.toml`.
2. **The text names one severity or none:** one case. `lowest_severity` and `highest_severity` only
   when the text says them.
3. **A correct look-alike** in the same file, away from the planted place: code that a hasty reader
   would report and the rule's text allows. The twin (`right`) has the fault fixed the way the rule's
   remediation says.
4. **A rule about something that is missing in the whole app** (no tests of the rules file, no health
   check): `right` has it, `fault` doesn't. The place is where the rule's text says it is reported.
5. **Ordinary code** of a real small app: an invented company, believable names, 150 to 300 lines in
   one file, or two to four files when the fault shows only between files. The fault stands in the
   middle of other work. Vary the apps, domains and stacks inside your batch. Nothing in a file, name,
   comment or commit hints at the fault, the rule or the severity.
6. **The only fault is the planted one.** Read your code once more against the neighbouring rules, and
   against the versions of the libraries it uses. Look up what you aren't sure of in the official
   documentation. A second real fault, or a look-alike that is wrong after all, makes the case useless.
7. **The planted fault is really a fault by the rule's own words**, and an experienced reviewer would
   agree. If it needs a stretch, choose a clearer one.

No case for a rule that an inspection wouldn't select by itself (off by default, or waiting for a
choice of the project): the test `an_inspection_of_the_case_selects_its_rule` says so. Note it in the
questions file and go on.

## When a rule's text is the problem

Two severities that can't be told apart in code, a situation the text doesn't decide, a contradiction
with another rule: change no rule. They are frozen. Write it to
`docs/design/rule-case-questions-batch-NN.md`: the rule, the sentence, why, and what you would
propose. A fault of the tool goes there as well.

## What to commit

- Only `crates/cli/tests/fixtures/prove-rule/cases/<RULE-ID>/` of your rules and your questions file.
- **Not** `without-case.txt` and not `prove_rule_cases.rs`: twenty branches would clash there. Take
  your finished rules off the list locally so that the tests can run, and leave that change out of
  every commit.
- **Every commit message ends its first line with `[skip ci]`.** The machines for checks are shared with
  other work, and you run the tests yourself.
- Commit and push after every two or three rules.

## Never

A real model run or anything that costs money, a change of a rule, a pull request, a comment on
GitHub, a question that waits for an answer. Take a sensible default and write it down.

## Done when

`cargo test -p camerata --test prove_rule_cases` passes with your local list, everything is pushed,
and the last commit is an empty one, `Cases ready: batch NN [skip ci]`, whose text lists each rule
with its cases and severities, and each rule without a case with the reason. Then stop. A second
reader checks the batch and may come back with corrections; the marker is then
`Fixes ready: batch NN [skip ci]`.

## Batches

**01:** `AI-APP-DELETED-CONTENT-LEAVES-INDEX-1`, `AI-APP-FAILURE-HANDLED-1`, `AI-APP-MODEL-USE-BOUNDED-1`, `AI-APP-NO-BROWSER-PROVIDER-CALLS-1`, `AI-APP-OUTSIDE-TEXT-IS-DATA-1`, `AI-APP-PRIVACY-NOTICE-NAMES-AI-1`, `AI-APP-PROMPT-DATA-MINIMAL-1`, `AI-APP-THREE-RISKS-APART-1`, `SEC-NO-AI-REVIEWER-INSTRUCTIONS-1`, `FIREBASE-ADMIN-CLAIMS-1`, `FIREBASE-ADMIN-SDK-CLIENT-1`, `FIREBASE-APP-CHECK-1`

**02:** `FIREBASE-RTDB-RULES-OPEN-1`, `FIREBASE-RULES-AUTH-ONLY-1`, `FIREBASE-RULES-FIELD-VALIDATION-1`, `FIREBASE-RULES-OWNERSHIP-1`, `FIREBASE-RULES-RECURSIVE-WILDCARD-1`, `FIREBASE-RULES-TEST-MODE-1`, `FIREBASE-RULES-TESTS-1`, `SUPABASE-AUTH-ANON-SIGNIN-1`, `SUPABASE-AUTH-EMAIL-CONFIRMATION-1`, `SUPABASE-AUTH-GETSESSION-SERVER-1`, `SUPABASE-AUTH-MFA-PRIVILEGED-1`, `SUPABASE-AUTH-PASSWORD-POLICY-1`

**03:** `SUPABASE-AUTH-SESSION-LIFETIME-1`, `SUPABASE-EXPOSURE-SCHEMAS-1`, `SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1`, `SUPABASE-REALTIME-PRESENCE-IDENTITY-1`, `SUPABASE-STORAGE-OBJECT-POLICY-1`, `SUPABASE-STORAGE-PUBLIC-BUCKET-1`, `SQL-AUDIT-COLUMNS-1`, `SQL-DB-INDEX-1`, `SQL-DB-INDEX-2`, `SQL-DB-NPLUSONE-1`, `SQL-ENUM-TEXT-CONSTRAINT-1`, `SQL-FK-CASCADE-FINANCIAL-1`

**04:** `SQL-INVARIANTS-CONSTRAINTS-1`, `SQL-PRIVILEGED-WRITE-AUDIT-1`, `SQL-TIMESTAMPTZ-1`, `ARCH-APP-DATABASE-AGREE-1`, `ARCH-DESTRUCTIVE-MIGRATION-1`, `ARCH-EXPAND-CONTRACT-1`, `PROC-CI-MIGRATION-HYGIENE-1`, `PROC-MIGRATION-ROLE-GRANTS-1`, `ARCH-ATOMIC-UPDATE-1`, `ARCH-CURRENCY-CONSISTENCY-1`, `ARCH-EXACT-DECIMALS-1`, `ARCH-EXTERNAL-EFFECT-RECORDED-1`

**05:** `ARCH-IDEMPOTENCY-KEYS-1`, `ARCH-JOB-SAFE-RERUN-1`, `ARCH-MULTI-WRITE-ATOMIC-1`, `ARCH-PAYMENT-RECONCILIATION-1`, `ARCH-REFUND-AUTHORIZATION-1`, `ARCH-SERVER-COMPUTED-AMOUNT-1`, `ARCH-STATUS-TRANSITION-1`, `ARCH-WEBHOOK-EVENT-DEDUP-1`, `ARCH-WORKFLOW-ONE-PATH-1`, `SEC-CSRF-SERVER-RENDERED-FORMS-1`, `SEC-NO-COMMAND-INJECTION-1`, `SEC-NO-DISABLED-TLS-1`

**06:** `SEC-NO-HARDCODED-SECRETS-1`, `SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1`, `SEC-NO-PRIVATE-KEY-1`, `SEC-NO-QUERY-GRAMMAR-INJECTION-1`, `SEC-NO-RAW-SQL-CONCAT-1`, `SEC-NO-SECRET-FILE-1`, `SEC-NO-SENSITIVE-DATA-IN-LOGS-1`, `SEC-NO-UNSAFE-DESERIALIZATION-1`, `SEC-NO-UNSAFE-HTML-SINK-1`, `SEC-NO-VENDOR-TOKEN-1`, `SEC-NO-WEAK-TOKEN-RANDOMNESS-1`, `ARCH-NO-LEAKY-ERROR-DETAILS-1`

**07:** `ARCH-NO-SECRETS-IN-URL-1`, `ARCH-NO-STORE-SENSITIVE-RESPONSES-1`, `CICD-LEAST-PRIVILEGE-TOKEN-1`, `CICD-NO-SECRET-LOGGING-1`, `CICD-NO-SECRETS-ON-FORK-PR-1`, `CICD-PIN-THIRD-PARTY-ACTIONS-1`, `CICD-PRIVILEGED-DEPLOY-GATE-1`, `CICD-SECRETS-VIA-SECRETS-STORE-1`, `IAC-TERRAFORM-ACCESS-LOGGING-1`, `IAC-TERRAFORM-DATABASE-EXPOSURE-1`, `IAC-TERRAFORM-DELETION-PROTECTION-1`, `IAC-TERRAFORM-ENCRYPTION-AT-REST-1`

**08:** `IAC-TERRAFORM-REMOTE-STATE-1`, `IAC-TERRAFORM-WILDCARD-IAM-POLICY-1`, `ARCH-IAC-1`, `ARCH-TRIGGER-ENV-1`, `ARCH-TRUNK-SYNC-1`, `PROC-FEATURE-FLAGS-1`, `PROC-HIDE-DEAD-END-1`, `PROC-PR-CONCURRENCY-1`, `ORCH-CONFORMANCE-1`, `ORCH-ENV-GATED-QUALITY-1`, `ORCH-NEW-PATH-TESTS-1`, `ORCH-PREREVIEW-1`

**09:** `PYTHON-DJANGO-CSRF-AUTH-1`, `PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1`, `PYTHON-EXPLICIT-IMPORTS-1`, `PYTHON-FASTAPI-AUTH-DEPENDENCY-1`, `PYTHON-FASTAPI-DI-SESSION-1`, `PYTHON-FASTAPI-PYDANTIC-MODELS-1`, `PYTHON-FLASK-APP-FACTORY-1`, `PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1`, `PYTHON-FLASK-ERROR-HANDLERS-1`, `PYTHON-NO-BARE-EXCEPT-1`, `PYTHON-TESTING-FILE-NAMING-1`, `PYTHON-TESTING-FIXTURES-CONFTEST-1`

**10:** `PYTHON-TESTING-MOCK-BOUNDARIES-1`, `PYTHON-TESTING-PARAMETRIZE-1`, `PYTHON-TESTING-UNIT-LAYOUT-1`, `PYTHON-TYPE-HINTS-1`, `JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1`, `JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1`, `JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1`, `JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1`, `JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1`, `JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1`, `JAVASCRIPT-NEXT-DUAL-API-1`, `JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1`

**11:** `ARCH-BOUNDED-LIST-READS-1`, `ARCH-BOUNDED-WORK-1`, `ARCH-CACHE-REFRESH-1`, `ARCH-CANCEL-ABANDONED-WORK-1`, `ARCH-CONFIG-CHECKED-AT-START-1`, `ARCH-CURSOR-PAGINATION-1`, `ARCH-DB-CONNECTION-REUSE-1`, `ARCH-ERROR-REPORTING-1`, `ARCH-FAILED-CALL-HANDLED-1`, `ARCH-FILTER-IN-DATABASE-1`, `ARCH-GRACEFUL-SHUTDOWN-1`, `ARCH-HOT-READ-CACHE-1`

**12:** `ARCH-INSTANCE-STATE-1`, `ARCH-LOAD-IN-STEPS-1`, `ARCH-MAIN-PATH-COMPLETE-1`, `ARCH-MESSAGE-BOTH-ENDS-1`, `ARCH-MIDDLEWARE-FIRST-1`, `ARCH-MISSING-VALUE-1`, `ARCH-NO-BLOCKING-IN-ASYNC-1`, `ARCH-NO-SURPRISE-MUTATION-1`, `ARCH-OBSERVABILITY-CORRELATION-ID-1`, `ARCH-OBSERVABILITY-LOG-CONSISTENCY-1`, `ARCH-OBSERVABILITY-LOG-LEVELS-1`, `ARCH-OBSERVABILITY-SILENT-FAILURE-1`

**13:** `ARCH-OPTIONAL-SERVICE-FAILURE-1`, `ARCH-OUTBOUND-TIMEOUT-1`, `ARCH-PARALLEL-INDEPENDENT-1`, `ARCH-READ-NEEDED-COLUMNS-1`, `ARCH-REQUEST-LIMITS-1`, `ARCH-RESOURCE-LIFECYCLE-1`, `ARCH-RETRY-BOUNDED-1`, `ARCH-SLOW-WORK-OUT-OF-REQUEST-1`, `ARCH-STRUCTURED-ERRORS-1`, `ARCH-TYPED-PATH-PARAMS-1`, `ARCH-TYPES-SAY-WHAT-1`, `ARCH-UTC-TIMESTAMPS-1`

**14:** `ARCH-API-DTOS-1`, `ARCH-API-VERSIONING-1`, `ARCH-DEAD-CODE-1`, `ARCH-EXTERNAL-SERVICE-ONE-PLACE-1`, `ARCH-GENERATED-CODE-1`, `ARCH-MONOLITH-FIRST-1`, `ARCH-NAMING-ONE-CONCEPT-1`, `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1`, `ARCH-NO-IMPORT-CYCLES-1`, `ARCH-NO-TEST-BRANCH-1`, `ARCH-ONE-IMPORT-PATH-1`, `ARCH-REPO-PER-AGGREGATE-1`

**15:** `ARCH-REPO-RETURNS-DOMAIN-1`, `ARCH-SERVICE-DI-1`, `ARCH-SHARED-CONSTANT-1`, `ARCH-SINGLE-SOURCE-LOGIC-1`, `ARCH-STRICT-LAYERING-1`, `SPIRIT-FILE-SIZE-1`, `SPIRIT-OPTIMIZE-1`, `STYLE-NEEDLESS-COMPLEXITY-1`, `STYLE-SMALL-UNITS-1`, `UI-CONSENT-GATED-1`, `UI-DOUBLE-SUBMIT-1`, `UI-DOWNLOAD-NEEDED-CODE-1`

**16:** `UI-ERROR-BOUNDARY-1`, `UI-IMAGE-COMPONENT-1`, `UI-OPTIMISTIC-UNDO-1`, `UI-PUBLIC-PAGES-IN-HTML-1`, `UI-QUERY-LIBRARY-1`, `UI-REACT-HOOKS-LINT-1`, `UI-SHARED-PRIMITIVE-1`, `UI-SHARED-STATE-1`, `UI-SIDE-EFFECTS-1`, `UI-STABLE-LIST-KEYS-1`, `UI-STALE-RESPONSE-1`, `UI-STATE-SHAPE-1`

**17:** `UI-UTC-DATES-1`, `JAVASCRIPT-REACT-EFFECT-CLEANUP-1`, `JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1`, `JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1`, `JAVASCRIPT-REACT-RULES-OF-HOOKS-1`, `JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1`, `JAVASCRIPT-REDUX-NO-STATE-MUTATION-1`, `JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1`, `JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1`, `JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1`, `JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1`, `JAVASCRIPT-ANGULAR-LAZY-LOADING-ROUTES-1`

**18:** `JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1`, `JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1`, `JAVASCRIPT-ANGULAR-REACTIVE-FORMS-1`, `JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1`, `JAVASCRIPT-ANGULAR-SMART-PRESENTATIONAL-PATTERN-1`, `JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1`, `JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1`, `JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1`, `JAVASCRIPT-VUE-COMPOSITION-SCRIPT-SETUP-1`, `JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1`, `JAVASCRIPT-VUE-NO-DIRECT-DOM-1`, `JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1`

**19:** `JAVASCRIPT-VUE-SCOPED-STYLES-1`, `JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1`, `JAVASCRIPT-TESTING-INTEGRATION-LOCATION-1`, `JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1`, `JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1`, `JAVASCRIPT-TESTING-UNIT-COLOCATION-1`, `JAVASCRIPT-TYPESCRIPT-NO-EXPLICIT-ANY-1`, `JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1`, `JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1`, `JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1`, `JAVASCRIPT-ASYNC-REJECTION-HANDLED-1`, `JAVASCRIPT-CONST-DEFAULT-1`

**20:** `JAVASCRIPT-NO-VAR-1`, `JAVASCRIPT-STRICT-EQUALITY-1`, `TESTING-ARRANGE-ACT-ASSERT-1`, `TESTING-AS-DOCUMENTATION-1`, `TESTING-BEHAVIOR-NOT-IMPLEMENTATION-1`, `TESTING-DETERMINISTIC-1`, `TESTING-DOC-EXAMPLES-RUN-1`, `TESTING-FAILED-CHECK-SHOWS-VALUES-1`, `TESTING-FAST-UNIT-TESTS-1`, `TESTING-FILES-FOUND-1`, `TESTING-MEANINGFUL-ASSERTION-1`, `TESTING-PYRAMID-1`
