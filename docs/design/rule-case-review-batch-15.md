# Second reader's review: batch 15

Read on 2026-12-26 at commit `7af4599a0` of `claude/rule-cases-15`: 14 cases for 11 rules. **5 are right,
9 need a correction.** The planted faults, the severities and the keys are right in all 14. Eight of the
nine have something wrong that stands in both twins, and in one the rule's text can excuse the fault.

Every correction below was tried on a copy: all 12 tests of `prove_rule_cases` pass with it, and the
changed apps were checked again as each part says. Paths start at
`crates/cli/tests/fixtures/prove-rule/cases/`. Each change goes into every `fault` and `right` of the rule,
so the difference between the twins stays as it is.

## Corrections

### 1. ARCH-REPO-RETURNS-DOMAIN-1: the note on the last day is sent again by each run

- **Where:** `halvorsen-rentals/rentals/letters.py` lines 70 to 75, with `due_on` in `repositories.py`
  lines 34 to 48.
- **What is wrong:** a second fault, ARCH-JOB-SAFE-RERUN-1 (at least medium). The overdue letter is saved
  with `record_letter`, the note on the last day is saved nowhere.
- **Why:** "The fault is work that can really run twice and then sends [...] again, because nothing it
  checks says which items are done". I ran `right` twice for the same morning: the customer got the note
  twice and the overdue letter once. In `fault` it happens on its own, because the run stops at the first
  overdue rental and has to be started again.
- **Correction:**
  - `models.py`, after `last_letter_at`: `last_note_on: Mapped[date | None] = mapped_column(Date)`
  - `repositories.py`, in `due_on` after `Rental.due_on == day,`:
    `Rental.last_note_on.is_distinct_from(day),`, and a method before `record_letter`:

    ```python
    def record_note(self, rental_id: int, day: date) -> None:
        with self._sessions.begin() as session:
            session.execute(
                update(Rental).where(Rental.id == rental_id).values(last_note_on=day)
            )
    ```

  - `letters.py`, the first loop of `send_letters` like the second one: `continue` after the warning, then
    `rentals.record_note(rental.id, now.date())` and `sent += 1` after the `try`.
  - `key.toml`: the place `def due_on(...)` gets `span = 16`.
- **Tried:** the second run sends nothing.

### 2. ARCH-STRICT-LAYERING-1: the server has no handler for `SIGTERM`

- **Where:** `quillfeather-seed-library/src/app.ts`, the last line, with `"start": "node dist/app.js"` in
  `package.json`.
- **What is wrong:** a second fault, ARCH-GRACEFUL-SHUTDOWN-1 (low).
- **Why:** "A Node.js server or a worker has no handler for `SIGTERM` at all", which counts when the
  repository shows "a start command such as `node server.js`".
- **Correction:** replace the last line with

  ```ts
  const server = serve({ fetch: app.fetch, port: Number(process.env.PORT ?? 3000) });

  process.on("SIGTERM", () => {
    server.close(() => void db.$client.end());
  });
  ```

- **Tried:** passes `tsc`, and the server ends with code 0 after the signal.

### 3. SPIRIT-OPTIMIZE-1: the rule's text can excuse the planted fault

- **Where:** `brightwater-energy/billing/monthly.py`, the text at the top, lines 1 to 8.
- **What is wrong:** the only thing the code shows about its use is the command
  `python -m billing.monthly 2026-03`. A reader may rightly take it for a script and report nothing.
- **Why:** the fault is a loop "in code that serves requests or handles many items", and among the correct
  things the text names "scripts, migrations, seeds and tests".
- **Correction:** say that it is the regular run. After "stores one bill for each meter." add "The scheduler
  of the billing server starts it in the night of the second day of each month:".

The fault itself is real: with 30 meters the loop took 2.15 seconds in `fault` and 0.1 in `right`, with
the same bills.

### 4. STYLE-SMALL-UNITS-1: settings that are read only when the first freight order comes

- **Where:** `fell-and-finch-dispatch/dispatch/carriers.py`, `PalletFreight.book`, lines 134, 135, 141 and
  143 of `fault`.
- **What is wrong:** a second fault, ARCH-CONFIG-CHECKED-AT-START-1. The other two carriers read their
  settings when they are made.
- **Why:** "The setting is read inside a handler or a function that runs later [...] so that its absence
  shows only when a request needs it." I ran it without `DISPATCH_EMAIL`: the `KeyError` is none of the
  errors that `evening.py` line 65 catches, so it ends the run and the orders after it aren't booked.
- **Correction:** give `PalletFreight` an `__init__` in front of `close`, and use its values in `book`:

  ```python
    def __init__(self) -> None:
        self._sender = os.environ["DISPATCH_EMAIL"]
        self._office = os.environ["FREIGHT_OFFICE_EMAIL"]
        self._smtp_host = os.environ["SMTP_HOST"]
        self._smtp_login = (os.environ["SMTP_USER"], os.environ["SMTP_PASSWORD"])
  ```

  In `book`: `self._sender`, `self._office`, `smtplib.SMTP(self._smtp_host, 587, ...)` and
  `smtp.login(*self._smtp_login)`.
- **Tried:** a missing setting now stops the run before anything is booked.

### 5. UI-CONSENT-GATED-1: a file that nothing uses, and no error page

- **Where:** `fjordlys-candles/lib/cart.ts`, and the folder `fjordlys-candles/app`.
- **What is wrong:** two more faults.
  - ARCH-DEAD-CODE-1 (low): nothing imports `lib/cart.ts`. "The fault is a source file that nothing in the
    repository uses".
  - UI-ERROR-BOUNDARY-1 (low): `app/layout.tsx` starts the app and there is "no `error.tsx` or
    `global-error.tsx` in the Next.js App Router".
- **Correction:** delete `lib/cart.ts` and its `[[case]]` `cart-kept-in-the-browser` in `key.toml`. Two
  look-alikes stay, the typed address and the statistics. Add `app/error.tsx`, so that there are four code
  files again:

  ```tsx
  "use client";

  export default function ErrorPage({ reset }: { error: Error; reset: () => void }) {
    return (
      <section role="alert">
        <h1>This page can&apos;t be shown right now</h1>
        <button onClick={reset}>Try again</button>
      </section>
    );
  }
  ```

- **Tried:** passes `tsc`. The app was not started.
- **Not counted as a mistake:** the pages behind the links and the route `/api/newsletter` aren't in the
  repository either. With no page at all in it, "not determined" is the right answer there.

### 6. UI-DOUBLE-SUBMIT-1, both cases: no error boundary and no handler for `SIGTERM`

- **Where:** `marlow-street-bakery/web/main.tsx`, the last lines, and `marlow-street-bakery/server/api.ts`,
  the last line.
- **What is wrong:** two more faults.
  - UI-ERROR-BOUNDARY-1 (medium): `main.tsx` starts a React app in which nothing catches an error while
    drawing, so the screen goes blank.
  - ARCH-GRACEFUL-SHUTDOWN-1 (low): as in part 2, with `"start": "node dist/server/api.js"`.
- **Correction:**
  - `package.json`: `"react-error-boundary": "6.1.7"` (it accepts React 19).
  - `web/main.tsx`: `import { ErrorBoundary } from "react-error-boundary";` and around the list

    ```tsx
    <ErrorBoundary fallback={<p role="alert">Something went wrong. Please load the page again.</p>}>
      <CakeList />
    </ErrorBoundary>
    ```

  - `server/api.ts`: `const server = app.listen(...)`, then

    ```ts
    process.on("SIGTERM", () => {
      server.close(() => void pool.end());
    });
    ```

- **Tried:** passes `tsc`, and the page builds. No marker and no span changes.

### 7. UI-DOWNLOAD-NEEDED-CODE-1, both cases: Nuxt loads the PDF library ahead of the click

- **Where:** `kestrel-valley-tours/nuxt.config.ts`. It touches `right` of both cases and both look-alikes.
- **What is wrong:** `await import("~/lib/brochure")` is what the rule asks for, but Nuxt 3.21.11 writes a
  `<link rel="prefetch">` for that part into the page. I built and opened the app: the page of `right`
  still fetched the PDF library (386,864 bytes) before any click.
- **Why:** the rule wants a first load that "brings no large part that the page doesn't show at once", and its
  remediation ends with "confirm that the library is no longer there, then click and confirm that it
  arrives". That check fails on `right`.
- **Correction:** in `nuxt.config.ts`, after `app`:

  ```ts
  hooks: {
    "build:manifest": (manifest) => {
      for (const part of Object.values(manifest)) part.dynamicImports = [];
    },
  },
  ```

- **Tried:** the home page and the page for groups of `right` then load without the library, and it
  arrives with the click. Both PDF files are saved.

## Right as they are

- **ARCH-SERVICE-DI-1:** `departures-with-a-second-pool`
- **ARCH-SHARED-CONSTANT-1:** `cutting-queue-named-in-three-files`
- **ARCH-SINGLE-SOURCE-LOGIC-1, `fee-differs`:** `late-fee-with-another-grace-period`
- **ARCH-SINGLE-SOURCE-LOGIC-1, `fee-agrees`:** `late-fee-written-out-twice`
- **STYLE-NEEDLESS-COMPLEXITY-1:** `form-shown-when-it-is-not-not-open`

## The questions file

The questions are real ones and the proposals fit, with one exception:

- **`STYLE-SMALL-UNITS-1`, under "Smaller points":** "a function of more than 250 lines with several jobs,
  hardly fits into a file of at most 300 lines". That limit holds only for a case of one file. With two to
  four files each may have any length, as the part on `SPIRIT-FILE-SIZE-1` says itself. The real reason is
  the other limit: moving jobs out of the function takes away more than 8 lines.

## What was checked

- All packages exist in the versions named. The TypeScript apps pass `tsc` on both sides, and `pyflakes`
  finds nothing in the Python apps.
- PostgreSQL 16 accepts the SQL written out in the apps, prepared on tables made for the check. The
  queries of Drizzle and Django were only read.
- The letters, the energy bills and the Nuxt app were run on both sides. The planted fault of the letters
  ends in a `DetachedInstanceError`, as its key says.
- No model has read any of the cases.
