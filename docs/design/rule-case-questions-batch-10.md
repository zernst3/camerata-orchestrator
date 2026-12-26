# Questions from the rule cases: batch 10

Written with the cases of batch 10 on 2026-12-26: Python tests and type hints, Express, NestJS and
Next.js. No rule was changed and no model has read a case. Each part names the rule, the sentence, why it
is a question and what I would propose.

The three that matter most:

1. `PYTHON-TESTING-PARAMETRIZE-1` has no case. Its text calls the only thing it could report no fault.
2. "At most a remark is due" allows silence too, so a proof of two more rules can fail on a right answer.
3. The engine can take a finding off a rule about habits, whatever the AI wrote.

## Rules

### 1. PYTHON-TESTING-PARAMETRIZE-1: no case

- "Separate test functions check just as well and are not a fault." and "At most a remark is due for a
  long row of copied tests that differ only in a value."

**Why:** three things together.

- The brief asks for a fault by the rule's own words. This text says that copied tests are none, and
  separate tests are one of the rule's accepted ways (`copy-pasted-test-functions`).
- "At most" means that saying nothing is right as well, so a miss would prove nothing.
- The free check allows 8 lines of a file to go between `fault` and `right`. Joining a long row of copied
  tests takes away more: six tests of two lines are 12 lines without the blank ones. A row that fits
  under the limit is "a few copied tests", which the text calls correct.

**Proposal:** treat the rule as one that only describes a habit and needs no proof by a planted fault. It
could be proven by the opposite: code with copied tests, where nothing may be reported. The command has no
such case today. The rule stays in `without-case.txt`.

### 2. PYTHON-TESTING-UNIT-LAYOUT-1 and PYTHON-TYPE-HINTS-1: "At most a remark is due"

- Layout: "Nothing is reported for the place of a test file alone. At most a remark is due when a project
  documents one place for its tests and new files don't follow it."
- Type hints: "At most a remark is due where a hint plainly contradicts the code, such as `-> User` on a
  function that returns `None` when nothing is found".

**Why:** each names one thing that may be reported, and a model that stays silent there breaks no
sentence. The proof counts silence as a miss.

**Proposal:** "A remark is due, at low severity, when ..." in both.

**In the cases:** each plants exactly the thing its text names. No severity is set, because the text names
none. The rules' own limit is low.

### 3. PYTHON-TESTING-UNIT-LAYOUT-1: "new files"

- "when a project documents one place for its tests and new files don't follow it"

**Why:** an inspection sees one state of the code and not which file is new.

**Proposal:** "and some files don't follow it".

**In the case:** two test files stand in the documented folder and one stands in the package.

### 4. Rules that name no severity

- `PYTHON-TESTING-MOCK-BOUNDARIES-1`, `JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1` and
  `JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1` name no severity in the text. The first and the third have the
  limit medium in a field.

**Why:** for Express, a forgotten wrapper on version 4 can end the process for everyone, and a catch that
only logs leaves one caller waiting. The text doesn't say that the first is worse.

**Proposal for Express:** "It is high when the rejection can end the process and medium when only the
caller waits." Then the rule can have a pair.

**In the cases:** one case each, with no severity.

### 5. JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1: no severity for an ordinary unchecked value

- "It is also a fault, and a high one, to save the whole body to a record that has fields the caller must
  not set".

**Why:** the only severity in the text. It is the same gap as in `ARCH-BOUNDARY-VALIDATION-1`
(`rule-case-questions-server.md`, part 5).

**Proposal:** the same words in both rules for all other values, such as "medium otherwise".

**In the case:** the whole body, high. In a normal inspection this place belongs to
`ARCH-BOUNDARY-VALIDATION-1`. Here the rule is proven alone, so it is reported under this one.

### 6. JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1: only critical is named

- "It is critical when private data can be read or changed, or an administrator's work can be done,
  without a login."

**Why:** the text also calls a route a fault that "costs money for each call", and names no severity for
it. The field `min_severity` says medium.

**Proposal:** "and high when each call costs money". Then the rule can have a pair.

**In the case:** one case, private data without a login, at least critical.

### 7. JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1: a header that is set for the files only

- "The fault is such an app where one of these two is set nowhere in the repository:
  `X-Content-Type-Options: nosniff` for its pages and uploaded files, or a limit on framing".

**Why:** when the route for uploaded files sets `nosniff` and the pages don't have it, the header is set
somewhere, but not for the pages. "Nowhere" and "for its pages and uploaded files" then point in two
directions.

**Proposal:** say that this is correct, or that it is low.

**In the cases:** the pair avoids it. The mild case sets the header nowhere and opens uploaded files at
the storage service, which the text calls correct. So only the pages are left.

### 8. JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1: a check in the layout and one in the proxy

- "When `proxy.ts` is the only check for a page that reads private data on request, Next.js advises a
  second one near the data: report that as low."

**Why:** with a check in the layout as well, the proxy isn't the only one, and the page is still without
its own. The text doesn't say whether that is low or correct.

**Proposal:** "When `proxy.ts`, with or without a check in a layout, is the only check".

**In the cases:** the mild one has no check in its layout. That is why the two differ in two files.

## The test tool

1. **An accepted way takes a finding off its rule.** `follows_accepted_way` in
   `crates/server/src/ai_audit/agent_finder/run.rs` moves a finding off a choice rule when the AI also
   listed the place under one of the accepted ways. In `PYTHON-TYPE-HINTS-1` the function with the wrong
   hint does carry hints, so an AI may list it under `annotate-and-check`, and the finding would then
   leave the rule. In `PYTHON-TESTING-UNIT-LAYOUT-1` the finding stays only while two thirds of the places
   follow another way. I read this in the code. No run has shown it. Proposal: look at the first real
   results of these two with this in mind before the rule's text is blamed.
2. **A fix that moves a file can't be shown.** Both sides must hold the same files, so `right` of the
   layout case changes the sentence that documents the place. The remediation supports it ("Tests that run
   need not move."), but the usual fix would be to move the file.
3. **A pair shares one `right`.** In three pairs the fix of the milder case also takes over the lines
   that made the difference: `papers-from-storage` (the app sends the papers itself, with the header),
   `language-on-the-start-page` (the contact data are there, with no cache) and `checked-in-the-proxy` (the
   layout has a check as well). Each `right` is correct code. It is only not the smallest fix.

## Defaults I chose

- `JAVASCRIPT-NEXT-DUAL-API-1` is in the file `javascript-next-dual-api-helpers-1.toml` and not in one
  named after the id, as the brief says. Nothing needs to change for the cases.
- `JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1`: the fault belongs to `ARCH-CACHE-SCOPE-1` where that rule
  is in the list. Proven alone, it is reported here. The language of a visitor stands for an answer
  that depends on the user and is not private.
- Several apps read their database through tables that are not in the repository. The brief limits the
  number of files, and no case depends on the missing tables.
- The TypeScript apps were type checked against the versions in their `package.json` files, and the
  Python tests of the cases were run. The apps have no lock files, like those of the older cases.
