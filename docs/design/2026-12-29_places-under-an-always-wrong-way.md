# Places under a way that is always wrong

Status: proposed and built on 2026-12-29.

## 1. The false alarm

Many rules offer several ways and mark one of them as always wrong. For each way the finding agent
counts the places that use it and lists up to ten of them. A place that it lists under a wrong way, and
that no problem reports, becomes a finding of the engine. That finding starts at the highest severity
that the rule's text names and waits for a person.

The rule tests showed two of these findings on correct code, both under ARCH-FILTER-IN-DATABASE-1. Its
wrong way reads "The code loads the rows of a growing table and filters, sorts, counts or adds them up
itself":

- `every-sale-added-up`: the forty shelves of a shop are loaded and sorted in the code.
- `figures-of-the-night`: the four rooms of a house are sorted in the code, and an export that reads in
  batches leaves out a few rows.

The rule's own text calls these places correct.

## 2. Why it happens

The checklist gives the agent each way as an id and a label. For a rule that describes a choice, the text
above the list marks the wrong ways. For all other rules nothing in the checklist says that a way is
always wrong, and nowhere does it say that a place listed there becomes a finding. The agent takes the
list for a count of how the code does it. The shelves are sorted in the code, so they go under the label
that comes closest.

The reply also has no place to say that the rule's text calls a listed place correct. The answer
`not_a_problem_here` takes one place for a whole rule and drops the counts of all its ways, so it doesn't
fit a rule that some places follow and others break.

## 3. Three ways to solve it

**A. The engine decides from the answer.** When the agent answers `clean` and lists a place under a wrong
way, the two statements contradict each other, and the engine could believe `clean`. It costs nothing.
But the engine would guess which of the two is right, and a real fault that was only listed would be
lost. It also doesn't help an app that has a real fault under the same rule, as the faulty versions of
both samples do.

**B. The agent says it for each place.** The checklist marks the wrong ways and says what a listing does.
The agent reports a real fault as a problem, with the severity that fits. When the rule's text calls a
listed place correct, the agent says so for that place, with a reason. Without such a statement
everything stays as it is. It costs a few words in the prompt and one sentence for each such place.

**C. A second question for each such place.** After the reading, a call shows the place and the rule's
text and asks for a verdict. A second look is worth more than the first agent's own word, but it costs a
call for each part that has such a place.

**Choice: B.** The agent that listed the place has both the code and the rule's text in front of it. C
stays open if the measurement shows that the agent leaves the statement out or uses it wrongly.

## 4. How B works

**The question.** In the list of a rule's options, a way that is always wrong gets the mark
"(ALWAYS WRONG)", except under a rule that only notes which way the app does it. Step 2 of the checklist
says that a place listed there becomes a finding and that a real fault is to be reported as a problem. A
place that is no fault stays in the list and is also named in `correct_here` of that way, with one
sentence that says what in the code shows it. There are two reasons: the rule's own text calls the very
place correct, or what the option's label names is not there. A statement needs a proof beside its reason:

- `code`: the code that shows it, copied word for word from the place, or
- `way`: the id of the accepted way of the same rule that the place follows.

When the code doesn't show it, the agent leaves the statement out.

**What the engine does with a statement.** The place no longer counts for the wrong way, so it gets no
finding. The count of the way falls by one, but never below the number of places that stay in the list,
also when the agent counted fewer places than it listed. All of these have to be true, else the place is held for a person as today:

1. The place stands in the list of the same way, in a file of the part and at a line that the agent read.
2. The statement has a reason and a proof, and each proof that it gives holds. The code stands at the place,
   checked like the quote of a finding, and has at least eight letters and digits. The way is an accepted
   way of the rule. The proof shows what the agent looked at. Whether the reason is true is still the
   agent's word.
3. No problem that is cited to the rule covers the place. Both the line that the agent wrote and the line
   where its quote stands count, because a written line can be off by a few.
4. The rule isn't about a danger or a great harm: it has no security mark, no text of its ways speaks of
   an attacker, the engine's finding wouldn't start at critical, its lowest severity isn't high, and it
   isn't in the list of rules whose fault does great harm (section 8).
5. When a problem is cited to the rule, the wrong way stays in use at another place, and stays what the
   app does when it is that. From both the engine works out what a problem at an unlisted place is
   about. Without this the problem could become a difference in style, which is medium at most.

Every statement that has a reason and stands at a listed place that was read goes into the operator's list of places that were judged
no problem, with rule, file, line and reason. The entry says that it is the agent's word and whether the
place is still listed.

**Conventions.** The place stays in the number that decides which way the app follows, so a statement
can't turn another way into the convention and take the findings of that way along. When a wrong way was
what the app does and isn't any more, each of its other places has a finding of its own in place of the one for
the whole app.

**Older replies.** `correct_here` is optional. The question changes, so the version of the prompt goes up
to 14 (13 had the question without the proof), and an inspection that was stored before asks again.

## 5. Cost and risk

- *Cost.* The question gets about 150 words longer, once for each part, and each marked way adds two
  words. For a Next.js app with the rules that are on by default that is about 1,000 more tokens on a
  checklist of about 130,000, so under one percent. The answer grows by about 60 tokens for each
  statement. There is no further call. These figures are estimates from the length of the text.
- *The limits on the length of a rule.* Tests keep the text of some rules short, because it is sent with
  every part. Three of them had less room left than the 15 characters of the mark. The limits stay as
  they are for the rule's own text, and the mark of the engine isn't counted.
- *The agent excuses a real fault.* It could always do that by not listing the place, and then nobody saw
  it. Now the place and the reason are written down. So far they are only in the closing report of the
  command line and in the file of the failure report. The app has no screen for this list. One belongs
  there before the operator can check these statements without a file.
- *The mark makes the agent list fewer places.* The instruction says to keep listing them. Only a
  measurement with the real agent can show whether it does, above all for the rules on dangers. There
  the engine still holds every listed place, with or without a statement.

## 6. Rules with such a way

385 rules have 489 ways that are always wrong. Under 156 of them every listed place stays. None of the
others can reach critical today.

**Every listed place stays, because of the security mark (130):**
AI-APP-DELETED-CONTENT-LEAVES-INDEX-1, AI-APP-ENDPOINT-CALLER-CHECK-1,
AI-APP-MODEL-OUTPUT-CHECKED-1, AI-APP-MODEL-USE-BOUNDED-1, AI-APP-NO-BROWSER-PROVIDER-CALLS-1,
AI-APP-NO-DANGEROUS-SETTINGS-1, AI-APP-OUTSIDE-TEXT-IS-DATA-1, AI-APP-PROMPT-DATA-MINIMAL-1,
AI-APP-SEARCH-SCOPED-1, AI-APP-THREE-RISKS-APART-1, AI-APP-TOOLS-ACT-AS-USER-1,
AI-APP-TOOLS-ASK-FIRST-1, ARCH-API-DTOS-1, ARCH-BOUNDARY-VALIDATION-1, ARCH-CACHE-SCOPE-1,
ARCH-FETCH-THEN-AUTHORIZE-1, ARCH-HOT-READ-CACHE-1, ARCH-IAC-1, ARCH-MESSAGE-RECIPIENT-FIXED-1,
ARCH-MIDDLEWARE-FIRST-1, ARCH-NO-LEAKY-ERROR-DETAILS-1, ARCH-NO-PAN-STORAGE-1,
ARCH-NO-SECRETS-IN-URL-1, ARCH-NO-STORE-SENSITIVE-RESPONSES-1, ARCH-NO-TEST-BRANCH-1,
ARCH-OUTBOUND-ADDRESS-CHECKED-1, ARCH-PATH-STAYS-IN-FOLDER-1, ARCH-PAYMENT-MATCHES-ORDER-1,
ARCH-PRIVILEGED-FIELD-WRITE-1, ARCH-REFUND-AUTHORIZATION-1, ARCH-REQUEST-DATA-ISOLATION-1,
ARCH-RESPONSE-FIELD-PROJECTION-1, ARCH-SERVER-AUTHZ-1, ARCH-SERVER-COMPUTED-AMOUNT-1,
ARCH-SERVER-ENFORCED-RULES-1, ARCH-STATUS-TRANSITION-1, ARCH-TOKEN-REFRESH-ROTATION-1,
ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1, CICD-LEAST-PRIVILEGE-TOKEN-1, CICD-NO-SECRET-LOGGING-1,
CICD-NO-SECRETS-ON-FORK-PR-1, CICD-PIN-THIRD-PARTY-ACTIONS-1, CICD-PRIVILEGED-DEPLOY-GATE-1,
CICD-SECRETS-VIA-SECRETS-STORE-1, CSHARP-ASPNETCORE-AUTHORIZE-ATTRIBUTE-1,
CSHARP-ASPNETCORE-CORS-EXPLICIT-1, CSHARP-EFCORE-PARAMETERIZED-LINQ-1,
CSHARP-NO-HARDCODED-SECRETS-1, CSHARP-SQL-PARAMETERIZED-1, FIREBASE-ADMIN-CLAIMS-1,
FIREBASE-ADMIN-SDK-CLIENT-1, FIREBASE-FUNCTIONS-AUTH-1, FIREBASE-RTDB-RULES-OPEN-1,
FIREBASE-RULES-AUTH-ONLY-1, FIREBASE-RULES-FIELD-VALIDATION-1, FIREBASE-RULES-OPEN-1,
FIREBASE-RULES-OWNERSHIP-1, FIREBASE-RULES-RECURSIVE-WILDCARD-1, FIREBASE-RULES-TEST-MODE-1,
FIREBASE-STORAGE-RULES-OPEN-1, GO-GORM-PARAMETERIZED-QUERIES-1, GO-GRPC-INTERCEPTORS-AUTH-LOGGING-1,
GO-SQL-PARAMETERIZED-1, IAC-TERRAFORM-DATABASE-EXPOSURE-1, IAC-TERRAFORM-ENCRYPTION-AT-REST-1,
IAC-TERRAFORM-NETWORK-EXPOSURE-1, IAC-TERRAFORM-PUBLIC-BUCKET-1, IAC-TERRAFORM-REMOTE-STATE-1,
IAC-TERRAFORM-WILDCARD-IAM-POLICY-1, JAVA-NO-HARDCODED-SECRETS-1, JAVA-SPRING-METHOD-SECURITY-1,
JAVA-SQL-PARAMETERIZED-1, JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1,
JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1, JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1,
JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1, JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1,
JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1, JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1,
PYTHON-DJANGO-CSRF-AUTH-1, PYTHON-FASTAPI-AUTH-DEPENDENCY-1, PYTHON-FASTAPI-PYDANTIC-MODELS-1,
PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1, RUBY-RAILS-CSRF-1, RUBY-RAILS-NO-SECRETS-IN-CODE-1,
RUBY-RAILS-NO-STRING-SQL-1, SEC-NO-AI-REVIEWER-INSTRUCTIONS-1, SEC-NO-COMMAND-INJECTION-1,
SEC-NO-DISABLED-TLS-1, SEC-NO-END-OF-LIFE-RUNTIME-1, SEC-NO-HARDCODED-SECRETS-1,
SEC-NO-KNOWN-VULNERABLE-RUNTIME-1, SEC-NO-PRIVATE-KEY-1, SEC-NO-RAW-SQL-CONCAT-1,
SEC-NO-SECRET-FILE-1, SEC-NO-SENSITIVE-DATA-IN-LOGS-1, SEC-NO-UNSAFE-DESERIALIZATION-1,
SEC-NO-VENDOR-TOKEN-1, SEC-SECRET-COMPARED-SAFELY-1, SEC-SIGNIN-RETURN-ADDRESS-EXACT-1,
SQL-PRIVILEGED-WRITE-AUDIT-1, SQL-SOFT-DELETE-PARTIAL-INDEX-1, SUPABASE-AUTH-ANON-SIGNIN-1,
SUPABASE-AUTH-EDGE-JWT-1, SUPABASE-AUTH-EMAIL-CONFIRMATION-1, SUPABASE-AUTH-GETSESSION-SERVER-1,
SUPABASE-AUTH-MFA-PRIVILEGED-1, SUPABASE-AUTH-PASSWORD-POLICY-1,
SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1, SUPABASE-AUTH-SESSION-LIFETIME-1,
SUPABASE-AUTH-USERS-EXPOSED-1, SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1,
SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1, SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1,
SUPABASE-FUNC-SEARCH-PATH-1, SUPABASE-KEY-SERVICE-ROLE-CLIENT-1, SUPABASE-REALTIME-AUTHORIZATION-1,
SUPABASE-REALTIME-CHANNEL-SCOPE-1, SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1,
SUPABASE-REALTIME-PRESENCE-IDENTITY-1, SUPABASE-RLS-ENABLED-1, SUPABASE-RLS-PERMISSIVE-TRUE-1,
SUPABASE-RLS-USER-METADATA-1, SUPABASE-RLS-VIEW-INVOKER-1, SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1,
SUPABASE-STORAGE-KEY-SANITIZATION-1, SUPABASE-STORAGE-OBJECT-POLICY-1,
SUPABASE-STORAGE-SIGNED-URL-1, SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1, UI-AUTH-TOKEN-STORAGE-1

**Every listed place stays, because the text speaks of an attacker (3):**
ARCH-WEBHOOK-EVENT-DEDUP-1, RUBY-AVOID-EVAL-SEND-1, RUBY-RAILS-STRONG-PARAMS-1

**Every listed place stays, because the lowest severity is high (1):**
SQL-FK-CASCADE-FINANCIAL-1

**Every listed place stays, because a fault deletes data or takes money twice (10):**
ARCH-ATOMIC-UPDATE-1, ARCH-CANCEL-ABANDONED-WORK-1, ARCH-DESTRUCTIVE-MIGRATION-1,
ARCH-EXTERNAL-EFFECT-RECORDED-1, ARCH-IDEMPOTENCY-KEYS-1, ARCH-INSTANCE-STATE-1, ARCH-JOB-SAFE-RERUN-1,
IAC-TERRAFORM-DELETION-PROTECTION-1, PROC-CI-MIGRATION-HYGIENE-1, UI-DOUBLE-SUBMIT-1

**Every listed place stays, because somebody outside can take the server down (12):**
ARCH-BOUNDED-LIST-READS-1, ARCH-BOUNDED-WORK-1, ARCH-DB-CONNECTION-REUSE-1, ARCH-NO-BLOCKING-IN-ASYNC-1,
ARCH-REQUEST-LIMITS-1, ARCH-RESOURCE-LIFECYCLE-1, GO-GRPC-STREAMING-CLEANUP-1,
GO-WEB-HANDLER-TIMEOUTS-1, JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1, PYTHON-NO-BLOCKING-IO-ASYNC-1,
RUST-AXUM-TIMEOUT-LIMITS-1, RUST-TOKIO-BOUNDED-CHANNELS-1

**A statement counts (229):**
AGENTIC-NO-TEST-TAMPER-1, AI-APP-ANSWER-FITS-APP-DATA-1, AI-APP-FAILURE-HANDLED-1,
AI-APP-ONE-EMBEDDING-MODEL-1, AI-APP-PRIVACY-NOTICE-NAMES-AI-1, ARCH-APP-DATABASE-AGREE-1,
ARCH-APP-SERVER-AGREE-1, ARCH-CACHE-REFRESH-1, ARCH-CONFIG-CHECKED-AT-START-1,
ARCH-CURRENCY-CONSISTENCY-1, ARCH-DEAD-CODE-1, ARCH-DEPENDENCY-VERSIONS-FIXED-1, ARCH-ERROR-REPORTING-1,
ARCH-EXACT-DECIMALS-1, ARCH-EXPAND-CONTRACT-1, ARCH-EXTERNAL-SERVICE-ONE-PLACE-1,
ARCH-FAILED-CALL-HANDLED-1, ARCH-FILTER-IN-DATABASE-1, ARCH-GENERATED-CODE-1, ARCH-GRACEFUL-SHUTDOWN-1,
ARCH-LOAD-IN-STEPS-1, ARCH-MAIN-PATH-COMPLETE-1, ARCH-MESSAGE-BOTH-ENDS-1, ARCH-MISSING-VALUE-1,
ARCH-MULTI-WRITE-ATOMIC-1, ARCH-NAMING-ONE-CONCEPT-1, ARCH-NO-CROSS-BOUNDARY-IMPORTS-1,
ARCH-NO-IMPORT-CYCLES-1, ARCH-NO-SURPRISE-MUTATION-1, ARCH-OBSERVABILITY-CORRELATION-ID-1,
ARCH-OBSERVABILITY-LOG-CONSISTENCY-1, ARCH-OBSERVABILITY-LOG-LEVELS-1,
ARCH-OBSERVABILITY-SILENT-FAILURE-1, ARCH-ONE-IMPORT-PATH-1, ARCH-OPTIONAL-SERVICE-FAILURE-1,
ARCH-OUTBOUND-TIMEOUT-1, ARCH-PARALLEL-INDEPENDENT-1, ARCH-PAYMENT-RECONCILIATION-1,
ARCH-READ-NEEDED-COLUMNS-1, ARCH-REPO-PER-AGGREGATE-1, ARCH-REPO-RETURNS-DOMAIN-1, ARCH-RETRY-BOUNDED-1,
ARCH-SERVICE-DI-1, ARCH-SHARED-CONSTANT-1, ARCH-SINGLE-SOURCE-LOGIC-1, ARCH-SLOW-WORK-OUT-OF-REQUEST-1,
ARCH-STRICT-LAYERING-1, ARCH-STRUCTURED-ERRORS-1, ARCH-TRIGGER-ENV-1, ARCH-TRUNK-SYNC-1,
ARCH-TYPED-PATH-PARAMS-1, ARCH-TYPES-SAY-WHAT-1, ARCH-UTC-TIMESTAMPS-1, ARCH-WORKFLOW-ONE-PATH-1,
CSHARP-ASPNETCORE-ASYNC-ACTIONS-1, CSHARP-ASPNETCORE-MIDDLEWARE-ORDERING-1,
CSHARP-ASPNETCORE-MODEL-VALIDATION-1, CSHARP-ASPNETCORE-OPTIONS-PATTERN-1,
CSHARP-ASPNETCORE-THIN-CONTROLLERS-1, CSHARP-DEPENDENCY-INJECTION-CONSTRUCTOR-1,
CSHARP-EFCORE-ASNOTRACKING-1, CSHARP-EFCORE-DBCONTEXT-SCOPED-1, CSHARP-EFCORE-EXPLICIT-TRANSACTIONS-1,
CSHARP-EFCORE-MIGRATIONS-CHECKED-IN-1, CSHARP-EFCORE-NO-LAZY-LOADING-1, CSHARP-EFCORE-NO-NPLUS1-1,
CSHARP-IDISPOSABLE-USING-1, CSHARP-NO-SWALLOWED-EXCEPTIONS-1, CSHARP-NULLABLE-REFERENCE-TYPES-1,
CSHARP-TESTING-AAA-STRUCTURE-1, CSHARP-TESTING-DETERMINISTIC-NO-FLAKY-1,
CSHARP-TESTING-INTEGRATION-WEBAPPLICATIONFACTORY-1, CSHARP-TESTING-NAMING-METHOD-SCENARIO-RESULT-1,
CSHARP-TESTING-XUNIT-CONSTRUCTOR-ISOLATION-1, FIREBASE-APP-CHECK-1, FIREBASE-RULES-TESTS-1,
GO-CONTEXT-PROPAGATION-1, GO-ERRORS-MUST-BE-CHECKED-1, GO-GORM-CONTEXT-QUERIES-1,
GO-GORM-MIGRATIONS-MANAGED-1, GO-GORM-NO-N-PLUS-ONE-1, GO-GORM-TRANSACTIONS-MULTI-WRITE-1,
GO-GRPC-CONTEXT-DEADLINES-1, GO-GRPC-STATUS-CODES-CORRECT-1, GO-HANDLER-SERVICE-REPOSITORY-1,
GO-LOGGING-STRUCTURED-1, GO-NO-GOROUTINE-GLOBALS-1, GO-PACKAGE-BOUNDARIES-CLEAR-1,
GO-TESTING-DETERMINISTIC-NO-TIME-SLEEP-1, GO-TESTING-HELPER-T-HELPER-1,
GO-TESTING-INTEGRATION-BUILD-TAGS-1, GO-WEB-GRACEFUL-SHUTDOWN-1, GO-WEB-MIDDLEWARE-CROSS-CUTTING-1,
GO-WEB-REQUEST-BINDING-VALIDATION-1, GO-WEB-STRUCTURED-ERROR-RESPONSES-1,
IAC-TERRAFORM-ACCESS-LOGGING-1, JAVA-EXCEPTION-HANDLING-1, JAVA-IMMUTABILITY-FINAL-1,
JAVA-LOGGING-STRUCTURED-1, JAVA-OPTIONAL-OVER-NULL-1, JAVA-RESOURCE-MANAGEMENT-1,
JAVA-SMALL-INTERFACES-1, JAVA-SPRING-CONSTRUCTOR-INJECTION-1, JAVA-SPRING-DTO-BOUNDARY-1,
JAVA-SPRING-LAYERED-ARCHITECTURE-1, JAVA-SPRING-NO-NPLUS1-FETCH-JOIN-1, JAVA-SPRING-THIN-CONTROLLERS-1,
JAVA-SPRING-TRANSACTIONAL-SERVICE-LAYER-1, JAVA-TESTING-DETERMINISTIC-1,
JAVA-TESTING-UNIT-TEST-LOCATION-1, JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1,
JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1, JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1,
JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1, JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1,
JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1, JAVASCRIPT-ASYNC-REJECTION-HANDLED-1,
JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1, JAVASCRIPT-NEXT-DUAL-API-1, JAVASCRIPT-NO-VAR-1,
JAVASCRIPT-REACT-EFFECT-CLEANUP-1, JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1,
JAVASCRIPT-REACT-RULES-OF-HOOKS-1, JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1,
JAVASCRIPT-REDUX-NO-STATE-MUTATION-1, JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1,
JAVASCRIPT-STRICT-EQUALITY-1, JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1,
JAVASCRIPT-TYPESCRIPT-NO-EXPLICIT-ANY-1, JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1,
JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1, JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1,
JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1, JAVASCRIPT-VUE-NO-DIRECT-DOM-1,
JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1, JAVASCRIPT-VUE-SCOPED-STYLES-1, ORCH-BUDGET-MONITOR-1,
ORCH-CONFLICTING-ROBUSTNESS-1, ORCH-CONFORMANCE-1, ORCH-CONTEXT-OVERRIDE-1, ORCH-ENV-GATED-QUALITY-1,
ORCH-NEW-PATH-TESTS-1, ORCH-NOVELTY-1, ORCH-ONE-WAY-DOOR-1, ORCH-PRECISION-RECALL-1, ORCH-PREREVIEW-1,
ORCH-TIERED-ESCALATION-1, PROC-HIDE-DEAD-END-1, PROC-MIGRATION-ROLE-GRANTS-1, PROC-REGRESSION-TEST-1,
PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1, PYTHON-EXPLICIT-IMPORTS-1, PYTHON-FASTAPI-DI-SESSION-1,
PYTHON-FLASK-ERROR-HANDLERS-1, PYTHON-NO-BARE-EXCEPT-1, PYTHON-TESTING-FILE-NAMING-1,
PYTHON-TESTING-FIXTURES-CONFTEST-1, PYTHON-TESTING-MOCK-BOUNDARIES-1, RUBY-RAILS-BACKGROUND-JOBS-1,
RUBY-RAILS-EAGER-LOAD-1, RUBY-RAILS-MODEL-VALIDATIONS-1, RUBY-RAILS-SCOPES-1,
RUBY-RAILS-SKINNY-CONTROLLERS-1, RUBY-TESTING-DESCRIBE-NAMING-1, RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1,
RUBY-TESTING-FACTORIES-OVER-FIXTURES-1, RUBY-TESTING-MOCK-AT-BOUNDARY-1, RUST-AXUM-MIDDLEWARE-TOWER-1,
RUST-AXUM-STATE-SHARED-DEPS-1, RUST-DIOXUS-12, RUST-DIOXUS-13, RUST-DIOXUS-3, RUST-DIOXUS-4,
RUST-DIOXUS-5, RUST-DIOXUS-6, RUST-DIOXUS-8, RUST-DOMAIN-6, RUST-ENTITIES-1, RUST-ENTITIES-10,
RUST-ENTITIES-4, RUST-ENTITIES-6, RUST-ENTITIES-7, RUST-NO-UNWRAP-1,
RUST-SQLX-COMPILE-CHECKED-QUERIES-1, RUST-SQLX-TRANSACTIONS-MULTI-WRITE-1, RUST-TESTING-4,
RUST-TESTING-6, RUST-TESTING-7, RUST-TOKIO-CANCELLATION-SAFE-SELECTS-1,
RUST-TOKIO-NO-BLOCKING-IN-ASYNC-1, RUST-TOKIO-NO-STD-MUTEX-ACROSS-AWAIT-1,
RUST-TOKIO-STRUCTURED-CONCURRENCY-JOINSET-1, SPIRIT-DOC-DECISIONS-1, SPIRIT-FILE-SIZE-1,
SPIRIT-OPTIMIZE-1, SQL-DB-INDEX-1, SQL-DB-INDEX-2, SQL-DB-NPLUSONE-1, SQL-ENUM-TEXT-CONSTRAINT-1,
SQL-INVARIANTS-CONSTRAINTS-1, SQL-NO-DEMO-DATA-IN-MIGRATIONS-1, SQL-TIMESTAMPTZ-1,
STYLE-NEEDLESS-COMPLEXITY-1, STYLE-SMALL-UNITS-1, SUPABASE-RLS-INITPLAN-1, SUPABASE-RLS-NO-POLICY-1,
TESTING-ARRANGE-ACT-ASSERT-1, TESTING-AS-DOCUMENTATION-1, TESTING-BEHAVIOR-NOT-IMPLEMENTATION-1,
TESTING-DETERMINISTIC-1, TESTING-DOC-EXAMPLES-RUN-1, TESTING-FAILED-CHECK-SHOWS-VALUES-1,
TESTING-FAST-UNIT-TESTS-1, TESTING-FILES-FOUND-1, TESTING-MEANINGFUL-ASSERTION-1, TESTING-PYRAMID-1,
UI-CONSENT-GATED-1, UI-DOWNLOAD-NEEDED-CODE-1, UI-ERROR-BOUNDARY-1, UI-OPTIMISTIC-UNDO-1,
UI-PUBLIC-PAGES-IN-HTML-1, UI-REACT-HOOKS-LINT-1, UI-SHARED-PRIMITIVE-1, UI-SHARED-STATE-1,
UI-SIDE-EFFECTS-1, UI-STABLE-LIST-KEYS-1, UI-STALE-RESPONSE-1, UI-STATE-SHAPE-1, UI-UTC-DATES-1

## 7. Questions for the owner

1. **Is "growing" clear enough in ARCH-FILTER-IN-DATABASE-1?** The text of the right way explains it well
   ("a list that stays small by nature"), and the agent reads that text. The text of the wrong way says
   only "a table that grows with use". Proposed sentence for its end, not made: "A list that stays small
   by nature, such as the shelves of one shop, and rows that are read in batches are not this way."
2. **Should three rules have the security mark?** ARCH-WEBHOOK-EVENT-DEDUP-1, RUBY-AVOID-EVAL-SEND-1 and RUBY-RAILS-STRONG-PARAMS-1
   speak of an attacker and have no mark. This step treats them as if they had it. Other parts of the
   program that ask for the mark don't.

## 8. Rules whose fault does great harm

Under some rules a wrong statement would hide a fault that deletes data, takes money twice or lets somebody
outside take the server down. Their places stay for a person, whatever the agent says. That is how it was
before, so nothing catches less (decided on 2026-12-29).

**A mark, a property or a list.** The lowest severity is a property of the rule file, so each rule that sets
it to high is held without a name in the code. That is one of the rules with an always wrong way. Nothing in
the files marks the others, and their words don't tell them apart, because many rules mention a deletion, a
payment or a slow page somewhere. A new mark in the rule files would be the better place, as the security
mark is. It changes the content of each rule, so each needs a new version, and other work on the same files is
under way. Until then there is a list in the code (`GREAT_HARM`). A test holds that each name in it exists
and has a way that is always wrong.

**How the list came about.** The labels of all 252 rules under which a statement counted were read once, and
the full texts of those that could fit. The list has the rules whose own text says one of these:

- Data is deleted, overwritten or lost at the next start.
- A charge, credit, an order or a booking goes through twice.
- Requests from outside use up the memory, the connections or the only thread, or end the process.

ARCH-WEBHOOK-EVENT-DEDUP-1 is held by its text already and is in the list so that a new wording can't
change that.

**Looked at and left out:**

- ARCH-MULTI-WRITE-ATOMIC-1, ARCH-PAYMENT-RECONCILIATION-1, ARCH-CURRENCY-CONSISTENCY-1,
  ARCH-EXACT-DECIMALS-1, ARCH-RETRY-BOUNDED-1, ARCH-WORKFLOW-ONE-PATH-1, SQL-INVARIANTS-CONSTRAINTS-1 and
  ARCH-TYPES-SAY-WHAT-1: a fault can cost money or leave wrong records, but by the text it neither deletes
  data nor takes money twice.
- JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1, GO-GRPC-CONTEXT-DEADLINES-1,
  CSHARP-ASPNETCORE-ASYNC-ACTIONS-1 and RUST-TOKIO-NO-BLOCKING-IN-ASYNC-1: a fault can stop a server, but
  their texts don't say that somebody outside brings it about.

**For the owner:** should these twelve be held, too? And should the list become a mark in the rule files?

**The second review on this:**

- Hold RUST-TOKIO-NO-BLOCKING-IN-ASYNC-1. Its fault is the one of ARCH-NO-BLOCKING-IN-ASYNC-1 and
  PYTHON-NO-BLOCKING-IO-ASYNC-1, which are held.
- Hold ARCH-CURRENCY-CONSISTENCY-1. By its own text a customer who should pay 500 yen is charged 50,000.
- Hold ARCH-STRUCTURED-ERRORS-1 and PYTHON-NO-BARE-EXCEPT-1 as well. Both call a fault high when a payment, an
  order or what a customer entered is lost for good.
- Turn the list into a mark in the rule files once the other work on them is done. A new rule is easily
  forgotten in a list that stands somewhere else.

## 9. Known limits

- **A rescan can tell another story than the inspection before it.** Nobody uses the right way, one place uses the
  exception, and three places are listed as wrong and all called correct. The inspection has a low row for
  the exception. A rescan in which no file changed takes that row away and says that the code follows the
  exception, because the saved record doesn't have the places that were called correct. In the reviewer's
  tests only such low rows about a difference in style went, 4 times in about 400 answers. No fault went.
  The repair needs a new field in the saved record, and the code of the rescan is being rebuilt elsewhere at
  the moment. So it waits.
- **A number that is too low.** When the agent counts something and too little, the numbers stay as it wrote them.
  Every listed place has its row or is told of in the row for the whole app. Only the shares of the ways
  can be a little off.

## 10. A count of nothing

The agent gives a number and up to ten places for each way. When all numbers of a rule are 0, the convention step
passes over the rule. Places that were listed under a wrong way went with it, and nobody heard of them. This
is older than the statements of section 4.

Now the listed places count, each once, when all parts together count 0 for the rule and at least one place is
listed under a way that is always wrong (`run/listed_places.rs`). The report is then the one of an agent that counts
what it lists. When only accepted ways are listed, the rule is passed over as before: there is no fault to
report, and nothing says which way the app follows.

A 0 can also be meant: the agent lists places that it looked at and writes 0 because none is wrong. They now get
rows that wait for a person. That is the safe side, and nobody has measured how often it happens. The next real
run should show it.
