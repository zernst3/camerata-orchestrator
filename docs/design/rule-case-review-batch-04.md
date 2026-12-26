# Review of the rule cases, batch 04

Read on `origin/claude/rule-cases-04` at `9aade5517`, by the author of batch 03. Ten of the fifteen
cases are right. Five need a correction, for three mistakes: two cases share one app, and two others
share another. In all fifteen the planted fault is a fault by the rule's words, the look-alike is
correct and the severities say what the text says. No mistake is in a key.

The three mistakes are faults outside the tested rule. A row about them would stand under another
rule or none, which decides nothing for the verdict. They are listed because the first brief says that
the only fault is the planted one.

Paths are below `crates/cli/tests/fixtures/prove-rule/cases/`.

## Right

- `SQL-INVARIANTS-CONSTRAINTS-1`: right. After the sale the plan of the day answers 500 in `fault`; in `right` the sale is refused with 409.
- `SQL-PRIVILEGED-WRITE-AUDIT-1`: right. The credit leaves no row in `fault` and one with 0 and 500 in `right`.
- `ARCH-APP-DATABASE-AGREE-1/tag-typed-at-the-desk`: right. Two tools get one tag, and lending answers 500; `right` refuses the second with 409.
- `ARCH-APP-DATABASE-AGREE-1/tag-made-by-the-program`: right. The only write of a tag is a new UUID, so low is what the text says.
- `ARCH-EXPAND-CONTRACT-1`: right. After the migration the old version's column is gone in `fault` and still filled in `right`.
- `PROC-CI-MIGRATION-HYGIENE-1`: right. The import works on both sides, and `makemigrations --check` finds nothing on either.
- `PROC-MIGRATION-ROLE-GRANTS-1`: right. A dose is refused to all four roles in `fault`; in `right` the kennel and the vet can note it.
- `ARCH-ATOMIC-UPDATE-1`: right. Eight requests at once for two seats: seven were booked in `fault`, two in `right`. The fabric held on both sides.
- `ARCH-CURRENCY-CONSISTENCY-1`: right. The 7,800 yen print goes to Stripe as 780000 in `fault` and as 7800 in `right`; 48.50 euros is 4850 on both.
- `ARCH-EXACT-DECIMALS-1`: right. Trips shown as 0.83, 1.66 and 2.37 add up to 4.8517 in `fault` and to 4.86 in `right`.

## Needs a correction

### 1. `SQL-TIMESTAMPTZ-1/gate-on-local-time` and `SQL-TIMESTAMPTZ-1/both-on-utc`

**Where:** `larch-street-garage/desk/payment.py`, lines 87, 95 and 99-101, the same in `fault` and
`right` of both cases (four files).

**What is wrong:** a driver who pays and needs more than 15 minutes can never leave. `leave` wants a
payment of the last 15 minutes and answers "Pay first". `pay` changes only a row with
`paid_at IS NULL` and answers "This ticket is paid". Seen by running it: 409 and 409, on all four sides.

**Why:** the first brief, point 6: "The only fault is the planted one." This is a second one, in both twins.

**Correction:** let the driver pay the rest after the 15 minutes. In all four files:

Before `def has_season_ticket(` add

```python
def paid_so_far(conn: psycopg.Connection, ticket: UUID) -> int:
    row = conn.execute(
        "SELECT coalesce(paid_cents, 0) FROM stays WHERE ticket = %s", [ticket]
    ).fetchone()
    return row[0] if row else 0


```

After line 87 and after line 95, the two lines that start with `due = 0 if`, add

```python
    due = max(due - paid_so_far(conn, ticket), 0)
```

Replace lines 99-101 by

```python
        """UPDATE stays SET paid_cents = coalesce(paid_cents, 0) + %s, paid_at = now()
            WHERE ticket = %s AND left_at IS NULL
              AND (paid_at IS NULL OR paid_at <= now() - make_interval(mins => %s))""",
        [form.paid_cents, ticket, MINUTES_TO_LEAVE],
```

Tried on all four sides: the second payment is taken, a third at once is refused and the exit opens.
The planted fault stays (420 minutes right after the entry in `gate-on-local-time`), and the keys
need no change.

### 2. `ARCH-DESTRUCTIVE-MIGRATION-1/words-of-the-orders` and `ARCH-DESTRUCTIVE-MIGRATION-1/fillings-of-the-cakes`

**Where:** `saltmarsh-cakes/knexfile.ts`, line 7, the same in `fault` and `right` of both cases (four files).

**What is wrong:** `npm run migrate` can't find the migrations, so none runs. `package.json` calls
`knex migrate:latest --knexfile dist/knexfile.js`, and the directory in the file is
`./dist/migrations`. The command stops with
`ENOENT: no such file or directory, scandir '.../dist/dist/migrations'`. In `deploy/release.sh` it runs
under `set -eu` after `systemctl stop`, so the shop stays offline.

**Why:** knex changes into the folder of its knexfile first (`bin/cli.js` of 3.3.0, `initKnex`:
`process.chdir(env.cwd)`), so the path counts from `dist/`. The second reader's brief, point 7: the
code has to work.

**Correction:** in all four files

```ts
  migrations: { directory: "./migrations", loadExtensions: [".js"] },
```

Tried on all four sides with `npm run migrate`: both migrations run, and only the planted copy is
missing in `fault`. The server uses no other part of that setting.

### 3. `ARCH-EXTERNAL-EFFECT-RECORDED-1`

**Where:** `right/fennimore-rare-books/shipping/main.py`, line 132.

**What is wrong:** the tablet sends the same `pickup_id` as long as the form is open. When the courier
refuses the order, the row stays as `failed` under that id. If the packer then changes the day and sends
the form again, the insert meets the primary key, and the answer is "The courier is ordered already".
Nobody is coming. Seen by running it: 409 with that sentence and no order at the courier.

**Why:** the twin has to be free of faults, and here the packer is told the opposite of what is true.

**Correction:** say what the conflict really means. A new form makes a new id, and with that the order
goes through.

```python
            raise HTTPException(status.HTTP_409_CONFLICT, "This form was sent before, or the courier is ordered")
```

Broken over two lines if you keep to 100 characters.

**Where:** `fault/fennimore-rare-books/shipping/main.py`, line 131.

**What is wrong:** `state` is also `pending` here, which `services.py` describes as "when nobody can
say". After a lost answer the packer reads "The courier didn't take the order", although the courier
may have taken it. This is a wrong statement of its own, beside the missing record.

**Correction:**

```python
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, "The courier didn't confirm the order")
```

The planted fault is untouched: after a lost answer the courier has the order, and no row and no job
knows of it. The keys need no change.

## The questions file

All seven questions are real, and the sentences they quote stand in the rules. Two proposals and one
statement need a change:

- **Question 2, SQL-PRIVILEGED-WRITE-AUDIT-1:** "say that it is always medium, or name what makes it
  high" leaves the choice open. The comment above `min_severity` in the rule file decides it: "a missing
  record opens no data and loses no money by itself". Propose `max_severity = "medium"`.
- **Question 6:** the proposed sentence would contradict another one in ARCH-APP-DATABASE-AGREE-1: "In
  Django [...] a query that names a column no migration creates is still reported here." The case is
  such a Django app. Propose to add "also in Django" to the new sentence.
- **How the cases were checked:** "All schemas and migrations ran on PostgreSQL 16" isn't true of the
  command that the cake shop itself uses, see 2. After the correction it is.

If the proposals of question 1 are taken, both cases there get one severity: the courier bills the
lost visit, so high, and the seats "are paid at the door", so medium.

## How this was checked

- The tests of `prove_rule_cases.rs` with the batch in place: all pass but the one about the shrinking
  list, as expected, because that list isn't part of a batch. After the corrections above the tests
  were run again without that one and without the slow selection test, and passed.
- Every version named in a `package.json` or `requirements.txt` exists at npm or PyPI. The
  TypeScript of all five apps was type checked with exactly these versions, on both sides,
  with a strict `tsconfig.json` of my own and without `drizzle.config.ts`.
- The code of all twelve rules was run on PostgreSQL 16, on both sides. Not run: the server of the cake
  shop, of which only the migrations ran, and `right` of `tag-made-by-the-program`, which is the same as
  `right` of `tag-typed-at-the-desk`.
- The print shop of ARCH-CURRENCY-CONSISTENCY-1 was run too, with only the call that opens a Stripe
  session replaced. Its webhook ran with a signature made by Stripe's own library.
- The two Express apps were run with the named import of `express-rate-limit`, which the author hadn't
  done after the change. They work.
- No model was run, and nothing cost money.
