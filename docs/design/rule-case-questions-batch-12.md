# Questions from the cases of batch 12

Status: open questions for the owner, written with batch 12 on 2026-12-26. No rule was changed. Each
part names the rule, the sentence, why it is a question and what I would propose. All twelve rules of
the batch have a case.

## Rules

### 1. Three rules name no severity in their text

- ARCH-INSTANCE-STATE-1 has only the fields `min_severity = "medium"` and `max_severity = "high"`.
- ARCH-MIDDLEWARE-FIRST-1 has only `max_severity = "medium"`.
- ARCH-NO-BLOCKING-IN-ASYNC-1 has only `max_severity = "medium"`.

**Why:** the AI reads no sentence that tells a serious case from a harmless one, so its rating is a
guess inside the limits, and no pair can be written.

**Proposal:**

- ARCH-INSTANCE-STATE-1: "It is high when people can't sign in, a limit or a lock doesn't hold or a
  file is lost, and medium otherwise."
- ARCH-MIDDLEWARE-FIRST-1: "It is medium when the missing step protects something, such as a rate
  limit at a sign-in, and low otherwise."
- ARCH-NO-BLOCKING-IN-ASYNC-1: "It is medium when the call can take longer than about a second or
  grows with the data, and low otherwise."

**In the cases:** one case for each, with no severity in the key.

### 2. ARCH-MAIN-PATH-COMPLETE-1: a side path is outside the rule and has a severity

- `qualifies`: "Applies to the main paths of an app: signing up, signing in, resetting a password,
  paying, creating, changing and deleting."
- Directive: "medium when there is a way around it and low for a side path."

**Why:** by the first sentence a dead link on a side path is no matter of this rule. By the second it is
a problem of low severity. The directive also counts "all placeholder links of one menu or footer".

**Proposal:** add to `qualifies`: "A broken step on a side path counts too and is low."

**In the cases:** `directions-page` follows the directive. The link to the directions on the page after a
paid booking is dead, and low is the highest severity.

### 3. ARCH-LOAD-IN-STEPS-1: what a step is

- "medium when a main page waits through three or more steps or for something slow by nature and low
  otherwise."

**Why:** the text doesn't say whether the first request of the page is a step. With two requests one
after the other the page waits for two answers, but only one of them waits for another.

**Proposal:** "three or more requests one after the other".

**In the cases:** I counted requests that run one after the other, the first one included. Two are low
(`boats-after-the-tides`), three are medium (`duties-after-the-boats`).

### 4. ARCH-OBSERVABILITY-SILENT-FAILURE-1 and ARCH-MAIN-PATH-COMPLETE-1: a lost save

- ARCH-OBSERVABILITY-SILENT-FAILURE-1: a broad catch around a save "that goes on as if it had worked",
  with findings "capped at Low severity".
- ARCH-MAIN-PATH-COMPLETE-1: high "when customers [...] lose what they entered while the app says that
  it worked". It hands over "an ignored failure to ARCH-FAILED-CALL-HANDLED-1", and that rule leaves a
  caught and dropped error to ARCH-OBSERVABILITY-SILENT-FAILURE-1.

**Why:** a customer's lost save with a "saved" on the screen is high under one rule and low under the
other, depending on whether nothing was sent or the error was dropped. The owner only skims low.

**Proposal:** one sentence in ARCH-MAIN-PATH-COMPLETE-1 that says where a caught and dropped failure of
a customer's save belongs, or a higher limit in ARCH-OBSERVABILITY-SILENT-FAILURE-1 for a save, a
payment or a deletion that counts as done.

**In the case:** no customer waits. It is a night run that takes over price lists, so the two rules
don't meet.

### 5. Four rules are low at most

ARCH-OBSERVABILITY-CORRELATION-ID-1, ARCH-OBSERVABILITY-LOG-CONSISTENCY-1 and
ARCH-OBSERVABILITY-SILENT-FAILURE-1 say in `qualifies` that their findings are capped at Low.
ARCH-OBSERVABILITY-LOG-LEVELS-1 says "it is low".

**Why:** the engine lowers every rating to that limit before the tool compares, so a rating that is too
severe can't fail here. Only the AI's own rating, which the tool prints beside it, shows one.

**Proposal:** none for the rules. When somebody wants to know what the AI itself thinks, read
`ai_severity` of the kept results.

**In the cases:** `highest_severity = "low"` for the first three, and low as the lowest and the highest
one for ARCH-OBSERVABILITY-LOG-LEVELS-1, whose directive names it.

## The test tool

Nothing to report. One note: `an_inspection_of_the_case_selects_its_rule` takes about a minute, since
it scans every case one after the other. With the cases of all batches it will take several minutes.
It could scan a few cases at the same time.

## Defaults I chose

- In the pairs of ARCH-MAIN-PATH-COMPLETE-1 and ARCH-MISSING-VALUE-1 the same kind of fault stands once
  on the important path and once on the unimportant one of the same file, and `right` has both in
  order. So the fix of each case is the smallest one. In the pair of ARCH-MESSAGE-BOTH-ENDS-1 both
  faults stand in the same route.
- The brief asks for the lowest severity on the serious case and the highest one on the mild case.
  In the pairs I set only these two, also where the text names exactly one severity.
- The look-alike of ARCH-LOAD-IN-STEPS-1 is a request that needs a value from the answer before it, in
  a dialog that opens on demand. A look-alike on the page itself would have added a step to the chain.
- The TypeScript and JavaScript apps were type checked against the versions in their manifests, in both
  forms, and the Python apps were linted. The corrected form of each app was run, against a test
  database or in a browser with a made-up API. For the Lambda function of ARCH-INSTANCE-STATE-1 that
  was first the plain source and not the built bundle, which didn't start. Since the review the bundle
  is built and run too.

## After the review

The review (`rule-case-review-batch-12.md`) found no wrong key and a second fault in 15 of the 17 cases.
I checked each point against the code and the rule and ran the corrected apps. All points hold, and all
are corrected in both forms. I disagree with none.

My own second reading found four more places, corrected in both forms too:

- **ARCH-LOAD-IN-STEPS-1 and ARCH-MAIN-PATH-COMPLETE-1 (all four cases):** both are React apps whose
  `package.json` names no linter. UI-REACT-HOOKS-LINT-1: "The fault, at low severity, is a React
  project whose setup turns on neither, or that has no linter at all". They now have Biome with the two
  checks, which find nothing in the code. **Cases of other batches with a React app and no linter hold
  the same second fault**, also ones that were there before the batches, such as `acme-boat-club-web`.
- **ARCH-LOAD-IN-STEPS-1 (both cases):** nothing said that the start page of the club is behind the
  sign-in, so UI-PUBLIC-PAGES-IN-HTML-1 could be read into it. The comment above the page says it now.
- **ARCH-OBSERVABILITY-LOG-LEVELS-1:** a toy could be taken out of the library while another request lends
  it, the same gap as the one in the limit of four toys. The condition is gone: a toy that is out can be
  retired and is still given back. The line about a lost database connection writes only the message.
- **ARCH-NO-SURPRISE-MUTATION-1 (both cases):** the statement looks up the name of whoever paid, and the
  code didn't say what happens when somebody moves out. A comment says it now.
