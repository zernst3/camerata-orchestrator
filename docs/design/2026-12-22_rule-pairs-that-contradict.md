# Pairs of rules that contradict each other: a small JavaScript or TypeScript app on Supabase

Part one of #1707. Date: 2026-12-22. No rule was changed. Nothing here was tried in an inspection, so another session
checks each conflict before a text changes.

## The result on one page

- **39 open conflicts.** In 29 of them correct code is reported because two rules disagree (list A). In 10 the fix of one
  rule brings a finding from another or is unsafe (list B).
- **3 are settled by a publisher.** The other 36 are choices, and each has a recommendation. 3 of those only need the yes that the
  review already asks for.
- **9 differences are in the texts only** (list C). No wrong finding is expected from them.
- **14 rules were in conflicts that rulings of this week settle** (list D). They need the new text and no further question.
- **27 groups of rules report the same place** (list E), with a proposal which one speaks.

**One question for the Product Owner: do you accept the recommendations as a whole?** Please look at these yourself first:
A1, A3, A5, A6, A8, A19, A23, A24 and B7. There a rule on security reports less than today.

**If an answer is not in time for the rehearsal**, these rules can be switched off without losing a security finding:
SUPABASE-RLS-NO-POLICY-1, ARCH-NO-CROSS-BOUNDARY-IMPORTS-1, ARCH-MIDDLEWARE-FIRST-1,
ARCH-SERVICE-DI-1, ARCH-REPO-PER-AGGREGATE-1 and TESTING-DETERMINISTIC-1.
That covers A2, A4, A14, A15, A16, A17 and A29. In all other conflicts the rule that gives way is worth keeping. There a finding of the described shape is best held for a person.

"Sure" means that the texts of both rules name this kind of code. "Likely" means that they read that way and an inspector
could judge it either way.

| No. | The code | Gives way | Stays | How sure | Who settles it |
|---|---|---|---|---|---|
| A1 | Live table changes on a public channel | SUPABASE-REALTIME-AUTHORIZATION-1 | SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1<br>SUPABASE-RLS-ENABLED-1 | sure | settled by the publisher |
| A2 | Imports in an app without layers | ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 | ARCH-STRICT-LAYERING-1<br>ARCH-HANDLER-NO-DB-1 | sure | choice |
| A3 | A file that belongs to the person who asks | SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1 | SUPABASE-STORAGE-OBJECT-POLICY-1 | sure | choice |
| A4 | A table that only the server uses | SUPABASE-RLS-NO-POLICY-1 | ARCH-WEBHOOK-EVENT-DEDUP-1<br>SQL-PRIVILEGED-WRITE-AUDIT-1<br>SUPABASE-RLS-ENABLED-1<br>SUPABASE-RLS-PERMISSIVE-TRUE-1 | sure | choice, already recommended by the review |
| A5 | A handler with the secret key and the second factor | SUPABASE-AUTH-MFA-PRIVILEGED-1 | SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1<br>SUPABASE-AUTH-EDGE-JWT-1<br>ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1<br>SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 | sure | choice |
| A6 | Writing from the browser under row level security | ARCH-SERVER-AUTHZ-1 | SUPABASE-RLS-ENABLED-1<br>SUPABASE-RLS-PERMISSIVE-TRUE-1 | likely | choice |
| A7 | Input that goes from the browser straight to the database | ARCH-BOUNDARY-VALIDATION-1 | SQL-INVARIANTS-CONSTRAINTS-1<br>SQL-ENUM-TEXT-CONSTRAINT-1 | likely | choice |
| A8 | A payment event with a checked signature | ARCH-BOUNDARY-VALIDATION-1<br>JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1 | ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1 | likely | choice |
| A9 | An address parameter that stays text | ARCH-TYPED-PATH-PARAMS-1 | ARCH-BOUNDARY-VALIDATION-1<br>JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1 | sure | choice, already recommended by the review |
| A10 | Amounts read from a numeric column | ARCH-EXACT-DECIMALS-1 | SQL-MONEY-FLOAT-1 | sure | choice |
| A11 | A shop with one currency | ARCH-CURRENCY-CONSISTENCY-1 | SQL-MONEY-FLOAT-1<br>ARCH-EXACT-DECIMALS-1 | likely | choice |
| A12 | An appointment in local time | SQL-TIMESTAMPTZ-1 | ARCH-UTC-TIMESTAMPS-1<br>UI-UTC-DATES-1 | likely | settled by the publisher |
| A13 | A date that is filled in after the page has loaded | UI-STATE-SHAPE-1 | UI-UTC-DATES-1 | likely | choice |
| A14 | The same work in each handler, chosen by the framework's rule | ARCH-MIDDLEWARE-FIRST-1 | JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1<br>JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1 | sure | choice |
| A15 | Refusing a payment event twice | ARCH-MIDDLEWARE-FIRST-1 | ARCH-WEBHOOK-EVENT-DEDUP-1 | sure | choice |
| A16 | Services made by hand in Nest | ARCH-SERVICE-DI-1 | JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1 | sure | choice |
| A17 | One data file for each feature | ARCH-REPO-PER-AGGREGATE-1 | ARCH-STRICT-LAYERING-1 | sure | choice |
| A18 | Answering with the row as it is | ARCH-API-DTOS-1<br>ARCH-REPO-RETURNS-DOMAIN-1 | ARCH-RESPONSE-FIELD-PROJECTION-1<br>ARCH-SERVER-CLIENT-PROJECTION-1 | sure | choice |
| A19 | A signed link to a file | ARCH-NO-SECRETS-IN-URL-1 | SUPABASE-STORAGE-SIGNED-URL-1 | likely | choice |
| A20 | Naming the wrong fields after a failed check | ARCH-NO-LEAKY-ERROR-DETAILS-1 | ARCH-STRUCTURED-ERRORS-1<br>ARCH-BOUNDARY-VALIDATION-1 | likely | choice |
| A21 | A failure that the person sees, or that a comment explains | ARCH-OBSERVABILITY-SILENT-FAILURE-1 | JAVASCRIPT-ASYNC-REJECTION-HANDLED-1 | likely | choice |
| A22 | A test with a local database | TESTING-DETERMINISTIC-1<br>JAVASCRIPT-TESTING-DETERMINISTIC-1 | TESTING-PYRAMID-1<br>TESTING-FAST-UNIT-TESTS-1<br>JAVASCRIPT-TESTING-INTEGRATION-LOCATION-1 | likely | choice |
| A23 | A channel named after a numbered record | SUPABASE-REALTIME-CHANNEL-SCOPE-1 | SUPABASE-REALTIME-AUTHORIZATION-1 | sure | choice |
| A24 | How a release reaches production | ARCH-TRIGGER-ENV-1<br>ARCH-TRUNK-SYNC-1 | CICD-PRIVILEGED-DEPLOY-GATE-1 | likely | choice |
| A25 | A foreign key to a short list | SQL-DB-INDEX-1 | SQL-DB-INDEX-2<br>SQL-ENUM-TEXT-CONSTRAINT-1 | sure | choice, already recommended by the review |
| A26 | A view on the account table | SUPABASE-RLS-VIEW-INVOKER-1 | SUPABASE-AUTH-USERS-EXPOSED-1 | sure | choice |
| A27 | An access token that lives for hours | ARCH-TOKEN-REFRESH-ROTATION-1 | SUPABASE-AUTH-SESSION-LIFETIME-1 | sure | choice |
| A28 | The person behind an audit entry is deleted | SQL-FK-CASCADE-FINANCIAL-1 | SQL-PRIVILEGED-WRITE-AUDIT-1 | likely | choice |
| A29 | A skipped test with a link to its issue | TESTING-DETERMINISTIC-1 | JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1 | sure | choice |
| B1 | One query for each row, all at once | ARCH-PARALLEL-INDEPENDENT-1 | SQL-DB-NPLUSONE-1 | likely | choice |
| B2 | One query for all rows | ARCH-BOUNDED-LIST-READS-1 | SQL-DB-NPLUSONE-1 | likely | choice |
| B3 | From browser storage to a cookie | UI-AUTH-TOKEN-STORAGE-1 | SEC-CSRF-SERVER-RENDERED-FORMS-1 | sure | choice |
| B4 | A second name during a clean-up | ARCH-NAMING-ONE-CONCEPT-1 | ARCH-ONE-IMPORT-PATH-1 | sure | choice |
| B5 | Shared logic that belongs to another feature | ARCH-SINGLE-SOURCE-LOGIC-1<br>ARCH-SHARED-CONSTANT-1 | ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 | likely | choice |
| B6 | An index on a table that is in use | SQL-DB-INDEX-1 | PROC-CI-MIGRATION-HYGIENE-1 | sure | settled by the publisher |
| B7 | Quoting inside a database function | SEC-NO-RAW-SQL-CONCAT-1 | SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 | likely | choice |
| B8 | Two saves with nothing between them | ARCH-EXPLICIT-TX-1 | ARCH-WEBHOOK-EVENT-DEDUP-1<br>SQL-PRIVILEGED-WRITE-AUDIT-1 | sure | choice |
| B9 | Record ids in a page | ARCH-SERVER-CLIENT-PROJECTION-1 | JAVASCRIPT-REACT-KEYED-LISTS-1 | likely | choice |
| B10 | Logging the whole error | ARCH-NO-LEAKY-ERROR-DETAILS-1 | SEC-NO-SENSITIVE-DATA-IN-LOGS-1 | likely | choice |

## What is built

The Product Owner ruled on 2026-12-22 (PR 1708), and an independent check added conditions. The entries below still describe
the texts as they were found. This table says what the rules say now.

| No. | Now | Condition that was added to the recommendation |
|---|---|---|
| A2 | ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 reports only across a boundary that the app has | The check in code measures the two thirds as well, by the database calls. Seeds, scripts, migrations and tests do not count. It stays silent where it can read none. |
| A10 | ARCH-EXACT-DECIMALS-1 reports computing with a fraction, not reading it | Turning a price into cents is fine where the column has as many decimals as the currency. Text from a driver may be shown and saved. Comparing two values as they were read is fine too. |
| A13 | UI-STATE-SHAPE-1 excepts a local time | The check in code of UI-UTC-DATES-1 stays silent for the same shape. |
| A14 | ARCH-MIDDLEWARE-FIRST-1 reports a gap, not a repetition | ARCH-STRUCTURED-ERRORS-1 asks for one shape, not for one place. A missing access check stays with the authorization rule. |
| A17 | ARCH-REPO-PER-AGGREGATE-1 accepts one data file for each feature | None |
| A18 | ARCH-API-DTOS-1 and ARCH-REPO-RETURNS-DOMAIN-1 say that the answer names its fields | The request takes only the fields that the caller may set. |
| A21 | ARCH-OBSERVABILITY-SILENT-FAILURE-1 and JAVASCRIPT-ASYNC-REJECTION-HANDLED-1 accept an error that the person sees | A comment is never enough for a write. The server also logs an unexpected failure. |
| A25 | SQL-DB-INDEX-1 accepts a missing index on a short fixed list | SQL-DB-INDEX-2 never reports an index on a foreign key. |
| B2 | ARCH-BOUNDED-LIST-READS-1 accepts the children of a limited page | Only where one parent has few by its nature, and only while a page of them stays far below the cap on rows of the platform (1,000 on Supabase). |
| B10 | ARCH-NO-LEAKY-ERROR-DETAILS-1 and ARCH-OBSERVABILITY-SILENT-FAILURE-1 say in the same words when the whole error may be logged | Fine when no customer data can be in it. For a database error or a sent request the log gets named fields: no `detail` or `details`, and no message that can repeat a customer's value. |
| A11 | ARCH-CURRENCY-CONSISTENCY-1 accepts one currency that is named once | A second currency anywhere brings the code back for every amount. Yen times 100 stays reported. |
| A12 | SQL-TIMESTAMPTZ-1 accepts a future event in local time | The column beside it holds the name of the zone, not an offset. A time that has happened stays reported. |
| A15 | ARCH-MIDDLEWARE-FIRST-1 leaves the event id to the handler | Its list keeps only the stored answer for a repeated `Idempotency-Key`. |
| A16 | ARCH-SERVICE-DI-1 leaves it to the framework's own rule how a service gets its parts | A service that opens its own connection stays reported there, also in Nest. The owner's answer on small apps is not part of it. |
| A22 | TESTING-DETERMINISTIC-1 and JAVASCRIPT-TESTING-DETERMINISTIC-1 report shared and remote services | A local service starts from a known state. A temporary folder of the test counts like it. |
| A28 | SQL-FK-CASCADE-FINANCIAL-1 accepts `set null` on an audit table only with a second value | That value is written with the entry in a column of its own. The fix names what `set null` does to the old entry. |
| A29 | TESTING-DETERMINISTIC-1 accepts a link to an issue | The example is silent only once every accepted way is sent (#1706). |
| B3 | The fix of UI-AUTH-TOKEN-STORAGE-1 names the check of where a request comes from | It lands with choice 2. |
| B4 | ARCH-NAMING-ONE-CONCEPT-1 moves all callers in the same change | A package with outside callers may keep the old name, marked as deprecated. |
| B5 | The fixes of ARCH-SINGLE-SOURCE-LOGIC-1 and ARCH-SHARED-CONSTANT-1 use the public entry of a module | None |
| B6 | SQL-DB-INDEX-1 accepts a second migration in the same change for a table in use | An index in a later change stays reported. |
| A21, B10 | The Product Owner's ruling of 07:50: a whole database error in the log is one low finding for the app, with its places | The whole error of a request library after a call with a key stays serious. Browser code, `fetch`, chosen fields and a logger that removes the fields are silent. |
| B11 | The Flask, C# and Python rules on errors say the same as B10 | New number: these three asked for the full exception in the log. |
| A26 | SUPABASE-RLS-VIEW-INVOKER-1 has no exception for `auth.users` | A view with `security_invoker` stays right. |
| B8 | ARCH-EXPLICIT-TX-1 says that short transactions are for writes that don't belong together | The Supabase client uses one database function. |
| M3 | The fix of SQL-PRIVILEGED-WRITE-AUDIT-1 names that function and who may call it | From the independent check, missed 3. |
| M6 | ARCH-BOUNDARY-VALIDATION-1: a limit in the database or on a bucket isn't a repeated check | Missed 6. |
| M7 | The fix of SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1: a table of its own, then a payload from the server, a column privilege last | The Product Owner's order. |
| C1 to C9 | Section C, but the line on JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 (C4), which is held | C3 changes the default way of ARCH-TRUNK-SYNC-1. |
| D1 | ARCH-MIDDLEWARE-FIRST-1 and ARCH-FETCH-THEN-AUTHORIZE-1 accept a plain check and a query limited to the caller | Middleware is never the only check. A policy counts only on this table, for this operation and for the role that the code uses. |
| D8 | ARCH-HOT-READ-CACHE-1: no cache is fine, permissions are not cached | The marks of its options change with step 2 of #1666. |
| D9 | SEC-NO-SECRET-FILE-1 accepts a `.pem` with only certificates, in the text and in the check | A key anywhere in the file, an encrypted key and an unreadable file are reported. |
| D12 | The shape and the names of tests are our recommendation, low at most | A test in several steps is fine when the order is what it proves. |
| A1, the fact | Both realtime rules: a deletion reaches every subscriber with its primary key | A key that says something is reported. Whether a public channel is fine waits for the owner. |
| A23, the stricter half | SUPABASE-REALTIME-AUTHORIZATION-1: the channel policy compares `realtime.topic()` with a record of the caller | A channel for everybody is held for a person. A number in a topic waits for the owner. |
| A27, the stricter half | SUPABASE-AUTH-SESSION-LIFETIME-1: the reason says why renewing the token can't do the job | More than a day is always reported. The other rule gives way only with the owner's yes. |
| B7, the stricter half | SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1: a quoting function only in its own place, in the text and in the check | A table name that the caller chooses comes from a fixed list. SEC-NO-RAW-SQL-CONCAT-1 waits for the owner. |

B1 and the other lines of section D are in the pull requests 1733, 1732 and 1721. Section E is not built: it extends the
way in which PR 1732 joins the rows of one place, so it comes after that one. The lines of section F stand in their issues.

Each number has a folder in `crates/rules/tests/fixtures/rule_pairs` with made-up apps: correct ones that stay silent and an
unsafe neighbor that is reported. Its README says how they are tested. What a rule that a model judges really reports is
shown by a run with a model, and none was made yet.

## A. Correct code that is reported

### A1. Live table changes on a public channel

```ts
// table "tasks" has row level security and a policy for its owner
supabase.channel('tasks')
  .on('postgres_changes', { event: '*', schema: 'public', table: 'tasks' }, show)
  .subscribe()
```

The payload rule accepts this when the policies limit each person to their own rows. The authorization rule reports it, because the channel is not private. It says that table policies give "zero protection" here.

**Recommendation: SUPABASE-REALTIME-AUTHORIZATION-1 gives way.** Supabase says: "When using Postgres Changes on tables with RLS, database records are sent only to clients who are allowed to read them" and "Private and public channels can subscribe to Postgres Changes" ([Realtime Authorization](https://supabase.com/docs/guides/realtime/authorization), page of 2026-12-11, opened 2026-12-22). The authorization rule keeps Broadcast and Presence. For Postgres Changes the policies of the table count.

### A2. Imports in an app without layers

```ts
// app/api/tasks/route.ts, no service or data layer anywhere
import { db } from '@/lib/db'
export async function GET() { return Response.json(await db.task.findMany({ take: 50 })) }
```

After the owner's answer on small apps this is no problem. The import rule still reports it: it names controller to repository as forbidden and calls an app with no import check a fault. It is not one of the five rules of that answer.

**Recommendation: ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 gives way.** Report only an import that crosses a boundary the project has declared or clearly has, by the same two thirds measure. "Unrestricted module imports" loses its mark for an app without layers.

### A3. A file that belongs to the person who asks

```ts
// storage.objects policy: using (owner_id = (select auth.uid()::text))
const supabase = await createClient()            // the session of the signed in person
await supabase.storage.from('files').createSignedUrl(path, 60)
```

The policy rule names this condition as the right one for changing a file. The download rule calls it a fault to rely on the policy, although this one decides for each single file.

**Recommendation: SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1 gives way.** The download rule accepts the call when the client carries the session of the person and the policy ties the file to that person. With a secret key, or with a policy for a whole bucket, it reports as today.

### A4. A table that only the server uses

```sql
create table processed_events (id text primary key);
alter table processed_events enable row level security;
-- no policy: only the webhook writes here, with the secret key
```

The webhook rule asks for this table and the first policy rule asks for row level security on it. Then the no policy rule reports it. Adding an open policy to quiet it brings a worse finding from SUPABASE-RLS-PERMISSIVE-TRUE-1. An audit table meets the same.

**Recommendation: SUPABASE-RLS-NO-POLICY-1 gives way.** The recommendation from the review stands: low, held for confirmation, silent when a server client uses the table. This is question 3 in the choices of the Supabase list.

### A5. A handler with the secret key and the second factor

```ts
const event = stripe.webhooks.constructEvent(raw, signature, secret)   // checked
await admin.from('orders').update({ paid: true }).eq('id', event.data.object.metadata.order)
```

The other rules accept a checked signature, a shared secret or a check that the row belongs to the caller. The second factor rule names "service-role-backed handlers" among the privileged actions, so it asks a machine for a second factor. It asks the same of a person who changes only their own row.

**Recommendation: SUPABASE-AUTH-MFA-PRIVILEGED-1 gives way.** The rule counts what a person with special rights does to others: grants roles, moves money by hand, opens another person's data. A machine caller with a checked secret and a handler limited to the caller's own rows are outside.

### A6. Writing from the browser under row level security

```ts
// browser code, the policy says: using ((select auth.uid()) = owner_id)
await supabase.from('notes').delete().eq('id', id)
```

The policy rules treat the policy as the access control. The server rule wants a check "on the server, on every request" and never says that a policy is one.

**Recommendation: ARCH-SERVER-AUTHZ-1 gives way.** One sentence: "A row level security policy that names the caller is a check on the server." It agrees with #1698, which already counts it.

### A7. Input that goes from the browser straight to the database

```ts
// browser code. The table has: title text not null check (length(title) <= 200)
await supabase.from('notes').insert({ title })
```

The database rules ask for exactly this constraint. The boundary rule calls it a fault when "bad data is detected when the database or external service rejects it". There is no handler of the app that could check first.

**Recommendation: ARCH-BOUNDARY-VALIDATION-1 gives way.** The boundary rule applies to the app's own handlers. Where the browser talks to the data API directly, constraints and policies are the boundary.

### A8. A payment event with a checked signature

```ts
const event = stripe.webhooks.constructEvent(req.body, req.headers['stripe-signature'], secret)
if (event.type === 'invoice.paid') await markPaid(event.data.object.id)
```

The signature rule calls this right: check the raw body first and then read the typed event. The two input rules want every body checked against a schema of the app.

**Recommendation: ARCH-BOUNDARY-VALIDATION-1 and JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1 give way.** An event that the provider's own library has verified and typed counts as checked input. JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1 is an always-on rule, so this is a choice and no fact.

### A9. An address parameter that stays text

```ts
app.get('/reports/:year', (req, res) => res.json(reports.forYear(req.params.year)))  // text all the way down
```

One rule offers this as an equal way, two others call it a fault.

**Recommendation: ARCH-TYPED-PATH-PARAMS-1 gives way.** Mark the option as a fault, as the review recommends. Limit it to values with a form of their own, such as numbers and dates. An id passed as text into a safe query stays silent in all three.

### A10. Amounts read from a numeric column

```ts
// price numeric(10,2) not null
const { data } = await supabase.from('products').select('name, price').limit(50)
return <b>{data[0].price.toFixed(2)}</b>          // 19.99 as a JavaScript number
```

The column rule recommends `numeric`. The client library hands the value over as a number with a fraction, which the decimals rule calls a fault. Text is a fault there too, and JavaScript has no exact decimal type of its own.

**Recommendation: ARCH-EXACT-DECIMALS-1 gives way.** The decimals rule stays silent when such a value is only read and shown. It reports when the code adds, multiplies or compares it.

### A11. A shop with one currency

```sql
create table orders (id uuid primary key, total_cents integer not null);  -- everything is in euros
```

The two other rules name `amount_cents integer` as right. The currency rule wants a currency code next to every stored amount and calls it a fault to assume one currency.

**Recommendation: ARCH-CURRENCY-CONSISTENCY-1 gives way.** A currency named once for the whole app, as a constant or in the call to the payment provider, is enough while there is only one.

### A12. An appointment in local time

```sql
create table appointments (starts_at timestamp not null, time_zone text not null);  -- 'Europe/Berlin'
```

The two corrected rules ask for exactly this: local time together with the name of its zone. The column rule can take `starts_at` for the time of an event and calls "a separate zone-tracking column" a fault. It excepts only a column that is documented as having no zone.

**Recommendation: SQL-TIMESTAMPTZ-1 gives way.** Add the same exception: a future event agreed in local time, stored with the name of its zone. The library already took this over as a fact in the two other rules.

### A13. A date that is filled in after the page has loaded

```tsx
const [label, setLabel] = useState('')
useEffect(() => { setLabel(new Date(iso).toLocaleString()) }, [iso])
```

The date rule accepts this as a way of its own: the server and the browser would show different times. The state rule calls every value that an effect copies from props a fault. Its check in code stays silent here, but its text is also read by the inspector.

**Recommendation: UI-STATE-SHAPE-1 gives way.** The state rule excepts a value that differs between server and browser, such as a local time.

### A14. The same work in each handler, chosen by the framework's rule

```ts
app.post('/orders', async (req, res) => {
  try { res.json(await createOrder(req.valid)) }
  catch (e) { log.error(e); res.status(500).json({ error: { code: 'INTERNAL', message: 'Try again' } }) }
})
```

The Express rule and the Nest rule accept a handler that does this itself. The general rule calls it a fault, inline as well as through a helper. Route handlers in Next.js and edge functions in Supabase have no middleware for a single route, so a helper or a wrapper is the usual way there.

**Recommendation: ARCH-MIDDLEWARE-FIRST-1 gives way.** Report a concern only when at least one handler that needs it leaves it out or does it differently. A helper that every handler calls is fine.

### A15. Refusing a payment event twice

```ts
// inside the handler of each payment provider
await db.$transaction(async tx => {
  await tx.processedEvent.create({ data: { id: event.id } })   // unique
  await tx.order.update({ where: { id }, data: { paid: true } })
})
```

The webhook rule wants the event id and its effect in one transaction, so it has to happen in the handler. The middleware rule lists "idempotency-key lookup" among the work that must never be in a handler.

**Recommendation: ARCH-MIDDLEWARE-FIRST-1 gives way.** Take that item off the list of the middleware rule, or limit it to handing out a stored answer.

### A16. Services made by hand in Nest

```ts
export class OrderService { private orders = new OrderRepository(prisma) }
```

The Nest rule accepts `new`. The general rule calls it a fault for a service to make its own repository.

**Recommendation: ARCH-SERVICE-DI-1 gives way.** Where a framework rule on the same question applies, only that one speaks. Outside such frameworks the general rule follows the owner's answer on small apps.

### A17. One data file for each feature

```text
features/invite-member/{route,logic,data}.ts
features/list-members/{route,logic,data}.ts      both data files read the table "members"
```

Folders by feature stay an equal way by the owner's answer. The repository rule keeps the mark on "One repository per use case", which is what such folders hold.

**Recommendation: ARCH-REPO-PER-AGGREGATE-1 gives way.** That option loses its mark for an app that is organized by feature.

### A18. Answering with the row as it is

```ts
const { data } = await supabase.from('members').select('*').eq('team_id', team).limit(50)
return Response.json(data)
```

Two options of the first rule accept one type for the database and the answer, and row types may now be returned directly. The projection rules report every answer that sends the whole row.

**Recommendation: ARCH-API-DTOS-1 and ARCH-REPO-RETURNS-DOMAIN-1 give way.** The projection rules stay, because a new column would leave the server by itself. The two others get one sentence: "One type for both is fine. The query or the answer still names its fields."

### A19. A signed link to a file

```ts
const { data } = await supabase.storage.from('files').createSignedUrl(path, 60)
return Response.json({ url: data.signedUrl })    // https://.../file.pdf?token=...
```

The storage rule recommends it and calls the link a credential itself. The other rule allows a token in an address only for links sent by email.

**Recommendation: ARCH-NO-SECRETS-IN-URL-1 gives way.** Add a signed link to one file that expires soon to the allowed cases.

### A20. Naming the wrong fields after a failed check

```ts
const parsed = Order.safeParse(body)
if (!parsed.success) return Response.json(
  { error: { code: 'INVALID_INPUT', message: 'Check the fields', details: parsed.error.flatten() } }, { status: 422 })
```

Two rules ask for errors for each field. The third forbids to pass on text that comes from the error itself.

**Recommendation: ARCH-NO-LEAKY-ERROR-DETAILS-1 gives way.** Messages from the app's own input schema are safe text and allowed. Errors of the database, the server and other services stay forbidden.

### A21. A failure that the person sees, or that a comment explains

```ts
async function save() { try { await api.save(form) } catch { setError('Could not save. Try again.') } }
async function remove() { try { await api.remove(id) } catch { /* the list reloads anyway */ } }
```

The first handler is right for the async rule, and the other rule reports it because nothing is logged and no comment stands there. The second is right for the other rule, because its comment gives the reason, and the async rule reports it because the person sees nothing.

**Recommendation: ARCH-OBSERVABILITY-SILENT-FAILURE-1 gives way.** An error shown to the person counts as handled in both. A comment is enough only where no person waits for the result.

### A22. A test with a local database

```ts
beforeEach(resetLocalDatabase)
it('keeps one order per cart', async () => { /* writes to the local database */ })
```

Three rules accept tests that use a database. One of the two others wants fakes in every test, the second forbids a real database in unit tests, which a third rule accepts.

**Recommendation: TESTING-DETERMINISTIC-1 and JAVASCRIPT-TESTING-DETERMINISTIC-1 give way.** A local service that each test starts from a known state is deterministic. A fault is a shared or remote service, a real clock or a random value that decides the result.

### A23. A channel named after a numbered record

```ts
// a policy on realtime.messages lets only members of order 1042 join
supabase.channel('order:1042', { config: { private: true } })
```

The first rule calls the private channel with its policy right. The second reports the number, although guessing it opens nothing.

**Recommendation: SUPABASE-REALTIME-CHANNEL-SCOPE-1 gives way.** Silent when the channel is private and its policy ties the name to the person. The number stays a fault where the name is the only protection.

### A24. How a release reaches production

```yaml
on: workflow_dispatch          # a person starts it by hand
jobs: { deploy: { runs-on: ubuntu-latest, steps: [{ run: ./deploy.sh production }] } }
```

One rule accepts a release that a person starts by hand, another one accepts that every change ships from the main branch. The gate rule reports both unless a second step asks for approval.

**Recommendation: ARCH-TRIGGER-ENV-1 and ARCH-TRUNK-SYNC-1 give way.** The gate rule stays, with one addition: a job that only a person can start is approved by that person. For releases that start by themselves the two others say in one sentence that the last step still waits for a person.

### A25. A foreign key to a short list

```sql
create table order_status (id smallint primary key, name text not null);     -- five rows
alter table orders add column status_id smallint references order_status (id);  -- no index
```

The enum rule offers the short list as a right way. One index rule advises against an index on a column with few values, the other reports its absence.

**Recommendation: SQL-DB-INDEX-1 gives way.** Accept a missing index when the list is short and fixed, or when the migration gives the reason. The review recommends the second half already.

### A26. A view on the account table

```sql
create view public.member_ids as select id from auth.users;   -- reviewed, one column only
```

The view rule excepts a reviewed view with fewer columns. The account rule reports it whatever its columns are.

**Recommendation: SUPABASE-RLS-VIEW-INVOKER-1 gives way.** The exception of the view rule does not hold for `auth.users`.

### A27. An access token that lives for hours

```toml
[auth]
jwt_expiry = 28800   # eight hours: field staff work without a connection
enable_refresh_token_rotation = true
```

The Supabase rule accepts a longer life with a reason beside it. The general rule asks for "minutes, not hours or days". The owner's answer on logins settles the refresh token and not this value.

**Recommendation: ARCH-TOKEN-REFRESH-ROTATION-1 gives way.** Where the login comes from Supabase, only the Supabase rule speaks about how long a token lives.

### A28. The person behind an audit entry is deleted

```sql
create table audit_log (actor_id uuid references users (id) on delete set null, action text not null);
```

The cascade rule names `set null` as right. After the deletion the entry no longer says who did it, which the audit rule asks for.

**Recommendation: SQL-FK-CASCADE-FINANCIAL-1 gives way.** For an audit table, `set null` is right only when the entry also keeps a value that names the actor.

### A29. A skipped test with a link to its issue

```ts
// waits on the calendar service, see https://example.com/issues/12
it.skip('sends the reminder once', async () => { /* ... */ })
```

The JavaScript rule accepts this as a way of its own. The general rule calls it a fault to put an unsteady test aside with no owner and no date.

**Recommendation: TESTING-DETERMINISTIC-1 gives way.** A linked issue is enough. The library itself calls the owner and the date "our own advice".

## B. A fix that leads to the next finding

### B1. One query for each row, all at once

```ts
for (const o of orders) o.items = await getItems(o.id)
// after the fix of the parallel rule:
await Promise.all(orders.map(async o => { o.items = await getItems(o.id) }))
```

Both rules can report the loop. The fix of one is the code that the other reports.

**Recommendation: ARCH-PARALLEL-INDEPENDENT-1 gives way.** Where a loop asks the same question for each row, only SQL-DB-NPLUSONE-1 reports. This belongs in #1642, which extends the parallel rule to loops.

### B2. One query for all rows

```ts
const ids = orders.map(o => o.id)                       // one page, 50 orders
await supabase.from('items').select('order_id, name').in('order_id', ids)
```

This is the fix for one query per row. It has no limit, and the list rule says that a filter alone is no bound when the filtered set can grow.

**Recommendation: ARCH-BOUNDED-LIST-READS-1 gives way.** A query for the children of a page that is limited already counts as bounded, unless one parent can have very many.

### B3. From browser storage to a cookie

```ts
res.cookie('session', token, { httpOnly: true, secure: true, sameSite: 'lax' })
app.post('/email', requireSession, changeEmail)          // nothing else is checked
```

This follows the storage rule, which asks for `Lax` "for most applications". The forgery rule then reports the form, because `SameSite=Lax` alone is not enough for it.

**Recommendation: UI-AUTH-TOKEN-STORAGE-1 gives way.** The fix of the storage rule names the next step: check the origin or a token on every request that changes something. It belongs with the text of the owner's answer on logins.

### B4. A second name during a clean-up

```ts
// lib/money.ts, the old place
export { formatPrice } from './format'                   // while callers move
```

The naming rule tells the client to do this. As long as some callers use the old place, the import rule reports two paths.

**Recommendation: ARCH-NAMING-ONE-CONCEPT-1 gives way.** The naming fix moves all callers in the same change and leaves nothing behind.

### B5. Shared logic that belongs to another feature

```ts
// features/checkout/total.ts
import { serviceFee } from '../billing/internal/fees'
```

The logic rule and the constant rule tell the client to import from the module that owns the matter. The import rule forbids to reach into the inside of another feature.

**Recommendation: ARCH-SINGLE-SOURCE-LOGIC-1 and ARCH-SHARED-CONSTANT-1 give way.** Both fixes add: "export it from the public entry of that module, or move it to a shared one".

### B6. An index on a table that is in use

```sql
-- migration 1
alter table orders add column team_id uuid references teams (id);
-- migration 2
create index concurrently orders_team_id_idx on orders (team_id);
```

One rule prefers the form that does not lock the table. The other wants the index in the same migration and calls the second file a fault.

**Recommendation: SQL-DB-INDEX-1 gives way.** PostgreSQL says that a regular CREATE INDEX "can be performed within a transaction block, but CREATE INDEX CONCURRENTLY cannot" ([CREATE INDEX](https://www.postgresql.org/docs/current/sql-createindex.html), opened 2026-12-22). A second migration in the same change is therefore right.

### B7. Quoting inside a database function

```sql
execute 'select count(*) from ' || quote_ident(tbl) || ' where team = ' || quote_literal(team);
```

The function rule names `quote_ident` and `quote_literal` as safe. The general rule gets a mark on "escape, then concatenate" by step 2 of #1666, which has the owner's yes and describes the same line. Its pattern in code does not match this example, but its text is also read.

**Recommendation: SEC-NO-RAW-SQL-CONCAT-1 gives way.** The new mark excepts the quoting functions of PostgreSQL inside a database function. It is best written into step 2 of #1666.

### B8. Two saves with nothing between them

```ts
await payments.markPaid(orderId)      // opens and closes its own transaction
await events.remember(event.id)       // opens and closes its own transaction
```

One option of the transaction rule accepts that nobody coordinates a unit of work. The webhook rule reports this code, and so will ARCH-MULTI-WRITE-ATOMIC-1 (#1664).

**Recommendation: ARCH-EXPLICIT-TX-1 gives way.** The rule keeps its kind, as decided. That option gets one sentence: "This is about writes that don't belong together."

### B9. Record ids in a page

```tsx
{tasks.map(t => <li key={t.id}>{t.title}</li>)}          // tasks: { id, title }[]
```

The list rule asks for the id of the record as the key. The projection rule says in its title and in its fix that no "internal id" reaches the browser.

**Recommendation: ARCH-SERVER-CLIENT-PROJECTION-1 gives way.** Say "an id the page has no use for". The id of a record that the person may see is no secret.

### B10. Logging the whole error

```ts
catch (e) { logger.error({ err: e, id }) }   // e.config.headers.Authorization is part of it
```

One rule tells the client to log the full raw error. An error of a request library can hold the sign-in header, which the log rule reports.

**Recommendation: ARCH-NO-LEAKY-ERROR-DETAILS-1 gives way.** The fix says "log the message, the code and the stack, without request headers and bodies".

## C. Pairs whose texts differ and that report nothing wrong

| Gives way | Against | What differs | Recommendation |
|---|---|---|---|
| ARCH-EXPAND-CONTRACT-1 | PROC-MIGRATION-ROLE-GRANTS-1<br>PROC-PERMISSION-CONFIG-1<br>SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1<br>SQL-ENUM-TEXT-CONSTRAINT-1 | "Migrations are schema-only" against role grants, storage buckets and lookup rows in a migration. The rule reports nothing. | The first gives way: drop "schema-only" and keep "never seed user data". The same sentence stands in AGENTS.md, which is generated. |
| PROC-PERMISSION-CONFIG-1 | PROC-MIGRATION-ROLE-GRANTS-1 | A new permission "has to" bring its grants in the migration, while the second accepts three other ways. | The first gives way. The review wants to make it a `decision` anyway. |
| ARCH-TRUNK-SYNC-1 | ARCH-TRIGGER-ENV-1 | A fix goes to the release branch first in one, to main first in the other. Both are recommended ways. | The first gives way: "fix trunk first" becomes its default, as the review recommends. |
| JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 | SUPABASE-KEY-SERVICE-ROLE-CLIENT-1 | By its own measure the first fails on any public name with "key" in it. `NEXT_PUBLIC_SUPABASE_ANON_KEY` is right by both directives. | The first gives way: a name that says anon or publishable is excepted, as the check in code for the second rule already does. |
| SQL-AUDIT-COLUMNS-1 | SQL-TIMESTAMPTZ-1 | The first writes "created_at timestamp". Taken word for word, the second reports it. | The first says `timestamptz`. |
| SQL-INVARIANTS-CONSTRAINTS-1 | ARCH-EXPAND-CONTRACT-1 | The fix of the first adds `not null` to a column of a live table in one step. The second splits that over releases, but reports nobody who does not. | The fix of the first adds: "on a table in use, only after no running version writes an empty value". |
| SUPABASE-RLS-PERMISSIVE-TRUE-1 | SUPABASE-RLS-INITPLAN-1 | The first shows `auth.uid() = user_id` as the right form, the second prefers `(select auth.uid())`. | The first shows the second form. Both are correct. |
| ARCH-NO-LEAKY-ERROR-DETAILS-1 | ARCH-OBSERVABILITY-CORRELATION-ID-1 | The first wants an id in every error answer, the second accepts an app without such ids. | The first calls the id advice. A safe message without an id is no fault. |
| JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1 | PROC-HIDE-DEAD-END-1<br>ARCH-SERVER-AUTHZ-1 | The first says that components do not check permissions, the others want a button hidden or disabled by permission. | The first says "do not protect a page this way". Showing and hiding is fine. |

## D. Conflicts that are settled already

The new texts have to carry the ruling. Most of them were not on the branches read here.

| Rule | Against | Settled by |
|---|---|---|
| ARCH-MIDDLEWARE-FIRST-1 | ARCH-FETCH-THEN-AUTHORIZE-1 | choice 3 on #1221 |
| ARCH-MIDDLEWARE-FIRST-1 | ARCH-SERVER-AUTHZ-1<br>JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1<br>SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1 | a check in each server action or route is right (PR 1708 and #1698) |
| ARCH-MIDDLEWARE-FIRST-1 | JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1 | the new mark in #1666 |
| ARCH-FETCH-THEN-AUTHORIZE-1 | SUPABASE-RLS-ENABLED-1 | a query limited to the rows of the caller counts, choice 3 |
| ARCH-HANDLER-NO-DB-1 | ARCH-STRICT-LAYERING-1<br>JAVASCRIPT-EXPRESS-THIN-CONTROLLERS-1<br>JAVASCRIPT-NEST-THIN-CONTROLLERS-DELEGATE-1 | choice 1 on #1221 |
| ARCH-REPO-RETURNS-DOMAIN-1 | ARCH-API-DTOS-1 | row types may be returned directly without a business layer (PR 1708) |
| UI-AUTH-TOKEN-STORAGE-1 | SUPABASE-AUTH-GETSESSION-SERVER-1<br>SUPABASE-AUTH-SESSION-LIFETIME-1 | the default of the login library is one low finding, choice 2 |
| ARCH-HOT-READ-CACHE-1 | ARCH-SERVER-AUTHZ-1<br>SPIRIT-OPTIMIZE-1 | permissions leave the list of things to cache and no cache is fine (#1666) |
| SEC-NO-SECRET-FILE-1 | SEC-NO-PRIVATE-KEY-1 | a `.pem` file with certificates only, choice 4 |
| JAVASCRIPT-NEXT-DUAL-API-1 | UI-QUERY-LIBRARY-1 | it becomes advice, choice 5 |
| SPIRIT-OPTIMIZE-1 | SQL-DB-INDEX-2<br>JAVASCRIPT-ANGULAR-LAZY-LOADING-ROUTES-1<br>SUPABASE-RLS-INITPLAN-1<br>SPIRIT-ROBUSTNESS-1 | it becomes advice, choice 5 |
| TESTING-ARRANGE-ACT-ASSERT-1 | TESTING-PYRAMID-1<br>ARCH-WEBHOOK-EVENT-DEDUP-1 | a test in several steps, such as sending one event twice: the shape of tests becomes advice, choice 5 |
| JAVASCRIPT-TESTING-AAA-STRUCTURE-1 | TESTING-PYRAMID-1<br>ARCH-WEBHOOK-EVENT-DEDUP-1 | the same |
| JAVASCRIPT-TESTING-NAMING-1 | TESTING-AS-DOCUMENTATION-1 | names of tests become advice, choice 5 |

## E. Rules that report the same place

One cause, one finding. The last column proposes which rule speaks.

| The place | Rules | Who reports |
|---|---|---|
| A provider key written into a file or a workflow | SEC-NO-VENDOR-TOKEN-1<br>SEC-NO-HARDCODED-SECRETS-1<br>CICD-SECRETS-VIA-SECRETS-STORE-1 | SEC-NO-VENDOR-TOKEN-1 |
| A committed `.pem` file with a private key | SEC-NO-PRIVATE-KEY-1<br>SEC-NO-SECRET-FILE-1 | SEC-NO-PRIVATE-KEY-1 |
| `NEXT_PUBLIC_SUPABASE_SECRET_KEY` | SUPABASE-KEY-SERVICE-ROLE-CLIENT-1<br>JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 | SUPABASE-KEY-SERVICE-ROLE-CLIENT-1 |
| The key of a model provider in browser code | AI-APP-NO-BROWSER-PROVIDER-CALLS-1<br>JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 | AI-APP-NO-BROWSER-PROVIDER-CALLS-1 |
| Input used with no check | JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1<br>JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1<br>ARCH-BOUNDARY-VALIDATION-1 | The framework rule |
| A handler that changes or returns a record and never asks whose it is | ARCH-REFUND-AUTHORIZATION-1<br>SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1<br>SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1<br>ARCH-FETCH-THEN-AUTHORIZE-1<br>ARCH-SERVER-AUTHZ-1 | The first of this list that fits |
| Access checked only in front of the page | JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1<br>JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1<br>ARCH-SERVER-AUTHZ-1<br>INTEGRATION-AUTH-SEAM-1 | The framework rule, as #1698 says for Next.js |
| A table with policies whose protection a migration switched off | SUPABASE-RLS-POLICY-DISABLED-1<br>SUPABASE-RLS-DISABLED-NOT-RESTORED-1<br>SUPABASE-RLS-ENABLED-1 | SUPABASE-RLS-DISABLED-NOT-RESTORED-1 |
| An open policy on `storage.objects` | SUPABASE-STORAGE-OBJECT-POLICY-1<br>SUPABASE-RLS-PERMISSIVE-TRUE-1 | SUPABASE-STORAGE-OBJECT-POLICY-1 |
| A view on `auth.users` | SUPABASE-AUTH-USERS-EXPOSED-1<br>SUPABASE-RLS-VIEW-INVOKER-1<br>SUPABASE-EXPOSURE-MATVIEW-1 | SUPABASE-AUTH-USERS-EXPOSED-1 |
| A public channel whose name is its only protection | SUPABASE-REALTIME-AUTHORIZATION-1<br>SUPABASE-REALTIME-CHANNEL-SCOPE-1 | SUPABASE-REALTIME-AUTHORIZATION-1 |
| A database function that joins text into SQL | SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1<br>SEC-NO-RAW-SQL-CONCAT-1 | SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 |
| A whole row sent to the browser | ARCH-SERVER-CLIENT-PROJECTION-1<br>ARCH-RESPONSE-FIELD-PROJECTION-1 | By the way it travels: page or address |
| A money column with a floating type | SQL-MONEY-FLOAT-1<br>ARCH-EXACT-DECIMALS-1 | SQL-MONEY-FLOAT-1 |
| Every amount multiplied by 100, yen included | ARCH-CURRENCY-CONSISTENCY-1<br>ARCH-EXACT-DECIMALS-1 | ARCH-CURRENCY-CONSISTENCY-1 |
| Rotation switched off in the Supabase settings | SUPABASE-AUTH-SESSION-LIFETIME-1<br>ARCH-TOKEN-REFRESH-ROTATION-1 | SUPABASE-AUTH-SESSION-LIFETIME-1 |
| A payment event that is applied twice | ARCH-WEBHOOK-EVENT-DEDUP-1<br>ARCH-IDEMPOTENCY-KEYS-1 | ARCH-WEBHOOK-EVENT-DEDUP-1 |
| A status column that takes any text | SQL-ENUM-TEXT-CONSTRAINT-1<br>SQL-INVARIANTS-CONSTRAINTS-1 | SQL-ENUM-TEXT-CONSTRAINT-1 |
| A stored time without its zone | SQL-TIMESTAMPTZ-1<br>ARCH-UTC-TIMESTAMPS-1<br>UI-UTC-DATES-1 | SQL-TIMESTAMPTZ-1 for the column, UI-UTC-DATES-1 for the page |
| A call whose failure nobody handles | JAVASCRIPT-ASYNC-REJECTION-HANDLED-1<br>JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1 | As their texts say: awaited or not |
| An empty `catch` in a click handler | JAVASCRIPT-ASYNC-REJECTION-HANDLED-1<br>ARCH-OBSERVABILITY-SILENT-FAILURE-1 | JAVASCRIPT-ASYNC-REJECTION-HANDLED-1 |
| A misused hook in a project without the lint rule | JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1<br>JAVASCRIPT-REACT-RULES-OF-HOOKS-1<br>UI-REACT-HOOKS-LINT-1 | The place for the hook, the lint rule for the missing setting |
| The same function twice under two names | ARCH-SINGLE-SOURCE-LOGIC-1<br>ARCH-NAMING-ONE-CONCEPT-1<br>UI-SHARED-PRIMITIVE-1 | UI-SHARED-PRIMITIVE-1 for components, ARCH-SINGLE-SOURCE-LOGIC-1 for a decision, else ARCH-NAMING-ONE-CONCEPT-1 |
| Protective headers set in each handler | ARCH-MIDDLEWARE-FIRST-1<br>JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1 | JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1 |
| A test that waits on the real clock | TESTING-DETERMINISTIC-1<br>JAVASCRIPT-TESTING-DETERMINISTIC-1 | The JavaScript rule |
| A test that checks several things in turn | TESTING-ARRANGE-ACT-ASSERT-1<br>JAVASCRIPT-TESTING-AAA-STRUCTURE-1<br>TESTING-ONE-ASSERTION-PER-TEST-1 | The JavaScript rule, as advice |
| A handler that goes around the layer of the app | ARCH-HANDLER-NO-DB-1<br>ARCH-STRICT-LAYERING-1<br>ARCH-REPO-PER-AGGREGATE-1<br>ARCH-REPO-RETURNS-DOMAIN-1<br>ARCH-SERVICE-DI-1<br>JAVASCRIPT-EXPRESS-THIN-CONTROLLERS-1<br>JAVASCRIPT-NEST-THIN-CONTROLLERS-DELEGATE-1 | At most one, settled by choice 1 and PR 1708 |

## F. Rules that are being built

They need the same comparison when their text exists. From their issues, these neighbors matter:

| New work | Compare with | What to watch |
|---|---|---|
| #1642, slow work and calls in line | SQL-DB-NPLUSONE-1, ARCH-EXPLICIT-TX-1 | B1: a loop with one query per row must not lead to many queries at once. Where a loop calls an outside service for each item, the fix names a limit on how many run at once. Calls inside one transaction stay in line. |
| #1664, data that belongs together | ARCH-EXPLICIT-TX-1, ARCH-WEBHOOK-EVENT-DEDUP-1, SQL-PRIVILEGED-WRITE-AUDIT-1 | B8, and one finding only when a payment event or an audit entry is the second write. |
| #1698, access checked only at the front gate | ARCH-SERVER-AUTHZ-1, ARCH-MIDDLEWARE-FIRST-1, SUPABASE-RLS-ENABLED-1 | One finding, from the Next.js rule. A policy that names the caller counts as a check, as in A6. |
| #1709, a change that throws data away | ARCH-EXPAND-CONTRACT-1, PROC-CI-MIGRATION-HYGIENE-1 | The first accepts a drop in one release as a way of its own. The new rule reports it when data is lost, so that option needs the same limit. |
| #1671, pages that stay fast | ARCH-HOT-READ-CACHE-1, ARCH-BOUNDED-LIST-READS-1, ARCH-NO-STORE-SENSITIVE-RESPONSES-1 | No cache is fine. B2 applies to lists. |
| #1640, the app against its server | INTEGRATION-API-CONTRACT-1, INTEGRATION-AUTH-SEAM-1 | One finding for each mismatch. |

## G. How the pairs were looked at

**The rules.** 209 rules: the domains `universal`, `api-layer`, `permissions`, `sql`, `javascript`, `supabase`, `ui` and
`fullstack` that #1707 names, and `testing`, `ci-cd`, `ai-app`, `integration` and `concurrency`, because such an app meets
them too. The texts are the corrected ones from `park/corpus-fix-architecture` (0bfb468ce), `park/corpus-fix-javascript`
(3fc394795), `park/corpus-fix-supabase` (9c104bb3c), `park/corpus-fix-python-ci` (997dc3976) and the draft PRs 1682, 1687,
1688 and 1696. No two of these branches change the same rule. The new layer rules and the new login text were not there yet,
so the owner's answers on #1221 were used in their place.

**The subjects.** Every rule stands in at least one subject, most stand in several. A script counted the pairs. It left out
pairs that can't meet in one app: Angular with Vue or React, and Vue with React.

| Subject | Rules | Pairs | Open conflict | Text only | Settled | Same place | Nothing found |
|---|---|---|---|---|---|---|---|
| Login and sessions | 31 | 463 | 5 | 1 | 7 | 6 | 444 |
| Access to records, files and channels | 56 | 1,539 | 18 | 4 | 7 | 21 | 1,489 |
| Input and injection | 36 | 629 | 10 | 0 | 1 | 5 | 613 |
| Database reads and speed | 21 | 208 | 3 | 0 | 6 | 1 | 198 |
| Tables, migrations and transactions | 43 | 903 | 18 | 8 | 0 | 8 | 869 |
| Money and payments | 23 | 253 | 12 | 0 | 1 | 3 | 237 |
| Errors and logs | 23 | 253 | 9 | 1 | 0 | 4 | 239 |
| Async work and effects | 28 | 354 | 4 | 0 | 1 | 4 | 345 |
| Layers, imports and shared code | 37 | 663 | 12 | 0 | 4 | 21 | 626 |
| Pages and components | 47 | 794 | 2 | 2 | 1 | 5 | 784 |
| JavaScript and TypeScript style | 17 | 136 | 0 | 0 | 0 | 1 | 135 |
| Tests | 25 | 300 | 7 | 0 | 5 | 5 | 283 |
| Secrets, builds and releases | 32 | 496 | 2 | 2 | 1 | 4 | 487 |
| **Each pair once** | **209** | **5,933** | **67** | **13** | **25** | **60** | **5,768** |

One conflict can hold several pairs, and one pair can stand in several subjects.

**What was done.** The texts of all 209 rules were read: the main way in full or its first 1,000 characters, the other ways
and the conditions in shorter form. The fix steps of all of them were read, most of them without the part on how to verify and cut at 520 characters. For
most rules of lists A, B and C the passages in question were read again in full. Then the rules were compared within each
subject by the four questions of #1707. As a second pass, each of the 105 ways that a rule accepts beside its main one was
held against the rules that call something a fault.

**What this does not show.**

- The comparison was made by reading subject by subject. There is no written note for each pair without a result, so
  "nothing found" is weaker than "proved free of conflict".
- 15,516 further pairs share no subject, such as a rule on test names and a rule on refunds. They were not compared.
- What two rules report together in a real inspection was not tried.
- Other languages follow after the rehearsal, as #1707 says.
