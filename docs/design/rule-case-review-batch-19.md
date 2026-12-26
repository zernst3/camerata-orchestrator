# Review of the rule cases of batch 19

Read on `origin/claude/rule-cases-19`, with the text of each rule beside its cases. 18 cases of 12
rules: **16 are right, 2 need a correction.** All rule IDs begin with `JAVASCRIPT-`, and all paths begin
with `crates/cli/tests/fixtures/prove-rule/cases/`.

## To correct

### 1. `ASYNC-REJECTION-HANDLED-1/keeping-a-new-entry`: the fault doesn't carry the severity high

**Where:** `JAVASCRIPT-ASYNC-REJECTION-HANDLED-1/keeping-a-new-entry/fault/bramblefield-plots/src/PlotDiary.tsx`,
lines 78 to 85, and `lowest_severity = "high"` in the case's `key.toml`.

**What is wrong:** the rule says "It is high when the call writes data (a save, a payment, a delete, an
upload) **and the user could believe that it worked**, and medium otherwise." In a browser, with the
save answered by 500, the text is still in the field, no entry appears in the list and the button says
"Save" again. After a save that worked, the field is empty and the entry is at the top. So the page
looks as it did before the click, and a reader who rates this medium has the second half of the
sentence on their side. The key would count that as wrong.

**Correction:** let the form empty itself in both outcomes, so that a failed save looks like a finished
one. In the `fault` of this case only:

```diff
     try {
       const entry = await saveEntry({ id: draftId, crop, text: text.trim() });
       setEntries((shown) => [entry, ...shown]);
-      setDraftId(crypto.randomUUID());
-      setText("");
     } finally {
+      setDraftId(crypto.randomUUID());
+      setText("");
       setSaving(false);
     }
```

`setDraftId` has to move too. Otherwise the next entry has the id of the failed one, and `api.ts` says
that an entry sent twice is kept once.

In `key.toml` the note becomes: "Saving a new entry has a finally and no catch. When it fails, the form
is emptied as after a save that worked, and nobody is told that the entry isn't kept." Markers, spans
and severities stay, and so do `right` and the case `reading-older-pages`.

**Tried:** it passes the type check and builds. In the browser the field is empty after the failed save,
with no message. By the count of `prove_rule_cases.rs`, one line of the file is gone in `right` (at most
8), and the two faults of the pair differ in 4 lines (at most 10).

### 2. `TYPESCRIPT-NO-FLOATING-PROMISES-1`: a second real fault in both twins

**Where:** `JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1/fault/hedgerow-veg-boxes/src/server.ts` and the
same file in `right`, line 185.

**What is wrong:** the callback of `app.listen` ignores its argument. The Express documentation says: "In
Express 5, the `app.listen` method will invoke the user-provided callback function (if provided) when
the server receives an error event. In Express 4, such errors would be thrown. This change shifts
error-handling responsibility to the callback function in Express 5."
(<https://expressjs.com/en/guide/migrating-5.html#applisten>). With the port in use, the server of `right`
printed "Veg boxes listen on port 18080" and ended with exit code 0. It is a failure that is lost,
which is close to what this rule is about, so a reader may report it on the corrected side.

**Correction,** in `fault` and in `right`:

```diff
-const server = app.listen(settings.PORT, () => {
+const server = app.listen(settings.PORT, (error) => {
+  if (error) {
+    throw error;
+  }
   console.info(`Veg boxes listen on port ${settings.PORT}`);
 });
```

The key stays as it is. **Tried:** it passes the type check, and with the port in use the server ends with
`EADDRINUSE` and exit code 1.

## Right

- `ASYNC-REJECTION-HANDLED-1/reading-older-pages`: in the browser the failed request leaves no message; medium, because nothing is written.
- `CONST-DEFAULT-1`: four `let` that never change among many `const`; every other `let` gets a second value or its first one later.
- `TESTING-INTEGRATION-LOCATION-1`: a mix of the same kind of test, and low is what the text says.
- `TESTING-MOCK-AT-BOUNDARIES-1`: the same own module is replaced in one file and real in the next; the replaced values equal the real fees.
- `TESTING-NO-DISABLED-TESTS-1/pipeline-refuses-it`: with `CI=true` Playwright refuses the file, so low.
- `TESTING-NO-DISABLED-TESTS-1/pipeline-stays-green`: with `CI=true` Playwright runs one of the ten tests and refuses nothing, so medium.
- `TESTING-UNIT-COLOCATION-1`: unit tests of one module in two places; the tests that ask the app are integration tests.
- `TYPESCRIPT-NO-EXPLICIT-ANY-1/answer-looked-at-first`: the schema has checked the value, so low.
- `TYPESCRIPT-NO-EXPLICIT-ANY-1/answer-not-looked-at`: a value from outside with no check, so medium.
- `TYPESCRIPT-NO-NON-NULL-ASSERTION-1`: an old link gives an empty page in `fault` and a message in `right`; both look-alikes are named in the text.
- `TYPESCRIPT-STRICT-MODE-1/missing-values-not-reported`: medium follows from the contrast with "low" and from `max_severity`.
- `TYPESCRIPT-STRICT-MODE-1/one-smaller-check`: low by the text.
- `VUE-SCOPED-STYLES-1/class-name-of-one-component`: no other component uses the four names, so low.
- `VUE-SCOPED-STYLES-1/class-name-of-two-components`: in the browser the heading of the summary turns red and into capitals, so medium.
- `VUE-STORE-PINIA-SHARED-STATE-1/court-choice`: after a member's visit, a guest's page had the member's court and time; not private, so high.
- `VUE-STORE-PINIA-SHARED-STATE-1/member-details`: after a member's visit, a guest's page had the member's name and email; critical by the text.

## The questions file

Every question is a real one, and the proposals are right. Nothing to correct.

## What was run

- The versions each `package.json` names exist and were installed. Every TypeScript side passed its type
  check; of the Nuxt app, all four sides were built and one `right` was type checked.
- The tests of the lockers and the boats passed. Those of the pottery ran against a real Postgres 16, with
  a small stand-in for the container library, since there is no Docker here: all passed, also with a
  container that takes six seconds to start.
- The servers ran against Postgres or a stand-in for the outside service, the browser apps in Chromium,
  and the command line tool with a small list.
- The Playwright checks have no library site to run against. Only which tests run was looked at.
- The tests of `prove_rule_cases.rs` were not run with the two corrections; the line counts above come from
  a copy of its counting function. No model was called.
