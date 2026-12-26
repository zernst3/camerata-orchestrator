# Second reading of batch 13

Read from `origin/claude/rule-cases-13` at `1e01c9886`. 17 cases of 12 rules: 5 are right and 12
need a correction. No planted fault is wrong. The corrections remove a second fault that stands in
both twins, or make a severity clear.

**Parts 8 to 12 were added later on 2026-12-26.** The first version called their cases right. I had read
the neighbouring rules too narrowly there. Parts 1 to 7 haven't changed, but the two cases of parts 6 and
7 also need part 12.

Paths below start at `crates/cli/tests/fixtures/prove-rule/cases/`. Line numbers are those of the
branch as it is now.

## Cases that are right

- `ARCH-OPTIONAL-SERVICE-FAILURE-1`: right.
- `ARCH-PARALLEL-INDEPENDENT-1`: right.
- `ARCH-READ-NEEDED-COLUMNS-1/history-of-each-object`: right.
- `ARCH-READ-NEEDED-COLUMNS-1/scan-of-each-object`: right.
- `ARCH-RESOURCE-LIFECYCLE-1`: right.

## Cases that need a correction

### 1. `ARCH-RETRY-BOUNDED-1`: a refused message is sent five times

- **Where:** `tarn-river-watch/src/watch.ts`, `sendMessage` and `deliverMessages`: `fault` lines
  156 to 158 and 172 to 177, `right` lines 159 to 161 and 175 to 180. The same loop is the
  look-alike `worker-that-waits-for-messages` in `key.toml`, line 26.
- **What is wrong:** every answer that isn't 2xx leads to another try, also 400, 401, 403 and 404.
  That is a second real fault in both twins, and the key calls the place "no finding".
- **Why:** the rule's text: "The fault is code [...] that repeats a request after an answer that
  will never change, such as 400, 401, 403 or 404. It can be a loop, [...] or a failed message that
  is handed straight back to its queue." Its remedy: "Stop at once at an answer that stays the same."
  Checked by running `right` against a server that answers 400 to every message: the same message
  was sent five times.
- **Correction,** the same in `fault` and `right`. Before `sendMessage`:

  ```ts
  /** An answer that stays the same however often the message is sent. */
  class Refused extends Error {}
  ```

  In `sendMessage`, in place of the one `throw`:

  ```ts
  if (!answer.ok) {
    const reason = `the SMS service answered ${answer.status}`;
    const passes = answer.status >= 500 || answer.status === 408 || answer.status === 429;
    throw passes ? new Error(reason) : new Refused(reason);
  }
  ```

  In `deliverMessages`, in place of `const last = message.tries >= MESSAGE_TRIES;`:

  ```ts
  const refused = error instanceof Refused;
  if (refused) {
    await pool.query("UPDATE messages SET tries = $2 WHERE id = $1", [
      message.id,
      MESSAGE_TRIES,
    ]);
  }
  const last = refused || message.tries >= MESSAGE_TRIES;
  ```

  In `key.toml`, line 26, `span = 25` becomes `span = 31`, and the note adds "A message that the
  service refuses is given up at once." With this the refused message was sent once.

### 2. and 3. `ARCH-REQUEST-LIMITS-1/recording-from-anybody` and `score-from-the-team`

**a) Text fields with no limit in both twins**

- **Where:** `ferncliff-players/src/server.ts`, lines 42 and 49, in `fault` and `right` of both cases.
- **What is wrong:** the uploads limit the number of files and, in `right`, their size, but not the
  number of text fields. Multer keeps text fields in memory, each up to 1 MB, as many as arrive. So
  the corrected twin still takes a request of any size, and anybody can send it to the auditions.
- **Why:** the rule's first sentence: "A server refuses a request whose body is too large or takes too
  long to arrive." The README of multer 2.5.0 names `fields` ("set to the maximum number of text
  fields per request") among the limits it recommends against denial of service. Checked by running
  `right`: one unsigned request with 400 fields of 1 MB raised the memory of the server from 63 MB
  to 520 MB. The rule names only `limits.fileSize` for multer, so the planted fault stays as it is.
- **Correction:** the recording has three text fields and the score has none.
  - `recordingUpload`: `limits: { files: 1, fields: 3, fileSize: 40 * MB },`, and
    `limits: { files: 1, fields: 3 },` in the `fault` of `recording-from-anybody`.
  - `scoreUpload`: `limits: { files: 1, fields: 0, fileSize: 25 * MB },`, and
    `limits: { files: 1, fields: 0 },` in the `fault` of `score-from-the-team`.
  - `key.toml` of both cases, line 21: the marker of `twin` becomes the new line of that upload.

  With this both uploads still work, and one field too many is answered with 400.

**b) The container can't write into its volume**

- **Where:** `ferncliff-players/Dockerfile`, line 14, with `compose.yaml`, lines 10 and 14, in `fault`
  and `right` of both cases.
- **What is wrong:** the image has no folder `/data`. Docker then creates the new volume `uploads` for
  root, and the server runs as `node`. `await mkdir(recordings, ...)` in `server.ts`, line 36, fails
  with `EACCES`, and the app doesn't start.
- **Why:** a new named volume takes its owner from the folder in the image and belongs to root when
  there is none. This one wasn't run (no Docker daemon here), and Docker's documentation couldn't be
  reached from here, so please look it up before the change.
- **Correction:** before `USER node`: `RUN mkdir /data && chown node:node /data`.

### 4. and 5. `ARCH-TYPED-PATH-PARAMS-1/number-of-the-page` and `name-of-the-region`

- **Where:** `ridgeway-huts/src/site.ts`, line 118 (line 116 in the `fault` of `number-of-the-page`),
  in `fault` and `right` of both cases.
- **What is wrong:** every page after the last one says "Every hut is full that night." With 25 free
  huts `?page=3` says so in `right` too, and in the `fault` of `number-of-the-page` so does
  `?page=1000`, which `right` turns into page 1. So the case for "low" also shows a wrong result that
  looks right, and "medium" would be a fair rating that its key (`highest_severity = "low"`) refuses.
- **Why:** the rule's text: "It is low when the visitor only sees an error page and medium when the
  result is wrong and looks right." Checked by running both twins.
- **Correction,** the same in all four files, in place of that line:

  ```ts
  ${huts.length === 0 && number === 1 ? html`<p>Every hut is full that night.</p>` : ""}
  ${huts.length === 0 && number > 1 ? html`<p>There are no more free beds.</p>` : ""}
  ```

  Then only `page=abc`, an empty page and numbers that PostgreSQL refuses are left in the low case,
  and they end on the error page. The medium case keeps its sentence, because it is on page 1.

### 6. and 7. `ARCH-STRUCTURED-ERRORS-1/order-not-saved` and `sold-out-day`

- **Where:** `crumb-street-bakery/server/app.ts`, lines 71 and 78 to 79, with `web/OrderPage.tsx`,
  line 89, in `fault` and `right` of both cases.
- **What is wrong:** an order also finds no row when the loaf isn't baked this week any more
  (`EXISTS (SELECT 1 FROM loaves WHERE id = $4 AND baked_this_week)`), for example from a page that
  was left open. It is answered like a day without enough loaves, and the page advises another day,
  which can't help. That is a second fault of this rule in both twins.
- **Why:** the rule's text: "Second, two failures that the caller has to treat differently arrive with
  the same status and nothing that tells them apart." Checked by running `right`: a loaf that isn't
  baked this week is answered with 409 and `sold-out`, although the day has 20 loaves left.
- **Correction:** one sentence that fits both, so that the page has nothing to tell apart. Line 89 of
  `web/OrderPage.tsx`, in all four copies:

  ```ts
  setNotice("Too little of this bread that day. Please choose another day or another loaf.");
  ```

  In `sold-out-day/key.toml`, the note ends "in place of choosing another day or another loaf".

### 8. `ARCH-OUTBOUND-TIMEOUT-1`: whole database errors in the log

- **Where:** `halvorsen-wholesale/wholesale/app.py`, line 211 in `fault` and 212 in `right`:
  `logger.error("request failed", exc_info=error)`.
- **What is wrong:** the handler gets every error, also those of the database, and writes them whole.
- **Why:** ARCH-NO-LEAKY-ERROR-DETAILS-1: "Writing the whole error to it on the server after a failed
  database call [...] is one low finding for the whole app". Checked with the pinned psycopg: the text of
  a unique violation holds `DETAIL:  Key (e)=(ann@example.com) already exists.`
- **Correction,** the same in both: `logger.error("request failed: %s", type(error).__name__)`, as the
  other handlers of the file do it.

### 9. and 10. `ARCH-TYPES-SAY-WHAT-1/loan-that-is-moved` and `number-in-the-message`

- **Where:** `lantern-street-tools/lending/desk.py`, line 27, and `lending/views.py`, line 78, in
  `fault` and `right` of both cases.
- **What is wrong:** `lend` counts the open loans and then creates one, and `extend` reads the number of
  extensions and then raises it in a second step. Neither limit holds when requests arrive together.
- **Why:** ARCH-ATOMIC-UPDATE-1: "The fault is code that reads such a value, decides in the app and
  writes the result in a separate step". It is medium to high, so it can stand above the planted fault.
  Checked by running `right` on PostgreSQL with twelve requests of one member at once: twelve open loans
  with a limit of 4, and four extensions with a limit of 2.
- **Correction,** the same in all four, run with the same requests, four loans and two extensions then.
  In `desk.py`:

  ```python
  @transaction.atomic
  def lend(tool: Tool, member: Member) -> Loan:
      # Two loans of one member wait for each other here, so the count below holds.
      member = Member.objects.select_for_update().get(pk=member.pk)
  ```

  In `views.py`, `from django.db import transaction`, `@transaction.atomic` below `@login_required` of
  `extend`, and in its query:

  ```python
  Loan.objects.select_for_update(of=("self",)).select_related("tool"),
  ```

### 11. `ARCH-SLOW-WORK-OUT-OF-REQUEST-1`: the mail server's certificate isn't checked

- **Where:** `thornbury-vets/practice/main.py`, line 155 in `fault` and 156 in `right`:
  `smtplib.SMTP_SSL(settings.mail_host, timeout=20)`.
- **What is wrong:** without a `context`, `SMTP_SSL` accepts any certificate. The app then sends the
  password of the mailbox and the summary of the visit to whoever answers.
- **Why:** SEC-NO-DISABLED-TLS-1: "The fault is a client that accepts any certificate there", and "It
  counts for database, mail and queue connections". It is high "when the connection carries passwords".
  Checked with Python 3.13 against a server with a certificate that it signed itself for another name: the
  call as written connects, and with the correction it stops with `SSLCertVerificationError`.
- **Correction,** the same in both, with `import ssl`:

  ```python
  context = ssl.create_default_context()
  with smtplib.SMTP_SSL(settings.mail_host, timeout=20, context=context) as server:
  ```

### 12. `ARCH-UTC-TIMESTAMPS-1` and both cases of `ARCH-STRUCTURED-ERRORS-1`: React without a linter

- **Where:** `velvet-row-tickets/package.json` and `crumb-street-bakery/package.json`, in `fault` and
  `right`.
- **What is wrong:** both are React projects, and nothing in the manifest or beside it is a linter.
- **Why:** UI-REACT-HOOKS-LINT-1: "The fault, at low severity, is a React project whose setup turns on
  neither, or that has no linter at all". Its check needs no judgment, so it reports this every time.
- **Correction:** `"@biomejs/biome": "2.6.12"` in `devDependencies`, a script `"lint": "biome lint web"`
  and a `biome.json` beside the manifest:

  ```json
  {
    "$schema": "https://biomejs.dev/schemas/2.6.12/schema.json",
    "formatter": { "enabled": false },
    "linter": {
      "rules": {
        "preset": "none",
        "correctness": {
          "useExhaustiveDependencies": {
            "level": "error",
            "options": { "reportUnnecessaryDependencies": false }
          },
          "useHookAtTopLevel": "error"
        }
      }
    }
  }
  ```

  Run on all six copies, and it reports nothing. The option is there because `visit` stands in a list of
  dependencies of `SeatPage.tsx` on purpose, to load the seats again, and `"preset": "none"` because the
  recommended set reports buttons without a `type` in both pages. Many cases of other batches have
  the same gap, so the one who puts the batches together may want one answer for all of them.

## The questions file

Every question is a real one. One proposal is wrong:

- `docs/design/rule-case-questions-batch-13.md`, "Severities the text doesn't give", first entry, for
  `ARCH-OPTIONAL-SERVICE-FAILURE-1`: "and low when only a part of a page is missing". A missing part is
  no fault by the rule's text, which counts a failure that "leaves the page empty" and calls "a page
  that shows its other parts through an error boundary around the extra one" correct. Correction: "It
  is medium when an action fails or is shown as failed after it was saved, and low when a page that
  only shows something stays empty."

## What was checked

- Every version that the cases name exists. All TypeScript files pass a strict type check with those
  versions, and all Python files pass ruff's checks for errors.
- Run against PostgreSQL or stand-ins, `fault` and `right`: the pottery, the seed swap, the vets, the
  tickets, the huts, the museum and the tool library. Each planted fault behaved as its key says.
  Only `right`: the theatre group, the river watch and the bakery's server. The wholesaler was only
  started, the marina only imported, and the two React pages only type checked.
- Corrections 1, 2a, 4/5, 9/10 and 12 were run and work, and the call of 11 was run by itself. With
  corrections 1 to 7 in a throwaway copy, the tests in `crates/cli/tests/prove_rule_cases.rs` pass
  (with the twelve rules taken off the list in that copy). They weren't run again with corrections 8
  to 12.
- No model was run, so this says nothing about whether the AI finds the faults.
