# Owner's table, corpus review 2027-Q1

Made by `owner_table.py` from the records, the lists of corrections, `marks.toml` and
`owner_notes.toml`. Do not edit it by hand. Nothing here has changed a rule on feat.

All 456 of 456 rules are reviewed: 113 current, 275 out of date in some
part and 68 that no page settles. 235 are corrected on a branch.
The facts are in `FACTS.md`: 130 where correct code is no longer reported, 28 where a real problem is reported that was missed, 124 where nothing changes in what is reported.

## Questions to settle first

Each one is a choice about what we recommend, not a mistake of fact. The first ones touch every
small JavaScript or TypeScript app on Supabase.

**1. Is it a defect when a sign-in library keeps its session where browser code can read it?** (UI-AUTH-TOKEN-STORAGE-1)

Today it is, always. Supabase's own library keeps the session in local storage by default and its guide for server rendering says that HttpOnly cookies are not necessary, because the browser needs the refresh token. So every ordinary Supabase app with a sign-in gets a defect for the setup its supplier documents. MSAL.js does the same with sessionStorage. OWASP still advises against it, because a script that gets into the page can read the session.

Recommended: no, not as a defect. Hold the default store of a known sign-in library for review at a lower severity, name the risk and say what limits it. A token that the app itself writes to browser storage stays a defect. A token held only in memory conforms. A security check then reports less, so this needs your yes.

**2. Does a person approve a production deploy, or do automated checks decide alone?** (ORCH-ENV-GATED-QUALITY-1 and CICD-PRIVILEGED-DEPLOY-GATE-1)

One rule calls a manual approval a bottleneck to avoid. The other calls its absence a defect. A client who follows one breaks the other. GitHub offers required reviewers in private repositories only on some paid plans, so a client can also be unable to follow the second.

Recommended: both, each in its place. Automated checks decide every step before production. A person approves the step into production. The first rule loses its words against approval for that last step, the second accepts another approval step where the plan has no required reviewers.

**3. Where does an access check belong: in middleware or after the record is loaded?** (ARCH-MIDDLEWARE-FIRST-1 and ARCH-FETCH-THEN-AUTHORIZE-1)

The first rule wants every shared concern in middleware, access gates included. The second wants the check after the record is loaded. Microsoft's page on resource-based authorization says that a check before loading is not enough when the answer depends on the record.

Recommended: split by what the check needs. Signed in and role go in middleware. Access to one record is checked after loading. The second rule also accepts a plain check in the handler and stops asking for a special authorized type.

**4. Is a database call in a handler always a defect?** (ARCH-HANDLER-NO-DB-1 and ARCH-STRICT-LAYERING-1)

The first rule says yes, always. The second accepts vertical slices, where the handler side owns its queries. Microsoft's architecture guide allows a data context in a controller for simple services.

Recommended: no. The first rule applies only where the project chose layers. In a project with vertical slices or a small service it is not reported. This changes what is reported.

**5. Is refresh token rotation the only right design?** (ARCH-TOKEN-REFRESH-ROTATION-1)

The rule reports every refresh token that does not rotate. The current standard, RFC 9700, asks for that only from apps in a browser or on a phone and accepts a token bound to the client as an equal way. A server that keeps the token needs neither. Supabase rotates by default, so its apps are not affected. The rule also cites CWE-613, which its publisher no longer allows for findings.

Recommended: no. Report it only for a browser or phone app that has neither rotation nor a bound token. Cite CWE-1463 and CWE-1464. A security check then reports less, so this needs your yes.

## Choices that touch a small JavaScript or TypeScript app on Supabase (41)

| Rule | Question | Recommended | Why |
|---|---|---|---|
| JAVASCRIPT-NEXT-DUAL-API-1 | Change `kind` to `decision`? | Yes. | Next.js asks for no helper. This is our own convention. |
| JAVASCRIPT-TESTING-NAMING-1 | Report only what the two lint rules check (unique and valid titles)? | Yes, the rest as advice. | No page asks for present tense or for leaving out "should". The Vitest guide uses such a title itself. |
| JAVASCRIPT-TESTING-AAA-STRUCTURE-1 | Change `kind` to `decision`? | Yes, and cite the pytest page. | Neither cited page names Arrange, Act, Assert. The Python rule on the same subject is a decision already. |
| SUPABASE-AUTH-REDIRECT-ALLOWLIST-1 | Is `https://*-<team-slug>.vercel.app/**` or `https://**--<site>.netlify.app/**` a high finding? | Hold a pattern that contains the team or site name for confirmation ("for previews, not for production"). Keep high for a bare `*` and for a whole shared domain. Most urgent of this list. | Supabase prints both patterns in its own guide (https://supabase.com/docs/guides/auth/redirect-urls), so a client who followed it gets a high finding today. It stays a choice because it makes a security rule catch less. |
| SUPABASE-RLS-NO-POLICY-1 | Is a table that is locked for everyone a finding? | Low, held for confirmation, silent when a server client uses the table. | Supabase rates its lint INFO, and a table used only by the server is correct this way. |
| SUPABASE-AUTH-PASSWORD-POLICY-1 | Which minimum length, and is a missing character mix a finding? | Keep 8 as the floor for now, drop the finding for a missing character mix and advise 15 where no second factor is required. | Supabase says 8 or more. The OWASP and NIST guidance named in the review asks for 15 without a second factor and no character rules. The settings reference does not list `minimum_password_length` or `password_requirements`. |
| UI-IMAGE-COMPONENT-1 | Is the framework's own image component (such as next/image) as good as a component of the project's own? | Yes, accept it as equal. Keep advising against a plain img element. | The Next.js page the rule cites tells developers to use its component. The second look thought that only a mix is reported. The rule is `architectural`, so the finder is given the default text only and every direct use counts as a fault. |
| SPIRIT-OPTIMIZE-1 | Is it a fault to measure first and tune afterwards? | No. Change the kind from defect to decision. | Microsoft's guidance says to measure first. The cited CWE entries describe concrete wasteful patterns and no duty to optimize from the first day. |
| SQL-DB-INDEX-1 | May a team leave out a foreign-key index and give a reason? | Yes, when the reason is written in the migration. | PostgreSQL calls the index "often a good idea" and says it is "not always needed". |
| SUPABASE-AUTH-USERS-EXPOSED-1 | Confirmed. The lint page recommends as its second fix a view over auth.users with security_invoker on, row level security on auth.users and a grant to authenticated. The rule calls exactly that a critical defect. | Yes: accept the publisher's own second fix. The text is a fact, but an always-on security check then reports less, so the owner decides. |  |
| SUPABASE-AUTH-SESSION-LIFETIME-1 | Does the high floor cover a long `jwt_expiry`? | Hold a long expiry for confirmation, high only for rotation switched off. | The rule says the expiry is only held, but its fault text and its floor cover both. |
| SUPABASE-FUNC-SEARCH-PATH-1, SUPABASE-EXPOSURE-MATVIEW-1, SUPABASE-AUTH-ANON-SIGNIN-1, SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1, SUPABASE-STORAGE-PUBLIC-BUCKET-1, SUPABASE-STORAGE-KEY-SANITIZATION-1 | Severity floors above the publisher's level: SUPABASE-FUNC-SEARCH-PATH-1, SUPABASE-EXPOSURE-MATVIEW-1 (both WARN at Supabase, high here), SUPABASE-AUTH-ANON-SIGNIN-1 (INFO, high here), SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1, SUPABASE-STORAGE-PUBLIC-BUCKET-1, SUPABASE-STORAGE-KEY-SANITIZATION-1 | Medium floor for all but SUPABASE-FUNC-SEARCH-PATH-1. | A missing bucket limit still has the project wide limit behind it, an avatar bucket is meant to be public, and a repeated file name is refused by default. |
| SUPABASE-RLS-POLICY-DISABLED-1, SUPABASE-RLS-DISABLED-NOT-RESTORED-1 | SUPABASE-RLS-POLICY-DISABLED-1 and SUPABASE-RLS-DISABLED-NOT-RESTORED-1: critical everywhere? | Critical in a schema the API exposes, medium elsewhere. | The API does not reach other schemas. |
| SUPABASE-RLS-ENABLED-1 | Critical when the migrations revoke every grant of `anon` and `authenticated`? | Hold it for confirmation at medium in that case. | Without a grant the API cannot read the table. It stays a choice because an always-on check would catch less. |
| SUPABASE-RLS-PERMISSIVE-TRUE-1 | Report `1 = 1` as well? | Yes, as a new part of the check. | Supabase lint 0024 reports it. |
| SUPABASE-STORAGE-KEY-SANITIZATION-1 | Keep CWE-22 (path traversal)? | Remove it here and keep it for files written to a disk. | No Supabase page describes `../` in an object key as traversal. The text no longer claims it. |
| JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 | Give the second violating option a lower severity, and keep CWE-200? | Lower it. Keep the number until a better one is agreed. | The rule itself says that nothing is exposed in that case. |
| UI-REACT-HOOKS-LINT-1 | Say in the report that a flat ESLint configuration was not assessed? | Yes. | The check cannot read a computed configuration and stays silent, which looks like a pass. It is a new line in the client's report. |
| ARCH-ONE-IMPORT-PATH-1 | Name the cost of barrel files? | Yes, prefer the defining file unless the barrel is the public entry of a package. | Vite's page on performance advises against them. The rule picks one of two good ways. |
| JAVASCRIPT-TESTING-INTEGRATION-LOCATION-1, JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1, STYLE-NEEDLESS-COMPLEXITY-1, JAVASCRIPT-ANGULAR-SMART-PRESENTATIONAL-PATTERN-1 | Do JAVASCRIPT-TESTING-INTEGRATION-LOCATION-1, JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1, STYLE-NEEDLESS-COMPLEXITY-1 (optional props) and JAVASCRIPT-ANGULAR-SMART-PRESENTATIONAL-PATTERN-1 stay, although no publisher asks for them? | Yes. | They are sound advice, and the text now says that they are our own. |
| general | Is the schema `public` always exposed, even when `api.schemas` leaves it out? | Follow the setting. | Our check adds `public` in every case. A project that removed it gets critical findings for tables the API does not serve. Same reason as above for a choice. |
| general | Read every `.jsonc` file? | No, only `config.jsonc` in a `supabase` folder, as built. | Every file read is billed. |
| ARCH-NO-LEAKY-ERROR-DETAILS-1 | May a team's own error handler show details when the environment is exactly `development`? | Yes, on the same terms as a framework's page. | The logic is the same, but the sources show a framework's page only, so the fix above stops there. |
| SEC-NO-RAW-SQL-CONCAT-1 | Shall the always-on check let an interpolated string pass when it goes directly into `FromSql`, `FromSqlInterpolated`, `ExecuteSql`, `ExecuteSqlInterpolated`, their Async forms or `SqlQuery`? | Yes for these calls only. Keep the Raw forms and `CommandText`. | Today it reports `FromSql($"... {id}")`, which Microsoft documents as safe because each value becomes a parameter. The corrected text of `CSHARP-SQL-PARAMETERIZED-1` calls it safe, so the check and the text disagree until this is decided. It is a security check that would catch less, so it is not mine to change. |
| SEC-NO-SECRET-FILE-1 | Is every `.pem` file a secret? | No. Count one only when it holds a private key block. | Python's documentation uses `.pem` for bundles of public certificates. It makes an always-on check catch less, so it is the owner's call. |
| SEC-NO-UNSAFE-DESERIALIZATION-1 | Should the write gate stop on FullLoader? | Not now. First let the gate read the PyYAML version, then stop below 5.4. | From one line it cannot know whether the call is dangerous. |
| SEC-NO-UNSAFE-DESERIALIZATION-1 | Should the write gate accept BaseLoader? | Yes. | It builds only strings, lists and maps. Today it is stopped. It makes an always-on check catch less. |
| ARCH-REPO-PER-AGGREGATE-1 | Is a project without repositories faulty? | No. Take `violates` off that option or limit it to projects that follow domain-driven design. | Fowler's page makes the layer worthwhile under conditions only. |
| ARCH-REPO-RETURNS-DOMAIN-1 | Does a plain class that an ORM saves directly count as a domain type? | Yes: "A plain class that an ORM saves without a base class or framework type in it counts as a domain type." | Microsoft's guide does exactly this. Many EF Core projects would be reported otherwise. |
| ARCH-SERVICE-DI-1 | Is a service locator a fault? | Only if Microsoft's guidelines become the cited source. Otherwise take `violates` off. | Fowler calls both ways roughly equivalent. Microsoft says to avoid the locator. |
| ARCH-TYPED-PATH-PARAMS-1 | Are raw strings through the whole application an equal way? | No. Mark that option as a fault. | ARCH-BOUNDARY-VALIDATION-1 already calls the same code a defect. |
| SQL-AUDIT-COLUMNS-1 | Keep three options marked as faults? | No. Take `violates` off the four-column set and the ORM hooks. | The cited page is about event logs, so a report could name no authority. |
| SQL-PRIVILEGED-WRITE-AUDIT-1 | Must the audit record be an append-only table in the same transaction, at a minimum severity of high? | Accept any durable log with actor, action, object and time. Lower the minimum severity. | OWASP, NIST and CWE-778 ask for logging and not for this form of it. |
| SQL-SOFT-DELETE-PARTIAL-INDEX-1 | Keep the minimum severity of high? | Lower it to medium and accept a product that blocks reuse on purpose. | PostgreSQL documents the index and says nothing about soft deletion. |
| TESTING-ARRANGE-ACT-ASSERT-1 | Does the rule cover every kind of test? | Limit it to unit tests and make it `default_with_exceptions`. | Its sources describe a pattern and none calls another order a fault. |
| TESTING-PYRAMID-1 | Is a suite with many integration tests a fault, and is a missing written policy one? | Rename the second option to "Most tests run end to end through the user interface" and take the fault off "No explicit distribution policy". | One option allows an integration-heavy suite while another calls it a fault. No source calls a missing policy a fault. |
| ARCH-UTC-TIMESTAMPS-1 | Is a type that carries its offset (such as DateTimeOffset) as good as a UTC type? | Yes, for a moment that has happened. | Microsoft recommends DateTimeOffset as the default type for a point in time. |
| PROC-HIDE-DEAD-END-1 | Is a disabled control with a reason an equal default? | Yes, and say that the endpoint must still answer 403. | The cited article leans that way. Nobody is reported for it today. |
| PROC-MIGRATION-ROLE-GRANTS-1 | The rule has no source and is marked as policy. It also conflicts with ARCH-EXPAND-CONTRACT-1, which says "Migrations are schema-only", because grants for roles are data. | Keep it as a house rule that is never reported to a client and add an exception for reference data to the other rule. |  |
| PROC-PERMISSION-CONFIG-1 | Is it a defect? | No. Change the kind to decision. | It describes how to sort a support request, which no code shows. It is not inspected today. |
| SPIRIT-DOC-DECISIONS-1 | Must every decision be recorded, "even small"? | Only one "that affects structure, interfaces, dependencies or a shared convention". | Nygard and Microsoft both limit it that way. It is not inspected today. |

## Choices for other stacks and for the build (38)

| Rule | Question | Recommended | Why |
|---|---|---|---|
| PROC-AUTO-MERGE-1 | Should auto-merge be the default for every change with green checks? | Limit the default to dependency updates and keep a human review for code an agent wrote. | The sources speak of dependency updates. It changes a default. |
| ARCH-TRUNK-SYNC-1 | Is a fix made on trunk first or merged back from the release branch? | Make "fix trunk first" the default. | ARCH-TRIGGER-ENV-1 now says main first, as its source does, so the two rules would agree. The review found that Git's own page prefers the other direction (git-scm.com was not reached here), so both are valid. |
| JAVASCRIPT-ANGULAR-REACTIVE-FORMS-1 | Add Signal Forms as a third option? | Yes. | Angular documents it as a third API. The text now names it and does not compare it. |
| JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1 | Does a guard on the parent route, `canActivateChild` or `canMatch` count? | Yes, all three. | Angular documents them. The rule asks for `canActivate` on each route, and the change would report less. |
| JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1 | Which Express page wins? Two of them disagree. | Keep the central handler for the response shape and the logging, and let a handler catch an error it can recover from. | The page on error handling supports the rule. The production page, which the rule cites first, advises the opposite. |
| JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1 | Does a hand-written check conform? The Express page on security shows one. | Yes, when it checks type, length and format and answers 400. | The rule asks for a schema library. This is an always-on security rule and the change would report less, so it is not ours to make. |
| JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1 | Accept `StandardSchemaValidationPipe` (Nest 12) as a second way, and demand `whitelist: true`? | Accept the second way. Keep `whitelist` as advice. | Both are on the page. The first is a second good way, the second a new demand. |
| JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1 | Keep its `kind`? | Keep. | The guide puts it in priority A but names exceptions, which the text now has. |
| JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1 | Change `kind` to `default_with_exceptions` and speak of new code? | Yes. | The style guide puts it in priority B, "strongly recommended". |
| JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1 | Change `kind` to `default_with_exceptions`? | Yes. | Vue itself says: "In cases where you do not want caching, use a method call instead." |
| AI-APP-NO-BROWSER-PROVIDER-CALLS-1 | What is reported for a Gemini client in the browser that may hold a short-lived token? | Grade it "not assessed" when the client is set to the `v1alpha` API and its key comes from the app's own endpoint. | Google documents short-lived tokens for the browser. The change makes a high severity security check report less, so the owner decides. |
| FIREBASE-RULES-OWNERSHIP-1 | Keep high although one Firebase example prints the pattern? | Yes, and say so in the finding. | The incoming document is whatever the caller sends, and two other Firebase examples show the safe form. |
| INTEGRATION-EVENT-WIRING-1 | Is an event that nobody subscribes to a failure? | Keep the failure for a subscription without an emitter and hold the other direction for a person. | Microsoft's guide on event-driven systems says that producers do not know who listens. |
| PROC-PR-CONCURRENCY-1 | Must a pull request carry a section on concurrency? | Make it a `decision` that race detection in CI satisfies too. | No source asks for such a section. The review found that Go advises to run tests with the race detector (go.dev was not reached here). |
| FIREBASE-STORAGE-RULES-OPEN-1 | Owner checks for private files are confirmed. The second half of the rule, that public files sit only under an explicit public folder, is not on either page: both show a public read inside the user folder, such as a profile picture anyone can view, as a recommended pattern. | Question: is the public folder a requirement or our preference? Suggested: keep the finding held as it is and change the last sentence of the directive to "Outside that folder an unconditional read is a deliberate choice that the project states, such as a public profile picture." |  |
| PYTHON-TESTING-FIXTURES-CONFTEST-1 | Is the choice between fixtures and TestCase a defect rule at all? | Change the kind to `decision`. | pytest supports both styles. The wording fix already takes TestCase suites out. |
| PYTHON-TYPE-HINTS-1 | Is a public function without type hints a defect? | Change the kind to `decision` or `default_with_exceptions`. | PEP 484, its first source, keeps hints optional. A changed kind changes the report. |
| CSHARP-TESTING-XUNIT-CONSTRUCTOR-ISOLATION-1 | Mention that the `xunit` v2 package is deprecated in favor of `xunit.v3`? | Yes, as a hint and not as a finding | NuGet marks the package as deprecated. A finding on it would be a new rule. |
| JAVA-SMALL-INTERFACES-1 | Should the option `no-interfaces` be limited to a dependency that crosses an architectural boundary and has or will have a second implementation? | Yes. | The cited PMD check counts public members and says nothing about a class without an interface. One implementation behind a concrete class is ordinary Spring code. Today it is reported. |
| JAVA-SPRING-LAYERED-ARCHITECTURE-1 | How severe is a controller that makes one repository call? | Low. High only when it makes several writes or decides a business rule. | The repository class of Spring Data is transactional, so one call is safe. The text now says so, the severity is unchanged. |
| JAVA-SPRING-METHOD-SECURITY-1 | Should a check that sits only on the controller be a fault just where a job, a listener or another entry point reaches the same service method? | Yes, but decide it on purpose. | URL rules have the same gap and the rule accepts them, so the present text is uneven. The change makes an always-on security rule report less, so it is not built. |
| JAVA-TESTING-UNIT-TEST-LOCATION-1 | Should the kind change from `defect` to `default_with_exceptions`? | Yes. | The text now accepts any package for a test through the public API, so what remains is a convention with exceptions. |
| RUBY-TESTING-DESCRIBE-NAMING-1 | Should the kind change from `defect` to `default_with_exceptions`? | Yes. | The sources call it a guideline and name exceptions. `defect` is stronger than that. |
| CSHARP-ASPNETCORE-MINIMAL-API-VS-CONTROLLERS-1 | Make Minimal APIs the default for new services? | Yes, for new services only | Microsoft recommends them for most new projects. The rule has no default today. |
| CSHARP-EFCORE-NO-LAZY-LOADING-1 | Change the kind from defect to a default with exceptions? | Yes | Microsoft warns of extra round trips and still documents lazy loading as a supported way. |
| GO-GRPC-INTERCEPTORS-AUTH-LOGGING-1 | Should the kind change from `defect` to `default_with_exceptions`? | Yes. | GO-WEB-MIDDLEWARE-CROSS-CUTTING-1 says the same for HTTP and has that kind. |
| GO-PACKAGE-BOUNDARIES-CLEAR-1 | Should the kind change from `defect` to `default_with_exceptions`? | Yes. | The Go module guide starts with a module that has no `internal/` directory. The text now says so, but a rule with a stated exception is no longer a plain defect. |
| RUBY-CONCERNS-JUDICIOUSLY-1 | Should the limits of 3 models and 50 lines stay? | Keep them. | Rails gives no number. The text now calls them its own limits and holds them for model concerns only. |
| RUBY-TESTING-MOCK-AT-BOUNDARY-1 | Should the kind change from `defect` to `default_with_exceptions`? | Yes. | RSpec documents plain doubles as normal use and calls the verifying ones a stricter alternative. |
| RUST-SQLX-MIGRATIONS-CHECKED-IN-1 | Add an equal option: checked-in migrations that run as a step before the deployment? | Yes | sqlx shows migrations on startup and does not call another moment wrong. Microsoft prefers a separate step in several cases. |
| RUST-SQLX-TRANSACTIONS-MULTI-WRITE-1 | Accept a design that documents how it reconciles intermediate states? | Yes | `RUST-SEAORM-INTRA-AGGREGATE-TX-1` accepts that design and this rule reports it. |
| RUST-TESTING-6 | Shall a test lock (a shared mutex or `serial_test`) count as a valid way, as `--test-threads=1` does now? | Yes | Both run the tests that share state one at a time. The Rust Book names only the flag, so this goes one step beyond the source. Our own tests use such a lock. |
| RUST-TOKIO-BOUNDED-CHANNELS-1 | Change the kind from defect to a default with exceptions, and except channels that carry messages from sync code? | Yes | The Tokio tutorial asks for bounded queues. The reference says that a message from sync to async code should use an unbounded channel. |
| RUBY-SMALL-METHODS-1 | Should the limit go from 20 lines to 10, the default of RuboCop? | Keep 20. | RuboCop itself notes that a third of projects reject its check and that the others disagree on the limit. The text now calls 20 its own limit. |
| RUST-DIOXUS-1 | Keep it without a presumed answer? | Yes | No outside source settles it. |
| RUST-ENTITIES-13 | Keep it without a presumed answer? | Yes | The SeaORM pages do not say in which crate an entity lives. |
| RUST-TESTING-4 | Stop counting a second act in one test as a fault? | Yes. Keep one act as advice. | The Rust Book calls the three steps typical and sets no limit. |
| RUST-TESTING-7 | Shall public items that are documented with prose only stay a fault? | Keep it for published libraries and drop it for internal crates | The sources say how doc-tests work, not that every item needs one. |

## Choices about how our own agents work, which wait until the inspection is done (5)

| Rule | Question | Recommended | Why |
|---|---|---|---|
| ORCH-MODEL-TIERING-1 | Should the rule offer "tune the effort setting" as an answer? | Add it as a fourth option. | The cited guide now names it. A new option is a choice. |
| ORCH-PREREVIEW-1 | Is "AI review replaces human review" a fault? | Mark it as one. | The rule's own explanation calls that option unacceptable, yet it is offered as an equal answer. |
| ORCH-TRAINING-CUTOFF-1 | May an agent read the official source before it asks a person? | Yes: read the source first, then ask with the citation. | LLM07:2026 asks for verification against evidence. It changes how the agent works. Only the source was updated here. |
| ORCH-BUDGET-MONITOR-1 | Should step and run time limits be part of the rule? | Add them to the default option. | LLM06:2026 asks for step, recursion, time and per-run cost limits. It adds a demand to a defect rule. Only the source was updated here. |
| ORCH-PRECISION-RECALL-1 | Is a default to precision a fault? | Make the rule `default_with_exceptions` and take the fault off. | The review found that Google's course names no default, it depends on which mistake costs more (developers.google.com was not reached here). |

## New rules to consider

| Rank | What is missing | Recommended |
|---|---|---|
| high | A Supabase function that runs a whole SQL string handed in by its caller is not found today. Supabase rates it ERROR. A test on 2026-12-22 gave 0 findings. | Yes: extend SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 before the first inspection (entry 0). |
| high | Four gaps with a current source and no rule that covers them: Server Actions with no check of the caller, SSRF, model output used without checks and Supabase queues with no access rules. | Yes to all four as new rules (entries 1 to 4). Entries 1 to 3 start held for review. |
| medium | Eight more gaps: tenant limits in embedding search, limits on model calls, secrets in prompts, powers of model tools, file paths, uploads outside Supabase, XML entities and install scripts with the lockfile. | Yes, after the first inspection (entries 5 to 11 and 13). |
| low | Supabase advisor checks with no rule, slow regular expressions, checks that fail open and CWE-1478. | Take four of the Supabase checks. Look at the next two again in Q2. No rule for CWE-1478 (entries 12 and 14 to 16). |

## Rules with no second look

Nobody but the first sweep has opened the pages of these rules. A rule that a correcting session
opened again is not named.

**Not current (47):**

- agentic (5): ORCH-CLEAR-WINNER-1, ORCH-CONFLICTING-ROBUSTNESS-1, ORCH-MODEL-TIERING-1, ORCH-NO-NATURAL-BREAK-1, ORCH-NOVELTY-1
- api-layer (2): ARCH-MIDDLEWARE-FIRST-1, ARCH-TYPED-PATH-PARAMS-1
- ci-cd (2): CICD-PRIVILEGED-DEPLOY-GATE-1, PROC-AUTO-MERGE-1
- firebase (5): FIREBASE-ADMIN-SDK-CLIENT-1, FIREBASE-FUNCTIONS-AUTH-1, FIREBASE-RULES-AUTH-ONLY-1, FIREBASE-RULES-OWNERSHIP-1, FIREBASE-STORAGE-RULES-OPEN-1
- fullstack (1): ARCH-PARALLEL-INDEPENDENT-1
- integration (1): INTEGRATION-EVENT-WIRING-1
- javascript (10): ARCH-ONE-IMPORT-PATH-1, JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1, JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1, JAVASCRIPT-EXPRESS-THIN-CONTROLLERS-1, JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1, JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1, JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1, JAVASCRIPT-TESTING-AAA-STRUCTURE-1, JAVASCRIPT-TESTING-NAMING-1, JAVASCRIPT-VUE-NO-DIRECT-DOM-1
- permissions (2): PROC-MIGRATION-ROLE-GRANTS-1, PROC-PERMISSION-CONFIG-1
- python (2): PYTHON-FLASK-PARAMETERIZED-SQL-1, PYTHON-ORM-EAGER-LOAD-1
- rust (1): RUST-DIOXUS-1
- sql (4): SQL-AUDIT-COLUMNS-1, SQL-FK-CASCADE-FINANCIAL-1, SQL-PRIVILEGED-WRITE-AUDIT-1, SQL-SOFT-DELETE-PARTIAL-INDEX-1
- supabase (7): SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1, SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1, SUPABASE-KEY-SERVICE-ROLE-CLIENT-1, SUPABASE-RLS-NO-POLICY-1, SUPABASE-RLS-POLICY-DISABLED-1, SUPABASE-STORAGE-KEY-SANITIZATION-1, SUPABASE-STORAGE-PUBLIC-BUCKET-1
- universal (5): PROC-CITE-CONVENTION-ID-1, SEC-NO-RAW-SQL-CONCAT-1, SEC-NO-SECRET-FILE-1, SPIRIT-OPTIMIZE-1, SPIRIT-ROBUSTNESS-1

**Current by the first sweep (66):**

- api-layer (5): ARCH-API-VERSIONING-1, ARCH-CURRENCY-CONSISTENCY-1, ARCH-REFUND-AUTHORIZATION-1, ARCH-RESPONSE-FIELD-PROJECTION-1, ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1
- ci-cd (2): CICD-LEAST-PRIVILEGE-TOKEN-1, CICD-NO-SECRET-LOGGING-1
- firebase (8): FIREBASE-ADMIN-CLAIMS-1, FIREBASE-APP-CHECK-1, FIREBASE-RTDB-RULES-OPEN-1, FIREBASE-RULES-FIELD-VALIDATION-1, FIREBASE-RULES-OPEN-1, FIREBASE-RULES-RECURSIVE-WILDCARD-1, FIREBASE-RULES-TEST-MODE-1, FIREBASE-RULES-TESTS-1
- javascript (12): JAVASCRIPT-ANGULAR-LAZY-LOADING-ROUTES-1, JAVASCRIPT-CONST-DEFAULT-1, JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1, JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1, JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1, JAVASCRIPT-NEST-THIN-CONTROLLERS-DELEGATE-1, JAVASCRIPT-REACT-KEYED-LISTS-1, JAVASCRIPT-REDUX-NO-STATE-MUTATION-1, JAVASCRIPT-TYPESCRIPT-NO-EXPLICIT-ANY-1, JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1, JAVASCRIPT-VUE-COMPOSITION-SCRIPT-SETUP-1, JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1
- python (10): PYTHON-DJANGO-SETTINGS-FROM-ENV-1, PYTHON-EXPLICIT-IMPORTS-1, PYTHON-FASTAPI-AUTH-DEPENDENCY-1, PYTHON-FASTAPI-DI-SESSION-1, PYTHON-FLASK-APP-FACTORY-1, PYTHON-NO-BARE-EXCEPT-1, PYTHON-NO-BLOCKING-IO-ASYNC-1, PYTHON-PARAMETERIZED-SQL-1, PYTHON-SETTINGS-FROM-ENV-1, PYTHON-TESTING-AAA-STRUCTURE-1
- sql (6): PROC-CI-MIGRATION-HYGIENE-1, SQL-DB-NPLUSONE-1, SQL-ENUM-TEXT-CONSTRAINT-1, SQL-INVARIANTS-CONSTRAINTS-1, SQL-MONEY-FLOAT-1, SQL-TIMESTAMPTZ-1
- supabase (5): SUPABASE-REALTIME-CHANNEL-SCOPE-1, SUPABASE-REALTIME-PRESENCE-IDENTITY-1, SUPABASE-RLS-INITPLAN-1, SUPABASE-RLS-USER-METADATA-1, SUPABASE-RLS-VIEW-INVOKER-1
- testing (1): TESTING-MEANINGFUL-ASSERTION-1
- universal (17): ARCH-DEAD-CODE-1, ARCH-NAMING-ONE-CONCEPT-1, ARCH-OBSERVABILITY-LOG-CONSISTENCY-1, ARCH-OBSERVABILITY-SILENT-FAILURE-1, ARCH-RESOURCE-LIFECYCLE-1, ARCH-SHARED-CONSTANT-1, ARCH-SINGLE-SOURCE-LOGIC-1, SEC-CSRF-SERVER-RENDERED-FORMS-1, SEC-NO-COMMAND-INJECTION-1, SEC-NO-DISABLED-TLS-1, SEC-NO-HARDCODED-SECRETS-1, SEC-NO-OPEN-REDIRECT-1, SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1, SEC-NO-PRIVATE-KEY-1, SEC-NO-SENSITIVE-DATA-IN-LOGS-1, SEC-NO-WEAK-TOKEN-RANDOMNESS-1, SPIRIT-FILE-SIZE-1

## Every rule that is not current

The number says what a correction does to a report: 1 correct code is no longer reported, 2 a real problem is reported that was missed, 3 nothing changes in what is reported.
A choice has no number until it is answered.

| Rule | Mark | Number | First verdict | Verdict now | Second session | Where it stands |
|---|---|---|---|---|---|---|
| SUPABASE-AUTH-EDGE-JWT-1 | Fact | 1 | SHIFTED | SHIFTED | yes | the settings file corrected, list `supabase`, the rest is open |
| JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-NEXT-DUAL-API-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-TESTING-DETERMINISTIC-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| ARCH-SERVER-AUTHZ-1 | Fact | 1 | UNCERTAIN | SHIFTED | yes | changed by #1679 |
| ARCH-NO-SECRETS-IN-URL-1 | Fact | 1 | UNCERTAIN | SHIFTED | yes | changed by #1679 |
| CICD-PIN-THIRD-PARTY-ACTIONS-1 | Fact | 1 | SHIFTED | SHIFTED | yes | changed by #1679 |
| JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| ARCH-EXACT-DECIMALS-1 | Choice | 1 | UNCERTAIN | SHIFTED | yes | corrected, list `architecture`, waits for the PO |
| SQL-DB-INDEX-1 | Fact | 1 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `architecture`, waits for the PO |
| UI-UTC-DATES-1 | Choice | 1 | UNCERTAIN | SHIFTED | yes | corrected, list `architecture`, waits for the PO |
| UI-QUERY-LIBRARY-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `architecture`, waits for the PO |
| SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 | Fact | 1 | SHIFTED | SHIFTED | no | changed by #1637 |
| SUPABASE-REALTIME-AUTHORIZATION-1 | Fact | 1 | SHIFTED | SHIFTED | yes | changed by #1679 |
| SUPABASE-AUTH-ANON-SIGNIN-1 | Fact | 1 | SHIFTED | SHIFTED | yes | the settings file corrected, list `supabase`, the rest is open |
| SUPABASE-EXPOSURE-SCHEMAS-1 | Fact | 1 | SHIFTED | SHIFTED | only for the settings file | the settings file corrected, list `supabase`, the rest is open |
| JAVASCRIPT-REACT-RULES-OF-HOOKS-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-NO-VAR-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| ARCH-HOT-READ-CACHE-1 | Fact | 1 | SHIFTED | SHIFTED | yes | changed by #1666 |
| ARCH-NO-LEAKY-ERROR-DETAILS-1 | Fact | 1 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `architecture`, waits for the PO |
| ARCH-TOKEN-REFRESH-ROTATION-1 | Fact | 1 | SHIFTED | SHIFTED | yes | not corrected yet |
| ARCH-BOUNDARY-VALIDATION-1 | Choice | 1 | UNCERTAIN | SHIFTED | yes | corrected, list `architecture`, waits for the PO |
| ARCH-IDEMPOTENCY-KEYS-1 | Fact | 1 | UNCERTAIN | SHIFTED | yes | corrected, list `architecture`, waits for the PO |
| TESTING-DETERMINISTIC-1 | Fact | 1 | UNCERTAIN | SHIFTED | yes | corrected, list `python-ci`, approved |
| UI-CONSENT-GATED-1 | Fact | 1 | UNCERTAIN | SHIFTED | yes | not corrected yet |
| ARCH-STRUCTURED-ERRORS-1 | Fact | 1 | UNCERTAIN | SHIFTED | yes | corrected, list `architecture`, waits for the PO |
| ARCH-UTC-TIMESTAMPS-1 | Choice | 1 | UNCERTAIN | UNCERTAIN | yes | corrected, list `architecture`, waits for the PO |
| CICD-SECRETS-VIA-SECRETS-STORE-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-VUE-SCOPED-STYLES-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| PYTHON-DJANGO-CSRF-AUTH-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `python-ci`, approved |
| PYTHON-DJANGO-SELECT-RELATED-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-FASTAPI-PYDANTIC-MODELS-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-FLASK-ERROR-HANDLERS-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-FLASK-REQUEST-VALIDATION-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-TESTING-FILE-NAMING-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-TESTING-MOCK-BOUNDARIES-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-SERVICE-LAYER-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-TESTING-FIXTURES-CONFTEST-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-TESTING-NO-FLAKY-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-TESTING-UNIT-LAYOUT-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-FLASK-PARAMETERIZED-SQL-1 | Fact | 1 | SHIFTED | SHIFTED | no | held back by the PO |
| CSHARP-ASPNETCORE-AUTHORIZE-ATTRIBUTE-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-ASPNETCORE-MIDDLEWARE-ORDERING-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-ASPNETCORE-MODEL-VALIDATION-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-DEPENDENCY-INJECTION-CONSTRUCTOR-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-EFCORE-ASNOTRACKING-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-EFCORE-DBCONTEXT-SCOPED-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-EFCORE-EXPLICIT-TRANSACTIONS-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-IDISPOSABLE-USING-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-NO-HARDCODED-SECRETS-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-NO-SWALLOWED-EXCEPTIONS-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-SQL-PARAMETERIZED-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-TESTING-XUNIT-CONSTRUCTOR-ISOLATION-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| GO-ERRORS-MUST-BE-CHECKED-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-GORM-CONTEXT-QUERIES-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-GRPC-STATUS-CODES-CORRECT-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-NO-GOROUTINE-GLOBALS-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-TESTING-DETERMINISTIC-NO-TIME-SLEEP-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-WEB-MIDDLEWARE-CROSS-CUTTING-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-EXCEPTION-HANDLING-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-IMMUTABILITY-FINAL-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-RESOURCE-MANAGEMENT-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-SPRING-CONSTRUCTOR-INJECTION-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-SPRING-NO-NPLUS1-FETCH-JOIN-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-SPRING-TRANSACTIONAL-SERVICE-LAYER-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-TESTING-DETERMINISTIC-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-TESTING-UNIT-TEST-LOCATION-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-RAILS-CSRF-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-RAILS-NO-STRING-SQL-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-RAILS-STRONG-PARAMS-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-TESTING-DESCRIBE-NAMING-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-TESTING-FACTORIES-OVER-FIXTURES-1 | Choice | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUST-AXUM-MIDDLEWARE-TOWER-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DOMAIN-6 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-ENTITIES-9 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-SQLX-COMPILE-CHECKED-QUERIES-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-TOKIO-NO-STD-MUTEX-ACROSS-AWAIT-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-TOKIO-STRUCTURED-CONCURRENCY-JOINSET-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-ASPNETCORE-OPTIONS-PATTERN-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-EFCORE-NO-LAZY-LOADING-1 | Choice | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-NULLABLE-REFERENCE-TYPES-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-TESTING-AAA-STRUCTURE-1 | Choice | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-TESTING-DETERMINISTIC-NO-FLAKY-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-TESTING-INTEGRATION-WEBAPPLICATIONFACTORY-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| GO-ACCEPT-INTERFACES-RETURN-STRUCTS-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-ERROR-WRAPPING-WITH-FMT-W-1 | Choice | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-GRPC-INTERCEPTORS-AUTH-LOGGING-1 | Fact | 1 | SHIFTED | SHIFTED | by the correcting session | corrected, list `go-java-ruby`, waits for the PO |
| GO-GRPC-STREAMING-CLEANUP-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-PACKAGE-BOUNDARIES-CLEAR-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-TESTING-COLOCATED-TEST-FILES-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-TESTING-HELPER-T-HELPER-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-SPRING-THIN-CONTROLLERS-1 | Choice | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-TESTING-AAA-STRUCTURE-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-TESTING-INTEGRATION-TEST-LOCATION-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-TESTING-MOCK-BOUNDARIES-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-CONCERNS-JUDICIOUSLY-1 | Choice | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-RAILS-EAGER-LOAD-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-RAILS-SKINNY-CONTROLLERS-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-TESTING-MOCK-AT-BOUNDARY-1 | Choice | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-TESTING-UNIT-FILE-LOCATION-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUST-AXUM-TIMEOUT-LIMITS-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DIOXUS-12 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DIOXUS-3 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DIOXUS-4 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DIOXUS-5 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DIOXUS-6 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DIOXUS-7 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DIOXUS-9 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-ENTITIES-12 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-ENTITIES-3 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-ENTITIES-4 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-ENTITIES-6 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-SEAORM-RAW-SQL-ESCAPE-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-TESTING-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-TESTING-2 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-TESTING-5 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-TESTING-6 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-TOKIO-CANCELLATION-SAFE-SELECTS-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-TOKIO-NO-BLOCKING-IN-ASYNC-1 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DIOXUS-2 | Fact | 1 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| SUPABASE-AUTH-GETSESSION-SERVER-1 | Fact | 2 | SHIFTED | SHIFTED | yes | not corrected yet |
| SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1 | Fact | 2 | SHIFTED | SHIFTED | yes | not corrected yet |
| SUPABASE-KEY-SERVICE-ROLE-CLIENT-1 | Fact | 2 | SHIFTED | SHIFTED | no | changed by #1636 |
| SUPABASE-AUTH-REDIRECT-ALLOWLIST-1 | Fact | 2 | UNCERTAIN | UNCERTAIN | only for the settings file | the settings file corrected, list `supabase`, the rest is open |
| SUPABASE-AUTH-PASSWORD-POLICY-1 | Fact | 2 | UNCERTAIN | UNCERTAIN | only for the settings file | the settings file corrected, list `supabase`, the rest is open |
| SUPABASE-AUTH-SESSION-LIFETIME-1 | Wording or source | 2 | SHIFTED | SHIFTED | yes | the settings file corrected, list `supabase`, the rest is open |
| SUPABASE-EXPOSURE-MATVIEW-1 | Fact | 2 | SHIFTED | SHIFTED | yes | the settings file corrected, list `supabase`, the rest is open |
| SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1 | Fact | 2 | SHIFTED | SHIFTED | no | changed by #1637 |
| SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 | Fact | 2 | SHIFTED | SHIFTED | yes | changed by #1637 |
| SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1 | Fact | 2 | SHIFTED | SHIFTED | yes | not corrected yet |
| SUPABASE-RLS-DISABLED-NOT-RESTORED-1 | Fact | 2 | UNCERTAIN | UNCERTAIN | only for the settings file | the settings file corrected, list `supabase`, the rest is open |
| SUPABASE-AUTH-EMAIL-CONFIRMATION-1 | Fact | 2 | SHIFTED | SHIFTED | only for the settings file | the settings file corrected, list `supabase`, the rest is open |
| SUPABASE-AUTH-MFA-PRIVILEGED-1 | Fact | 2 | SHIFTED | SHIFTED | yes | not corrected yet |
| SUPABASE-RLS-ENABLED-1 | Wording or source | 2 | SHIFTED | SHIFTED | yes | the settings file corrected, list `supabase`, the rest is open |
| ARCH-NO-STORE-SENSITIVE-RESPONSES-1 | Fact | 2 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `architecture`, waits for the PO |
| ARCH-WEBHOOK-EVENT-DEDUP-1 | Fact | 2 | SHIFTED | SHIFTED | yes | changed by #1634 |
| SEC-NO-UNSAFE-DESERIALIZATION-1 | Fact | 2 | SHIFTED | SHIFTED | yes | corrected, list `architecture`, waits for the PO |
| SQL-FK-CASCADE-FINANCIAL-1 | Fact | 2 | SHIFTED | SHIFTED | no | changed by #1634 |
| CICD-NO-SECRETS-ON-FORK-PR-1 | Fact | 2 | SHIFTED | SHIFTED | yes | corrected, list `python-ci`, approved |
| JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1 | Fact | 2 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| FIREBASE-FUNCTIONS-AUTH-1 | Fact | 2 | SHIFTED | SHIFTED | no | not corrected yet |
| GO-GORM-PARAMETERIZED-QUERIES-1 | Fact | 2 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-WEB-REQUEST-BINDING-VALIDATION-1 | Fact | 2 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| IAC-TERRAFORM-DATABASE-EXPOSURE-1 | Fact | 2 | UNCERTAIN | SHIFTED | yes | corrected, list `python-ci`, approved |
| RUST-NO-UNWRAP-1 | Fact | 2 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-ASPNETCORE-ASYNC-ACTIONS-1 | Fact | 2 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-ASPNETCORE-CORS-EXPLICIT-1 | Fact | 2 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| JAVA-LOGGING-STRUCTURED-1 | Fact | 2 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| SUPABASE-STORAGE-OBJECT-POLICY-1 | Fact | 3 | SHIFTED | SHIFTED | yes | not corrected yet |
| SUPABASE-FUNC-SEARCH-PATH-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | not corrected yet |
| SUPABASE-STORAGE-SIGNED-URL-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | not corrected yet |
| SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | not corrected yet |
| JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| UI-REACT-HOOKS-LINT-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-ASYNC-REJECTION-HANDLED-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-REACT-EFFECT-CLEANUP-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-STRICT-EQUALITY-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-TESTING-INTEGRATION-LOCATION-1 | Wording or source | 3 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1 | Wording or source | 3 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-TESTING-UNIT-COLOCATION-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| STYLE-NEEDLESS-COMPLEXITY-1 | Wording or source | 3 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `javascript`, approved |
| ARCH-EXPAND-CONTRACT-1 | Fact | 3 | UNCERTAIN | SHIFTED | yes | changed by #1666 |
| ARCH-NO-PAN-STORAGE-1 | Wording or source | 3 | UNCERTAIN | SHIFTED | yes | not corrected yet |
| SEC-NO-VENDOR-TOKEN-1 | Wording or source | 3 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `architecture`, waits for the PO |
| ARCH-EXPLICIT-TX-1 | Wording or source | 3 | UNCERTAIN | UNCERTAIN | yes | corrected, list `architecture`, waits for the PO |
| SEC-NO-AI-REVIEWER-INSTRUCTIONS-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `architecture`, waits for the PO |
| SEC-NO-END-OF-LIFE-RUNTIME-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `architecture`, waits for the PO |
| SEC-NO-KNOWN-VULNERABLE-RUNTIME-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `architecture`, waits for the PO |
| SQL-DB-INDEX-2 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `architecture`, waits for the PO |
| TESTING-FAST-UNIT-TESTS-1 | Wording or source | 3 | UNCERTAIN | SHIFTED | yes | not corrected yet |
| UI-SHARED-PRIMITIVE-1 | Wording or source | 3 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `architecture`, waits for the PO |
| UI-STATE-SHAPE-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `architecture`, waits for the PO |
| ARCH-TRIGGER-ENV-1 | Fact | 3 | UNCERTAIN | SHIFTED | yes | corrected, list `python-ci`, approved |
| CICD-CODEQL-SECURITY-SCAN-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `python-ci`, approved |
| CICD-DEPENDENCY-AUDIT-1 | Fact | 3 | UNCERTAIN | SHIFTED | yes | corrected, list `python-ci`, approved |
| CICD-SEMGREP-SECURITY-SCAN-1 | Fact | 3 | UNCERTAIN | SHIFTED | yes | corrected, list `python-ci`, approved |
| CICD-BUILD-PROVENANCE-1 | Wording or source | 3 | UNCERTAIN | SHIFTED | yes | not corrected yet |
| JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1 | Fact | 3 | SHIFTED | SHIFTED | no | changed by #1666 |
| JAVASCRIPT-ANGULAR-REACTIVE-FORMS-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-ANGULAR-SMART-PRESENTATIONAL-PATTERN-1 | Wording or source | 3 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1 | Fact | 3 | SHIFTED | SHIFTED | no | changed by #1666 |
| JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `javascript`, approved |
| JAVASCRIPT-VUE-NO-DIRECT-DOM-1 | Fact | 3 | SHIFTED | SHIFTED | no | changed by #1666 |
| ARCH-PARALLEL-INDEPENDENT-1 | Fact | 3 | SHIFTED | SHIFTED | no | changed by #1642 |
| AI-APP-NO-BROWSER-PROVIDER-CALLS-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `python-ci`, approved |
| INTEGRATION-API-CONTRACT-1 | Fact | 3 | UNCERTAIN | SHIFTED | yes | corrected, list `python-ci`, approved |
| ARCH-MONOLITH-FIRST-1 | Wording or source | 3 | UNCERTAIN | SHIFTED | yes | not corrected yet |
| ARCH-SERVER-CLIENT-PROJECTION-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| FIREBASE-ADMIN-SDK-CLIENT-1 | Wording or source | 3 | SHIFTED | SHIFTED | no | not corrected yet |
| FIREBASE-RULES-AUTH-ONLY-1 | Wording or source | 3 | SHIFTED | SHIFTED | no | not corrected yet |
| PYTHON-DJANGO-ORM-PARAMETERIZED-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-ORM-EAGER-LOAD-1 | Fact | 3 | SHIFTED | SHIFTED | no | changed by #1666 |
| PYTHON-TESTING-PARAMETRIZE-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-TYPE-HINTS-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-DJANGO-FAT-MODEL-SERVICE-1 | Wording or source | 3 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-FLASK-CONFIG-FROM-ENV-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PYTHON-FLASK-SERVICE-LAYER-1 | Wording or source | 3 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `python-ci`, approved |
| JAVA-SMALL-INTERFACES-1 | Choice | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-SPRING-LAYERED-ARCHITECTURE-1 | Choice | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-SPRING-METHOD-SECURITY-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-SPRING-VALID-REQUEST-VALIDATION-1 | Fact | 3 | SHIFTED | SHIFTED | yes | changed by #1666 |
| CSHARP-ASPNETCORE-MINIMAL-API-VS-CONTROLLERS-1 | Choice | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-EFCORE-MIGRATIONS-CHECKED-IN-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-EFCORE-NO-NPLUS1-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-RECORDS-IMMUTABILITY-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-TESTING-MOCK-AT-BOUNDARY-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| GO-GORM-MIGRATIONS-MANAGED-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-GORM-NO-N-PLUS-ONE-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-GRPC-PROTO-GENERATED-IMMUTABLE-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-SQL-PARAMETERIZED-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-WEB-GRACEFUL-SHUTDOWN-1 | Fact | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-NO-HARDCODED-SECRETS-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-OPTIONAL-OVER-NULL-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-SPRING-CONFIGURATION-PROPERTIES-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-SPRING-DTO-BOUNDARY-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-FROZEN-STRING-LITERAL-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-RAILS-BACKGROUND-JOBS-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-RAILS-MODEL-VALIDATIONS-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-TESTING-DETERMINISTIC-NO-FLAKY-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-TESTING-INTEGRATION-LOCATION-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUST-ENTITIES-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-ENTITIES-11 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-SQLX-CONNECTION-POOL-SIZED-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | changed by #1666 |
| RUST-TESTING-3 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-ASPNETCORE-THIN-CONTROLLERS-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-EFCORE-PARAMETERIZED-LINQ-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-IENUMERABLE-COLLECTIONS-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-SMALL-FOCUSED-INTERFACES-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-TESTING-NAMING-METHOD-SCENARIO-RESULT-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| CSHARP-TESTING-SEPARATE-UNIT-PROJECT-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `rust-csharp`, waits for the PO |
| GO-GOROUTINE-LEAKS-DEFER-CLEANUP-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | changed by #1666 |
| GO-HANDLER-SERVICE-REPOSITORY-1 | Fact | 3 | UNCERTAIN | SHIFTED | yes | not corrected yet |
| GO-LOGGING-STRUCTURED-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-TESTING-BLACK-BOX-PKG-TEST-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-TESTING-INTEGRATION-BUILD-TAGS-1 | Choice | 3 | UNCERTAIN | UNCERTAIN | by the correcting session | corrected, list `go-java-ruby`, waits for the PO |
| GO-TESTING-TABLE-DRIVEN-T-RUN-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-WEB-HANDLER-TIMEOUTS-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| GO-WEB-STRUCTURED-ERROR-RESPONSES-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| IAC-TERRAFORM-ENCRYPTION-AT-REST-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | not corrected yet |
| IAC-TERRAFORM-NETWORK-EXPOSURE-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | not corrected yet |
| IAC-TERRAFORM-PUBLIC-BUCKET-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | not corrected yet |
| IAC-TERRAFORM-WILDCARD-IAM-POLICY-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | not corrected yet |
| JAVA-SQL-PARAMETERIZED-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| JAVA-TESTING-ASSERTIONS-ASSERTJ-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-AVOID-EVAL-SEND-1 | Fact | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-SMALL-METHODS-1 | Choice | 3 | UNCERTAIN | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUBY-TESTING-AAA-STRUCTURE-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `go-java-ruby`, waits for the PO |
| RUST-AXUM-EXTRACTORS-VALIDATE-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | changed by #1666 |
| RUST-AXUM-HANDLERS-THIN-DELEGATE-1 | Wording or source | 3 | UNCERTAIN | SHIFTED | yes | changed by #1666 |
| RUST-AXUM-STATE-SHARED-DEPS-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DIOXUS-11 | Wording or source | 3 | UNCERTAIN | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DIOXUS-8 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DOMAIN-1 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DOMAIN-4 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-DOMAIN-5 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-ENTITIES-10 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-ENTITIES-2 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-ENTITIES-5 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-ENTITIES-7 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| RUST-TESTING-7 | Wording or source | 3 | SHIFTED | SHIFTED | yes | corrected, list `rust-csharp`, waits for the PO |
| ORCH-TRAINING-CUTOFF-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| PROCESS-ADO-LINK-1 | Fact | 3 | SHIFTED | SHIFTED | yes | held back by the PO |
| ORCH-AUTOCALLS-LEDGER-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| ORCH-BUDGET-MONITOR-1 | Wording or source | 3 | SHIFTED | SHIFTED | by the correcting session | corrected, list `python-ci`, approved |
| ORCH-CONFORMANCE-1 | Wording or source | 3 | UNCERTAIN | UNCERTAIN | yes | not corrected yet |
| UI-AUTH-TOKEN-STORAGE-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| JAVASCRIPT-TESTING-NAMING-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| JAVASCRIPT-TESTING-AAA-STRUCTURE-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| SUPABASE-RLS-NO-POLICY-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| UI-IMAGE-COMPONENT-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| ARCH-HANDLER-NO-DB-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| ARCH-STRICT-LAYERING-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| SPIRIT-OPTIMIZE-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| SUPABASE-AUTH-USERS-EXPOSED-1 | Choice |  | SHIFTED | SHIFTED | yes | open question |
| SUPABASE-RLS-POLICY-DISABLED-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| SUPABASE-STORAGE-KEY-SANITIZATION-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| SUPABASE-STORAGE-PUBLIC-BUCKET-1 | Choice |  | SHIFTED | SHIFTED | no | open question |
| ARCH-ONE-IMPORT-PATH-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| ARCH-FETCH-THEN-AUTHORIZE-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| ARCH-MIDDLEWARE-FIRST-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| SEC-NO-RAW-SQL-CONCAT-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | changed by #1666 |
| SEC-NO-SECRET-FILE-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| ARCH-REPO-PER-AGGREGATE-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| ARCH-REPO-RETURNS-DOMAIN-1 | Choice |  | UNCERTAIN | SHIFTED | yes | open question |
| ARCH-SERVICE-DI-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| ARCH-TYPED-PATH-PARAMS-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| SQL-AUDIT-COLUMNS-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| SQL-PRIVILEGED-WRITE-AUDIT-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| SQL-SOFT-DELETE-PARTIAL-INDEX-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| TESTING-ARRANGE-ACT-ASSERT-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| TESTING-PYRAMID-1 | Choice |  | UNCERTAIN | SHIFTED | yes | open question |
| PROC-CITE-CONVENTION-ID-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | house rule, stays |
| PROC-HIDE-DEAD-END-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| PROC-MIGRATION-ROLE-GRANTS-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| PROC-PERMISSION-CONFIG-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| SPIRIT-DOC-DECISIONS-1 | Choice |  | UNCERTAIN | SHIFTED | yes | open question |
| SPIRIT-ROBUSTNESS-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | house rule, stays |
| CICD-PRIVILEGED-DEPLOY-GATE-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| PROC-AUTO-MERGE-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| ARCH-TRUNK-SYNC-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| JAVASCRIPT-EXPRESS-THIN-CONTROLLERS-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | changed by #1666 |
| JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1 | Choice |  | SHIFTED | SHIFTED | no | open question |
| JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1 | Choice |  | SHIFTED | SHIFTED | no | changed by #1666 |
| FIREBASE-RULES-OWNERSHIP-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| INTEGRATION-EVENT-WIRING-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| PROC-PR-CONCURRENCY-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| FIREBASE-STORAGE-RULES-OPEN-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| RUST-SQLX-MIGRATIONS-CHECKED-IN-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| RUST-SQLX-TRANSACTIONS-MULTI-WRITE-1 | Choice |  | UNCERTAIN | SHIFTED | yes | open question |
| RUST-TOKIO-BOUNDED-CHANNELS-1 | Choice |  | UNCERTAIN | SHIFTED | yes | open question |
| RUST-DIOXUS-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | open question |
| RUST-ENTITIES-13 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| RUST-TESTING-4 | Choice |  | UNCERTAIN | SHIFTED | yes | open question |
| ORCH-ENV-GATED-QUALITY-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| ORCH-MODEL-TIERING-1 | Choice |  | SHIFTED | SHIFTED | no | open question |
| ORCH-PREREVIEW-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | open question |
| AGENTIC-NO-TEST-TAMPER-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | house rule, stays |
| ORCH-CLEAR-WINNER-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | house rule, stays |
| ORCH-CONFLICTING-ROBUSTNESS-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | house rule, stays |
| ORCH-CONTEXT-OVERRIDE-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | house rule, stays |
| ORCH-NO-NATURAL-BREAK-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | house rule, stays |
| ORCH-NOVELTY-1 | Choice |  | UNCERTAIN | UNCERTAIN | no | house rule, stays |
| ORCH-OUTPUT-DIGEST-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | house rule, stays |
| ORCH-PRECISION-RECALL-1 | Choice |  | UNCERTAIN | SHIFTED | yes | open question |
| ORCH-TIERED-ESCALATION-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | house rule, stays |
| PROC-STORY-DOCS-1 | Choice |  | UNCERTAIN | UNCERTAIN | yes | house rule, stays |

## Counts

| Domain | Rules | CURRENT | SHIFTED | UNCERTAIN | Second look | Corrected |
|---|---|---|---|---|---|---|
| agentic | 20 of 20 | 3 | 5 | 12 | 12 | 3 |
| ai-app | 1 of 1 | 0 | 1 | 0 | 1 | 1 |
| api-layer | 29 of 29 | 11 | 8 | 10 | 20 | 8 |
| ci-cd | 14 of 14 | 3 | 8 | 3 | 9 | 6 |
| concurrency | 1 of 1 | 0 | 0 | 1 | 1 | 0 |
| csharp | 31 of 31 | 0 | 31 | 0 | 5 | 31 |
| firebase | 13 of 13 | 8 | 3 | 2 | 0 | 0 |
| fullstack | 3 of 3 | 0 | 3 | 0 | 1 | 1 |
| go | 33 of 33 | 5 | 27 | 1 | 30 | 26 |
| iac | 9 of 9 | 4 | 5 | 0 | 9 | 1 |
| integration | 3 of 3 | 1 | 1 | 1 | 2 | 1 |
| java | 25 of 25 | 2 | 23 | 0 | 25 | 23 |
| javascript | 56 of 56 | 12 | 35 | 9 | 0 | 34 |
| permissions | 6 of 6 | 0 | 2 | 4 | 4 | 0 |
| process | 4 of 4 | 3 | 1 | 0 | 4 | 0 |
| python | 32 of 32 | 11 | 19 | 2 | 2 | 19 |
| ruby | 20 of 20 | 2 | 18 | 0 | 20 | 18 |
| rust | 60 of 60 | 10 | 47 | 3 | 59 | 41 |
| sql | 13 of 13 | 6 | 3 | 4 | 1 | 2 |
| supabase | 35 of 35 | 7 | 22 | 6 | 18 | 10 |
| testing | 8 of 8 | 4 | 3 | 1 | 7 | 1 |
| ui | 7 of 7 | 0 | 4 | 3 | 4 | 4 |
| universal | 33 of 33 | 21 | 6 | 6 | 9 | 5 |

## Questions about the review itself

**1. Some publishers' pages cannot be opened from the cloud sessions. Who reads them?** The network of these sessions refuses among others www.rfc-editor.org, www.w3.org, martinfowler.com and slsa.dev. A second session on another machine opened almost all of them and `unreachable.md` lists the rest.

Recommended: keep the network as it is and let one session that reaches them read the list each quarter. The runbook says so. PCI DSS is the one page that a person must open, because its text is behind a license form.

**2. JAVASCRIPT-EXPRESS-THIN-CONTROLLERS-1 names a page of Express that does not say what the rule says. What becomes the source?** The page has no advice on business logic in route handlers. The Express FAQ says that there is no definitive answer on structure.

Recommended: keep the rule as our own advice, remove the page as its source and say in the text that Express leaves the structure open. #1666 changes the same rule, so do it there.

**3. The rules name `CORPUS_WORK_ORDER_CONSISTENCY_RULES.md`, which is not in the repository. Restore it or drop the reference?** The link check reports it as a missing document. Nobody can check what the rules took from it.

Recommended: drop the reference, unless you still have the file.

**4. Does each quarter review every rule or a quarter of them?** This review of all 456 rules took three sweep sessions, a second look and six correcting sessions. Three in four rules needed some correction, but most were only wording.

Recommended: from Q2 on, a third of the rules in rotation, plus every rule for JavaScript and Supabase, every security rule and every rule whose source reports a change in the link check.
