# Rules that only describe a habit: which ones should also name a problem

Date: 2026-12-22. Issue #1666, step 1. The Product Owner checked it the same day and accepted it with
five changes, which are worked in here. No rule is changed yet.

## For the owner: one page

**What it is about.** 144 of our 456 rules can say "this app does it both ways" and can never say
"this is wrong". For most of them that is right. For some it is a gap: when an app does the bad thing
everywhere, that rule has nothing to report. The inspector may still notice it, but nothing makes sure of it.

**What changes in a report.** 19 rules would report the bad way as a problem, also when the whole app does
it. 88 rules stay as they are and 2 belong to other issues. One rule goes the other way and stops
calling an app wrong because it has no cache.

**The five that matter most for a small web app**

| | What the report would say | Rule |
|---|---|---|
| 1 | The app has a service or data layer, and these handlers go around it. | JAVASCRIPT-EXPRESS-THIN-CONTROLLERS-1 |
| 2 | Text is escaped by hand and joined into a database query. | SEC-NO-RAW-SQL-CONCAT-1 |
| 3 | A Redux reducer calls a server or makes an id. | JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1 |
| 4 | The code changes a part of the page that Vue draws itself, so the change is lost. | JAVASCRIPT-VUE-NO-DIRECT-DOM-1 |
| 5 | Nothing any more about a missing cache. A small app does not need one. | ARCH-HOT-READ-CACHE-1 |

**One question is left. The Product Owner recommends yes.**

Do these 16 rules get their problem mark? They are the rules of the table below without the three on
handlers, which follow an answer the owner already gave. Each mark is narrowed so that correct code next
to it stays silent, and each has an upper limit for the severity.

**What is settled (2026-12-22)**

- **Database calls in handlers.** The owner's answer on #1221 decides it. An app that calls its database
  directly everywhere has no problem. An app that has a layer and goes around it has one.
- **Two writes that belong together** are the new rule ARCH-MULTI-WRITE-ATOMIC-1 (#1664). So
  ARCH-EXPLICIT-TX-1 stays as it is, because two rules for one fault would contradict each other.
- **A missing or simpler cache** is no problem.
- **Database row types** may be returned directly when the app has no separate business layer.
- **ARCH-EXPAND-CONTRACT-1 and SUPABASE-RLS-INITPLAN-1** stay as they are.

## The rules that change

Ordered by how common the code is in a small JavaScript or TypeScript app on Supabase, then the other
stacks. The order is a judgment, no count of real apps stands behind it.

How to read the kinds: `defect` has no good exception. `default_with_exceptions` has one recommended way,
other ways that are fine and at least one that is a problem.

"Goes around the layer that the app has" is a new option for the rules on handlers. An app has a layer when
at least two thirds of its database calls go through it. All places that go around it are one finding.

| Rule | New kind | Option that becomes a problem | Severity | Older rule that already reports it | Why |
|---|---|---|---|---|---|
| SEC-NO-RAW-SQL-CONCAT-1 | `defect` | "Escape special characters, then concatenate as before" | medium to critical (medium when every value is escaped) | The rule itself reports plain joining today. PYTHON-, GO-, JAVA- and CSHARP- rules on SQL say the same for their stacks. | OWASP strongly discourages escaping by hand and the rule rejects it in its own words. Quoted table and column names stay allowed, because a parameter cannot carry them. |
| JAVASCRIPT-EXPRESS-THIN-CONTROLLERS-1 | `default_with_exceptions` | New option: "Goes around the layer that the app has" | low to medium | ARCH-HANDLER-NO-DB-1 and the other layer rules. One place is reported at most once. | A rule that lives in the layer is skipped where a handler goes around it. An app with no layer is fine, so "Business logic and DB access in route handlers" gets no mark. The same decision written twice stays with ARCH-SINGLE-SOURCE-LOGIC-1. The cited Express page does not say this, so the text must call it our own advice. |
| JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1 | `defect` | "Side effects performed directly in reducers" | low to medium | None. JAVASCRIPT-REDUX-NO-STATE-MUTATION-1 covers changed state only. | The Redux style guide lists it among its essential rules. A `console.log` is a grey area there and must not be reported. |
| JAVASCRIPT-VUE-NO-DIRECT-DOM-1 | `default_with_exceptions` | "Directly manipulate the DOM", limited to changing an element that Vue renders | low to medium | SEC-NO-UNSAFE-HTML-SINK-1 for unsafe HTML only. | Vue overwrites the change at the next update. Focus, measuring and a library started on a template ref are documented and stay fine. |
| JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1 | `default_with_exceptions` | "Direct DOM manipulation", limited to changing an element that a template binding controls | low to medium | SEC-NO-UNSAFE-HTML-SINK-1 for unsafe HTML only. | Same reason. Native methods inside a render callback are documented by Angular and stay fine. |
| JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1 | `default_with_exceptions` | "Implement auth logic in controllers", limited to the sign-in and role check | low to medium | ARCH-SERVER-AUTHZ-1 reports a route with no check at all. | A check that each method must remember is forgotten one day. A check on one loaded record belongs after the loading and stays fine. The review recommends the same mark. |
| JAVASCRIPT-NEST-THIN-CONTROLLERS-DELEGATE-1 | `default_with_exceptions` | New option, as for Express | low to medium | As for Express. | Same reason as for Express. |
| JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1 | `default_with_exceptions` | New option: input used with no check | medium to high | ARCH-BOUNDARY-VALIDATION-1 reports the same place. | The rule has no option for "no check" today. Checks written by hand are correct code and stay fine. The gain is a fix written for Nest. |
| PYTHON-ORM-EAGER-LOAD-1 | `default_with_exceptions` | "Rely on lazy loading and per-item relationship access", limited to a loop whose length grows with the data | low to medium | SQL-DB-NPLUSONE-1 reports the same place. PYTHON-DJANGO-SELECT-RELATED-1 for Django. | One query for each row gets slow with real data. A short fixed list and the `FETCH_PEERS` mode of Django 6.1 are fine. |
| PYTHON-DJANGO-FORMS-SERIALIZERS-VALIDATE-1 | `default_with_exceptions` | New option: input used with no check | medium to high | ARCH-BOUNDARY-VALIDATION-1 reports the same place. | Its two other options do check, by hand or with `full_clean()`. Marking them would call checked input wrong. |
| PYTHON-TESTING-MOCK-BOUNDARIES-1 | `default_with_exceptions` | "Patch at the canonical definition path regardless of import style", limited to a name the tested module imported with `from` | low to medium | None | The patch does nothing and the test runs the real code. After `import lib` the same patch is right, as the corrected text already says. |
| JAVA-SPRING-VALID-REQUEST-VALIDATION-1 | `default_with_exceptions` | New option: input used with no check | medium to high | ARCH-BOUNDARY-VALIDATION-1 reports the same place. | Its two other options do check, in the controller or in the service. Since Spring 6.1 a constraint on a request parameter works without `@Valid`. |
| RUBY-RAILS-NO-SECRETS-IN-CODE-1 | `defect` | "Store secrets in plain-text config or initializer files committed to git" and "use a .env file committed to git" | high to critical | SEC-NO-HARDCODED-SECRETS-1 and SEC-NO-SECRET-FILE-1 report the same places. | The title already says never. Placeholders, test values and the encrypted credentials file are fine. |
| GO-GOROUTINE-LEAKS-DEFER-CLEANUP-1 | `default_with_exceptions` | New option: a goroutine started for a request that nothing ever ends | medium to high | None | Memory grows until the server stops. The present second option (closing at the end of the function) stays unmarked, because inside a loop it is the right way. A worker that lives as long as the program is fine. |
| GO-GRPC-PROTO-GENERATED-IMMUTABLE-1 | `default_with_exceptions` | "Generated code is hand-edited to add helper methods or tweak types" | low to medium | None | The next generator run deletes the edit, and the file itself says not to edit it. Report it only with proof: something in the file that its `.proto` does not have. |
| RUST-AXUM-HANDLERS-THIN-DELEGATE-1 | `default_with_exceptions` | New option, as for Express | low to medium | As for Express. | Same reason as for Express. The only source of the rule says the opposite, so it needs another one or a mark as our own policy. |
| RUST-AXUM-EXTRACTORS-VALIDATE-1 | `default_with_exceptions` | New option: input used with no check | medium to high | ARCH-BOUNDARY-VALIDATION-1 reports the same place. | Checking inside the handler or the service is still checking and stays fine. |
| RUST-SQLX-CONNECTION-POOL-SIZED-1 | `default_with_exceptions` | "Create a new connection for each query", limited to a running server | medium | None | Each query pays for a new sign-in and the database runs out of connections. A pool with default settings and a one-time script are fine. |
| RUST-DIOXUS-5 | `default_with_exceptions` | "Side effects run directly in component body" | low to medium | None | The effect runs again at every render. Its two other options are ways that work. |

### Where this differs from the first list

- **ARCH-EXPAND-CONTRACT-1 stays.** The problem is a breaking database change released together with the
  code. An inspection sees the files and not the releases, so it would have to guess. For an app with a
  short maintenance break it is also correct. No rule reports a change that throws data away, so that is a
  new story, #1709.
- **ARCH-EXPLICIT-TX-1 stays.** It is not on the first list. This table first proposed a mark for it. The
  fault belongs to ARCH-MULTI-WRITE-ATOMIC-1 (#1664). One call to a database function (`rpc`) and writes that
  do not depend on each other must stay silent there.
- **SUPABASE-RLS-INITPLAN-1 stays.** It was settled in October: the plain call is correct on a small
  table and only costs time on a large one. The rule is also switched on by hand only, so a new kind
  alone would report nothing. Should the owner want it in every report, the way is "low" at most and a
  new default, as advice on speed.
- **The validation rules need a new option** (Django, Spring and Axum on the first list, and Nest). None of them has an option for "no check at all".
  Their present options all check the input somewhere. Marking one of those would call correct code wrong.
- **The goroutine rule needs one too.** Its second option is about closing files at the end of a function.
- **Four rules are added** that the first list does not name: JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1,
  PYTHON-TESTING-MOCK-BOUNDARIES-1, GO-GRPC-PROTO-GENERATED-IMMUTABLE-1 and RUST-DIOXUS-5.

## The other direction: rules that call a small app wrong

**ARCH-HOT-READ-CACHE-1, accepted.** Today three of its four options are problems, so an app without a cache, with a
time limit only or with clearing only is always wrong. The change:

| Option | Today | Proposed | Why |
|---|---|---|---|
| No cache | problem | fine | The rule itself says that it "works fine at low volume". A repository does not show the traffic. |
| Time limit only | problem | fine | Right wherever a short delay is acceptable, such as a public list. |
| Clearing on write only | problem | fine | Right when every write goes through the app. |
| Both | recommended | recommended | No change. |

The kind becomes `decision`. The text also stops naming permission checks among the things to cache, because
its own source says to read security data from the main store. The review confirmed that point. What a person
sees after a save is ARCH-CACHE-REFRESH-1 (#1671).

**ARCH-REPO-RETURNS-DOMAIN-1**, accepted. The rule applies only where the project has a separate
business layer. A plain class that an ORM saves counts as a domain type.

Smaller points, for the session that builds step 2:

- **ARCH-IDEMPOTENCY-KEYS-1** treats a contact form that may send an email twice like a double charge.
  Proposal: at most medium unless money moves.
- **ARCH-MIDDLEWARE-FIRST-1** calls a helper at the top of each handler a problem. A sign-in check inside each
  server action or route is right and must stay silent. That agrees with #1698, where the check next to the
  data is what we ask for. It is built with choice 3 on #1221.
- **Seven rules of the same family have a problem mark and no upper limit**, so an app without a layer
  gets a high problem for a question of order: CSHARP-ASPNETCORE-THIN-CONTROLLERS-1,
  JAVA-SPRING-THIN-CONTROLLERS-1, PYTHON-SERVICE-LAYER-1, PYTHON-FLASK-SERVICE-LAYER-1,
  PYTHON-DJANGO-FAT-MODEL-SERVICE-1, RUBY-RAILS-SKINNY-CONTROLLERS-1 and GO-HANDLER-SERVICE-REPOSITORY-1.
  They get the same new option and the same limit as the three rules on handlers here. One place is
  reported at most once by all of them and the five layer rules together.

The rules in this direction that the review table already holds are not repeated.

## The rules that stay as they are

### Any small JavaScript or TypeScript app on Supabase (21)

| Rule | Why it stays |
|---|---|
| ARCH-TYPED-PATH-PARAMS-1 | Already with the owner in the review table, so it is not asked here. If the answer is yes, limit it to numbers and dates: an id passed as text into a safe query is correct code. |
| ARCH-UTC-TIMESTAMPS-1 | Several types name a moment without doubt. SQL-TIMESTAMPTZ-1 already reports the column that loses its zone. |
| UI-UTC-DATES-1 | Local time and UTC are both right for some apps. A fixed check already reports a date shown in no stated zone. |
| UI-IMAGE-COMPONENT-1 | Already with the owner: the image component of the framework becomes an equal answer. |
| ARCH-EXPLICIT-TX-1 | It asks who owns the transaction. A missing one is ARCH-MULTI-WRITE-ATOMIC-1 (#1664). |
| SUPABASE-RLS-INITPLAN-1 | On the first list. Stays, see "Where this differs from the first list". |
| ARCH-EXPAND-CONTRACT-1 | On the first list. Stays, see "Where this differs from the first list". |
| SQL-DB-INDEX-2 | Adding an index after measuring is good practice. |
| PROC-CI-MIGRATION-HYGIENE-1 | A small team can review migrations by hand. The Supabase tool already keeps the list of applied ones. |
| PROC-MIGRATION-ROLE-GRANTS-1 | Already with the owner: a house rule with no source. |
| ARCH-OBSERVABILITY-CORRELATION-ID-1 | The owner ruled on 2026-10-12 that it stays a decision. |
| JAVASCRIPT-CONST-DEFAULT-1 | Style. Nothing breaks. |
| JAVASCRIPT-TESTING-UNIT-COLOCATION-1 | A separate `tests` folder is just as good. |
| JAVASCRIPT-TESTING-INTEGRATION-LOCATION-1 | Both places are good. The review asks to keep it. |
| JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1 | Two known schools of testing. The review asks to keep it. |
| JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1 | A skipped test with a link to its issue is a choice a team may make. |
| TESTING-AS-DOCUMENTATION-1 | Naming style. |
| TESTING-BEHAVIOR-NOT-IMPLEMENTATION-1 | Tests of inner steps cost upkeep and still have uses. |
| TESTING-FAST-UNIT-TESTS-1 | Tests against a local database are a valid choice. |
| ARCH-TRIGGER-ENV-1 | Three ways to release, each used by good teams. |
| ARCH-TRUNK-SYNC-1 | Already with the owner: which direction becomes the default. All four ways are valid. |

### Express, Nest, Redux and Angular (9)

| Rule | Why it stays |
|---|---|
| JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1 | Already with the owner: two Express pages disagree. JAVASCRIPT-ASYNC-REJECTION-HANDLED-1 reports the request that never ends. |
| JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1 | Repeating a log line is untidy, not wrong. |
| JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1 | A plain object made with `new` is often right, and code alone does not show when it is not. |
| JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1 | The review asks to keep its kind. The guide names exceptions. |
| JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1 | A question of degree. |
| JAVASCRIPT-ANGULAR-LAZY-LOADING-ROUTES-1 | A small app may load everything at once. |
| JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1 | Both modes are supported. It is about speed in large pages. |
| JAVASCRIPT-ANGULAR-SMART-PRESENTATIONAL-PATTERN-1 | Our own advice. The review asks to keep it. |
| JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1 | A request made in a component works. It is about reuse. |

### Python (4)

| Rule | Why it stays |
|---|---|
| PYTHON-FLASK-APP-FACTORY-1 | The Flask quickstart itself uses one global app. |
| PYTHON-TESTING-AAA-STRUCTURE-1 | Test style. |
| PYTHON-TESTING-FILE-NAMING-1 | pytest lets a project set its own pattern. |
| PYTHON-TESTING-PARAMETRIZE-1 | Test style. |

### Ruby (6)

| Rule | Why it stays |
|---|---|
| RUBY-CONCERNS-JUDICIOUSLY-1 | The limits are our own numbers. |
| RUBY-FROZEN-STRING-LITERAL-1 | Style. No page we cite demands it. |
| RUBY-SMALL-METHODS-1 | The limit is our own number. |
| RUBY-TESTING-AAA-STRUCTURE-1 | Test style. |
| RUBY-TESTING-INTEGRATION-LOCATION-1 | Controller specs are discouraged and still supported. |
| RUBY-TESTING-UNIT-FILE-LOCATION-1 | Folder layout. |

### Java (6)

| Rule | Why it stays |
|---|---|
| JAVA-SPRING-CONFIGURATION-PROPERTIES-1 | `@Value` is a supported way to read settings. |
| JAVA-TESTING-AAA-STRUCTURE-1 | Test style. |
| JAVA-TESTING-ASSERTIONS-ASSERTJ-1 | Choice of a library. |
| JAVA-TESTING-INTEGRATION-TEST-LOCATION-1 | Both layouts are supported by the build tools. |
| JAVA-TESTING-MOCK-BOUNDARIES-1 | Mockito itself allows mocks of concrete classes. |
| JAVA-TESTING-NAMING-1 | Naming style. |

### Go (7)

| Rule | Why it stays |
|---|---|
| GO-ACCEPT-INTERFACES-RETURN-STRUCTS-1 | Go documents an exception, so code alone does not decide it. |
| GO-ERROR-WRAPPING-WITH-FMT-W-1 | The Go team says when not to wrap an error. |
| GO-SMALL-INTERFACES-1 | A question of degree. |
| GO-TESTING-BLACK-BOX-PKG-TEST-1 | Go supports both kinds of test package. |
| GO-TESTING-COLOCATED-TEST-FILES-1 | The Go tool finds tests in other folders too. |
| GO-TESTING-MOCK-AT-INTERFACE-BOUNDARY-1 | Swapping a global works while tests run one at a time. |
| GO-TESTING-TABLE-DRIVEN-T-RUN-1 | Test style. |

### C# (5)

| Rule | Why it stays |
|---|---|
| CSHARP-IENUMERABLE-COLLECTIONS-1 | Returning a list is common and correct. |
| CSHARP-RECORDS-IMMUTABILITY-1 | Classes with setters are ordinary C#. |
| CSHARP-SMALL-FOCUSED-INTERFACES-1 | A question of degree. |
| CSHARP-TESTING-MOCK-AT-BOUNDARY-1 | The Moq page does not limit mocks to interfaces. |
| CSHARP-TESTING-SEPARATE-UNIT-PROJECT-1 | One test project with categories works. |

### Rust (18)

| Rule | Why it stays |
|---|---|
| RUST-AXUM-TYPED-ERROR-RESPONSE-1 | Building the answer in the handler is correct, only repetitive. |
| RUST-DOMAIN-4 | `anyhow` everywhere is a fair choice for a small program. |
| RUST-DOMAIN-5 | A program with no async code is fine. RUST-TOKIO-NO-BLOCKING-IN-ASYNC-1 reports the harmful case. |
| RUST-PURE-STATE-TRANSITIONS-1 | Changing state in place is ordinary Rust. |
| RUST-SQLX-MIGRATIONS-CHECKED-IN-1 | Already with the owner: a third good option is missing. Look again once it is there. |
| RUST-DIOXUS-11 | How an app is split and deployed is a choice. |
| RUST-DIOXUS-2 | Dioxus documents properties written inline as the first form. |
| RUST-DIOXUS-7 | The guide turns any closure into a handler. The compiler catches the rest. |
| RUST-ENTITIES-11 | A missing relation costs comfort and breaks nothing. |
| RUST-ENTITIES-12 | A text column for an enum works. It is weaker typing. |
| RUST-ENTITIES-2 | Turning a table row into JSON directly is fine in a small service. ARCH-RESPONSE-FIELD-PROJECTION-1 reports a leaked field. |
| RUST-ENTITIES-5 | Stub functions are noise. The compiler reports a missing block. |
| RUST-ENTITIES-9 | SeaORM itself documents both directions. |
| RUST-SEAORM-RAW-SQL-ESCAPE-1 | Three workable ways. |
| RUST-TESTING-1 | A test file of its own works too. |
| RUST-TESTING-2 | A separate test crate is a valid layout. |
| RUST-TESTING-3 | Naming style. |
| RUST-TESTING-5 | The mock libraries support structs and modules too. |

### Rules about how our own agents work, which say nothing about a client (12)

| Rule | Why it stays |
|---|---|
| ORCH-ENV-GATED-QUALITY-1 | Already with the owner, question 2 of the review table. |
| ORCH-PREREVIEW-1 | Waits until the inspection is done, as the Product Owner ruled. |
| ORCH-AUTOCALLS-LEDGER-1 | Not inspected. |
| ORCH-CLEAR-WINNER-1 | Not inspected. |
| ORCH-MODEL-TIERING-1 | Not inspected. |
| ORCH-NO-NATURAL-BREAK-1 | Not inspected. |
| ORCH-OUTPUT-DIGEST-1 | Not inspected. |
| ORCH-REVIEWER-SPLIT-1 | Not inspected. |
| ORCH-TRAINING-CUTOFF-1 | Not inspected. |
| PROC-STORY-DOCS-1 | Not inspected. |
| PROC-CITE-CONVENTION-ID-1 | Not inspected. |
| SPIRIT-ROBUSTNESS-1 | Not inspected. |

### Handled by another issue (2)

| Rule | Where |
|---|---|
| ARCH-PARALLEL-INDEPENDENT-1 | #1642 |
| JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 | #1221 |

## How the rules were counted

- The 144 rules of this kind split into 109 with a recommended answer (`default = true`) and 35 without one.
  This table covers the 109.
- `default` does not switch a rule on or off. A rule is ticked in advance when it fits the stack, has a
  checked source or a policy mark and is not `opt_in_only`. So 25 of the other 35 are ticked and inspected too. I read
  their options as well: they are written as equal ways, and none needs a problem mark.

## For step 2 (Engineering)

Step 2 waits for the owner's yes and for #1706. The points were found by reading the code. No inspection was run.

1. **Severity.** When at least two thirds of the places follow a marked option, the finding starts at high
   (`crates/server/src/ai_audit/routing.rs`, `apply_alternative_decision`). Only `max_severity` lowers it.
   Every rule in the table needs one.
2. **Two good ways mixed.** Outside `decision`, a rule with no clear majority falls back to its default (or to
   the most common way), and places of the other options become departures
   (`crates/server/src/ai_audit/agent_finder/run/conventions.rs`). An app that mixes two good ways would then
   get problems for correct code. An app that mixes two good ways is a test for every changed rule.
3. **Places.** The finding for a habit names the first place only. The smoke test of the issue wants all handlers.
4. **Smoke test.** The Express example of the issue is replaced. The sample app has a service layer, and some
   handlers go around it. A second sample calls the database directly everywhere and stays silent.
5. **Rules that are never counted.** The engine skips a rule for the count of habits when it is `mechanical` or
   `architectural` or its name starts with `ORCH-`, `PROC-` or `SPIRIT-` (`is_semantic_multi_option_rule`). For 19 of the rules here
   the inspector gets the recommended text as the yardstick and the report never says "both ways". So a good
   second way, such as a separate `tests` folder, can be reported as a problem. This also means that a new kind
   changes little for SEC-NO-RAW-SQL-CONCAT-1 and RUBY-RAILS-NO-SECRETS-IN-CODE-1 by itself. #1706 is the issue for it.
6. **Fixed lists in tests.** `w14_corpus_schema_gates.rs` names SEC-NO-RAW-SQL-CONCAT-1. It is changed on purpose and in
   the open.
7. **Text corrections.** The review found mistakes of fact in rules of this table and left them to this issue.
   They are under "Left out" in the `park/corpus-fix-*` branches and in `FACTS.md` on `park/corpus-q1`. The sentence "Migrations
   are schema-only" in ARCH-EXPAND-CONTRACT-1 is one of them, although the kind of that rule stays.
