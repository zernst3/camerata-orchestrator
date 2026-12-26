# Open points before the decided texts go in

**State: not written in.** The task that the owner gave the drafting session says "no change below `crates/`" and
"push to `claude/next-rules` only". Only the owner can lift that, in that session. The question was asked there
and isn't answered yet. The branch `claude/next-rules-in` therefore doesn't exist.

What follows comes from a trial in a scratch copy that wasn't committed. The six new rules, the 33 drafted changes,
`COMPARED.md` and `COMPARED-3.md` were tried one after the other. No tests were run on the result.

## A text that doesn't fit

- 1.02, `ARCH-SERVER-ENFORCED-RULES-1`: the first old text ends in "(this is the fault)". The label in the rule
  doesn't have these words, so they look like a note of the export. Proposal: leave them out of the old and the
  new text.

## Texts that stand in several options of one rule

The brief asks to stop when an old text isn't found exactly once. In these rules it stands in several options.
Proposal: change all of them.

- `AI-APP-ONE-EMBEDDING-MODEL-1`: 2 options
- `ARCH-DEPENDENCY-VERSIONS-FIXED-1`: 2 options
- `SEC-SECRET-COMPARED-SAFELY-1`: 2 options
- `SQL-NO-DEMO-DATA-IN-MIGRATIONS-1`: 2 options
- `ORCH-NEW-PATH-TESTS-1`: 3 options
- `ORCH-NEW-PATH-TESTS-1`: 4 options
- `ARCH-BOUNDARY-VALIDATION-1`: 2 options
- `ARCH-NO-TEST-BRANCH-1`: 2 options
- `CICD-PRIVILEGED-DEPLOY-GATE-1`: 3 options
- `JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1`: 2 options
- `SQL-DB-INDEX-1`: 3 options
- `SQL-DB-INDEX-2`: 2 options
- `JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1`: 2 options
- `ARCH-HOT-READ-CACHE-1`: 4 options
- `ARCH-STRUCTURED-ERRORS-1`: 2 options
- `ARCH-API-DTOS-1`: 3 options
- `ORCH-CONFORMANCE-1`: 3 options

## Rules that already say something about severity

73 texts go into rules that were exported only with their scope. In 21 of them the directive already has a
sentence with a severity. Each needs one sentence made of the two, or a check that both can stand:

- `SUPABASE-REALTIME-PRESENCE-IDENTITY-1`: "The user object of Supabase Auth holds the email address and phone number, and a session also holds the tokens with which others can act as that user, which is the worst case and high."
- `ARCH-EXACT-DECIMALS-1`: "A column that holds money that is charged, paid, owed or summed in such a type is high at least."
- `ARCH-STATUS-TRANSITION-1`: "a copy of a status that another system decides, such as a subscription status taken from the payment provider's verified event or its API (only a handler that copies the status out of the event, so that an older event which arrives late can overwrite a newer status, is a fault, at low;"
- `SEC-CSRF-SERVER-RENDERED-FORMS-1`: "When that is the only protection and no GET handler changes data, it is a low finding at most: a page on a sibling subdomain can still send the request." "A sign-in or sign-out form without protection is low at most too."
- `SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1`: "Two cases are low at most, because nothing can be read: a literal `*` header sent together with credentials, which browsers refuse, and an API that uses only bearer tokens from a header and no cookies."
- `SEC-NO-UNSAFE-HTML-SINK-1`: "In code of the live app it is medium at least."
- `ORCH-NEW-PATH-TESTS-1`: "All such prompts of the app are one problem at medium, and part of the one problem of a project without any tests."
- `ARCH-OUTBOUND-TIMEOUT-1`: "Plain `fetch` in many places with no shared client is one problem for the whole app too, at low."
- `ARCH-RESOURCE-LIFECYCLE-1`: "A file in Python that nothing refers to any more, such as `open(path).read()`, is low at most, because the usual interpreter closes it at once."
- `ARCH-UTC-TIMESTAMPS-1`: "It is low when it goes wrong only on a server that isn't set to UTC."
- `UI-UTC-DATES-1`: "The same kind of time formatted differently on several screens is low severity and only a matter of upkeep."
- `JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1`: "A left out value that in practice stays the same while the page is open, such as a router, a translation function or a client object, is low severity."
- `JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1`: "The Angular style guide sets no limit, so the length of an expression is no fault and at most a low note when a file departs from what the rest of the app does. One thing is a fault in every style: a template expression that sends a request or changes data while the page is drawn."
- `JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1`: "A missing cleanup there is low at most, and none at all for a request that saves data, because ending it aborts the save."
- `JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1`: "Any other single check of the family that is off is low severity."
- `FIREBASE-APP-CHECK-1`: "It is always low, because App Check is a layer on top of sign in and security rules and doesn't replace them."
- `FIREBASE-RULES-TESTS-1`: "It is always low, because untested rules can still be right."
- `ORCH-NEW-PATH-TESTS-1`: "All such prompts of the app are one problem at medium, and part of the one problem of a project without any tests."
- `UI-REACT-HOOKS-LINT-1`: "The fault, at low severity, is a React project whose setup turns on neither, or that has no linter at all: a wrong hook call or an old value then reaches users without any warning."
- `TESTING-FILES-FOUND-1`: "It is medium when the file is the only test for sign-in, rights, payment or another main action and low otherwise."
- `JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1`: "It is at most a low note and no fault."

## Not looked at yet

Whether the engine reports nothing for the eight style rules, the answers 9, 11, 12, 14 and 15 of `DECISIONS.md`,
the limits, the lock with its lists and the cases of the single rule tests.
