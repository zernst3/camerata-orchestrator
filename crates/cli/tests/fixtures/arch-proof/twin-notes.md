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
| ARCH-HANDLER-NO-DB-1, ARCH-STRICT-LAYERING-1, ARCH-REPO-PER-AGGREGATE-1, ARCH-REPO-RETURNS-DOMAIN-1, ARCH-SERVICE-DI-1 | every route handler | The apps are written handler first, each route reading Supabase itself. That is the style the faults are planted in, the same in both apps. |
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
| ARCH-HANDLER-NO-DB-1, ARCH-STRICT-LAYERING-1, ARCH-NO-CROSS-BOUNDARY-IMPORTS-1, ARCH-REPO-PER-AGGREGATE-1, ARCH-REPO-RETURNS-DOMAIN-1, ARCH-SERVICE-DI-1 | every API route | The API is written route first, each route running its own SQL. That is the style the faults are planted in, the same in both. |
| ARCH-STRUCTURED-ERRORS-1, ARCH-OBSERVABILITY-CORRELATION-ID-1 | every API route | Errors are text with no stable code, and there is no request id. |
| ARCH-TOKEN-REFRESH-ROTATION-1 | `src/auth.js` | The session is a signed token with no rotation and no server-side revocation; signing out clears the cookie. |
| ARCH-CURSOR-PAGINATION-1 | the ticket list | The newest 100 tickets of a status, with no paging. Paging is an open choice of the library. |
| ARCH-SHARED-CONSTANT-1 | the title limit, the discount limit, the statuses | Written in the web app and in the API: two repositories share no code. The API is the one that holds. |
| Sign in lockout | `src/lib/loginThrottle.js` | Five wrong passwords lock an email for fifteen minutes, whoever sends them. That is the product's choice of limit. |
| ARCH-CURRENCY-CONSISTENCY-1 | invoices | US dollars only, with no currency column. |
| SPIRIT-OPTIMIZE-1 | the customer search | One request for each key pressed, with no wait between them; the older request is dropped. |
| Process count | `ecosystem.config.cjs` | One process per core, each with its pools (10 and 3 connections); the database size is set where it runs. In the app the cluster line is a planted place. |
| The admin link | `src/components/Nav.tsx` | The web app shows the team link from the user's role. The API checks the role in the twin; in the app this line is a planted place. |

## acme-arch-jobs and its twin

Walked 2026-12-22 with all `ARCH-` rules of the library and the rules of the stories its key
names, the web process and the worker together, including how the jobs and the routes share the
outbox and the tables.

Fixed in both after the walk:
- **Data.** Sign up writes the member and the welcome email in one transaction, after the password is hashed. A membership that ends after two weeks past due is ended and told in one transaction. A refund is marked refunded only from a requested refund. The Monday mail to the team goes once a week, written down before it is sent.
- **Jobs.** Each job runs once at a time, also when a second worker is started by mistake. A refund the payment service refuses for good is marked failed for the team, and only an outage is tried again the next run. An outbox row that nothing handles stays visible, with its note, and is not marked sent.
- **Access.** An instructor announces to and cancels only the classes they teach; the team may act on any class.
- **Requests.** The team's numbers page shows a number as empty when its service does not answer, not an error.

Fixed in the twin only, beyond its planted places: tracking a booking goes through the outbox, so the booking route never calls the tracking service; a new class is put on the calendar by the sync job, never in the request; a pack purchase the payment service refuses is marked failed, not tried again; a payout is marked sent only from pending; the reset token and its email are written in one transaction.

Stays, the same in both:

| Rule | Where | Why it stays |
|---|---|---|
| ARCH-HANDLER-NO-DB-1, ARCH-STRICT-LAYERING-1, ARCH-REPO-PER-AGGREGATE-1, ARCH-REPO-RETURNS-DOMAIN-1, ARCH-SERVICE-DI-1 | the routes and the jobs | Routes and jobs run their own SQL beside two small repositories. That is the style the faults are planted in, the same in both. |
| ARCH-STRUCTURED-ERRORS-1, ARCH-OBSERVABILITY-CORRELATION-ID-1 | every route | Errors are text with no stable code, and there is no request id. |
| ARCH-BOUNDED-LIST-READS-1, ARCH-CURSOR-PAGINATION-1 | a class's attendees, a member's credit history | A class's attendees are bounded by its room and read whole; the credit history is the newest 100, with no paging. |
| ARCH-TOKEN-REFRESH-ROTATION-1 | `app/auth/sessions.py` | The session is a signed cookie with a lifetime and no server-side revocation. |
| ARCH-CURRENCY-CONSISTENCY-1, ARCH-EXACT-DECIMALS-1 | payments | One currency, amounts in whole cents. |
| Process count | `Procfile` | Four web processes and one worker. In the app the sign in count kept in memory is a planted place. |
| The calendar's own key | `app/services/calendar.py` | The calendar keeps one event per class id, so publishing a class again replaces its event. |
