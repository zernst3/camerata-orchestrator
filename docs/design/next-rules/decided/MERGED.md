# Two severity sentences in one rule

COMPARED-3.md gives a severity sentence to 21 entries (20 rules, because one rule has two entries) whose
text already had one of its own. This file lists each with the old sentence, the decided sentence and what
stands in the rule now. The order of work was: where both can't contradict, both stay. Otherwise they
became one sentence that never rates a fault lower than either, unless a decision says so.

**Please look at four of them.** In 4, 5 and 6 the old text said "low at most" and the decided sentence
says medium or high, so the fault is now rated higher than before. In 1 "high at least" became "high".

## Merged into one

**1. ARCH-EXACT-DECIMALS-1** (3.20, in two options). LOOK

- Old: "A column that holds money that is charged, paid, owed or summed in such a type is high at least."
- Decided: "It is high when amounts are compared or added as text or when a sum that isn't rounded to the
  smallest unit is charged, paid out or compared with what was paid, and medium otherwise."
- Now: "It is high when a column keeps money that is charged, paid, owed or summed as a floating-point number,
  when amounts are compared or added as text or when a sum that isn't rounded to the smallest unit is charged,
  paid out or compared with what was paid, and medium otherwise."
- The reason for 3.20 says that a float column alone isn't high. The old sentence says it is when the money is
  charged, paid, owed or summed. The higher of the two stays, as ordered. If 3.20 was meant to lower it, take
  the first clause out.

**2. ARCH-STATUS-TRANSITION-1** (3.27).

- Old, inside the list of correct code: "only a handler that copies the status out of the event, so that an
  older event which arrives late can overwrite a newer status, is a fault, at low"
- Decided: "It is high when the status moves money, goods or access, also when an older event can overwrite a
  newer status there, and medium otherwise. A status that only shows something and is copied out of an older
  event is low."
- Now: the decided sentences, and ", at low" is gone from the bracket.
- Raised where such a copy moves money, goods or access. That is what 3.27 decided.

**3. ARCH-UTC-TIMESTAMPS-1** (3.59).

- Old: "It is low when it goes wrong only on a server that isn't set to UTC."
- Decided: "It is high when money, access or a deadline depends on the time, and medium otherwise."
- Now: the decided sentence alone. A fault that shows only on a server outside UTC is medium or high.

**4. SEC-CSRF-SERVER-RENDERED-FORMS-1** (3.28). LOOK

- Old: "When that is the only protection and no GET handler changes data, it is a low finding at most: a page
  on a sibling subdomain can still send the request." ("That" is a session cookie with SameSite=Strict or
  SameSite=Lax.) "A sign-in or sign-out form without protection is low at most too."
- Decided: "It is high when the request moves money, deletes data, gives rights or changes an account or how a
  user signs in, and medium otherwise."
- Now: the decided sentence, and at the old place: "When that is the only protection, the fault stays, because
  a page on a sibling subdomain can still send the request. A sign-in or sign-out form without protection is a
  fault too."
- Many apps have a Lax cookie and nothing else. They get medium or high now in place of low.

**5. SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1** (3.29). LOOK

- Old: "Two cases are low at most, because nothing can be read: a literal `*` header sent together with
  credentials, which browsers refuse, and an API that uses only bearer tokens from a header and no cookies."
- Decided: "It is high when a page of another site can read data of a signed-in user, change something in their
  name or read private data of an API that only its network protects, and medium otherwise."
- Now: the decided sentence, and "Two cases are medium, because nothing can be read:" with the same two cases.
- The two cases are harmless today, so low may be the better answer. That needs a decision.

**6. ARCH-RESOURCE-LIFECYCLE-1** (3.58). LOOK

- Old: "A file in Python that nothing refers to any more, such as `open(path).read()`, is low at most, because
  the usual interpreter closes it at once."
- Decided: "It is high when each request or message leaves a process, a connection or an open file behind on
  its ordinary path, and medium otherwise."
- Now: the decided sentence, and "A file in Python that nothing refers to any more, such as
  `open(path).read()`, is a fault too and medium, although the usual interpreter closes it at once."
- `open(path).read()` is common in scripts, so this will be reported more loudly than it deserves.

**7. JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1** (3.70).

- Old: "A missing cleanup there is low at most, and none at all for a request that saves data, because ending it
  aborts the save."
- Decided: "A stream that goes on is medium when its effects show or add up, and low otherwise. A single
  request that ends by itself, such as one of HttpClient, is no fault."
- Now: the decided sentences, and "A missing cleanup there is no fault, and for a request that saves data ending
  it would abort the save."
- Lowered from "low at most" to no fault, because 3.70 decided exactly this.

**8. JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1** (3.134).

- Old, about values in state that only lives in memory: "It is at most a low note and no fault."
- Decided: "Report it as medium when the code uses the value after the restore as if it were still what it was,
  such as `.getTime()` on a date or `.get()` on a Map, and as low otherwise. Report nothing for values in state
  that only lives in memory."
- Now: the decided sentences, and at the old place "It is no fault."
- Lowered from a low note to nothing, because 3.134 decided exactly this.

## Both sentences stay

| Rule | Old sentence that stays | Decided sentence beside it |
| --- | --- | --- |
| 9. SUPABASE-REALTIME-PRESENCE-IDENTITY-1 (3.15) | "... a session also holds the tokens with which others can act as that user, which is the worst case and high." | "It is high for a token or another secret, an email address, a phone number, a home address, a date of birth and a health or payment detail, and medium for any other personal field. A whole object counts by its gravest field." |
| 10. SEC-NO-UNSAFE-HTML-SINK-1 (3.31) | "In code of the live app it is medium at least." | "It is high when a value that another person, another system or a model wrote or that a link can carry, such as a query parameter or the part of the address behind `#`, gets into the page, and medium when only what the person typed in the same visit does." |
| 11. ORCH-NEW-PATH-TESTS-1 (3.39) | "All such prompts of the app are one problem at medium, and part of the one problem of a project without any tests." (from the draft) | "It is medium." |
| 12. ORCH-NEW-PATH-TESTS-1 (3.123) | the same | "The finding stands at the function without a test, and for a project without any tests at its manifest, such as `package.json` or `pyproject.toml`." |
| 13. ARCH-OUTBOUND-TIMEOUT-1 (3.57) | "Plain `fetch` in many places with no shared client is one problem for the whole app too, at low." | "A call with no limit is medium when a person waits for it or other work in a queue stands behind it, and low in any other job. A limit of several minutes while a person waits is low." |
| 14. UI-UTC-DATES-1 (3.63) | "The same kind of time formatted differently on several screens is low severity and only a matter of upkeep." | "These three faults are medium." It stands before the old sentence, so "three" means the faults above it. |
| 15. JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1 (3.67) | "A left out value that in practice stays the same while the page is open, such as a router, a translation function or a client object, is low severity." | "Any other left out value is medium." It stands behind the old sentence. |
| 16. JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1 (3.68) | "... the length of an expression is no fault and at most a low note when a file departs from what the rest of the app does." | "It is medium." It stands behind the fault, before that sentence. |
| 17. JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1 (3.73) | "Any other single check of the family that is off is low severity." | "That is medium." It stands behind the two checks that it means. |
| 18. FIREBASE-APP-CHECK-1 (3.120) | "It is always low, because App Check is a layer on top of sign in and security rules and doesn't replace them." | "The finding stands at the place where the client starts Firebase." |
| 19. FIREBASE-RULES-TESTS-1 (3.121) | "It is always low, because untested rules can still be right." | "The finding stands at the rules file, and at the first one by path when there are several." |
| 20. UI-REACT-HOOKS-LINT-1 (3.124) | "The fault, at low severity, is a React project whose setup turns on neither, or that has no linter at all: ..." | "The finding stands at the lint configuration, or at `package.json` when there is none." |
| 21. TESTING-FILES-FOUND-1 (3.126) | "It is medium when the file is the only test for sign-in, rights, payment or another main action and low otherwise." | "The finding stands at the setting or the test command that leaves the file out, and at the test file when neither does." |

## Also changed by the same rule of work

- **ARCH-API-VERSIONING-1** (3.130, in five options) had "Worth a note is only that endpoints of the same
  published API carry their version in different ways." The decided sentence takes its place: "Report it as low,
  once for the API, when endpoints of the same published API carry their version in different ways and nothing
  says that the API is moving from one to the other. Report nothing else by this rule."
- **Rules that report nothing** (decision 15) had a sentence that allows a note. It contradicts "Report nothing by
  this rule." and is out: ARCH-CURSOR-PAGINATION-1, ARCH-MONOLITH-FIRST-1, JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1,
  PYTHON-TESTING-PARAMETRIZE-1, JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1 and
  JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1. For ARCH-MONOLITH-FIRST-1 no block names the sentence.
- **Another place than "before 'These are correct'"**, because the sentence begins with "It" and would mean the
  wrong thing there: 3.10, 3.13, 3.37, 3.39, 3.54, 3.56, 3.62, 3.63, 3.67, 3.73 and 3.123. Each stands directly
  behind the fault that it rates.
- **One comma less than decided in nine texts.** The house check for commas in lists
  (`crates/rules/tests/no_serial_comma_client_facing.rs`) reads "money, stock or access, and medium otherwise" as
  a list. The check stays as it is, and the comma before that "and" is out. The words are the decided ones:
  ARCH-EXTERNAL-EFFECT-RECORDED-1, ARCH-MULTI-WRITE-ATOMIC-1, FIREBASE-RTDB-RULES-OPEN-1,
  PROC-MIGRATION-ROLE-GRANTS-1, PYTHON-NO-BARE-EXCEPT-1, SQL-DB-NPLUSONE-1, TESTING-DETERMINISTIC-1,
  TESTING-MEANINGFUL-ASSERTION-1 and SEC-NO-WEAK-TOKEN-RANDOMNESS-1.
