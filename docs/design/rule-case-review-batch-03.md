# Review of the rule cases: batch 03

Read on `origin/claude/rule-cases-03` at `4938fd019`: 12 rules, 15 cases of 11 rules and one rule without
a case. **11 cases are right, 4 need a correction.** The planted faults, the places in the keys, the
severities, the look-alikes and the fixes in `right` are right in all 15. Each correction is about a
second real fault in ordinary code beside the planted one, the same in `fault` and `right`. No line that
a key names changes.

No real model run was made. What was run:

- The free tests with these cases: 12 of 12 pass, before and after the corrections below.
- Every npm and Python version in the manifests installs, and strict `tsc` passes on all the TypeScript.
- The Supabase migrations in PostgreSQL 16 with stand-ins for `auth`, `storage` and `realtime`. In `fault`
  the wrong upload or message goes through, and in `right` it doesn't.
- `drizzle-kit generate` finds no difference between the schema, the migration and the snapshot on all four
  sides, and `prisma migrate diff` gives the same SQL as the migration.
- The Django app: 7 queries for 2 plots and 25 for 20 in `fault`, 5 and 5 in `right`. `makemigrations
  --check` finds nothing to do.
- `EXPLAIN` on 120,000 messages: a scan of the whole table without the index, the new index with it.
- The Fastify, Express and FastAPI servers and the text message service, against that database or a
  stand-in for Supabase. Closing the account deletes the invoice in `fault` and keeps it in `right`.

`terraform validate` wasn't run, because the provider's registry can't be reached from here. The arguments
of `supabase_project`, `supabase_settings` and `supabase_apikey` were read in the provider's documentation.

## Right

- `SUPABASE-AUTH-SESSION-LIFETIME-1`, `access-token-for-a-week`: right.
- `SUPABASE-AUTH-SESSION-LIFETIME-1`, `refresh-token-used-again`: right.
- `SUPABASE-STORAGE-OBJECT-POLICY-1`, `pupils-in-every-folder`: right.
- `SUPABASE-STORAGE-OBJECT-POLICY-1`, `visitors-in-every-folder`: right.
- `SUPABASE-STORAGE-PUBLIC-BUCKET-1`: right.
- `SQL-DB-INDEX-1`: right.
- `SQL-DB-INDEX-2`: right.
- `SQL-DB-NPLUSONE-1`: right.
- `SQL-ENUM-TEXT-CONSTRAINT-1`, `every-write-checked`: right.
- `SQL-ENUM-TEXT-CONSTRAINT-1`, `import-of-any-state`: right.
- `SQL-FK-CASCADE-FINANCIAL-1`: right.

## Needs a correction

### 1. `SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1`: a channel that fails says nothing

- **File:** `pomade-and-pine/src/live.ts`, lines 61 to 63 (`followQueue`) and 109 to 110 (`followShifts`), in
  both copies.
- **What is wrong:** both functions take a `failed` callback, but only a failed query calls it. When the
  channel itself is refused or times out, the callback of `subscribe` gets `CHANNEL_ERROR` or `TIMED_OUT`
  and drops it. The list is then never loaded, and the customer sees an empty queue with no message.
- **Why:** `JAVASCRIPT-ASYNC-REJECTION-HANDLED-1`: "It is the same fault when a call reports its failure as
  a value [...] and the code goes on without looking at it." `realtime-js` declares the callback as
  `(status: REALTIME_SUBSCRIBE_STATES, err?: Error) => void`.
- **Correction:** `CLOSED` is left out because `removeChannel` causes it. In place of lines 61 to 63:

```ts
    .subscribe((status, error) => {
      if (status === "SUBSCRIBED") void load();
      else if (status !== "CLOSED") failed(error ?? new Error("The queue is not live."));
    });
```

  and in place of lines 109 and 110:

```ts
    .subscribe((status, error) => {
      if (status !== "SUBSCRIBED") {
        if (status !== "CLOSED") failed(error ?? new Error("The plan of the day is not live."));
        return;
      }
```

### 2. `SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1`: customers can read the barber's note about them

- **File:** `pomade-and-pine/supabase/migrations/20260706071500_walk_in_queue.sql`, lines 26, 57 and 58 and
  the policy "Customers read their tickets", in both copies.
- **What is wrong:** `authenticated` may select every column of `queue_entries`, and the policy gives a
  customer their own rows. So a customer can read `barber_note` with an ordinary query, in `right` too. The
  key itself counts the note among the fields that people must not see.
- **Why:** `ARCH-RESPONSE-FIELD-PROJECTION-1` names "an internal note" and "a query from the browser that may
  read such a column (`select('*')` on a table whose policies and grants allow it)".
- **Correction:** nothing in the app uses the column, and the name and the phone number carry the planted
  fault. Remove line 26 (`barber_note text check ...`) and change line 58 to
  `grant update (state) on public.queue_entries to authenticated;`. In `key.toml` the note of
  `whole-entry-sent-to-everybody-who-waits` becomes "with the name and the phone number, to all customers".
  A grant of single columns would not do, because the staff have the same role.

### 3. `SUPABASE-REALTIME-PRESENCE-IDENTITY-1`, `last-sign-in-of-the-helpers` and `session-of-the-helpers`

- **File:** `tallow-house-seating/src/seatingRoom.ts`, line 193 in `fault` and 192 in `right` (`openOffice`),
  in all four copies.
- **What is wrong:** when the channel fails, the page "Who is in" stays empty and says nothing. `openPlan` in
  the same file shows its own failure.
- **Why:** the sentence of `JAVASCRIPT-ASYNC-REJECTION-HANDLED-1` quoted in 1.
- **Correction:** add one line after it:

```ts
      else if (status !== "CLOSED") say("The list can't be shown live at the moment.");
```

### 4. `SUPABASE-EXPOSURE-SCHEMAS-1`

- **File:** `harrowgate-tool-library/src/counter.ts`, line 27 (`explained`), in both copies.
- **What is wrong:** every failure that isn't in the list becomes "The library could not be reached", and the
  first error is lost: no `cause`, no log. A wrong column name looks like a network failure.
- **Why:** `ARCH-OBSERVABILITY-SILENT-FAILURE-1`: "It is the same fault when the failure is passed on and its
  cause is lost: a new error that says nothing of the first, with no log, such as
  `throw new Error('Could not save')` without `{ cause: error }`". The other apps of the batch pass it on.
- **Correction:** in place of line 27:

```ts
  const text = MESSAGES[error.code] ?? "The library could not be reached. Please try again.";
  return new Error(text, { cause: error });
```

## Looked at and not counted

- `larch-street-physio/clinic/main.py`, `add_referral`: the stored file stays when the insert after it fails.
  `ARCH-EXTERNAL-EFFECT-RECORDED-1` calls "a stored file that no record names" harmless.
- `larch-street-physio/clinic/main.py`, `signed_in`: `AuthError` also covers an outage of the sign-in service,
  which then looks like a signed-out person. `ARCH-OBSERVABILITY-SILENT-FAILURE-1` accepts "in Python any error
  raised inside `except`", and no caller stands in the code.
- `kiln-and-quill/src/server.ts`: a broken JSON body is answered with 500. `ARCH-STRUCTURED-ERRORS-1` asks
  for a caller that decides by the status, and none stands in the code.
- `millpond-dental/dental/reminders.py`: up to five tries, 15 seconds apart. `ARCH-RETRY-BOUNDED-1` accepts "a
  small number of tries with a wait, also one that stays the same".
- `pomade-and-pine`, `queue_entries.customer_id`: only open tickets are in its index. The functions and the
  Realtime policy ask for open tickets, and no other query or delete is in the code (`SQL-DB-INDEX-1`).
- `harrowgate-tool-library`, `internal.standing_of`: in `fault` it can be called for another member. That
  follows from the planted fault and is gone in `right`.

## The questions file

All the questions are real. Checked in the sources: `SQL-AUDIT-COLUMNS-1` is a decision and no option of it
is marked as a violation, so leaving it without a case is right. `.prisma` is missing in the list `CODE` of
`prove_rule_cases.rs`. The proposals fit, with two remarks:

- **`SUPABASE-REALTIME-PRESENCE-IDENTITY-1`:** the key's `highest_severity = "medium"` follows from the
  directive only indirectly: the session is "the worst case and high", so less than that is medium. It can
  stay. The proposed sentence goes further than the file's comment, which says that an email address or a
  phone number "top out at high" and so allows medium too. Closer to the comment: "It is high for
  tokens, medium or high for an email address or a phone number, and medium for any other personal field."
- **`SQL-DB-INDEX-1` and `SQL-DB-INDEX-2`:** the example "when the query runs only on a delete" fits the first
  rule only. The second is about frequent queries and needs a sentence of its own, or simply "It is medium."
