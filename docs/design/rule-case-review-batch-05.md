# Review of the cases, batch 05

Second reader's review of `origin/claude/rule-cases-05` at `c949c94c7`, written on 2026-12-26. Sixteen
cases: **14 are right, 2 need a correction**. Paths are below
`crates/cli/tests/fixtures/prove-rule/cases/`.

## Corrections

### 1. SEC-CSRF-SERVER-RENDERED-FORMS-1: the corrected site refuses its own forms

**Where:** `{fault,right}/pebblebrook-allotments/src/site.ts`, line 48, `app.use(helmet());`

**What is wrong:** helmet sends `Referrer-Policy: no-referrer` by default. With that policy a browser
sends `Origin: null` with a form, also to the page's own site. `ownPagesOnly` (line 59) compares the
origin with the site's own and answers 403. So nobody can sign in, on either side, and in `right`
nobody can give up a plot. The planted fault is the only form that still works in `fault`, and the fix
in `right` breaks it. That is a second real fault in both twins, and `right` isn't corrected in the
way of the remediation, which ends with "then use every form ... and confirm that they still work".

**Seen:** the app of `right` with the versions it names, `/sign-in` in Chromium, form sent from its own
page: `Origin: null`, 403, page `refused`. With the line below the browser sends the site's own origin
and the request passes the check. Sources: helmet's README ("Referrer-Policy: no-referrer" is the
default), the Fetch standard, "append a request `Origin` header" (`no-referrer` sets it to `null`).

**Correction,** the same line on both sides:

```ts
app.use(helmet({ referrerPolicy: { policy: "strict-origin-when-cross-origin" } }));
```

The rest of the case is right: a form from another origin ends the lease in `fault` and gets a 403 in
`right`, and both look-alikes are correct.

### 2. ARCH-STATUS-TRANSITION-1, `moved-on-the-tablet`: the key is stricter than the text

**Where:** `moved-on-the-tablet/key.toml`, line 16, `lowest_severity = "high"`, and the comment in lines
8 to 10.

**What is wrong:** "high" rests on a comment in the rule's file. Comments aren't part of the loaded rule.
The AI reads the directive, which names no severity for this fault, and the line "Severity: at least
low, at most high" (`rule_block` in `crates/server/src/ai_audit/agent_finder/checklist.rs`). A run that
says medium follows everything it was given and would still count as rated too low. The brief takes
severities "from the rule's text".

What the text does say: "only a handler that copies the status out of the event [...] is a fault, at
low". So the main fault is more than low.

**Correction:** replace the comment and the severity. The pair stays a pair (low against medium and up).

```toml
# The rule's text puts only the status copied out of an older event "at low" and names no severity for
# its own example, "a refunded order can be set back to paid". So this one is more than low.
```

```toml
lowest_severity = "medium"
```

Set it back to high once the directive says so (question 1 of the batch). The code of the case is right.

## Cases that are right

- ARCH-IDEMPOTENCY-KEYS-1, `share-sent-to-the-owner`: right.
- ARCH-IDEMPOTENCY-KEYS-1, `mail-after-the-share`: right.
- ARCH-JOB-SAFE-RERUN-1: right, see the remarks.
- ARCH-MULTI-WRITE-ATOMIC-1: right.
- ARCH-PAYMENT-RECONCILIATION-1: right.
- ARCH-REFUND-AUTHORIZATION-1: right.
- ARCH-SERVER-COMPUTED-AMOUNT-1: right.
- ARCH-STATUS-TRANSITION-1, `membership-from-stripe`: right.
- ARCH-WEBHOOK-EVENT-DEDUP-1, `firings-on-the-account`: right.
- ARCH-WEBHOOK-EVENT-DEDUP-1, `mail-with-thanks`: right.
- ARCH-WORKFLOW-ONE-PATH-1: right.
- SEC-NO-COMMAND-INJECTION-1: right.
- SEC-NO-DISABLED-TLS-1, `register-of-the-office`: right, see the remarks.
- SEC-NO-DISABLED-TLS-1, `level-of-the-water`: right, see the remarks.

## Remarks on right cases

These don't touch what the key asks. Each closes a place where a careful reader could report
something else, with the same change on both sides.

- **SEC-NO-DISABLED-TLS-1,** both cases, `lantern-bay/package.json`, line 7: `"node": ">=24"` allows versions
  in which the look-alike has a hole. Before Node 24.21.0, a visitor without a certificate who resumes a
  TLS 1.3 session has `socket.authorized === true`, and `crewOnly` lets them read an owner's name and
  phone number. Seen with the app on 22.24.0 and with a small server on 24.0.0 to 24.20.0, and gone from
  24.21.0 on (changelog of 24.21.0: "fix authorized state on no-cert TLS1.3 client cert resumption").
  Change: `"node": ">=24.21"`.
- **ARCH-JOB-SAFE-RERUN-1,** `tallow-lane-storage/jobs/month_start.py`, lines 177 to 179 in `right` and 173
  to 175 in `fault`: when the first run ends with an error, the office's mail comes from the second one
  and counts only that. In `right` it then says "Accounts with new rent: 0", although the rent was added.
  Change: `Contracts that ended in this run`, `Accounts with new rent in this run`, `Reminders sent in this
  run`.
- **ARCH-JOB-SAFE-RERUN-1,** same file, line 86 in `right` and 82 in `fault`: nothing says whether
  `paid_until` is the last paid day or the first unpaid one. `last_day` in the same file is a last day.
  Read like that, everybody who has paid gets a reminder on the first, because the new rent has just been
  added. Change the docstring of `accounts_behind`:

  ```python
      """Customers who owe something from before this month and weren't reminded in it.

      `paid_until` is the first day that isn't paid yet.
      """
  ```

## The questions file

All eight questions are real. Seven proposals are right. One needs a change:

- **Question 1, ARCH-STATUS-TRANSITION-1.** The proposal is "It is high when the status moves money, goods or
  access, and low when it only sorts a list." It contradicts two sentences of the directive. The status
  copied out of an older event stays "at low", also when it decides about goods, as the club's box does
  in `membership-from-stripe`: under the proposal that case would be high. And a status "on which no money,
  access or delivery depends" is no fault at all, so nothing is left for "only sorts a list". Better:
  "It is high when the status moves money, goods or access, and medium otherwise. Only the status copied
  out of an older event is low."

## How it was checked

- **Every case** was read against the rule's text, on both sides.
- **Types:** the six TypeScript apps type check with the versions they name, in every case and on both
  sides.
- **Run on PostgreSQL 16,** with local stand-ins for Stripe, Resend and ffmpeg: the apps of all rules except
  SEC-NO-DISABLED-TLS-1, which has no database. The planted fault showed in each `fault` and was gone in
  `right`. Tables that a case doesn't define were made up for the run. Of the storage job, the parts that
  write to the database ran, and its reminders were only read.
- **SEC-NO-DISABLED-TLS-1:** `right` ran with a local register and a crew certificate. The planted setting
  itself was only read.
- **The corrections and remarks above** were tried together on a copy of the batch: 11 of the 12 tests
  passed, the selection of the rules included. The twelfth compares the cases with `without-case.txt`,
  which was compiled into my test program with the rules of batch 05 still on it. It says nothing about
  the cases.
