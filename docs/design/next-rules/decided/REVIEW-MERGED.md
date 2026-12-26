# Review of the rule texts on `brief/next-rules-written-in`

Reviewed at efa157f84 against 3fb076da5. No rule was changed. Every wording below is a proposal.

How it was checked: a script applied the drafts and all decided blocks to the old rule files and compared the
result with the branch. The merged texts, the 30 sampled rules and the six new rules were then read by hand.
Whatever is said about the server comes from reading its code. No model was run on the rules.

## The short answer

1. **No severity is lower than before without a decision.** Two merged places are lower (7 and 8 in MERGED.md) and
   3.70 and 3.134 decided both.
2. **Three merged places are higher than before with no decision that says so**: the cookie case and the sign-in form
   in SEC-CSRF-SERVER-RENDERED-FORMS-1, the two harmless cases in SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1 and
   `open(path).read()` in ARCH-RESOURCE-LIFECYCLE-1.
3. **ARCH-DEPENDENCY-VERSIONS-FIXED-1 would report healthy projects.** The AI reader never sees a lockfile and is told
   that its list of files is complete. This should be solved before the rule goes live.
4. **Two raised severities never reach the report**, because the server sets a fixed severity for cross-origin access
   and for silent failures.
5. **SEC-NO-SENSITIVE-DATA-IN-LOGS-1 contradicts itself in three places**: a card number is high in the new sentence
   and medium in the explanation.

## 1. The 21 merged places

| No. | Rule | Result |
| --- | --- | --- |
| 1 | ARCH-EXACT-DECIMALS-1 | Consistent. It goes against the reason of 3.20, see 1.4 |
| 2 | ARCH-STATUS-TRANSITION-1 | Right. Raised by 3.27 |
| 3 | ARCH-UTC-TIMESTAMPS-1 | Right. Raised by 3.59 |
| 4 | SEC-CSRF-SERVER-RENDERED-FORMS-1 | Raised without a decision, see 1.1 |
| 5 | SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1 | Raised without a decision, see 1.2 |
| 6 | ARCH-RESOURCE-LIFECYCLE-1 | Raised without a decision, see 1.3 |
| 7 | JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1 | Right. Lowered by 3.70. One thing is said twice, see 1.6 |
| 8 | JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1 | Right. Lowered by 3.134. One thing is said twice, see 1.6 |
| 9 | SUPABASE-REALTIME-PRESENCE-IDENTITY-1 | Right |
| 10 | SEC-NO-UNSAFE-HTML-SINK-1 | Right. The old sentence is no longer needed, see 1.6 |
| 11, 12 | ORCH-NEW-PATH-TESTS-1 | Right |
| 13 | ARCH-OUTBOUND-TIMEOUT-1 | Right. "at low" stands there twice, see 4 |
| 14 | UI-UTC-DATES-1 | Right |
| 15 | JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1 | Right |
| 16 | JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1 | "No fault" and "a low note" stand in one sentence, see 1.5 |
| 17 | JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1 | Right |
| 18, 19 | FIREBASE-APP-CHECK-1, FIREBASE-RULES-TESTS-1 | Right |
| 20 | UI-REACT-HOOKS-LINT-1 | Right |
| 21 | TESTING-FILES-FOUND-1 | Right |

### 1.1 SEC-CSRF-SERVER-RENDERED-FORMS-1

**What is wrong.** 3.28 speaks of the list of actions and not of the cookie. A form behind a SameSite=Lax cookie was
low and is now medium or high. A sign-in form without a token was low and may now be read as high, because the list
names "how a user signs in". Many healthy apps would get a high finding.

**Proposed wording.** "When that is the only protection and no GET handler changes data, it is low, because only a page on
a sibling subdomain can still send the request. A sign-in or sign-out form without protection is low too."

### 1.2 SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1

**What is wrong.** "Two cases are medium, because nothing can be read" gives a reason for low and not for medium. The
second case also stands close to the list of correct code, which accepts an open origin without credentials.

**Proposed wording.** "Two cases are low, because nothing can be read: ..." with the same two cases.

**The server overrules both.** `crates/server/src/ai_audit/severity_rules.rs` (rule R2) sets a finding whose rule id
holds the word CORS to exactly medium when its text speaks of CORS. It does so upwards and downwards. Neither the "high" of 3.29
nor the "low" above reaches the report until that code follows the rule's text. CASES.md doesn't name this.

### 1.3 ARCH-RESOURCE-LIFECYCLE-1

**What is wrong.** 3.58 decides about files that stay open. `open(path).read()` closes at once in the usual interpreter.
A reader could even choose high, because the sentence before it says "each request ... leaves ... an open file behind".

**Proposed wording.** "A file in Python that nothing refers to any more, such as `open(path).read()`, is a fault too but
always low, because the usual interpreter closes it at once."

### 1.4 ARCH-EXACT-DECIMALS-1

**What is wrong.** Nothing got lower. The merged sentence calls a float column high when the money is charged, paid, owed
or summed. The reason of 3.20 says that a float column alone isn't high. Only the owner can say which one is meant.

**Proposed wording, if the reason of 3.20 counts.** "It is high when amounts are compared or added as text or when a sum that
isn't rounded to the smallest unit is charged, paid out or compared with what was paid, and medium otherwise." This would
be lower than before for the column, so it needs a clear yes.

### 1.5 JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1

**What is wrong.** "The length of an expression is no fault and at most a low note" allows silence and a finding. The reason
of 3.68 says no fault.

**Proposed wording.** "The Angular style guide sets no limit, so the length of an expression is no fault."

JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1 has the same pattern ("no fault, at most a low note when ..."). It is an
old sentence. Proposed: "The strategy is a choice and an Eager component is no fault."

### 1.6 Said twice, no contradiction

- JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1: "A single request that ends by itself ... is no fault" and "A missing cleanup
  there is no fault". Proposed for the second place: "Ending an HttpClient request that saves data would abort the save."
- JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1: "Report nothing for values in state that only lives in memory" and "It is no
  fault." The second can go.
- SEC-NO-UNSAFE-HTML-SINK-1: "In code of the live app it is medium at least." The new sentence covers it. Leaving it in
  does no harm.

### 1.7 Nine sentences without the comma

**What is wrong.** "It is high when one of the writes concerns money, stock or access and medium otherwise" can be read
wrongly, because "and medium otherwise" seems to belong to the list.

**Proposed wording.** Two sentences need no comma and pass the house check: "It is high when one of the writes that belong
together concerns money, stock or access. Otherwise it is medium." The same form fits ARCH-EXTERNAL-EFFECT-RECORDED-1,
ARCH-MULTI-WRITE-ATOMIC-1, FIREBASE-RTDB-RULES-OPEN-1, PROC-MIGRATION-ROLE-GRANTS-1, PYTHON-NO-BARE-EXCEPT-1,
SQL-DB-NPLUSONE-1, TESTING-DETERMINISTIC-1, TESTING-MEANINGFUL-ASSERTION-1 and SEC-NO-WEAK-TOKEN-RANDOMNESS-1.

### 1.8 The eight rules that report nothing

**What is wrong.** For a rule of kind `decision` the server puts its own sentence in front of the text: report "a mix of the
ways with no reason for it" (`REPORT_SENTENCE` in `crates/server/src/choice_rules.rs`). The rule then says "Report nothing
by this rule." The reader gets both. In seven of the eight the sentence also stands in only some of the ways.

**Proposal.** Leave the server's sentence out for these eight. Until then this wording is clearer, in the first way of
each rule: "Report nothing by this rule, whichever way the code uses and also when it mixes them."

## 2. The changed limits

**Each limit follows from its text.** No changed rule has a highest severity below one that its text names or a lowest
severity above one.

| Rule | Change | Result |
| --- | --- | --- |
| ARCH-DB-CONNECTION-REUSE-1, ARCH-EXPAND-CONTRACT-1, PROC-MIGRATION-ROLE-GRANTS-1, ARCH-UTC-TIMESTAMPS-1 | `deviation_ceiling` high | Follows. The text says high |
| ARCH-OBSERVABILITY-SILENT-FAILURE-1 | highest low to medium | Follows, without effect yet, see 2.1 |
| FIREBASE-RULES-AUTH-ONLY-1 | highest high to critical | Follows (decision 4) |
| SUPABASE-AUTH-MFA-PRIVILEGED-1 | highest none to high | Follows (decision 10) |
| UI-SHARED-STATE-1 | highest low to medium | Follows (decision 14) |
| The six new rules | as in the drafts | Follow |

### 2.1 ARCH-OBSERVABILITY-SILENT-FAILURE-1

**What is wrong.** The server sets every rule whose id begins with ARCH-OBSERVABILITY to exactly low (D8 in
`severity_rules.rs`) and moves it to the appendix for information (`report_export/classification.rs`). CASES.md names the
first. Decision 12 has no effect until both change. The `qualifies` text still promises low, see 3.

### 2.2 PYTHON-FASTAPI-DI-SESSION-1 (the open case)

**What is wrong.** The text says high for a shared session. A departure row without a ceiling is cut to medium.

**What the test protects.** `req_w5_q3` in `crates/rules/src/lib.rs` keeps rules from inheriting the ceiling of a rule that
only sounds alike. Its reason here is "resource lifecycle, not DI posture". It doesn't say how grave a shared session is.
A ceiling that follows from the rule's own text is another thing, and four rules on this branch got one.

**Proposal.** Set `deviation_ceiling = "high"` and take the rule out of that list. Put this comment there:
"PYTHON-FASTAPI-DI-SESSION-1 has a ceiling from its own text (3.42: a shared session is high). It mirrors no other rule."
The test holds an earlier ruling, so the owner should confirm it.

**The more robust way, for later.** A place that follows a way marked `violates` is a fault and no departure from a
habit. If the server treated it so, no such rule would need a ceiling. That is a change to the engine.

### 2.3 Four more rules with the same cut

Counted over all 500 rules: the text names high, the highest severity allows it, the rule isn't a security rule, it has
several ways and no ceiling. Only the first was changed on this branch.

| Rule | What the text rates high | Proposal |
| --- | --- | --- |
| ARCH-FILTER-IN-DATABASE-1 | a wrong total decides what someone pays or is paid | `deviation_ceiling = "high"` |
| ARCH-DESTRUCTIVE-MIGRATION-1 | payments, orders, users, files or messages are lost | `deviation_ceiling = "high"` |
| ARCH-WEBHOOK-EVENT-DEDUP-1 | money, credit or goods go out twice | `deviation_ceiling = "high"` |
| ARCH-WORKFLOW-ONE-PATH-1 | a check on money, stock or access is passed by | `deviation_ceiling = "high"` |

A finding whose own words name lost data escapes the cut, so it doesn't hit every row.

## 3. The sample

**Word for word: yes, for all 156 existing rules and not only for 30.** Every decided block is in. Outside of them only the
changes exist that MERGED.md or DECISIONS.md name. The six new rules are exactly their draft plus the decisions.

Sampled by hand for `qualifies`: AI-APP-NO-BROWSER-PROVIDER-CALLS-1, AI-APP-TOOLS-ASK-FIRST-1, ARCH-FETCH-THEN-AUTHORIZE-1,
ARCH-MIDDLEWARE-FIRST-1, ARCH-NO-LEAKY-ERROR-DETAILS-1, ARCH-NO-TEST-BRANCH-1, ARCH-RESPONSE-FIELD-PROJECTION-1,
ARCH-SERVER-AUTHZ-1, CICD-NO-SECRET-LOGGING-1, CICD-PIN-THIRD-PARTY-ACTIONS-1, FIREBASE-RTDB-RULES-OPEN-1,
FIREBASE-RULES-AUTH-ONLY-1, FIREBASE-RULES-OPEN-1, FIREBASE-RULES-OWNERSHIP-1, FIREBASE-STORAGE-RULES-OPEN-1,
JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1, JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1, PYTHON-DJANGO-CSRF-AUTH-1,
PYTHON-FASTAPI-PYDANTIC-MODELS-1, SEC-NO-COMMAND-INJECTION-1, SEC-NO-QUERY-GRAMMAR-INJECTION-1, SEC-NO-SECRET-FILE-1,
SEC-NO-SENSITIVE-DATA-IN-LOGS-1, SEC-NO-UNSAFE-DESERIALIZATION-1, SEC-SIGNIN-RETURN-ADDRESS-EXACT-1,
SUPABASE-AUTH-MFA-PRIVILEGED-1, SUPABASE-RLS-ENABLED-1, SUPABASE-RLS-PERMISSIVE-TRUE-1, SUPABASE-RLS-VIEW-INVOKER-1 and
UI-AUTH-TOKEN-STORAGE-1. A search for severity words went over `qualifies` of all changed rules. JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1
and PYTHON-DJANGO-CSRF-AUTH-1 have no `qualifies`. Where a rule isn't named below, its text still fits.

### 3.1 SEC-NO-SENSITIVE-DATA-IN-LOGS-1

**What is wrong.** 3.32 rates a full card number, the number of an identity document and health data as high. Three older sentences
still say otherwise:

| Place | Now | Proposed |
| --- | --- | --- |
| `qualifies` | "A secret is high, a sensitive personal value medium." | "A secret is high, and so are a full card or account number, the number of an identity document and health data. Any other sensitive personal value is medium." |
| directive, near the end | "A secret is the graver case, because it can be used right away." | take it out |
| `why` of the decision | "... nobody can sign in with it alone, so it counts as medium." | "... can break privacy law and can't be changed like a password, so it counts as high too." |

The second one reaches the AI reader and speaks against the new sentence.

### 3.2 Firebase rules

**What is wrong.** `qualifies` describes the severity of the pattern check. The review of the code now goes higher, and only
FIREBASE-RULES-OPEN-1 says so, for writes. For the client the two then seem to disagree.

| Rule | Proposed sentence, behind the description of the check |
| --- | --- |
| FIREBASE-RTDB-RULES-OPEN-1 | "The review of the code raises an open write on a node that gives rights and an open read of private data to critical." |
| FIREBASE-RULES-AUTH-ONLY-1 | "The review of the code raises a write on a collection that gives rights to critical." |
| FIREBASE-RULES-OPEN-1 | "The review of the code raises an open read of private data to critical." |
| FIREBASE-STORAGE-RULES-OPEN-1 | "The review of the code raises an open read of private files to critical." |

It should also be checked which severity wins when the check and the review report the same line.

### 3.3 Other `qualifies` texts that no longer fit

| Rule | Now | Proposed |
| --- | --- | --- |
| ARCH-OBSERVABILITY-SILENT-FAILURE-1 | "Its findings are capped at Low severity and kept out of the report's action tiers ..." | Take the sentence out together with the change of the server (2.1). Until then it is true |
| ARCH-API-VERSIONING-1 | "Worth a note is only that endpoints ... in different ways. That is a matter of habit and no fault." | "The one finding, at low, is that endpoints of the same published API carry their version in different ways." |
| ARCH-CURSOR-PAGINATION-1 | "Worth a note is only that lists of the same kind ... That is a matter of habit and no fault." | "Nothing is reported by this rule." |
| JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1 | "Worth a note is only that new components ..." | "Nothing is reported by this rule." |
| PROC-FEATURE-FLAGS-1 | "Only features that hide the same kind of unfinished work in different ways ... are worth a remark." | "Nothing is reported by this rule." |
| ARCH-STATUS-TRANSITION-1 | "a copy of a status that another system decides" is no fault | "a copy of a status that another system decides, unless a late older event can overwrite a newer status" |

### 3.4 SUPABASE-RLS-PERMISSIVE-TRUE-1 leaves a severity open

**What is wrong.** "... and high or medium otherwise" leaves the choice to the reader without saying how to make it. A search
for such pairs found no other in the 500 rules. It is an old sentence.

**Proposed wording.** "It is critical when visitors can read or change rows that are plainly private. Otherwise it is high when
they can change rows and medium when they can only read them."

## 4. The length limits

**What they are for.** The whole list of rules goes with every part of a repository, and a part is about 240,000 bytes of code.
The limits keep a rule from growing unnoticed. They aren't a limit of a model or of a file: a rule that is over
is still sent whole. They were set close to the size the texts had at the time, so nearly any new sentence breaks them.

| Test | Limit | Before | Now | Over |
| --- | --- | --- | --- | --- |
| ARCH-OUTBOUND-TIMEOUT-1 alone | 2,800 | 2,762 | 2,945 | 145 |
| ARCH-INSTANCE-STATE-1 alone | 2,800 | 2,758 | 2,868 | 68 |
| The three write rules | 8,100 | 8,087 | 8,535 | 435 |
| The eleven rules (Next.js) | 27,500 | 27,469 | 29,032 | 1,532 |

"Now" is measured with the tests themselves: these four fail and the other six length tests pass. "Before" subtracts what
each text grew by.

**What raising them costs per inspection.** The three smaller tests count characters that the eleven already hold, so the
sum is 1,532 characters or roughly 380 tokens for each part. For a Next.js app the whole list has 183 rules and 495,832
characters, so that is about 0.3 percent of the list. The list is written once per part and read again from the cache at each
further turn.

The list as a whole matters far more than these limits. At about 124,000 tokens it is twice as long as the code of a full part
(about 60,000 tokens). Over all 500 rules the default texts grew from about 671,000 to 708,000 bytes on this branch, the six new rules
included. That is 5.5 percent and no test looks at it. A limit on the whole list would guard the real cost.

**Proposal.** Raise the limits to 3,000 for one rule, 8,600 for the three and 29,100 for the eleven. The growth is the decided severity
sentences, which is the very thing that was missing. Cutting alone isn't enough: all proposals below save
707 characters and the eleven are 1,532 over.

**Sentences that say something twice.** Each keeps the meaning. Three of them are held word for word by the tests in
`agent_finder/run/tests`, marked with (t), so the test would have to follow.

| Rule | Now | Proposed | Saves |
| --- | --- | --- | --- |
| ARCH-OUTBOUND-TIMEOUT-1 | "A payment, an email or another service answers in seconds, so a default of minutes doesn't help a person who waits." (t) | take it out: it gives a reason and no instruction | 116 |
| ARCH-OUTBOUND-TIMEOUT-1 | "... for the whole app too, at low." (t) | "... for the whole app too." The severity follows two sentences later | 8 |
| ARCH-OUTBOUND-TIMEOUT-1 | "a background job or a build on a library with a default of minutes;" (t) | take it out: the fault already asks for a person who waits | 68 |
| ARCH-INSTANCE-STATE-1 | "...: an app on one server isn't broken because it could have two." (t) | take it out: "no fault is asserted" says it | 61 |
| ARCH-INSTANCE-STATE-1 | "in a variable of the module that" | "in a module variable that" | 7 |
| ARCH-DB-CONNECTION-REUSE-1 | "It is high when a route or a message handler opens ... and medium when only a job or a route for administrators does." | "It is medium when only a job or a route for administrators does this, and high otherwise." | 123 |
| ARCH-EXTERNAL-EFFECT-RECORDED-1 | "..., such as a charge, a refund, an order, a shipment or a booking and medium otherwise." | "It is high when the lost effect costs money or somebody waits for it. Otherwise it is medium." | 66 |
| ARCH-OPTIONAL-SERVICE-FAILURE-1 | "It is medium when an action fails, is shown as failed after it was saved or a whole page stays empty, and low when only a part of a page does." | "It is low when only a part of a page stays empty, and medium otherwise." | 71 |
| ARCH-MULTI-WRITE-ATOMIC-1 | "..., and its write stays when the others are rolled back" | take it out: "runs outside it" says it | 53 |
| ARCH-ATOMIC-UPDATE-1 | "...: two requests read the same value, both pass the check and both write" | take it out: it explains the fault that the sentence names | 70 |
| ARCH-STATUS-TRANSITION-1 | "(only a handler that copies the status out of the event, so that ... is a fault; reading ... closes it)" | "(a handler that lets a late older event overwrite a newer status is a fault; reading the current state from the provider closes it)" | 64 |

With these cuts ARCH-OUTBOUND-TIMEOUT-1 and ARCH-INSTANCE-STATE-1 fit into 2,800 again, the second one with nothing to spare. The two sums
still don't fit.

## 5. The six new rules, read as the AI reader

| Rule | Would I know what to report? |
| --- | --- |
| ARCH-DEPENDENCY-VERSIONS-FIXED-1 | Yes from the text, but I would be wrong, see 5.1 |
| ARCH-MESSAGE-RECIPIENT-FIXED-1 | Mostly. One contradiction about invitations, see 5.2 |
| AI-APP-ANSWER-FITS-APP-DATA-1 | Mostly. It is the hardest of the six, see 5.3 |
| AI-APP-ONE-EMBEDDING-MODEL-1 | Yes, with one gap, see 5.4 |
| SQL-NO-DEMO-DATA-IN-MIGRATIONS-1 | Yes, with two small gaps, see 5.5 |
| SEC-SECRET-COMPARED-SAFELY-1 | Yes, with one gap, see 5.6 |

### 5.1 ARCH-DEPENDENCY-VERSIONS-FIXED-1

**What is wrong.** The first form reports a `package.json` with no lockfile beside it. The inspection takes lockfiles out before
the AI reads anything (`NOISE_FILES` in `crates/server/src/onboard/files.rs`: `package-lock.json`, `yarn.lock`,
`pnpm-lock.yaml`, `poetry.lock` and others). They aren't in the list of files either, and the brief says that this list
"lists every file of the whole repository" (`agent_finder/brief_text.rs`). `uv.lock` isn't read either. So a healthy project looks as if it had
no lockfile and gets a medium finding. The fourth form can't be judged for the same reason, because it compares lockfiles.
The README of the drafts expects "not determined" here, but nothing tells the reader that a lockfile was taken out.

**Proposal.** Best: the server adds the names of the lockfiles it left out to the list of files, with the remark "not shown". The
rule then works for the first form as written. Two lockfiles that disagree would still be "not determined". Until then the rule should stay off, or
the text needs this sentence: "Lockfiles are left out of what you are shown. When a manifest has ranges and you see no
lockfile, the answer is "not determined" and no fault is asserted."

**Its test case doesn't show this** if the case is run without the step that takes the files out. The case with a lockfile beside the manifest
should run through the whole inspection.

**Two smaller points.**
- "An import that names at least the major version" is correct. A script address such as
  `https://cdn.jsdelivr.net/npm/chart.js@4` isn't an import. Proposed: "an import or a script address that names at least the
  major version".
- The place isn't named. Proposed: "The finding stands at the manifest, at the import or at the build step that passes the lockfile by."

### 5.2 ARCH-MESSAGE-RECIPIENT-FIXED-1

**What is wrong.** A message with the app's own text to a typed address is correct. An invitation is only correct "when the server
counts and limits how many they send". Most invitations are the app's own text to a typed address, so both
sentences apply and disagree.

**Proposed wording.** "an invitation with the sender's own words or a newsletter by a signed-in person, when the server counts and
limits how many they send". In the sentence on "not determined": "for such an invitation or a newsletter".

**A second point.** The severity isn't clear when the request sets only the subject and the app writes the body. The text says high.
If that is meant, nothing has to change.

### 5.3 AI-APP-ANSWER-FITS-APP-DATA-1

**What is wrong.** When code checks neither the form nor the content of an answer, the fault fits here and in
ARCH-BOUNDARY-VALIDATION-1. "An answer whose form nobody checks belongs to ARCH-BOUNDARY-VALIDATION-1" could mean that nothing is reported
here. Then the smaller fault would hide the bigger one.

**Proposed wording.** "The missing check of the form belongs to ARCH-BOUNDARY-VALIDATION-1, and the missing comparison is
reported here as well."

**The place isn't named.** Proposed: "The finding stands where the value is saved or used, and it names the data to compare with."
This also makes the reader prove that the app holds such data, which is the most likely source of a wrong report.

### 5.4 AI-APP-ONE-EMBEDDING-MODEL-1

**What is wrong.** A large repository is read in parts. The code that fills the index and the code that searches it can lie in two parts. The
text doesn't say what to answer when one side isn't there.

**Proposed wording.** "When only one of the two sides is in the code you see, when the names come from settings whose values the
code doesn't show or for the question whether old passages were embedded again after a change of the model, the answer is
"not determined" and no fault is asserted. The finding stands where the question is embedded and names both models."

### 5.5 SQL-NO-DEMO-DATA-IN-MIGRATIONS-1

- **Severity.** The code often doesn't show who sees the content. Proposed: "When the code doesn't show who sees it, it is low."
- **Place.** All migrations are one problem, but at which file? Proposed: "The finding stands at the first such migration by path and
  names the tables."

### 5.6 SEC-SECRET-COMPARED-SAFELY-1

**What is wrong.** A password that is compared with `===` against a stored readable password fits the fault and would be low. The real fault is
the readable password, and it is grave. A search of all
rule texts found none that has this fault as its subject.

**Proposed wording.** "A user's password that is stored in readable form and compared with `===` isn't this fault. Report it
as a problem of its own, at high." If the library should cover it, it needs a rule of its own.

## What was not checked

- How a real model judges the new texts. That needs the test cases that CASES.md lists as missing.
- The truth of the sentences about other products, such as default time limits.
- The full test suites, as asked. Only the ten tests that measure the length were run.
