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
| ARCH-NO-LEAKY-ERROR-DETAILS-1, ARCH-ERROR-REPORTING-1 | `main.py`, `night.py` | Errors go to the output of the container with their parameters, and nothing calls anybody. |
