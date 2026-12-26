# Second reading of batch 14

Read on 2026-12-26 from `origin/claude/rule-cases-14` at `bc4443835`. 14 cases: 10 are right, 4 need a
correction. One line of the questions file is wrong too. Paths start at
`crates/cli/tests/fixtures/prove-rule/cases/`.

## Right

- `ARCH-API-DTOS-1` (`job-change-written-as-it-came`)
- `ARCH-DEAD-CODE-1` (`seating-that-nobody-imports`)
- `ARCH-EXTERNAL-SERVICE-ONE-PLACE-1` (`refunds-with-a-client-of-their-own`)
- `ARCH-GENERATED-CODE-1` (`types-older-than-the-water-meters`)
- `ARCH-MONOLITH-FIRST-1` (`postage-asked-over-the-network`)
- `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1` (`invoices-read-the-inside-of-visits`)
- `ARCH-NO-TEST-BRANCH-1/in-a-test-run`
- `ARCH-NO-TEST-BRANCH-1/by-a-header`
- `ARCH-ONE-IMPORT-PATH-1` (`days-late-by-two-paths`)
- `ARCH-REPO-PER-AGGREGATE-1` (`late-costumes-asked-for-twice`)

## To correct

### 1. `ARCH-NAMING-ONE-CONCEPT-1`: the copied helper falls under the rule's own exception

- **Where:** `fault/tarnside-tours/src/rides.js:31-36` and `fault/tarnside-tours/src/tours.js:6-11`.
- **What is wrong:** each copy has six lines, with its first line and its closing brace. A reader who
  reports nothing follows the text, so the case can fail a model that is right.
- **Why:** "These are correct and not a fault: short functions of up to about five lines that look
  alike". Six is "about five". The search in `crates/checks/src/clone_rules/naming.rs`
  (`SHORT_FUNCTION_LINES = 5`) lets six lines pass, but the review of the code follows the directive.
- **Correction:** seven lines, the most that the limit of eight lost lines allows (seven and the empty
  line after them). In `fault/.../rides.js:34`, `fault/.../tours.js:9` and `right/.../tours.js:9`
  replace

  ```js
    const [hours, rest] = [Math.floor(total / 60), total % 60];
  ```

  by

  ```js
    const hours = Math.floor(total / 60);
    const rest = total % 60;
  ```

  and in `key.toml` (lines 17, 18 and 21) `span = 6` by `span = 7`. The result is the same for every
  number from 0 to 1999 and for `null`, `undefined`, text and a negative number.

### 2. `ARCH-API-VERSIONING-1`: the key accepts only one of the two ways

- **Where:** `key.toml:17`.
- **What is wrong:** the only accepted place is `/crossings`. What the rule asks for is a difference
  between two ways, and the other one stands at `skerry/api.py:92`. A finding that names both fails.
- **Why:** "Worth a note is only that endpoints of the same published API carry their version in
  different ways." Every further place of a problem is a row of its own (`docs/TECHNICAL.md`), and
  `judge_key` in `crates/cli/src/arch_proof/judge.rs` counts a row on no planted place as wrongly
  reported. The key of `ARCH-EXTERNAL-SERVICE-ONE-PLACE-1` names both sides for the same reason.
- **Correction:**

  ```toml
  places = [
      { file = "skerry-tides/skerry/api.py", marker = "@app.get(\"/crossings\", dependencies=[Depends(partner)])", span = 4 },
      { file = "skerry-tides/skerry/api.py", marker = "v1 = APIRouter(prefix=\"/v1\", dependencies=[Depends(partner)])" },
  ]
  ```

### 3 and 4. `ARCH-NO-IMPORT-CYCLES-1`, both cases: the key names what one file takes and not what the other takes

- **Where:** `names-used-later/key.toml:17-21` and `cards-made-at-start/key.toml:19-24`.
- **What is wrong:** `findCabin` is accepted where it is defined, and `lowestNightCents`
  (`pricing.ts:27`) isn't. The two places where the names are used (`cabins.ts:20`, `pricing.ts:36`)
  are missing as well. A finding that names them fails, for the reason given under 2.
- **Why:** "Name every file of the circle in its order and what each one takes from the next." The
  severity hangs on the use: "It is low when the imported names are used only inside functions that
  run later."
- **Correction:** in both keys, after the line with `import { findCabin } from \"./cabins.js\";` in
  `places`:

  ```toml
      { file = "marram-cabins/src/pricing.ts", marker = "export function lowestNightCents(cabin: Cabin): number {", span = 6 },
      { file = "marram-cabins/src/cabins.ts", marker = "fromCents: lowestNightCents(cabin)," },
      { file = "marram-cabins/src/pricing.ts", marker = "const cabin = findCabin(stay.cabinId);" },
  ```

  The code of both cases is right.

## The questions file

All eight questions are real and the proposals fit. One sentence is wrong:

- **Where:** `docs/design/rule-case-questions-batch-14.md`, part 8.
- **What is wrong:** "The copied function in the case has seven lines". It has six. With correction 1
  the sentence is true and can stay.

## What was checked

- Every file of the 14 cases was read on both sides, with the rule's text.
- With the four corrections in place and the rules taken off the list locally, all 12 tests of
  `prove_rule_cases` pass. That change was not committed.
- `tsc` passes on both sides of the eight TypeScript cases with the versions of their `package.json`.
  Every version those files name exists on npm. `tarnside-tours` is plain JavaScript: it was read and
  not started.
- The Python apps load on both sides with their pinned versions, and `pyflakes` finds nothing.
- Import Linter 2.18 breaks the contract of `dovecote-vets` on the faulty side and keeps it on the
  other. `allowed_imports` is a real option of that version.
- The circles of `marram-cabins` were run in both loading orders. Only `cards-made-at-start` stops,
  when `pricing.ts` comes first.
- Not checked: no SQL was run against a database, no request was sent to Stripe, Resend or Supabase,
  and `database.types.ts` was compared with the migrations by reading and not with the output of the
  Supabase command. No model has read the cases.
