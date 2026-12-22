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
