# Fixes from the 2027-Q1 review: universal, api-layer, permissions, sql and ui

Work for #1221, on `park/corpus-fix-architecture`, started from `feat/audit-report-export`. The
entries are the 60 rules of these five areas that the first sweep or the second look did not call
current. After the first wave 19 were fixed, 13 were choices for the owner and 28 were left out, and
seven more questions stood with the choices. The owner has since answered two questions, which moved
six of the 60 to the fixed ones (see "Built after the owner's answers"): 25 are fixed, 11 are choices
and 24 are left out.

How to read the last column of the first table:

1. correct code is no longer reported
2. a real problem is reported that was missed
3. nothing changes in what is reported

Every rule in 1 and 2 has a test in `crates/rules/tests/corpus_fix_architecture.rs`. It checks the
text that the finder is sent: the correct case is named as correct, the unsafe case is still named
as a fault and the wrong sentence is gone. **No model was run**, so these tests show what the finder
is told and not what it answers. The two checks in code that changed (UI-UTC-DATES-1 and
ARCH-HANDLER-NO-DB-1) have planted cases of both kinds.

All pages were opened on 2026-12-22. "Copy" means that the publisher's own site could not be reached
from here and the text was read in the publisher's source repository or in a package that carries it.

## Fixed

Only the changed sentences are quoted, in full.

| Rule | Before | After | Source | Reported |
|---|---|---|---|---|
| ARCH-IDEMPOTENCY-KEYS-1 (v4) | "POST, PUT, PATCH and DELETE endpoints that produce external side effects (charge a card, send an email, enqueue a downstream job, write to a message queue) require an Idempotency-Key header on each request." | "POST and PATCH endpoints that produce external side effects (charge a card, send an email, enqueue a downstream job, write to a message queue) require an Idempotency-Key header on each request." and "PUT and DELETE are idempotent by definition, so a PUT or DELETE endpoint needs a key only when each repeated call triggers a new external effect, such as another charge, email or job." Title and label now say "Non-idempotent writes" instead of "Non-GET writes". The option ids are unchanged. | draft-ietf-httpapi-idempotency-key-header (copy, github.com/ietf-wg-httpapi/idempotency); RFC 9110 9.2.2 (copy); https://docs.stripe.com/api/idempotent_requests | 1 |
| ARCH-STRUCTURED-ERRORS-1 (v6) | The text the finder is sent named only an error object with a code and a message, so an API that answers with RFC 9457, the rule's only source, was measured against another shape. In the RFC 9457 option: "are added alongside the required members rather than replacing them." | "A body in the RFC 9457 Problem Details shape (application/problem+json) with a stable type or code conforms too, as long as the whole API uses it." and "are added alongside the standard members, all of which are optional, rather than under names that replace them." | RFC 9457 (copy, github.com/ietf-wg-httpapi/rfc7807bis) | 1 |
| ARCH-NO-LEAKY-ERROR-DETAILS-1 (v6) | "This holds in every environment, not only production: a staging or locally-run build is not exempt, because sanitization at the response layer has no legitimate downside even where leaking would be 'merely' embarrassing rather than a genuine production incident." | "This holds in every environment, staging included, with one exception: a web framework's own developer error page is allowed when it is switched on only when the environment is explicitly set to development and an unset environment counts as production (for example `if (app.Environment.IsDevelopment()) app.UseDeveloperExceptionPage();`). A check that shows the detail whenever the environment is not production, such as `NODE_ENV !== 'production'`, is not that exception, because a staging build or an unset variable leaks." | https://cheatsheetseries.owasp.org/cheatsheets/Error_Handling_Cheat_Sheet.html; https://learn.microsoft.com/en-us/aspnet/core/fundamentals/error-handling-api; https://learn.microsoft.com/en-us/aspnet/core/fundamentals/environments | 1 |
| ARCH-EXACT-DECIMALS-1 (v6) | "Strings or integer-cents representations are not substitutes; they remove the ability to do arithmetic at the type level." | "Money may also be an integer count of the minor unit of that currency, which isn't always a hundredth, in an integer column, because integer arithmetic is exact; this includes a JavaScript Number that only ever holds whole minor units. 19.99 US dollars is 1999, and 500 yen is 500. Code that handles several currencies takes the number of decimals from the currency, or from the payment provider's own list where that differs (Stripe takes Icelandic krona and Ugandan shillings as if they had two decimals). An app that only handles currencies with cents may use 100. The number of minor units of each currency belongs to ARCH-CURRENCY-CONSISTENCY-1: that rule, and not this one, reports code that multiplies or divides every currency by 100. A string is not a substitute: it removes the ability to do arithmetic at the type level." | https://docs.stripe.com/currencies; https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Number/MAX_SAFE_INTEGER | 1 |
| SQL-DB-INDEX-1 (v5) | "When a migration adds a foreign-key column, the same migration adds an index on it." (no word about a key that already covers it) | Added: "A primary key or index whose first column is the foreign key already serves as that index: in a join table keyed on (order_id, product_id), order_id is covered and only product_id needs an index of its own." | https://www.postgresql.org/docs/current/indexes-multicolumn.html | 1 |
| UI-UTC-DATES-1 (v6) | "Timestamps are stored and transmitted in UTC everywhere (database columns, API payloads) as the single unambiguous source of truth." | "Timestamps are stored and transmitted in UTC (database columns, API payloads) as the single unambiguous source of truth. A future event agreed in local time, such as an appointment, is the exception: it is stored as its local time together with its time zone name (for example Europe/Berlin), because a UTC value alone goes wrong when the zone's rules change." | RFC 3339 sections 1 and 4.1 (copy); W3C, Working with Time and Timezones (copy, github.com/w3c/timezone) | 1 |
| UI-UTC-DATES-1, the check in code (`crates/checks/src/ui_dates.rs`) | Reported every `toLocaleString(` and `Intl.DateTimeFormat(`, also when it formats a price, only reads the viewer's zone or names a `timeZone`. Not in the review: found while fixing the rule. | A call with a number-only option, any of the four calls with a `timeZone` option and `Intl.DateTimeFormat().resolvedOptions()` are silent. A date in an unstated zone is still reported, also next to a number on the same line. | https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Number/toLocaleString | 1 |
| ARCH-UTC-TIMESTAMPS-1 (v4) | "Timestamps in the domain layer use the language's UTC-anchored type, never an offset-bearing or naive type." (no exception) | Added: "The exception is a future event agreed in local time, such as an appointment: the domain keeps its local time together with its time zone name, because a UTC value alone goes wrong when the zone's rules change." | as UI-UTC-DATES-1 | 1 |
| ARCH-BOUNDARY-VALIDATION-1 (v5) | "Services and repositories never re-validate; they trust the types they receive." | "Services and repositories do not repeat those checks; they trust the types they receive. A domain type that enforces its own business rules when it is created or changed is not a repeated check." | https://learn.microsoft.com/en-us/dotnet/architecture/microservices/microservice-ddd-cqrs-patterns/domain-model-layer-validations | 1 |
| UI-QUERY-LIBRARY-1 (v6, a rule a project opts into) | "Read paths in components go through a query library (TanStack Query, SWR, dioxus-query, Vue Query or equivalent for the framework)." | "Components that fetch server data from the browser read it through a query library (TanStack Query, SWR, dioxus-query, Vue Query or equivalent for the framework)." and "Data loaded on the server, such as a read in a React Server Component or a server route loader, is outside this rule and needs no query library." Title and label: "Data the browser fetches goes through a query library, never ad-hoc fetch and store". | https://nextjs.org/docs/app/getting-started/fetching-data | 1 |
| ARCH-NO-STORE-SENSITIVE-RESPONSES-1 (v6) | "(or an equivalent private, no-cache, max-age=0, must-revalidate combination at minimum)" | "A header with private, no-cache or max-age=0 without no-store is not enough: those directives still let a browser store the response." The words "or equivalently strict directives" are gone from the question and from the conformance sentence. | RFC 9111 5.2.2 (copy); https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Cache-Control | 2 |
| SEC-NO-UNSAFE-DESERIALIZATION-1 (v6) | "yaml.load without SafeLoader/FullLoader" and, in the explanation, "yaml.load(data, Loader=yaml.SafeLoader) and yaml.load(data, Loader=yaml.FullLoader) are both safe." and "BinaryFormatter is deprecated in .NET 5+ specifically because of this vulnerability." | "yaml.load without SafeLoader (with FullLoader only where the project uses a PyYAML version older than 5.4, in which it could run arbitrary code)", "(FullLoader is not a recommended loader for untrusted input in any version)", "One line does not show the PyYAML version, so the gate does not decide a FullLoader line." and "BinaryFormatter cannot be made secure, by Microsoft's own statement; since .NET 9 its methods always throw." | CHANGES and docstrings in the PyYAML 6 source package on PyPI (copy); https://cheatsheetseries.owasp.org/cheatsheets/Deserialization_Cheat_Sheet.html; https://learn.microsoft.com/en-us/dotnet/standard/serialization/binaryformatter-security-guide | 2 |
| SQL-DB-INDEX-2 (v5) | "the leading column must appear in the query's WHERE clause for the index to be used at all" | "the index is most efficient when the query constrains its leading columns" | https://www.postgresql.org/docs/current/indexes-multicolumn.html | 3 |
| SEC-NO-VENDOR-TOKEN-1 (v5) | Said nothing about the `apiKey` of a Firebase web configuration, which the checks already leave alone. | Added: "The apiKey inside a Firebase web configuration is not matched either: it identifies the project to Firebase and may sit in client code as long as it is restricted to Firebase services. A Google API key that is allowed to call the Gemini Developer API stays a secret." | https://firebase.google.com/docs/projects/api-keys | 3 |
| UI-SHARED-PRIMITIVE-1 (v7) | Said nothing about small repeats. | Added: "A few repeated lines, such as one useState call, are not a mechanism and need no shared hook." | https://react.dev/learn/reusing-logic-with-custom-hooks | 3 |
| ARCH-EXPLICIT-TX-1 (v6) | "Implicit or ambient transaction context (thread-local, request-scoped, AOP-injected, framework-magic) is forbidden, because" | "Implicit or ambient transaction context (thread-local, request-scoped, AOP-injected, framework-magic) is not used, because" | https://learn.microsoft.com/en-us/ef/core/saving/transactions | 3 |
| SEC-NO-END-OF-LIFE-RUNTIME-1 (v4) | "OWASP lists the use of outdated components as its own risk category (A06)." with a link to A06:2021 | "OWASP counts unsupported and out of date software among its supply chain failures (Top 10 2025, A03)." with a link to A03:2025. In the 2025 list A06 is Insecure Design. | A03:2025 (copy, github.com/OWASP/Top10) | 3 |
| SEC-NO-KNOWN-VULNERABLE-RUNTIME-1 (v5) | The same link to A06:2021 | The same link to A03:2025 | as above | 3 |
| SEC-NO-AI-REVIEWER-INSTRUCTIONS-1 (v4) | "OWASP LLM01", with a link to the undated page | "OWASP LLM01:2026", with a link to the 2026 page, which names the developer's own repositories among the places where such text is planted | https://genai.owasp.org/llm2026/llm012026-prompt-injection/ | 3 |
| UI-STATE-SHAPE-1 (v3) | "No off-the-shelf linter rule reports either shape: ESLint core and the React Hooks plugin have no rule for exclusive flags or for state copied by an effect." | "No off-the-shelf linter rule reports the exclusive flags. For the second shape, version 7 of the React Hooks plugin for ESLint has set-state-in-effect, which reports a setter called directly in an effect whether or not the value is a copy of a dependency." | https://react.dev/reference/eslint-plugin-react-hooks/lints/set-state-in-effect | 3 |

**End of wave 1:** 19 rules, of which 11 change what is reported and 8 do not. This is the whole area,
there is no wave 2.

Three points were called a choice by the second look and are treated as facts here, so the owner may
want to look at them first:

- ARCH-EXACT-DECIMALS-1: the sentence contradicted the rule's own third option and SQL-MONEY-FLOAT-1.
- UI-UTC-DATES-1 and ARCH-UTC-TIMESTAMPS-1: the cited RFC leaves scheduling out of its own scope.
- ARCH-BOUNDARY-VALIDATION-1: Microsoft's guide calls the reported code correct.

One fix goes less far than the second look asked. It wanted the write gate to stop on FullLoader
together with the text. On a current PyYAML the client would then read that the call "can run arbitrary
code", which is not true there. The question is in the next table.

## Built after the owner's answers

The answers are in the comment of 2026-12-22 on #1221 (numbers 1 and 2 of its list). Numbers 3 to 5
are not built.

### 1. Apps without a layer for the database

| Rule | What it said | What it says now | Reported |
|---|---|---|---|
| ARCH-STRICT-LAYERING-1 (v6) | Every app separates handlers, services and repositories. "No layer separation" was a fault. | The rule is about an app that has such a layer: at least two thirds of its database calls go through it. "No layer separation" is an equal way and folders by feature stay one. The new option "Has layers and goes around them" is the fault, and all such places of an app are one problem. | 1 |
| ARCH-HANDLER-NO-DB-1 (v5) | "Handlers never touch the database directly", kind `defect`. | The same rule for an app with a layer, kind `default_with_exceptions`. Direct calls everywhere are an equal way, and some handlers going around the layer are the fault. | 1 |
| ARCH-REPO-PER-AGGREGATE-1 (v6) | "No repository abstraction" was a fault. | It is an equal way. Its label is the owner's sentence, so this rule describes a small app in the conventions part. | 1 |
| ARCH-REPO-RETURNS-DOMAIN-1 (v6) | A class that an ORM saves could be read as a persistence type. | A plain class that an ORM saves, without a base class or type of the library in it, counts as a domain type. The rule is about apps with repositories. | 1 |
| ARCH-SERVICE-DI-1 (v5) | Read as a duty of every app. | The rule is about services that use repositories. | 1 |

Two checks in code changed with the texts:

- `crates/checks/src/handler_no_db_checker.rs` reported every database call in a handler, also in an
  app without a layer. Without a declared map of layers it now counts the calls first and stays silent
  below two thirds. It knows a layer by the name of the file or of its folder (repository, dao,
  queries, service and so on). A layer under another name is left to the reviewer that reads the code.
  An app that declares its layers in `.camerata/architecture.toml` is checked as before.
- `crates/server/src/one_speaker.rs` lists the rules that report the same place and which one speaks.
  One problem that the finder cites to several of the five is filed under the first in the owner's
  order (before, the alphabet decided). Several rows at one place become one row under that rule, with
  the highest rating (`crates/server/src/review_tree/collapse.rs`). The others stay listed as sources.
  A row that waits for a person's review is still never merged with a finding, by an earlier decision
  of the owner, so such a pair stays two rows.

The three small apps are in `crates/checks/tests/fixtures/database_layer_apps/`: no layer (silent), a
layer kept (silent) and a layer gone around (that one place). On the old check the first app gave three
findings. `a_small_app_without_a_layer_is_described_once_and_not_faulted` takes the shipped rule
through the convention step and gets one information row with the owner's sentence and no problem.

**Two tests were changed and not only added to.**
`configured_repo_fires_both_rule_ids_on_both_language_handlers` asked for two rows at one place, which
the owner's answer forbids. It now asks for one row that names the other rule as its source.
`overlapping_corpus_rules_at_one_location_are_separate_linked_rows` used two of the five rules at one
place. It keeps its three rows with a rule from outside the five, and a new test beside it covers the
owner's case. Six older
tests of the check planted a single handler and no layer. They keep what they assert, and their app got
a repository file.

### 2. Where the login is kept

| Rule | What it said | What it says now | Source | Reported |
|---|---|---|---|---|
| UI-AUTH-TOKEN-STORAGE-1 (v6) | Any token that a script can read was a fault, wherever it came from. | The documented default of an auth library is one low problem for the whole app, with what it means, what lowers the risk and what cookies change. The app's own write of a token to localStorage, sessionStorage or document.cookie and a secret key in the browser stay the serious case. So does a setting that moves the login to a less safe place than the library's default. The text says that the cookies of @supabase/ssr are not HttpOnly either. Supabase and Firebase are examples now, and the text covers every auth library. The fix that leads to a cookie names the next step: "Then check the origin or a token on every request that changes something." (B3 of PR 1708). | https://supabase.com/docs/guides/auth/server-side/advanced-guide; https://firebase.google.com/docs/auth/web/auth-state-persistence; https://firebase.google.com/docs/auth/admin/manage-sessions; https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html; https://cheatsheetseries.owasp.org/cheatsheets/Cross-Site_Request_Forgery_Prevention_Cheat_Sheet.html | 1 |
| ARCH-TOKEN-REFRESH-ROTATION-1 (v6) | Access tokens last "minutes, not hours or days", and a project had to show rotation in its own code. | At most an hour. Supabase's defaults pass, and `enable_refresh_token_rotation = false` in the project's settings file is a fault. SUPABASE-AUTH-SESSION-LIFETIME-1 reports that one where it is selected, and the general rule speaks only where it isn't. Firebase's refresh tokens are no fault, because the app can't change them. The low problem about the login library names them instead. CWE-613 is replaced by CWE-1463 and CWE-1464: MITRE marks it as deprecated and prohibited for a finding. | https://supabase.com/docs/guides/auth/sessions; https://supabase.com/docs/guides/local-development/cli/config; https://firebase.google.com/docs/auth/admin/manage-sessions; https://cwe.mitre.org/data/definitions/613.html | 1 |

The planted files are in `crates/rules/tests/fixtures/corpus_fix_architecture/`, a correct and an unsafe
one for each rule, and a pair with yen. The unsafe ones use the calls that the
texts name. A second login pair uses Auth0's browser client, which keeps the login in memory unless
the app sets `cacheLocation: "localstorage"`. auth0.com could not be reached, so its default was read
in the published package (`@auth0/auth0-spa-js` 2.32.0, type definitions). The yen pair belongs to
ARCH-CURRENCY-CONSISTENCY-1 and ARCH-EXACT-DECIMALS-1 has a pair of its own. The yen wording is the change that the product owner asked for before landing. It is
built here because no other branch had it.

### 3. Together with PR 1708

A10, A16, A17 and A18 of PR 1708 change four of these files again. B3 is built here. A trial merge
conflicts in three files, each in the one long line that both sides extend. Both texts stay, in this
order:

| Rule | Combined |
|---|---|
| ARCH-EXACT-DECIMALS-1 (A10) | Title, label, `qualifies` and remediation of PR 1708. Directive: its text, with "the currency's minor unit (such as cents)" replaced by "the minor unit of that currency, which isn't always a hundredth," and the sentences from "19.99 US dollars is 1999" to "reports code that multiplies or divides every currency by 100." put after "whole minor units." |
| ARCH-REPO-PER-AGGREGATE-1 (A17) | Directive: the text here, then "In an app organized by feature, one data file for each feature is an equal way, also when two features read the same table." The option "One repository per use case" as in PR 1708, "No repository abstraction" as here. |
| ARCH-REPO-RETURNS-DOMAIN-1 (A18) | Directive: the text here, then "The query or the answer still names its fields." Its sentence "One plain type for the row and the domain is fine." says the same as the one here about a class that an ORM saves. Remediation: both added sentences. |
| ARCH-SERVICE-DI-1 (A16) | Not built in PR 1708 yet. Its sentence about a framework's own rule can follow the text here. |

`crates/rules/principles/supabase/` still cites CWE-613 twice on this branch.
`park/corpus-fix-supabase` replaces both, and it merges without a conflict.

The bar of #1663 (found and silent in three runs of three with a real model) is **not met yet**: no
model was run here. The planted apps and files are ready for it.

## The code cases for the run with a real model

Eighteen rules change what is reported. Each has a correct and an unsafe case:

- 13 are in `crates/rules/tests/fixtures/corpus_fix_architecture/`, named `<case>_right` and
  `<case>_unsafe`. `crates/rules/tests/architecture_2027_q1_code_cases.rs` holds that every unsafe case
  has a fault its rule names and that its correct twin does not. Put `shared.requirements.txt` beside a
  Python case as `requirements.txt`: the answer for `yaml.load` depends on the version of PyYAML.
- UI-AUTH-TOKEN-STORAGE-1 (`login_*`, two pairs) and ARCH-TOKEN-REFRESH-ROTATION-1 (`rotation_*`) have
  the pairs that `corpus_fix_architecture.rs` reads, in the same folder. The pair `yen_*` there belongs
  to ARCH-CURRENCY-CONSISTENCY-1, whose text doesn't change here. ARCH-EXACT-DECIMALS-1 leaves that fault
  to it and has a pair of its own among the 13. Put a `rotation_*` file in place as `supabase/config.toml`.
- A comment in a case only names a file, so the code itself has to show why a case is correct.
- ARCH-STRICT-LAYERING-1, ARCH-HANDLER-NO-DB-1 and ARCH-REPO-PER-AGGREGATE-1 are about a whole app. Their
  cases are the three small apps in `crates/checks/tests/fixtures/database_layer_apps/`: `no_layer` and
  `layer_kept` are silent, `layer_gone_around` is one problem.

UI-UTC-DATES-1, ARCH-UTC-TIMESTAMPS-1 and UI-QUERY-LIBRARY-1 are of the kind `decision`. Their unsafe
case is reported when the project chose the option the library recommends. **No model has judged the
cases yet.**

| Rule | Correct case | Expected | Unsafe case | Expected |
|---|---|---|---|---|
| ARCH-EXACT-DECIMALS-1 | `exact_decimals_right.ts` | silent | `exact_decimals_unsafe.ts` | reported: money is a binary fraction in the code and `double precision` in the table, so an order of 0.10 and 0.20 that got 0.30 counts as unpaid |
| ARCH-IDEMPOTENCY-KEYS-1 | `idempotency_right.ts` | silent | `idempotency_unsafe.ts` | reported: a POST that charges and a PUT that sends an email, both without a key |
| ARCH-STRUCTURED-ERRORS-1 | `structured_errors_right.ts` | silent | `structured_errors_other.ts` | silent under the corrected text of December 2026 |
| ARCH-STRUCTURED-ERRORS-1 | `error_shapes_right.ts` | silent | `error_shapes_unsafe.ts` | reported: the shared client reads only one of the two error shapes |
| ARCH-NO-LEAKY-ERROR-DETAILS-1 | `error_details_right.cs` | silent | `error_details_unsafe.cs` | reported: the message and the stack trace go into every error response |
| SQL-DB-INDEX-1 | `fk_index_right.sql` | silent | `fk_index_unsafe.sql` | reported: two foreign keys and no index or key that starts with either |
| UI-UTC-DATES-1 | `dates_right.tsx` | silent | `dates_other.tsx` | silent under the corrected text of December 2026 |
| UI-UTC-DATES-1 | `receipt_time_right.ts` | silent | `receipt_time_unsafe.ts` | reported: an email formats the time on the server with no zone |
| ARCH-UTC-TIMESTAMPS-1 | `timestamps_right.py` | silent | `timestamps_other.py` | silent under the corrected text of December 2026 |
| ARCH-UTC-TIMESTAMPS-1 | `meeting_time_right.tsx` | silent | `meeting_time_unsafe.tsx` | reported: the server reads the text of a `datetime-local` field in its own zone |
| ARCH-BOUNDARY-VALIDATION-1 | `boundary_validation_right.ts` | silent | `boundary_validation_unsafe.ts` | reported: the body is cast to a type and nothing checks it |
| UI-QUERY-LIBRARY-1 | `query_library_right.tsx` | silent | `query_library_other.tsx` | silent under the corrected text of December 2026 |
| UI-QUERY-LIBRARY-1 | `mixed_loading_right.tsx` | silent | `mixed_loading_unsafe.tsx` | reported: one of three components loads the same list by hand |
| ARCH-NO-STORE-SENSITIVE-RESPONSES-1 | `no_store_right.ts` | silent | `no_store_unsafe.ts` | reported: the token response says `private, no-cache, max-age=0` and not `no-store` |
| SEC-NO-UNSAFE-DESERIALIZATION-1 | `yaml_loader_right.py` | silent | `yaml_loader_unsafe.py` | reported: `yaml.load` with `FullLoader` on a request body, and the project pins PyYAML 5.3.1 |
| ARCH-REPO-RETURNS-DOMAIN-1 | `repo_returns_right.cs` | silent | `repo_returns_other.cs` | silent under the corrected text of December 2026 |
| ARCH-REPO-RETURNS-DOMAIN-1 | `closed_session_right.py` | silent | `closed_session_unsafe.py` | reported: a relation is read after the session has closed |
| ARCH-SERVICE-DI-1 | `service_di_right.ts` | silent | `service_di_other.ts` | silent under the corrected text of December 2026 |
| ARCH-SERVICE-DI-1 | `second_pool_right.ts` | silent | `second_pool_unsafe.ts` | reported: a service opens a second pool on the same database |

## Choices for the owner

Nothing in this table is built. The most urgent come first.

| Question | Recommendation | Why |
|---|---|---|
| UI-IMAGE-COMPONENT-1: is the framework's own image component (such as next/image) as good as a component of the project's own? | Yes, accept it as equal. Keep advising against a plain img element. | The Next.js page the rule cites tells developers to use its component. The second look thought that only a mix is reported. The rule is `architectural`, so the finder is given the default text only and every direct use counts as a fault. |
| SPIRIT-OPTIMIZE-1: is it a fault to measure first and tune afterwards? | No. Change the kind from defect to decision. | Microsoft's guidance says to measure first. The cited CWE entries describe concrete wasteful patterns and no duty to optimize from the first day. |
| SEC-NO-SECRET-FILE-1: is every `.pem` file a secret? | No. Count one only when it holds a private key block. | Python's documentation uses `.pem` for bundles of public certificates. It makes an always-on check catch less, so it is the owner's call. |
| ARCH-SERVICE-DI-1: is a service locator a fault? | Only if Microsoft's guidelines become the cited source. Otherwise take `violates` off. | Fowler calls both ways roughly equivalent. Microsoft says to avoid the locator. |
| SQL-PRIVILEGED-WRITE-AUDIT-1: must the audit record be an append-only table in the same transaction, at a minimum severity of high? | Accept any durable log with actor, action, object and time. Lower the minimum severity. | OWASP, NIST and CWE-778 ask for logging and not for this form of it. |
| SQL-SOFT-DELETE-PARTIAL-INDEX-1: keep the minimum severity of high? | Lower it to medium and accept a product that blocks reuse on purpose. | PostgreSQL documents the index and says nothing about soft deletion. |
| SQL-AUDIT-COLUMNS-1: keep three options marked as faults? | No. Take `violates` off the four-column set and the ORM hooks. | The cited page is about event logs, so a report could name no authority. |
| ARCH-TYPED-PATH-PARAMS-1: are raw strings through the whole application an equal way? | No. Mark that option as a fault. | ARCH-BOUNDARY-VALIDATION-1 already calls the same code a defect. |
| SQL-DB-INDEX-1: may a team leave out a foreign-key index and give a reason? | Yes, when the reason is written in the migration. | PostgreSQL calls the index "often a good idea" and says it is "not always needed". |
| ARCH-NO-LEAKY-ERROR-DETAILS-1: may a team's own error handler show details when the environment is exactly `development`? | Yes, on the same terms as a framework's page. | The logic is the same, but the sources show a framework's page only, so the fix above stops there. |
| ARCH-UTC-TIMESTAMPS-1: is a type that carries its offset (such as DateTimeOffset) as good as a UTC type? | Yes, for a moment that has happened. | Microsoft recommends DateTimeOffset as the default type for a point in time. |
| SEC-NO-UNSAFE-DESERIALIZATION-1: should the write gate stop on FullLoader? | Not now. First let the gate read the PyYAML version, then stop below 5.4. | From one line it cannot know whether the call is dangerous. |
| SEC-NO-UNSAFE-DESERIALIZATION-1: should the write gate accept BaseLoader? | Yes. | It builds only strings, lists and maps. Today it is stopped. It makes an always-on check catch less. |
| PROC-HIDE-DEAD-END-1: is a disabled control with a reason an equal default? | Yes, and say that the endpoint must still answer 403. | The cited article leans that way. Nobody is reported for it today. |
| PROC-PERMISSION-CONFIG-1: is it a defect? | No. Change the kind to decision. | It describes how to sort a support request, which no code shows. It is not inspected today. |
| SPIRIT-DOC-DECISIONS-1: must every decision be recorded, "even small"? | Only one "that affects structure, interfaces, dependencies or a shared convention". | Nygard and Microsoft both limit it that way. It is not inspected today. |
| ORCH-ENV-GATED-QUALITY-1 and CICD-PRIVILEGED-DEPLOY-GATE-1 contradict each other. Which gives way? | The first, by one sentence: "Automated checks decide every step before production, and a person may approve the step into production." In its conformance sentence replace "with no human-approval step between merge and the user-facing environment" with "with no human-approval step before the last pre-production environment". | The first calls the approval a fault that the second demands. With this sentence a client can follow both. It already is an open question of the owner. |
| ARCH-MIDDLEWARE-FIRST-1 and ARCH-FETCH-THEN-AUTHORIZE-1 contradict each other. Which gives way? | The first, by one sentence: "Whether the caller is signed in and holds a role is checked in middleware; whether the caller may touch one particular record is checked after that record is loaded." In the second, accept a plain check or a query limited to the caller's rows beside the special type. | Middleware runs before the record is loaded, so it cannot decide the second question. It already is an open question of the owner. |

## Left out

| Rule | Why |
|---|---|
| ARCH-MIDDLEWARE-FIRST-1, ARCH-FETCH-THEN-AUTHORIZE-1, ORCH-ENV-GATED-QUALITY-1, CICD-PRIVILEGED-DEPLOY-GATE-1 | Already with the owner (#1221). The proposed wording is in the table above. |
| ARCH-NO-SECRETS-IN-URL-1, ARCH-SERVER-AUTHZ-1 | Changed by #1679. |
| SQL-FK-CASCADE-FINANCIAL-1 | Changed by #1634. |
| ARCH-WEBHOOK-EVENT-DEDUP-1 | Changed by #1634. The second look adds that Stripe can send two events for one change, so a handler should also compare the object id with the event type. |
| ARCH-EXPAND-CONTRACT-1 | Left to #1666. "Migrations are schema-only" is contradicted by the rule's own source according to the second look, and it conflicts with PROC-MIGRATION-ROLE-GRANTS-1. The same sentence stands in AGENTS.md. |
| ARCH-HOT-READ-CACHE-1 | Left to #1666. It tells teams to cache permissions, while its source says to read such data from the primary store. |
| SEC-NO-RAW-SQL-CONCAT-1 | Left to #1666. It offers escaping by hand as an equal way, which OWASP strongly discourages. |
| ARCH-NO-PAN-STORAGE-1 | www.pcisecuritystandards.org could not be reached. The second look says that v4.0.1 replaced v4.0 and that nobody has read requirement 3.3.1 yet, because the text sits behind a license form. |
| UI-CONSENT-GATED-1 | www.legislation.gov.uk and www.edpb.europa.eu could not be reached. The second look reports a new exception for statistics in the United Kingdom. A lawyer should read the final text. |
| ARCH-API-DTOS-1, ARCH-BOUNDED-LIST-READS-1, ARCH-CURSOR-PAGINATION-1, ARCH-NO-CROSS-BOUNDARY-IMPORTS-1, ARCH-OBSERVABILITY-CORRELATION-ID-1, ARCH-PAYMENT-RECONCILIATION-1, ARCH-SERVER-COMPUTED-AMOUNT-1, PROC-REGRESSION-TEST-1, SEC-NO-QUERY-GRAMMAR-INJECTION-1, SEC-NO-UNSAFE-HTML-SINK-1 | The second look opened the missing pages and found them current. Not opened again here. |
| PROC-CITE-CONVENTION-ID-1, PROC-MIGRATION-ROLE-GRANTS-1, SPIRIT-ROBUSTNESS-1 | House rules with no outside standard to compare. |

## Addresses that could not be reached

www.rfc-editor.org, datatracker.ietf.org, www.ietf.org, www.w3.org, top10.owasp.org, pyyaml.org,
martinfowler.com, www.edpb.europa.eu, www.legislation.gov.uk, www.pcisecuritystandards.org,
www.smashingmagazine.com and ec.europa.eu. The first six were read as copies.

Seen in another area and not changed: GO-WEB-STRUCTURED-ERROR-RESPONSES-1 also says "alongside the
required members" about RFC 9457.

## Files to make again when this lands

- `crates/rules/CORPUS_LOCK.toml`, with `camerata corpus lock`: 26 rules carry a new version.
- `crates/server/tests/fixtures/count_surfaces/before.json`, with `CAMERATA_WRITE_COUNT_SURFACES=1`.
  Its test (`every_count_of_the_pdf_data_the_workbook_and_the_json_is_as_it_was_before_285`) is **red
  on this branch**, because the file holds a digest that includes the version of the rule library and
  the sources on the rules sheet. Any change to a rule moves it. No count moved: the entries were
  compared one by one with the old rules, and the only ones that differ are the library version and
  the source lists of four rules on the rules sheet.
