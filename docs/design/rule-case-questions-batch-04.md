# Questions from the cases, batch 04

Written with the cases of batch 04 (`camerata prove-rule`). No rule was changed. Each point names the
rule, the sentence, why it is a question and a proposal. All twelve rules have a case.

## 1. ARCH-ATOMIC-UPDATE-1 and ARCH-EXTERNAL-EFFECT-RECORDED-1: two ends and nothing between them

**What the rules say:** `min_severity = "medium"` and `max_severity = "high"` in both. Neither directive
names a severity.

**Why:** the AI has to choose between medium and high without a word about what decides. The owner
only skims medium, so a seat that is sold twice may or may not be read.

**Proposal:** ARCH-ATOMIC-UPDATE-1: "Severity is high when money, credit or something that was paid
for can be given out twice, and medium otherwise." ARCH-EXTERNAL-EFFECT-RECORDED-1: "Severity is high
when money was taken or is owed for the lost effect, and medium otherwise."

**In the cases:** one case for each rule, no pair, medium to high.

## 2. SQL-PRIVILEGED-WRITE-AUDIT-1 and ARCH-CURRENCY-CONSISTENCY-1: only a lowest severity

**What the rules say:** `min_severity = "medium"`, and nothing about when it is more.

**Why:** a customer who is charged a hundred times the price and a wrong number on a page are the same
to the text of ARCH-CURRENCY-CONSISTENCY-1. In the audit rule, a role that was given and a small credit
are the same.

**Proposal:** currency: "High when a customer is charged or refunded the wrong sum, medium when it is
only shown or stored." Audit: `max_severity = "medium"`. The comment above `min_severity` in the rule's
file gives the reason: "a missing record opens no data and loses no money by itself".

**In the cases:** one case each, medium at least, no highest. So neither catches a rating that is too
severe.

## 3. ARCH-EXACT-DECIMALS-1: no severity for a calculation without a column

**Sentence:** "A column that holds money that is charged, paid, owed or summed in such a type is high at
least."

**Why:** for money that is only calculated as a floating-point number, the rule has just its
`min_severity = "medium"`. Nothing says that it isn't high too, so a mild case would accept every
rating from medium on and prove nothing.

**Proposal:** add "Medium when the amount is only calculated that way and stored exactly." Then the
rule can have a pair.

**In the case:** one case, the column, high at least.

## 4. SQL-TIMESTAMPTZ-1: "worse" has no name

**Sentence:** `qualifies`: "It is low, as a matter of storage, when all of them use UTC, and worse only
when the code shows that the time is read or written in two zones or as local time outside UTC."

**Why:** the directive names low and leaves the serious side open. A wrong fee, a link that ends too
early and a wrong time on a page can be anything above low.

**Proposal:** "Medium when a time is off, and high when money, access or a deadline depends on it."

**In the cases:** `both-on-utc` is low exactly. `gate-on-local-time` is medium at least, since that is
the least that is worse than low. It charges drivers for seven hours too many and could rightly be high.

## 5. Four rules name no severity at all

SQL-INVARIANTS-CONSTRAINTS-1, ARCH-EXPAND-CONTRACT-1, PROC-CI-MIGRATION-HYGIENE-1 and
PROC-MIGRATION-ROLE-GRANTS-1 have neither a severity in the text nor a lowest or highest one.

**Why:** their cases prove that the fault is found, and `prove-rule` can't say whether it is rated well.

**Proposal:** one sentence each. For example, SQL-INVARIANTS-CONSTRAINTS-1: "High when the wrong row
moves money or gives access, medium when it breaks a page or a job."

**In the cases:** one case each, without a severity.

## 6. PROC-CI-MIGRATION-HYGIENE-1 and ARCH-APP-DATABASE-AGREE-1 claim the same column

- PROC-CI-MIGRATION-HYGIENE-1: a script "changes a table of that tool directly, with `CREATE TABLE` or
  `ALTER TABLE`, and no migration records the change".
- ARCH-APP-DATABASE-AGREE-1: "a query, insert or update that names a table or column that no migration
  or schema file creates".

**Why:** a script that adds a column to a table nearly always writes to it as well. In a normal
inspection both rules fit the one mistake, and neither text gives it to the other.

**Proposal:** in ARCH-APP-DATABASE-AGREE-1: "A column that a script in the repository adds outside the
migrations belongs to PROC-CI-MIGRATION-HYGIENE-1 where that rule is in your list, also in Django." The
last words are needed because the directive says of Django that "a query that names a column no migration
creates is still reported here".

**In the case:** `prove-rule` selects one rule alone, so it doesn't matter there. The script is the only
code that uses the column.

## 7. ARCH-APP-DATABASE-AGREE-1: "keeps its own severity" points to nothing

**Sentence:** "a query for a name that doesn't exist keeps its own severity."

**Why:** no such severity is named. There is only `max_severity = "high"`.

**Proposal:** "a query for a name that doesn't exist is high when a user's action fails or is lost by it,
and medium otherwise."

**In the cases:** the pair takes the other kind of fault, a rule that only the model claims, because the
text rates both of its situations: low and medium. The kind with the missing name has no case yet.

## Defaults chosen

- `min_severity` and `max_severity` count as the rule's text, as in the cases before. The key of a rule
  that has one of them states it and says so in its comment.
- ARCH-DESTRUCTIVE-MIGRATION-1: one migration moves data out of two tables, and each case leaves out
  one of the copies. So both cases have the same corrected side, and the other move is the look-alike.
- ARCH-DESTRUCTIVE-MIGRATION-1: the release script stops the shop while the migration runs. Without that,
  dropping a column in the same release would be a fault under ARCH-EXPAND-CONTRACT-1 on both sides.
- ARCH-EXPAND-CONTRACT-1: `right` is only the first release of the remediation (add the column, write to
  both). The later ones can't stand in the same state of the code.
- ARCH-EXPAND-CONTRACT-1, PROC-MIGRATION-ROLE-GRANTS-1 and ARCH-EXTERNAL-EFFECT-RECORDED-1: a short README
  says how the app is released, where roles get their permissions, and that the outside services don't
  call back. Without it the rules' own answer would be "not determined".

## How the cases were checked

Beyond the tests in `prove_rule_cases.rs`, the TypeScript was type checked with the library versions it
names. All schemas and migrations ran on PostgreSQL 16, those of the cake shop with a script of my own
until the review, and since then with its own `npm run migrate`. The apps ran on both sides, apart from the
print shop of ARCH-CURRENCY-CONSISTENCY-1, which needs Stripe: there only the types and the schema were
checked. In the others the planted fault showed in `fault` and was gone in `right`. For the mild pairs,
where nothing goes wrong yet, only that the app works was confirmed. After their run the two Express apps
(SQL-PRIVILEGED-WRITE-AUDIT-1 and ARCH-EXPAND-CONTRACT-1) got the named import of `express-rate-limit`.
The second reader ran both with it, and the print shop with a stand-in for Stripe's call.

## After the review

The review is `docs/design/rule-case-review-batch-04.md` on `claude/rule-cases-03`. All of its points were
checked and are right. Its corrections are in, one of them in another form:

- **SQL-TIMESTAMPTZ-1, both cases:** a driver can pay the rest after the 15 minutes. With the proposed code,
  a driver who had just paid was asked for the next half hour as soon as it began, and that payment was
  then refused. So the fee is now nothing while the way out is open, in one function for both answers.
- **ARCH-DESTRUCTIVE-MIGRATION-1, both cases:** the path of the migrations, as proposed.
- **ARCH-EXTERNAL-EFFECT-RECORDED-1:** both messages, as proposed.

Reading all cases again gave five more faults outside the tested rule. They are corrected on both sides,
except where only `right` had them:

- **SQL-TIMESTAMPTZ-1, both cases:** when the ticket printer failed, the car was noted as inside and never got
  a ticket. Now the entry is only kept when the ticket was printed.
- **ARCH-EXACT-DECIMALS-1:** the list hides cars with a low battery, but the trip could still be started.
- **ARCH-EXPAND-CONTRACT-1:** the list hides lessons on a day when the pool is closed, but they could still be
  booked.
- **ARCH-DESTRUCTIVE-MIGRATION-1, both cases:** a comment said that the bakery is closed on Mondays, while
  the shop takes orders for Mondays. The comment no longer says so.
- **SQL-INVARIANTS-CONSTRAINTS-1, only `right`:** a press with bookings can't be deleted, and nothing said what
  to do when it is sold. The message now says to take it out of service. The key's place for the `right`
  side is two lines longer for that.

Left as they are, since they are gaps and not wrong behaviour:

- ARCH-CURRENCY-CONSISTENCY-1: the checkout has no limit on the number of requests.
- ARCH-ATOMIC-UPDATE-1: when the cut that used up a roll is sent again, the answer is "not-enough-fabric"
  and not "cut-already". Nothing is cut twice.

## The test tool

Nothing is wrong. `an_inspection_of_the_case_selects_its_rule` inspects every case one after the other
and took 90 seconds in a debug build with this batch. With twenty batches it will take several
minutes. Proposal: inspect the cases at the same time.
