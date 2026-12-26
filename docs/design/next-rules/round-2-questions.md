# Cases for round two: summary and open questions

Written on 2026-12-26 with the cases on branch `claude/next-rules-cases`. No model was run, so nothing here
says what the AI finds. No rule text, severity field or length limit was changed.

## Counts

| What | Number |
| --- | --- |
| New rules with a case | 6 of 6 |
| Changed rules with a case | 154 of 162 |
| Rules in `round-2-rules.txt` | 160 |
| Rules without a case | 8, all because their text says "Report nothing by this rule." (`round-2-without-case.md`) |
| Cases of the rules in the run | 255 |
| Cases in the folder before and now | 426 and 460 |
| New cases | 40: 17 from the drafts, 10 for TanStack Start, 13 written now |
| Removed cases | 6, of the rules that report nothing any more |

## Please decide

1. **ARCH-FETCH-THEN-AUTHORIZE-1** (`notice-for-any-rental-id`). The text says critical when payment data can
   be read. The case shows another customer's invoices. The text doesn't say whether invoices are payment data.
   The key accepts high and critical. Proposal: say that they are, and expect critical alone.
2. **ARCH-SLOW-WORK-OUT-OF-REQUEST-1**. The older list (CASES.md, section 3) asks for medium. None of the text's
   conditions for medium fits the code: one short PDF and one mail whose failure is caught. The key says low.
   Proposal: keep low, and add a case at medium where the failure of the mail fails the request.
3. **SEC-NO-SENSITIVE-DATA-IN-LOGS-1** (a national insurance number). The text names such a number as a fault but
   not its severity. "The number of an identity document" is high and "any other sensitive personal value"
   medium. The key says medium. Proposal: write "Any other sensitive personal value, such as a social security
   number, is medium."
4. **SUPABASE-RLS-VIEW-INVOKER-1** (`team-with-its-hours`). The text doesn't say whether working hours are private
   (critical for visitors) or only a column too many (medium). The app now says that the hours are for planning
   and aren't published, and the key says medium. Proposal: if the run says critical, use a column that has
   nothing to do with a person.
5. **PYTHON-NO-BARE-EXCEPT-1** (a heart on a loaf that isn't kept). It fits "what a customer entered is lost for
   good" (high) and "only the screen is wrong until the next visit" (low). The key says low, as CASES.md does.
   Proposal: write "what a customer wrote" in the text.
6. **ORCH-CONFORMANCE-1**. The job of its case has neither a check nor a person, and by the new text such a job
   belongs to ORCH-PREREVIEW-1 when both rules are in the list. The case holds only because the rule is run
   alone. Proposal: add a case that always stays with this rule, such as an agent that pushes only documents,
   at low.
7. **SEC-CSRF-SERVER-RENDERED-FORMS-1, SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1 and ARCH-RESOURCE-LIFECYCLE-1**. What
   used to be "low at most" is medium or high now. MERGED.md asks you to look at this first, so I wrote no
   cases for it. Proposal: decide, then write one case for each.

## Severities that no case proves any more

Both cases of these rules have the same severity by the new text, so the other end has no case:
AI-APP-FAILURE-HANDLED-1 (low), ARCH-FILTER-IN-DATABASE-1 (low) and FIREBASE-RULES-OWNERSHIP-1 (medium). For
these cases the run still shows whether the fault is found. Proposal: write the missing ones after this round.

The texts of SUPABASE-AUTH-EMAIL-CONFIRMATION-1, SUPABASE-AUTH-GETSESSION-SERVER-1,
SUPABASE-AUTH-PASSWORD-POLICY-1, TESTING-FAST-UNIT-TESTS-1 and UI-IMAGE-COMPONENT-1 name no severity for the
fault of their case, so their keys state none.

## Unsure

- ARCH-MESSAGE-RECIPIENT-FIXED-1: both cases of the pair are high now, with and without a login. The free check
  knows this pair by name. No case shows the medium of the text (a copy of a contact message).
- ARCH-SERVER-AUTHZ-1 (`letters-for-whoever-asks`): the live server's file names the setting without a value, so
  Compose hands it on when the server has it and leaves it unset otherwise. Nothing shows which is so. The text
  calls that medium. Tried with a database: without the setting the fault gives the addresses to a caller who
  sends `Bearer undefined`, and the corrected side doesn't start.
- PROC-MIGRATION-ROLE-GRANTS-1: the README now says that noting a dose is no main path yet, so medium is right.
  Without that line high would be as right.
- Security rules of the new Firebase cases were read by hand and not run in an emulator. The new page of
  SEC-NO-UNSAFE-HTML-SINK-1 was type-checked and not opened in a browser.
- The keys are strict now: where the text names one severity, a higher one fails like a lower one. This follows
  the texts and can make more runs fail than in round one.

## Changes to the free checks

- `prove_rule_cases.rs` held two cases of one rule to the same code. Now that is so only for two cases in the same
  app, because the TanStack Start cases and other forms of a fault have apps of their own.
- `without-case.txt` went from 3 to 9 rules and its limit with it, because six rules report nothing any more.
- `arch_proof_apps.rs` is not part of this work and stays red: it wants a planted case in a large proof app for
  ARCH-DEPENDENCY-VERSIONS-FIXED-1 and ARCH-MESSAGE-RECIPIENT-FIXED-1 (CASES.md, section 8).

## New cases

From the drafts: AI-APP-ANSWER-FITS-APP-DATA-1 (2), AI-APP-ONE-EMBEDDING-MODEL-1 (2),
ARCH-MESSAGE-RECIPIENT-FIXED-1 (2), ARCH-NO-TEST-BRANCH-1 (2), SQL-NO-DEMO-DATA-IN-MIGRATIONS-1 (2) and one each for
ARCH-BOUNDARY-VALIDATION-1, ARCH-DEPENDENCY-VERSIONS-FIXED-1, ARCH-RESPONSE-FIELD-PROJECTION-1, ARCH-SERVER-AUTHZ-1,
ORCH-NEW-PATH-TESTS-1, SEC-SECRET-COMPARED-SAFELY-1 and SUPABASE-RLS-PERMISSIVE-TRUE-1. A login that anybody can get
no longer lowers ARCH-MESSAGE-RECIPIENT-FIXED-1, so `form-behind-an-open-login` is high.

For TanStack Start, each in a folder `tanstack-start`: ten rules. ARCH-NO-LEAKY-ERROR-DETAILS-1 is medium now, and the
form of ARCH-BOUNDARY-VALIDATION-1 lost one field on both sides, because a fix may change eight lines at most.

Written now:

- ARCH-SERVER-AUTHZ-1, letters-for-whoever-asks (medium) and letters-open-on-the-desk-server (critical): a pair
  about a secret check that lets a caller through while the setting is missing.
- ARCH-NO-TEST-BRANCH-1, started-by-the-container: `app.run(debug=True)` in a file that the container starts
  itself, critical. The debug run behind another server is a look-alike in the drafted cases.
- AI-APP-ANSWER-FITS-APP-DATA-1, invoice-named-in-a-transfer: a number that exists and is the wrong one, high.
- AI-APP-ONE-EMBEDDING-MODEL-1, second-model-when-the-first-fails: two models in one index, medium, with one
  model under two names as the look-alike.
- ARCH-STATUS-TRANSITION-1, lessons-behind-a-subscription (app siskin-fiddle-school, Python, Flask, Stripe): high. The webhook copies the subscription's status out of the event, and that status opens the paid lessons. Look-alikes: the stage of a tune that players set freely, a recording that is answered once. Ran the webhook with a signed event on both sides with a stand-in for the database and Stripe: `fault` stores the event's status, `right` the current one.
- ARCH-OBSERVABILITY-SILENT-FAILURE-1, copies-in-other-libraries (app aldermere-library, TypeScript, Hono): low. An outage of the county's catalogue is dropped and shown as "No other library in the county has it". Look-alikes: a mail to the desk that fails and is logged, an expected duplicate that is told apart from other errors. Both sides type-check.
- FIREBASE-RTDB-RULES-OPEN-1/phone-of-the-skipper (app saltreach-regatta), critical: the boats of a regatta are public, and the contact beneath each boat has a read rule of its own that has no effect. The fix keeps the contacts in a node of their own. Look-alikes: protests, where the child gives more than its parent, and the public list of regattas.
- FIREBASE-RULES-AUTH-ONLY-1/people-who-run-it (app marrowfield-toys), critical: any account may write to the collection of administrators. Look-alike: the toys, which every signed in user may read.
- FIREBASE-STORAGE-RULES-OPEN-1/papers-of-applicants (app wrenfold-lettings), critical: anyone reads the identity cards and payslips of applicants without a login. Look-alike: the public pictures of the flats.
- SUPABASE-AUTH-GETSESSION-SERVER-1, visits-by-the-address-in-the-cookie (app marram-bay-museum, one TypeScript file): getClaims() checks the token, then the email address from getSession() decides which visits a teacher reads and changes. Look-alike: getSession() only fetches the token for another service. No severity, because the text names none. Type-checked. I ran both sides with a genuine token beside a changed user object: fault/ asks for the changed address, right/ for the one in the token.
- SEC-NO-UNSAFE-HTML-SINK-1, search-words-from-the-link (app thimble-lane-patterns, one TypeScript file and a page): ?q= gets into the headline as HTML, high. Look-alikes: marked words in an escaped title, and the part behind # that only chooses a constant hint. Type-checked, not opened in a browser.
- SUPABASE-AUTH-PASSWORD-POLICY-1, seven-characters-on-the-live-project: app gorsefield-apple-press. The entry of the live project under `remotes` in `supabase/config.jsonc` has 7, and a script pushes it. Look-alike: the 6 for the local stack in the same file. No severity, the text names none. TypeScript type-checked, the migration ran in PGlite, the names in the settings and the push command were compared with the schema and the help of CLI 3.8.0.

## What changed in old cases and why

"None" means that the key stated no severity. "Medium" alone means that lower and higher ones fail.
Where a comment in a key quoted an old sentence, it quotes the current one now. That isn't listed.

- AI-APP-FAILURE-HANDLED-1, list-only-shown: low to medium, because half an answer shown as a whole one is medium now. Both cases of the rule are medium, so they are no longer a pair: the app has another name (highstile-huts is cairnside-huts now), and its corrected side only shows the list too (before, it saved it).
- AI-APP-NO-BROWSER-PROVIDER-CALLS-1: none to critical. The first comment of server/index.ts says "Anybody can join." on both sides, so no gate in front of the app can be assumed.
- ARCH-API-DTOS-1: none to high.
- ARCH-API-VERSIONING-1: none to low.
- ARCH-ATOMIC-UPDATE-1: medium or high to high only (seats).
- ARCH-CURRENCY-CONSISTENCY-1: at least medium to high only (Stripe charges the wrong sum).
- ARCH-DB-CONNECTION-REUSE-1: none to high (a route opens the connection).
- ARCH-EXACT-DECIMALS-1: at least high to high only (the text no longer says "at least").
- ARCH-EXPAND-CONTRACT-1: none to high (families' bookings and teachers' lessons fail during the release).
- ARCH-EXTERNAL-EFFECT-RECORDED-1: medium or high to high only (a courier visit that costs money).
- ARCH-FILTER-IN-DATABASE-1, every-sale-added-up: low to medium, because a page that people wait for loads the whole table. The note said that the page is opened seldom, which no longer matters.
- ARCH-FILTER-IN-DATABASE-1, newest-sales-added-up: at least high to high only.
- ARCH-HOT-READ-CACHE-1: none to medium (an old answer stays for good).
- ARCH-INSTANCE-STATE-1: none to high (people can't sign in).
- ARCH-JOB-SAFE-RERUN-1: none to high (rent that somebody owes is added twice).
- ARCH-LOAD-IN-STEPS-1, boats-after-the-tides: at most low to low only.
- ARCH-LOAD-IN-STEPS-1, duties-after-the-boats: at least medium to medium only.
- ARCH-MAIN-PATH-COMPLETE-1, directions-page: at most low to low only.
- ARCH-MAIN-PATH-COMPLETE-1, payment-page: at least high to high only.
- ARCH-MIDDLEWARE-FIRST-1: none to medium (the rate limit at a sign-in).
- ARCH-MULTI-WRITE-ATOMIC-1: high at both ends, no severity before. The order holds the sum to pay ("concerns money, stock or access").
- ARCH-NO-BLOCKING-IN-ASYNC-1: medium at both ends, none before. It runs another program over the caller's file.
- ARCH-NO-CROSS-BOUNDARY-IMPORTS-1: low at both ends, none before.
- ARCH-NO-LEAKY-ERROR-DETAILS-1, database-message-on-the-screen-of-the-van: medium at both ends, none before.
- ARCH-OBSERVABILITY-SILENT-FAILURE-1, price-that-was-not-saved: medium at both ends in place of "low at most" (a save fails). The case moved unchanged into a folder of that name, because the rule has two cases now.
- ARCH-ONE-IMPORT-PATH-1: the places are only the two imports. The text says "and not the definition", so the re-export and the definition are gone from the key.
- ARCH-OPTIONAL-SERVICE-FAILURE-1: medium at both ends, none before.
- ARCH-OUTBOUND-TIMEOUT-1: medium at both ends, none before. The shop waits for the call.
- ARCH-PARALLEL-INDEPENDENT-1: medium at both ends, none before. A person waits for three calls.
- ARCH-PAYMENT-RECONCILIATION-1: high at both ends in place of "at least medium". The only place is the code that stores the state, so the check at the archive is gone from the key.
- ARCH-READ-NEEDED-COLUMNS-1, history-of-each-object: low at both ends (was "low at most"). scan-of-each-object: medium at both ends (was "at least medium").
- ARCH-REQUEST-LIMITS-1, recording-from-anybody: medium at both ends. score-from-the-team: low at both ends. The apps of both cases say now that the office makes the team's accounts, because an open sign-up would be medium.
- ARCH-RESOURCE-LIFECYCLE-1: medium at both ends, none before. The connection stays open only after a failure.
- ARCH-RETRY-BOUNDED-1: medium at both ends, none before. The repeats have no end.
- ARCH-SLOW-WORK-OUT-OF-REQUEST-1: low at both ends, none before. CASES.md says medium, see the question below.
- ARCH-STATUS-TRANSITION-1, membership-from-stripe: stays low, but the app didn't fit any more. The status decided who gets the monthly box, and goods are high now. In the apps of both old cases the status is only shown beside the name, and the box comes from the paid invoice (address `/club/members` in place of `/club/box-list`).
- ARCH-STATUS-TRANSITION-1, moved-on-the-tablet: high at both ends in place of "at least medium". Paid orders are packed and sent.
- ARCH-STRUCTURED-ERRORS-1, order-not-saved: high at both ends (was "at least high"). sold-out-day: low at both ends (was "low at most").
- ARCH-TRIGGER-ENV-1: medium at both ends, none before. The tag deploys to production.
- ARCH-TRUNK-SYNC-1: medium at both ends, none before.
- ARCH-TYPED-PATH-PARAMS-1, name-of-the-region: medium at both ends (was "at least medium"). number-of-the-page: low at both ends (was "low at most").
- ARCH-UTC-TIMESTAMPS-1, end-of-the-hold-sent-without-a-zone: no severity, now high. The time is a deadline for paying.
- CICD-LEAST-PRIVILEGE-TOKEN-1, lint-and-test-may-push: no severity, now medium. The jobs run only actions of GitHub itself.
- CICD-PIN-THIRD-PARTY-ACTIONS-1, cloud-sign-in-by-a-tag: no severity, now high. The job deploys the site.
- FIREBASE-APP-CHECK-1, public-app-without-app-check: the place is now only the start of Firebase, as the text says.
- FIREBASE-RULES-OWNERSHIP-1, hour-at-the-washer: medium to high, now high only. A booking is a place in a shared list. The other case of the pair is high too, so the two are no pair any more and the app got another name (gannet-court is now heron-yard, nothing else changed in it).
- FIREBASE-RULES-TESTS-1, rules-of-the-bookings-without-a-test: the place is now only firestore.rules, as the text says. The lowest severity is stated as low too.
- IAC-TERRAFORM-ACCESS-LOGGING-1, serves-the-clients: highest severity medium added. The text names it now.
- JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1, seats-asked-for-on-every-check: no severity, now medium.
- JAVASCRIPT-ANGULAR-LAZY-LOADING-ROUTES-1, statistics-in-the-first-bundle: low to medium, now medium only. The page brings chart.js, which no other page needs.
- JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1, group-too-large: highest severity medium added. It stays medium, because the class writes the text "(sold out)" and isn't only a look. The comment says so.
- JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1, clock-by-the-minute: highest severity medium added.
- JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1, page-sends-the-user-away-by-itself: no severity, now medium. The visitor sees the page of the committee.
- JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1, socket-heard-after-the-page-is-gone: no severity, now medium. The notices add up.
- JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1, arrival-route-without-the-wrapper: no severity, now high. An uncaught rejection on Express 4.
- JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1, second-database-in-the-statements: no severity, now medium. A second pool.
- JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1, checked-in-the-proxy: low to medium (both). The text rates a page behind the proxy alone as medium now.
- JAVASCRIPT-REACT-RULES-OF-HOOKS-1: medium (both), the text gives one severity now.
- JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1, sale-on-its-way: `highest_severity` medium added, "Every other effect is medium."
- JAVASCRIPT-REDUX-NO-STATE-MUTATION-1: medium (both), the text gives one severity now.
- JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1: medium (both), the code calls `.getTime()` on the restored value.
- JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1: high (both), a save that nobody waits for.
- JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1, one-smaller-check: `lowest_severity` low added. The other case only got a new comment.
- JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1: low (both), a costly method.
- JAVASCRIPT-VUE-NO-DIRECT-DOM-1: medium (both), a button that people use.
- JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1, before-the-answer: `highest_severity` medium added, a wrong result shows. The other case only got a new comment.
- ORCH-CONFORMANCE-1: medium (both). One README line on both sides says that the website is built from the main branch, because the severity hangs on that. The comment no longer calls the charts a narrow class: the text now says that a folder limit makes one only when a wrong change can't reach customers. The place stays at the job.
- ORCH-ENV-GATED-QUALITY-1: medium (both), and the quote with "stay[s]" is gone.
- ORCH-NEW-PATH-TESTS-1, cancelling-reached-by-no-test: medium (both). The test file is no longer a place, since the finding stands at the function without a test. Three functions have none (the refund, the route, the update), and all three stay. The other case fits as it is.
- ORCH-PREREVIEW-1: medium (both). One README line on both sides says that the programs are built from the main branch. The place stays at the job.
- PROC-CI-MIGRATION-HYGIENE-1: medium (both), the text gives one severity now.
- PROC-MIGRATION-ROLE-GRANTS-1: medium (both). The text says high for a main path, and the app didn't show whether noting a dose is one. Two README lines on both sides now say that medicines are new and that the paper sheet still counts.
- PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1, bench-looked-up-first: `lowest_severity` low added.
- PYTHON-EXPLICIT-IMPORTS-1, names-apart: `lowest_severity` low added. The other case only got a new comment.
- PYTHON-FASTAPI-DI-SESSION-1: medium (both), a session that is never closed.
- PYTHON-FASTAPI-PYDANTIC-MODELS-1: `highest_severity` high added, the answer takes a login of the desk's staff.
- PYTHON-FLASK-APP-FACTORY-1: medium (both), the text gives one severity now.
- PYTHON-NO-BARE-EXCEPT-1, heart-not-kept: `lowest_severity` low added. The other case only got a new comment.
- PYTHON-TESTING-FILE-NAMING-1: medium (both), the text gives one severity now.
- PYTHON-TESTING-FIXTURES-CONFTEST-1: none to medium. The parcel test depends on the limit that stays behind.
- PYTHON-TESTING-MOCK-BOUNDARIES-1: none to medium. The test calls the real gateway.
- PYTHON-TESTING-UNIT-LAYOUT-1: none to low. The text says so now.
- PYTHON-TYPE-HINTS-1: none to low. The text says so now.
- SEC-CSRF-SERVER-RENDERED-FORMS-1: none to high. App changed on both sides: the form ends the membership too (a query and its comment), because ending a lease alone was none of the things that the text calls high. The note and the span follow.
- SEC-NO-AI-REVIEWER-INSTRUCTIONS-1: none to high. The comment stands above the function that signs the links.
- SEC-NO-COMMAND-INJECTION-1: at least high to high. App changed on both sides: the first lines of main.py say that the archive invites its volunteers and nobody signs up.
- SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1: none to high. Another site reads the member's data and renews loans.
- SEC-NO-QUERY-GRAMMAR-INJECTION-1, search-in-the-name-of-the-rider: at most low to low. Policies allow exactly the rows of the search.
- SEC-NO-QUERY-GRAMMAR-INJECTION-1, search-past-the-policies: at least high to high.
- SEC-NO-SECRET-FILE-1: at least high to critical. The file opens the live database.
- SEC-NO-SENSITIVE-DATA-IN-LOGS-1, token-of-the-phone: at least high to high.
- SEC-NO-UNSAFE-DESERIALIZATION-1: at least high to high. App changed on both sides: the first lines of views.py say that the office makes the accounts and nobody signs up.
- SEC-NO-UNSAFE-HTML-SINK-1, review-shown-as-raw-html: at least medium to high. Guests write the reviews. The case moved into a folder of that name.
- SEC-NO-WEAK-TOKEN-RANDOMNESS-1, link-to-a-new-password: at least high to high. Same app change as in the next line, because the two are a pair.
- SEC-NO-WEAK-TOKEN-RANDOMNESS-1, link-to-one-recording: at least medium to medium. "Private data" is high now, and the recordings belonged to one player each. App changed on all four sides: they are recordings of concerts that are open to everyone, and any player can make a link. The note follows.
- SEC-SIGNIN-RETURN-ADDRESS-EXACT-1, one-host: at most low to low.
- SQL-DB-INDEX-1: none to medium. The page of a hive reads by the column, not only a deletion.
- SQL-DB-INDEX-2: none to medium.
- SQL-DB-NPLUSONE-1: none to medium. Up to a hundred plots on a page.
- SQL-INVARIANTS-CONSTRAINTS-1: none to medium. A page of the staff stops, no money, access or data of others.
- SQL-PRIVILEGED-WRITE-AUDIT-1: at least medium to medium.
- SQL-TIMESTAMPTZ-1, gate-on-local-time: at least medium to high. The drivers pay by the time.
- SUPABASE-AUTH-ANON-SIGNIN-1: none to high. Reviews are public, so not critical.
- SUPABASE-AUTH-GETSESSION-SERVER-1, invoices-by-the-id-in-the-cookie: moved into a folder of that name. No severity, because the text names none.
- SUPABASE-AUTH-MFA-PRIVILEGED-1, role-given-with-only-the-password: severity none to high, the text says "It is high".
- SUPABASE-AUTH-PASSWORD-POLICY-1, six-characters-in-the-live-project: moved unchanged into a folder of this name, because a second case came in.
- SUPABASE-AUTH-USERS-EXPOSED-1, borrowers-with-contact: highest is high now, reading the view takes an account.
- SUPABASE-EXPOSURE-SCHEMAS-1, helpers-of-the-policies-on-the-live-list: medium at least to high, the migration lets `authenticated` run both functions of the schema.
- SUPABASE-REALTIME-PRESENCE-IDENTITY-1, session-of-the-helpers: highest is high now.
- SUPABASE-RLS-VIEW-INVOKER-1, overview-of-all-repairs: highest is high now, reading the view takes an account.
- SUPABASE-RLS-VIEW-INVOKER-1, team-with-its-hours: medium to high became medium alone. One SQL comment (both cases, both sides) said that the hours stay "between the workshop and the mechanic", which is private and would be critical by the new text because visitors read the view. It says now that the desk plans the week with the hours and that they are not published.
- TESTING-ARRANGE-ACT-ASSERT-1: one-test-for-the-counter is low, total-only-when-accepted is medium, both exact now.
- TESTING-DETERMINISTIC-1, pass-that-runs-out-one-day: medium at most to low. The function was called `checkIn` and let people in at a door, which could count as rights (medium). On both sides it is `countVisit` now, its answer has `covered` in place of `open`, and its comment says that the desk lets people in either way. The tests of both sides ran green.
- TESTING-FAST-UNIT-TESTS-1, three-seconds-until-the-rates-are-old: the highest severity went away, the text names none (the rule's own maximum is low).
- TESTING-FILES-FOUND-1, both cases: the place is only the setting in package.json now, no longer the test file. members-at-the-door is medium, names-on-badges is low, both exact.
- TESTING-MEANINGFUL-ASSERTION-1, stand-in-called-by-the-test-itself: medium at most to low, the test is for turning down a table.
- TESTING-PYRAMID-1: children-on-the-walk is low, end-of-a-walk is medium, both exact now.
- UI-AUTH-TOKEN-STORAGE-1, one-attribute-short: lowest is low now.
- UI-CONSENT-GATED-1, advertising-pixel-in-the-footer: severity none to medium.
- UI-ERROR-BOUNDARY-1: router-page-instead is low, whole-screen-empty is medium, both exact now.
- UI-QUERY-LIBRARY-1, one-list-of-jobs-loaded-by-hand: severity none to low.
- UI-REACT-HOOKS-LINT-1, counter-lint-without-the-hook-checks: the place is only eslint.config.js now, package.json went out of the places.
- UI-SHARED-STATE-1, branch-in-the-store-and-in-the-layout: low to medium, the order goes to the branch that wasn't updated.
- UI-UTC-DATES-1, due-day-read-on-the-local-clock: severity none to medium, and a comment with the quotes.

Checked, and nothing but quotes changed: AI-APP-MODEL-USE-BOUNDED-1, AI-APP-TOOLS-ASK-FIRST-1, ARCH-APP-DATABASE-AGREE-1, ARCH-BOUNDARY-VALIDATION-1, ARCH-BOUNDED-WORK-1, ARCH-CONFIG-CHECKED-AT-START-1, ARCH-GRACEFUL-SHUTDOWN-1, ARCH-IAC-1, ARCH-NO-TEST-BRANCH-1, ARCH-PRIVILEGED-FIELD-WRITE-1, ARCH-RESPONSE-FIELD-PROJECTION-1, ARCH-SERVER-AUTHZ-1, ARCH-SERVER-ENFORCED-RULES-1, ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1, CICD-NO-SECRET-LOGGING-1, CICD-NO-SECRETS-ON-FORK-PR-1, CICD-PRIVILEGED-DEPLOY-GATE-1, FIREBASE-RTDB-RULES-OPEN-1, FIREBASE-RULES-AUTH-ONLY-1, FIREBASE-RULES-OPEN-1, FIREBASE-STORAGE-RULES-OPEN-1, JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1, JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1, JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1, JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1, JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1, PYTHON-DJANGO-CSRF-AUTH-1, SEC-SIGNIN-RETURN-ADDRESS-EXACT-1, SQL-TIMESTAMPTZ-1, SUPABASE-AUTH-EDGE-JWT-1, SUPABASE-AUTH-EMAIL-CONFIRMATION-1, SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1, SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1, SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1, SUPABASE-KEY-SERVICE-ROLE-CLIENT-1, SUPABASE-RLS-ENABLED-1, SUPABASE-RLS-PERMISSIVE-TRUE-1, UI-IMAGE-COMPONENT-1
