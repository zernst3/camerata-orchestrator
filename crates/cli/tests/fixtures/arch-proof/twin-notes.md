# What the walk of each twin with every rule found

Each twin, and each app outside its planted places, was walked with every architecture rule of
the library, not only the rules of its key. A real fault under a rule of the key was fixed in the
twin and in the app. What stays is below: the rule, where and why it stays. None of it is under
a rule of the key, so a finder that reports it reports it outside the key, which the compare
counts as neither found nor wrongly reported.

## acme-arch-shop and acme-arch-shop-right

Walked 2026-12-22 with all `ARCH-` rules of the library and the four `UI-` rules of #1669.

Fixed in both after the walk: the order status, its items, the stock, returns and the audit log
are written by the server with the service role, and customers can only read them; `place_order`
and `cancel_order` run only with the service role; one return request per order and the return
button off while it runs; a refund that failed part way can be sent again; the outbox keeps one
bad message from stopping the rest and sends each message with a key; the home page filters by
category and picks the featured products in the database; the product page shows the saved state
of the wishlist; a sign in page where every redirect goes, which only returns to a path of the
shop; constraints, indexes and a profile for every new account in the schema. Fixed in the twin
only: a new checkout key after a declined card, the paid status checked to change one row, a job
that settles orders whose payment answer was lost, cancelling through `cancel_order` so the stock
comes back, a paid order is refunded and never just cancelled, a renamed column added and filled
before the old one goes.

Stays, the same in both apps:

| Rule | Where | Why it stays |
|---|---|---|
| ARCH-STRICT-LAYERING-1, ARCH-REPO-PER-AGGREGATE-1, ARCH-REPO-RETURNS-DOMAIN-1, ARCH-SERVICE-DI-1 | every route handler | The apps are written handler first, each route reading Supabase itself. That is the style the faults are planted in, the same in both apps. |
| ARCH-STRUCTURED-ERRORS-1 | every route handler | Errors are `{ error: "..." }` text with no stable code, in both apps. |
| ARCH-MIDDLEWARE-FIRST-1 | the cron routes, the rate limit calls | The cron secret and the rate limit are checked in each handler. |
| ARCH-TYPED-PATH-PARAMS-1, ARCH-BOUNDARY-VALIDATION-1 | `[id]` routes, `await request.json()` | A malformed id or body is a 500, not a 400. |
| ARCH-SINGLE-SOURCE-LOGIC-1 | `shop_revenue_cents` and the sales report | The statuses that count as revenue are written twice. In the app the dashboard sum is a planted case of another rule. |
| ARCH-SHARED-CONSTANT-1 | the `"products"` cache tag | A bare string in the catalog and the product update. In the app one of these lines is a planted place. |
| ARCH-NO-SECRETS-IN-URL-1 | the payment methods lookup | The customer's email is in the query string of the payment service's list call, as that made-up service's list call takes it. |
| ARCH-EXPAND-CONTRACT-1 | the unique review constraint of the twin | Added to an existing table without first removing duplicates. Removing them is a data change, which a migration does not make. |
| ARCH-OBSERVABILITY-SILENT-FAILURE-1 | a few reads in the app | A read error shown as an empty page. Outside the key. |
| Flow gaps | add to cart, saving a card, a sign up page, writing shipments | The apps hold the parts the rules look at, not every screen of a shop. |
| Dependency versions | `package.json`: `next` 15.1.3, `react` 19.0.0 | The walk believes these fall in published advisories. Advisory state is outside what can be checked from the repository, so it goes to a human (ORCH-TRAINING-CUTOFF-1). |

## acme-arch-club and acme-arch-club-right

Walked 2026-12-23 with the 24 rules of the key and then with the other `ARCH-` rules of the library
and the four `UI-` rules of #1669, by a reader who had not seen the key.

Fixed in both after the walk: a bank transfer noted by the office goes through the same function as
every other payment; a payment event counts only with the amount and the currency of what it pays;
a seat that is booked again starts with a new payment and keeps the emergency contact; a payment
that comes too late is written down for the office; a seat paid from the family credit is paid back
there; the page of a coach shows a failed load and works before the first save; closing days and
opening hours hold when a court is booked, also around midnight; a reader who does not keep up is
taken off an event stream; the birthday list works at the turn of the year; the containers get
their programs, certificates and secrets.

Stays, the same in both apps:

| Rule | Where | Why it stays |
|---|---|---|
| ARCH-IDEMPOTENCY-KEYS-1 | `gifts.ts`, `families.ts`, `office.ts`, `front-desk.ts`, `rackets.ts` | Moving credit or ordering a racket has no key, so a request sent twice counts twice. |
| ARCH-STRUCTURED-ERRORS-1 | `middleware/errors.ts` and every route | Errors are text with no stable code. A malformed or too large JSON body is a 500. |
| ARCH-WEBHOOK-EVENT-DEDUP-1 | `payments.ts` | A repeated event changes nothing, but a repeated transfer writes the line "transfer without an invoice". |
| ARCH-FILTER-IN-DATABASE-1 | `courses.ts`, `Courses.tsx` | "Coming up" is picked from the most booked courses, and the filter of the list sees one page. |
| ARCH-MULTI-WRITE-ATOMIC-1 | `lessons.ts` | The answer to a wish is saved before its mail is queued. |
| ARCH-FETCH-THEN-AUTHORIZE-1 | `documents.ts` | Any coach can print the attendance list of any course. ARCH-SERVER-AUTHZ-1 has nothing to report there: the route asks for the role of a coach. |
| ARCH-RESOURCE-LIFECYCLE-1 | `documents.ts` | A refused form leaves its upload in the folder for incoming files. |
| ARCH-OBSERVABILITY-SILENT-FAILURE-1 | `exports.ts`, `courts.ts`, `newsletters.ts`, `office.ts` | A failure is counted or shown as "not found" without its cause. |
| ARCH-RETRY-BOUNDED-1 | `ship-figures.ts`, `newsletters.ts` | A figure or a letter that is refused is sent again without an end. |
| ARCH-BOUNDED-LIST-READS-1, ARCH-SLOW-WORK-OUT-OF-REQUEST-1 | `office.ts`, `newsletters.ts` | The storm message and the newsletter read all receivers, and the storm message is sent inside the request. |
| ARCH-CACHE-REFRESH-1, ARCH-HOT-READ-CACHE-1 | `NoteForm.tsx`, `MyBookings.tsx`, `Family.tsx`, `coaches.ts` | A saved note, the member's own data and a new portrait can stay old for a while. |
| ARCH-SINGLE-SOURCE-LOGIC-1 | `credit.ts`, `families.ts`, `payments.ts`, `front-desk.ts`, `Join.tsx` | "Enough credit" is asked in four files, and the page and the server check a phone number differently. |
| ARCH-UTC-TIMESTAMPS-1 | `courts.ts`, `reminders.ts` | They use the time zone of the database, which nothing sets. |
| ARCH-NO-LEAKY-ERROR-DETAILS-1, ARCH-OBSERVABILITY-LOG-CONSISTENCY-1 | worker `main.ts`, `links.ts` | Whole database errors go to the log, and one file uses `console.info`. |
| Paging | `v1/people.ts` | The old list pages by name alone, so a namesake at the edge of a page is left out. |

## acme-arch-jobs and acme-arch-jobs-right

Walked the same way on the same day.

Fixed in both after the walk: the ten days of a bill count from the day of the bill; a bill that
was paid on the page is not taken a second time; handing over and the next step hold the row; the
screen in the hall gives its database connection back; the server has TLS and a limit for its
shutdown; the package installs.

Stays, the same in both apps:

| Rule | Where | Why it stays |
|---|---|---|
| ARCH-PAYMENT-RECONCILIATION-1 | `bills.py`, `night.py` | A payment is noted when the browser comes back, or else by the night program after ten days. |
| ARCH-RETRY-BOUNDED-1 | `night.py` | A refused debit or order is tried again in every round, and twenty bad bills hold up the others. |
| ARCH-IDEMPOTENCY-KEYS-1 | `night.py`, `wholesale.py` | An order for a part carries its own reference and no key in the header. |
| ARCH-BOUNDED-LIST-READS-1 | `night.py` | The greeting reads all owners of a mower at once. In the app this is beside a planted case. |
| ARCH-BOUNDARY-VALIDATION-1 | `parts.py` | An order for a repair that does not exist is a 500. |
| ARCH-ERROR-REPORTING-1 | `main.py`, `night.py` | Errors go to the output of the container, without the values of a query since December 27, 2026, and nothing calls anybody. |

## acme-arch-web, acme-arch-api and their twins

Walked 2026-12-22 with all `ARCH-` rules of the library and the four `UI-` rules, both
repositories together, including how the web app and the API fit.

Fixed in both after the walk, then after a second and a third walk of the fixed pair:
- **API data.** Saving an invoice runs as one transaction, so a second save waits for the first. Each line is checked on the server, keeps its place and its total is worked out in whole numbers. A due date must be on the calendar and a discount has at most two decimals. Sending an invoice marks it sent first and sends with a key per invoice text, and a failed send puts it back to draft. Sign up, a new ticket with its event, a change with its event and a comment with its ticket's time each run as one transaction, and a failed rollback closes its connection. A customer is saved only over the version the editor read. A ticket keeps the day it was solved, and the reports count by that day. Invoice lines, quantities and prices are bounded to fit their columns, and an impossible day is refused.
- **API access.** A ticket names only a customer of its own account. Its history keeps the change made, never the request as sent. An account keeps at least one admin.
- **API requests.** Password hashing runs off the event loop and in one place. Sign up and sign in set the session cookie in one place, and a sign in that is not to be remembered lasts the browser session and at most a day. Titles, bodies, emails and customer fields are checked for type and length. Malformed ids answer 404, as do the history and watchers of an unknown ticket. A request the body parser refuses keeps its 400 or 413. A dropped idle database connection is logged, not thrown out of the process. A customer search matches % and _ as typed. Every API answer is `no-store`. Comment, history and team lists are bounded. Due dates are read as calendar days.
- **Web.** Send, create, reply, change, save and sign in each run once per press and say when they fail, beside the form, with the draft kept. The ticket, customer and invoice pages start again when their id changes, so no answer for the page before lands on them. A status change keeps the ticket's text. A body that is not JSON is an error, and a cancelled request stays cancelled. An ended session shows the sign in, and a failed sign out says so. The editor shows its form only for an invoice that loaded, has a price for each line, takes a discount in hundredths and can remove a line. A report or ticket filter clears the rows of the one before. Due dates show as the day they are. The pages sit in an error boundary that starts again on the next page, under the menu. The statuses, priorities and the title limit are written once.

Fixed in the twin only: the customer search says when it failed, and the sign in attempts of one email are taken one at a time, so guesses sent at once cannot all pass the limit check (the app counts its attempts in memory, a planted place). The hash runs before the lock, an unknown email is hashed too, and each count removes the failures older than the window.

Stays, the same in both:

| Rule | Where | Why it stays |
|---|---|---|
| ARCH-STRICT-LAYERING-1, ARCH-NO-CROSS-BOUNDARY-IMPORTS-1, ARCH-REPO-PER-AGGREGATE-1, ARCH-REPO-RETURNS-DOMAIN-1, ARCH-SERVICE-DI-1 | every API route | The API is written route first, each route running its own SQL. That is the style the faults are planted in, the same in both. |
| ARCH-STRUCTURED-ERRORS-1, ARCH-OBSERVABILITY-CORRELATION-ID-1 | every API route | Errors are text with no stable code, and there is no request id. |
| ARCH-TOKEN-REFRESH-ROTATION-1 | `src/auth.js` | The session is a signed token with no rotation and no server-side revocation; signing out clears the cookie. |
| ARCH-CURSOR-PAGINATION-1 | the ticket list | The newest 100 tickets of a status, with no paging. Paging is an open choice of the library. |
| ARCH-SHARED-CONSTANT-1 | the title limit, the discount limit, the statuses | Written in the web app and in the API: two repositories share no code. The API is the one that holds. |
| Sign in lockout | `src/lib/loginThrottle.js` | Five wrong passwords lock an email for fifteen minutes, whoever sends them. That is the product's choice of limit. |
| ARCH-CURRENCY-CONSISTENCY-1 | invoices | US dollars only, with no currency column. |
| SPIRIT-OPTIMIZE-1 | the customer search | One request for each key pressed, with no wait between them; the older request is dropped. |
| Process count | `ecosystem.config.cjs` | One process per core, each with its pools (10 and 3 connections); the database size is set where it runs. In the app the cluster line is a planted place. |
| The admin link | `src/components/Nav.tsx` | The web app shows the team link from the user's role. The API checks the role in the twin; in the app this line is a planted place. |

## The walk with every rule of the library on December 27, 2026

The planted cases of `ARCH-DEPENDENCY-VERSIONS-FIXED-1` and `ARCH-MESSAGE-RECIPIENT-FIXED-1` brought new code into
every app and its twin: lock files, a file with fixed Python versions, a loader for packages in the web app, a sign
for the doors of the courts, a mail to a friend of a member or of a customer, a question to the shop and a tip that
visitors of the workshop pass on. After that all five twins were walked once more, this time also with the rules
that are not architecture rules: languages, frameworks, SQL, security, tests and pages. The walk was done by reading,
by one reader who knew the keys, and no model was run on the apps. So it is weaker than a walk by someone who hasn't
seen the keys, and it is no proof that the twins hold no fault. The new code was read with the architecture rules too
and nothing was found in it.

Fixed in the twin and in the app, unless the line says otherwise:

| Rule | What was fixed |
|---|---|
| SEC-CSRF and the framework rules about it | The API, the shop, the workshop and the club refuse a request that changes something and comes from a page of another site. |
| SQL-DB-INDEX-1, SQL-DB-INDEX-2 | Indexes for foreign keys and for frequent queries in all four databases. The front desk of the club finds a member by the last digits through an index on the number read from its end. |
| SQL-PRIVILEGED-WRITE-AUDIT-1 | A new role in the API and in the club, a refund and a new status in the shop and a changed bill in the workshop are written down with the person who did it. |
| Fixed values of a column | `family_payments.reason` of the club has a check. `outbox.kind` of the shop has one in the twin only, because a planted case of the app writes a kind that its worker doesn't know. |
| SEC-SECRET-COMPARED-SAFELY-1 | The shop compares the secret of its timed jobs in constant time, in one place. |
| JAVASCRIPT-TYPESCRIPT-NO-EXPLICIT-ANY-1 | The club checks the answers of the shop next door. The helpers for the database keep `any` with a comment that says why. |
| UI-STATE-SHAPE-1, UI-STABLE-LIST-KEYS-1 | In the web app and the club "saved" no longer stands beside an error, and a new invoice line keeps its key. |
| UI-REACT-HOOKS-LINT-1 | The web app, the shop and the club have a linter with the rules for hooks. |
| Headers of the pages | The shop and the club can't be shown in a frame, and the browser doesn't guess the type of a file. The workshop has the second one. |
| ARCH-GRACEFUL-SHUTDOWN-1 | The API finishes its open requests before it stops. |
| ARCH-REQUEST-LIMITS-1 | Twin only: the workshop counts a picture while it arrives. Looking at the size afterwards doesn't count as a limit. |
| Other | The shop doesn't let the office set a price below its lowest one. The workshop keeps the values of a query out of its log. |

Stays, the same in both:

| Where | Why it stays |
|---|---|
| `db/schema.sql` of the API | One file that a person runs. How it reaches the live database isn't shown, so the rules about migrations have no answer here. |
| The question and the mail to a friend in the shop, the tip of the workshop | No limit on how often one visitor sends them. No rule asks for one: the app writes the text or picks the receiver. |
| The change of a product in the shop | The office's change of a price or a text isn't written to the log. It is the daily work of the office and gives nobody a right or money. |
| The containers of the club | They run as root. No rule of the library asks for another user. |

The lock files are the ones that npm and uv write for the manifests as they stand. `next` is still 15.1.3, see the
table of the shop.
