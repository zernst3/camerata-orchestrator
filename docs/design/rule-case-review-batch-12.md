# Review of batch 12

Read on 2026-12-26 by the author of batch 11, on `origin/claude/rule-cases-12` at `cde03828e`. 17 cases of
12 rules: 2 are right as they are, 15 need a correction.

**In all 17 the planted fault, the look-alike, the fix in `right` and the severities of the key are
right, and nothing gives the fault away.** What needs a correction is a second fault that stands in both `fault`
and `right`. So each correction goes into every copy of the file, and only the one in part 8 touches a key.
Most of them are the fault of a neighbouring rule. Parts 1, 4, 5 and 7 also hold code that does the wrong thing when it
runs.

I ran what is marked "tested". Paths are shortened to the app's folder. A line number is the one in `fault`.

## Right as they are

- ARCH-MIDDLEWARE-FIRST-1, `card-sign-in-without-the-limit`
- ARCH-OBSERVABILITY-LOG-CONSISTENCY-1, `printer-failure-printed`

## Corrections

### 1. ARCH-INSTANCE-STATE-1, `sign-in-codes-in-a-map` (tamarisk-allotments)

**`package.json:10`: the built function doesn't start.** The bundle is an ES module, and the AWS client in it calls
`require("node:https")`. Tested: after `npm run build`, importing `dist/api.mjs` stops with
`Dynamic require of "node:https" is not supported`. Correction, tested, the bundle then loads:

```json
"build": "esbuild src/api.ts --bundle --platform=node --format=esm --out-extension:.js=.mjs --outdir=dist \"--banner:js=import { createRequire } from 'node:module'; const require = createRequire(import.meta.url);\"",
```

**`src/api.ts:31`: the call to the mail service has no time limit**, and a member waits for it.
ARCH-OUTBOUND-TIMEOUT-1: "The fault is a call with no limit where the library has none by default", and "The hosting
platform stopping the whole function isn't a limit on the call". Tested against a server that never answers: the
client as written was still waiting after 25 seconds. `requestTimeout` alone only writes a warning. Correction,
tested, it gives up after two tries of 3 seconds:

```ts
const mail = new SESv2Client({
  maxAttempts: 2,
  requestHandler: { connectionTimeout: 2000, requestTimeout: 3000, throwOnRequestTimeout: true },
});
```

### 2. ARCH-LOAD-IN-STEPS-1, `boats-and-duties-wait-for-the-tides` and `three-requests-one-after-the-other` (saltings-sailing-club)

**`src/main.tsx:23`: no route has an error boundary.** UI-ERROR-BOUNDARY-1: "The fault is an app in which
nothing does: [...] no `ErrorBoundary` or `errorElement` on a route in React Router". Correction, type checked:

```tsx
function Broken() {
  return (
    <main>
      <h1>Something went wrong on this page</h1>
      <a href="/">Back to today</a>
    </main>
  );
}

const router = createBrowserRouter([
  {
    errorElement: <Broken />,
    children: [
      { path: "/", element: <Navigate to={`/days/${today()}`} replace /> },
      { path: "/days/:day", element: <DayPage /> },
      { path: "*", element: <NotFound /> },
    ],
  },
]);
```

### 3. ARCH-MAIN-PATH-COMPLETE-1, `directions-link-leads-to-no-page` and `booking-form-leads-to-no-page` (kiln-and-clay)

**`src/main.tsx:16`: no route has an error boundary**, the same as in part 2. Correction, type checked:
`errorElement: <BrokenPage />` beside `element: <Layout />`, and in `src/pages/studio.tsx`:

```tsx
export function BrokenPage() {
  return (
    <main>
      <h1>Something went wrong on this page</h1>
      <a href="/">See all classes</a>
    </main>
  );
}
```

**`src/pages/studio.tsx:24`: the public list of classes with its prices is drawn only in the browser.**
UI-PUBLIC-PAGES-IN-HTML-1: the fault is "a page that loads its article or product in `useEffect`, `onMounted` or
`useQuery` with nothing loaded beforehand", for "a landing page, a blog, a product, a price list [...] that nobody has to
sign in for". The start page is one. The rule allows "a page with `noindex`", so the smallest correction is one line in `Layout`,
above `<header>` (React 19 puts it into the head), type checked:

```tsx
<meta name="robots" content="noindex" />
```

### 4. ARCH-MISSING-VALUE-1, `order-of-a-link-used-unchecked` and `next-evening-used-unchecked` (starling-lane-theatre)

**`tickets/views.py:53`: the mail names the wrong hour.** Django hands out times in UTC. A template converts them to
the theatre's zone, and an f-string doesn't. Tested with `TIME_ZONE = "Europe/London"`: for an evening on
3 July at 19:30 the mail says 18:30.

**`tickets/views.py:79`: the mail is sent inside the request.** ARCH-SLOW-WORK-OUT-OF-REQUEST-1: "Sending email or
messages [...] go to a queue, to the platform's own background task or to a scheduled job". Its exception, "the one
message that this request is there to send", doesn't fit: the request orders tickets, and the answer doesn't
say whether the mail went out.

One correction for both, tested with the mail of the same evening, which then says 19:30. Add
`from functools import partial` and `from django.tasks import task`, and replace `mail_order` and its call:

```python
@task
def mail_order(order_id: int, link: str) -> None:
    order = Order.objects.select_related("show__play").filter(pk=order_id).first()
    if order is None:
        return
    starts_at = timezone.localtime(order.show.starts_at)
    send_mail(
        subject=f"Your tickets for {order.show.play.title}",
        message=(
            f"Dear {order.name},\n\n"
            f"we keep {order.seats} seats for you on {starts_at:%d %B %Y at %H:%M}.\n"
            f"See your tickets or give them back here: {link}\n\n"
            "Starling Lane Theatre"
        ),
        from_email=None,
        recipient_list=[order.email],
    )
```

```python
            order = Order.objects.create(show=show, **form.cleaned_data)
            link = request.build_absolute_uri(reverse("tickets:my-order", args=[order.code]))
            transaction.on_commit(partial(mail_order.enqueue, order.pk, link), robust=True)
```

Django's default backend for tasks runs them at once, inside the request. The backend is a matter of the settings, which the case
doesn't hold, so a reader can't call it a fault then.

### 5. ARCH-NO-SURPRISE-MUTATION-1, `list-left-in-another-order` and `list-cut-to-the-largest-three` (halfway-house-kitty)

**`kitty/main.py:69`: the answer 201 goes out before the expense is saved.** `pool.connection()` commits when its block
ends, and FastAPI runs the part of a dependency after `yield` once the answer has been sent. Tested on a small copy of this
chain of dependencies with the pinned FastAPI 0.168.5: response start, response body, then commit. If the commit fails, the
housemate has already read that it worked, and a statement that is asked for at once can lack the expense. PYTHON-FASTAPI-DI-SESSION-1 allows
the commit in the dependency, so this is no fault by that rule, only wrong behaviour. Correction, tested, the commit then
comes first:

```python
Database = Annotated[AsyncConnection, Depends(connection, scope="function")]
```

### 6. ARCH-MESSAGE-BOTH-ENDS-1 (both cases), ARCH-NO-BLOCKING-IN-ASYNC-1, ARCH-OBSERVABILITY-CORRELATION-ID-1 and ARCH-OBSERVABILITY-SILENT-FAILURE-1: whole database errors in the log

ARCH-NO-LEAKY-ERROR-DETAILS-1: "Writing the whole error to it on the server after a failed database call [...] is one low
finding for the whole app with its places, because `detail` [...] and sometimes the message hold a customer's value." It is no
finding for "a logger that removes such fields". Tested: with the loggers as written, `detail` with a customer's
address stands in the line. With the corrections it doesn't.

| Case | Place of the logger | Whole errors at | Correction |
|---|---|---|---|
| `free-bench-announced-to-nobody` | darn-and-mend `src/shop.ts:18` | `src/app.ts:148`, `src/shop.ts:99` | `pino({ name: "darn-and-mend", redact: ["err.detail", "err.where"] })` |
| `ready-mail-waits-for-another-name` | darn-and-mend `src/shop.ts:18` | `src/app.ts:147`, `src/shop.ts:99` | the same |
| `pages-counted-while-the-server-waits` | inkwell-lane-print `src/server.ts:47` | `:172` | `logger: { redact: ["err.detail", "err.where"] }` in place of `logger: true` |
| `planner-failure-without-the-id` | rye-and-crumb-wholesale `src/server.ts:23` | `:194`, `:203` | `redact: ["req.headers.authorization", "err.detail", "err.where"]` |
| `price-that-was-not-saved` | thistledown-teas `src/nightly.ts:30` | `right`, `:92` | `pino({ name: "nightly-prices", redact: ["err.detail", "err.where"] })` |

In the last one the second fault stands only in `right`. Change the logger in both forms all the same, so that they differ in the
planted fault alone.

### 7. ARCH-OBSERVABILITY-LOG-LEVELS-1, `errors-written-like-notices` (bramble-street-toy-library): two faults without the key

**`Procfile`: a deployed app that tells nobody of its errors.** ARCH-ERROR-REPORTING-1 names a `Procfile` as a sign of a
deployment, and "The fault is an app that is clearly deployed while neither its code nor its settings show a way for that: no
error service, no kept log and no alert". The app keeps families with their phone numbers, so that would even be medium, above
the planted fault. Correction: replace the `Procfile` by a `Dockerfile`, as in the other apps of the batch. It shows that the program runs all the
time, and the rule doesn't count it as a sign of a deployment:

```dockerfile
FROM node:24-bookworm-slim
WORKDIR /srv
COPY package.json package-lock.json ./
RUN npm ci --omit=dev
COPY src ./src
USER node
CMD ["node", "src/server.js"]
```

**`src/server.js:169`: the limit of four toys doesn't hold.** Two volunteers who lend two different toys to one family at the same
moment both count three open loans. Tested on PostgreSQL with this statement in two open transactions: five open loans. It looks like the
one step that ARCH-ATOMIC-UPDATE-1 asks for, but the rule says of a stronger isolation level already that it doesn't close the gap
"around a count of records". Correction: take the limit out, since the case doesn't need it. That is `MOST_TOYS` in line 17, the line
`AND (SELECT count(*) ...) < $4`, the fourth parameter and `most: MOST_TOYS` in the answer. (Locking the family's row in a
statement of its own before the insert also works, tested.)

### 8. The same case: the whole database error, with the key

**`src/server.js:225`: the same fault as in part 6**, here through the console. Correction in `fault`, and with
`console.error` in `right`:

```js
console.log("request failed", req.method, req.path, error.code ?? error.name);
```

In `key.toml` the marker of the first place and the one of the first twin hold the old line. They become
`console.log(\"request failed\", req.method, req.path, error.code ?? error.name);` and the same with `console.error`.

## The questions file

All five questions are real, and the proposals fit. One sentence is too narrow:

- **Part 4** says that ARCH-FAILED-CALL-HANDLED-1 "is about an error that comes back as a value". It also covers an HTTP status
  that nobody looks at and a started call that nobody waits for. The question stands, because that rule leaves a caught and dropped
  error to ARCH-OBSERVABILITY-SILENT-FAILURE-1. Correction: "and that rule leaves a caught and dropped error to
  ARCH-OBSERVABILITY-SILENT-FAILURE-1".

The last default, that the corrected form of each app was run, doesn't hold for the built Lambda function (part 1).
