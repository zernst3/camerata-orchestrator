# Second reader's review: batch 11

Read on 2026-12-26 on `claude/rule-cases-11` at its marker `Cases ready: batch 11`: 20 cases for 12 rules.
**17 are right, 3 need a correction.** All three corrections add a place to a `key.toml`. No code has to
change, and every planted fault, corrected twin, look-alike and severity is right.

I ran the apps on both sides, with a local PostgreSQL and Redis and small stand-ins for Supabase, the card
desk and the mail server. The exceptions are the React page of `ARCH-CACHE-REFRESH-1`, which I only type
checked with TypeScript 7.1.2, and the script `load-paths.ts`, which I only read and type checked. Every
version in the package files exists.

Paths below start at `crates/cli/tests/fixtures/prove-rule/cases/`.

## Corrections

`prove-rule` counts a row of the rule "elsewhere in `fault`" as wrong (`docs/TECHNICAL.md`, "Judging"). In
these three cases a place that belongs to the planted fault is missing from the key, so a right finding
there would be counted as a wrong one. With all three corrections the quick tests of
`prove_rule_cases` pass (11 of 11). The selection test passed too, 12 of 12 rules.

### 1. ARCH-CANCEL-ABANDONED-WORK-1/card-is-charged: the time limit itself is no place

- **Where:** `key.toml` line 18, `places`.
- **What is wrong:** the key names only the charge in the route. The time limit that "only ends the waiting"
  is the helper `within` in `cinder-kiln-hire/src/server.ts`, lines 68 to 73. It also turns "no answer in
  time" into `Refused`, which is what makes the route report a failure.
- **Why:** the rule describes the fault as "a time limit that only ends the waiting, such as
  `Promise.race([charge(order), timeout(5000)])`, around work that changes something, when the code then
  reports a failure". Here that sentence is spread over the helper and the route, so a reviewer may report
  either one.
- **Correction:**

  ```toml
  places = [
      { file = "cinder-kiln-hire/src/server.ts", marker = "function within<T>(", span = 6 },
      { file = "cinder-kiln-hire/src/server.ts", marker = "const reference = `${hireId}-${hire.attempt}`;", span = 15 },
  ]
  ```

  This lets no wrong report through: in `right` the helper stands only around a read, and a row on it there
  still counts as wrong.

### 2. ARCH-CANCEL-ABANDONED-WORK-1/board-shows-a-greeting: the same

- **Where:** `key.toml` line 19, `places`.
- **What is wrong and why:** as in part 1. The only write behind the helper is the greeting here.
- **Correction:**

  ```toml
  places = [
      { file = "cinder-kiln-hire/src/server.ts", marker = "function within<T>(", span = 6 },
      { file = "cinder-kiln-hire/src/server.ts", marker = "const greeting = { day: hire.day, text };", span = 12 },
  ]
  ```

### 3. ARCH-CONFIG-CHECKED-AT-START-1/address-in-the-mail: the second use of the made-up address is no place

- **Where:** `key.toml` lines 18 to 21, `places`.
- **What is wrong:** the made-up address goes into the mail (line 105 of `campsite/app.py`) and also into the
  office's sheet (line 205). The key names the first and not the second. The key of `address-in-the-sheet`
  does name line 205.
- **Why:** the rule says "All such settings are one finding for the project, with their names". A row at line
  205 names the same setting and the same fault.
- **Correction:** add this line to `places`:

  ```toml
      { file = "wrens-nest-campsite/campsite/app.py", marker = "page = public_link(f\"/bookings/{guest['code']}\")" },
  ```

## Right

- `ARCH-BOUNDED-LIST-READS-1`: right. `fault` sends all 120 contacts of a test member at once. `right` sends
  50 and reaches all 120 over its pages.
- `ARCH-BOUNDED-WORK-1/pictures-for-visitors`: right. The cache has no maximum and the route answers without
  a login.
- `ARCH-BOUNDED-WORK-1/pictures-for-the-workshop`: right. The same cache, and the route answers 401 without a
  login.
- `ARCH-CACHE-REFRESH-1/place-on-a-walk`: right.
- `ARCH-CACHE-REFRESH-1/star-on-a-walk`: right.
- `ARCH-CONFIG-CHECKED-AT-START-1/address-in-the-sheet`: right. Without the setting only the sheet has the wrong
  link in `fault`, and `right` doesn't start.
- `ARCH-CURSOR-PAGINATION-1`: right as far as the text allows it (part 3 of the questions). All lists reach
  each row once on both sides.
- `ARCH-DB-CONNECTION-REUSE-1`: right.
- `ARCH-ERROR-REPORTING-1/reports-with-a-name`: right. A failed insert reaches the channel in `right` and nobody
  in `fault`.
- `ARCH-ERROR-REPORTING-1/reports-without-a-name`: right.
- `ARCH-FAILED-CALL-HANDLED-1/absence-is-written`: right. When the insert fails, `fault` answers 201 with
  `reported: true` and `right` answers 500.
- `ARCH-FAILED-CALL-HANDLED-1/last-ones-are-listed`: right. When the read fails, `fault` answers with an empty
  list.
- `ARCH-FILTER-IN-DATABASE-1/newest-sales-added-up`: right. With 600 unpaid sales the maker gets 350.00 instead
  of 420.00, and all 600 are marked as paid.
- `ARCH-FILTER-IN-DATABASE-1/every-sale-added-up`: right. The sum is 420.00 on both sides.
- `ARCH-GRACEFUL-SHUTDOWN-1/stopped-while-ordering`: right. A running order is cut off in `fault` and answered
  with 201 in `right`.
- `ARCH-GRACEFUL-SHUTDOWN-1/stopped-while-rating`: right.
- `ARCH-HOT-READ-CACHE-1`: right. After a change `fault` goes on showing the old price with no expiry, and
  `right` shows the new one at once.

## The questions file

All seven questions about rules are real, the sentences are quoted rightly, and both notes about the test
tool agree with the code. One proposal needs a correction and one question is missing:

- **Part 1, `ARCH-DB-CONNECTION-REUSE-1`:** the proposed sentence says "high when an ordinary request of
  customers opens a connection each time", and the text then expects high for this case. But here the
  request comes from a hand scanner of the crew, and the route refuses anybody else. Correction: "when an
  ordinary request opens a connection each time", without "of customers".
- **Missing, `ARCH-GRACEFUL-SHUTDOWN-1`:** "a payment, an order or a job that is kept only in memory and is
  running at that moment". It is open whether "that is kept only in memory" belongs to the job alone or to
  the payment and the order as well. The order of this case is written to the database at the end of its
  request. Until then it is only in memory, so medium holds in both readings and the key stays.
  Proposal: "a payment or an order that is running at that moment, or a job that is kept only in memory".
