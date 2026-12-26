# Questions from the cases of batch 14

Status: open questions for the owner, written with batch 14 on 2026-12-26. No rule was changed. Each
part names the rule, the sentence, why it is a question and what I would propose. The last parts are
about the test tool and about what was checked.

## Rules

### 1. ARCH-MONOLITH-FIRST-1 and ARCH-API-VERSIONING-1: a note that a case can only call a finding

- Both: "This is a choice and not a fault. Worth a note is only that ..."

**Why:** the rule says that nothing here is a fault, and names one thing that is worth a note. A case
knows only "finding" and "no finding". Neither text names a severity for the note.

**Proposal:** say how the note is filed, for example "reported at low severity", as
ARCH-ONE-IMPORT-PATH-1 does.

**In the cases:** the thing worth a note is expected as a finding, with no severity in the key.

### 2. ARCH-MONOLITH-FIRST-1 is not selected for a server in Python only

- `domain = "fullstack"`

**Why:** an inspection proposes the rules of that domain only when it sees JavaScript, TypeScript or a
UI framework. A backend of several Python services never gets the rule, although it is about just
that. The first version of the case was such an app, and
`an_inspection_of_the_case_selects_its_rule` refused it.

**Proposal:** move the rule to `api-layer` or `universal`.

**In the cases:** the app is written in TypeScript.

### 3. ARCH-GENERATED-CODE-1: one of its forms can't be seen in an inspection

- "in a file whose first lines say that it is generated"

**Why:** the inspection leaves out files that declare themselves generated in their first lines, and
files under `generated/` or with `.gen.` or `.generated.` in their name. A hand edit in such a file is
never read, and neither is such a file that is out of date. What can be found is a file with no such
mark, such as the types that the Supabase command writes.

**Proposal:** either read such a file when its source stands in the repository, or say in
`qualifies` that this form is found only where the file carries no mark.

**In the cases:** `src/database.types.ts` has no header, a script in `package.json` writes it, and it
lacks a column of the second migration.

### 4. ARCH-API-DTOS-1 gives its fault away to another rule

- "A request body that is written to a record unchecked is reported by ARCH-BOUNDARY-VALIDATION-1
  where that rule is in your list, and not again here."

**Why:** that is the same thing as "the one fault here". In a full inspection both rules are in the
list, so this one stays silent. A proof with this rule alone shows that its text works and not that
an inspection ever files it.

**Proposal:** decide which of the two owns a body with no schema whose record has internal fields, and
take the fault out of the other text.

**In the cases:** the body is written as it came, with no schema. The internal fields are a price and
the status of an order, because a role, a balance or an owner belongs to
ARCH-PRIVILEGED-FIELD-WRITE-1.

### 5. The severity stands beside the text and not in it

- ARCH-DEAD-CODE-1, ARCH-NAMING-ONE-CONCEPT-1, ARCH-REPO-PER-AGGREGATE-1: `max_severity = "low"`, and
  no word about it in the text.
- ARCH-API-DTOS-1: `min_severity = "medium"`, and no word about it in the text.
- ARCH-NO-CROSS-BOUNDARY-IMPORTS-1: neither.

**Why:** the brief takes severities from the text only, so these keys name none.

**Proposal:** add the severity to each text in one short sentence. For
ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 I would say low.

### 6. ARCH-ONE-IMPORT-PATH-1: which lines are the places of a finding?

- "Make one finding for each symbol, with its places."

**Why:** the places can be the two imports only, or also the line of the barrel and the definition.

**Proposal:** "with both imports as its places".

**In the cases:** the two imports are expected, and a finding at the re-export or at the definition is
accepted as well.

## The test tool

### 7. A file that exists on one side only can't be tested

`every_key_fits_its_files` wants the same files in `fault` and in `right`. The remediation of
ARCH-DEAD-CODE-1 ends with deleting the file, which the case can't show.

**Proposal:** let a key name a file that is only in `fault`.

**In the cases:** `right` keeps `src/seating.ts` and the server uses it. This fixes the fault, though
in the other direction.

### 8. Eight changed lines leave little room for a repeated function

A copy may lose at most eight lines between the two sides. ARCH-NAMING-ONE-CONCEPT-1 leaves "short
functions of up to about five lines" alone, and the empty line after a function counts as well, so
only copies of about seven lines are both a fault and small enough. The copied function in the case
has seven lines, close to the exception. The query in the
case of ARCH-REPO-PER-AGGREGATE-1 is held to eight lines for the same reason.

**Proposal:** raise the limit for a case whose fault is a copy, for example with a key
`copied_lines = 20`.

## After the second reading

The review (`docs/design/rule-case-review-batch-14.md` on `claude/rule-cases-13`) asked for corrections
in four cases and for one sentence in part 8. I checked each against the code, the rule's text and
`judge_key`. All of them are right and all are made.

Then I read each case once more for a second fault. Three rules' cases had one:

- **ARCH-EXTERNAL-SERVICE-ONE-PLACE-1**, both sides: a guest waited for the mail about a booking or a
  cancellation. Resend's package sends with `fetch` and no time limit, which is a fault under
  ARCH-OUTBOUND-TIMEOUT-1 and close to one under ARCH-SLOW-WORK-OUT-OF-REQUEST-1. Now the answer
  doesn't wait, and a failure is logged. The package returns a network error as a value, so nothing is
  left unhandled.
- **ARCH-NO-TEST-BRANCH-1**, both cases and both sides: the settings of the mail server were read only
  when the first tickets were mailed, after the order was marked as paid
  (ARCH-CONFIG-CHECKED-AT-START-1). Now they are read at the start.
- **ARCH-MONOLITH-FIRST-1**, only `fault`: the postage service had no handler for `SIGTERM`
  (ARCH-GRACEFUL-SHUTDOWN-1). Now it has one.

One more change is a precaution. In **ARCH-GENERATED-CODE-1** nothing in the repository used
`src/plots.ts`, so a reader could report it under ARCH-DEAD-CODE-1. Now `package.json` names it under
`exports`.

## What was checked and what wasn't

- The TypeScript apps pass `tsc` on both sides with the versions in their `package.json`.
- The Python apps start, and `pyflakes` finds nothing. Import Linter breaks its contract on the faulty
  side of `dovecote-vets` and keeps it on the other.
- The circles of `marram-cabins` were run with Node.js in both loading orders: the mild one loads
  each time, the serious one stops at the start when `pricing.ts` comes first.
- `gallowglass-costumes` was run against PostgreSQL 16 on both sides with the same answers.
- PostgreSQL 16 accepts the SQL of the other apps (66 statements, prepared and not run, on tables
  made up for the check) and both migrations of `hazelbank-allotments`. The Prisma calls of
  `quillon-framing-api` were only checked by `tsc`.
- No model has read any of the cases.
