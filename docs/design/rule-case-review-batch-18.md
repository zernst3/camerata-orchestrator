# Review of the cases of batch 18 (Angular and Vue)

Read on `origin/claude/rule-cases-18` at `e60e5663c`: 12 rules, 16 cases. **14 cases are right, 2 need a
correction.** Both belong to `JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1`, and one change of the shared code
corrects both.

How it was checked: every file was read beside its rule. All Angular cases compile with `ngc` and
strict templates, all Vue cases with `vue-tsc`, in the versions of their `package.json`, which all
exist. Every rule ran in a browser with a made-up server, `fault` and `right`, only the milder case of
`JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1` was read and compiled but not run.

## Cases that need a correction

Paths are below `crates/cli/tests/fixtures/prove-rule/cases/JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1/`, in
`old-mill-rounds/src/`.

### 1. `after-the-answer`: a wrong result can be shown, and the key accepts only low

- **Where:** `after-the-answer/fault/old-mill-rounds/src/StopForm.vue`, lines 27 and 28
  (`await saveStop(draft.value);`, then `Object.assign(props.stop, draft.value);`), and
  `after-the-answer/key.toml`, the comment and `highest_severity = "low"`.
- **What is wrong:** the fields stay usable while the save runs, only the two buttons are switched off.
  What is typed in that time goes into the parent's object although it was never sent. Tried in the
  browser: 9 loaves saved, 30 typed during the save. The request holds 9, the form closes, and the list
  shows "30 loaves" and the sum 35 instead of 14. In `right` the list shows 9.
- **Why:** the rule says "The other two are low unless a wrong result can be shown." Here one can be
  shown, so a finder that sees it rates the case rightly above low and is counted as wrong. The
  comment in the key, "so the list never shows anything wrong", isn't true.
- **Correction:** switch the fields off during the save, in the `StopForm.vue` of all four folders
  (`after-the-answer` and `before-the-answer`, `fault` and `right`), so that the pair stays alike. Put
  everything between the message and the two buttons, from the label "Street" to the paragraph with the
  places, into

  ```html
  <fieldset :disabled="saving">
    ...
  </fieldset>
  ```

  and add to the styles

  ```css
  fieldset {
    border: 0;
    display: grid;
    gap: 0.75rem;
    padding: 0;
  }
  ```

  The key can then stay as it is, and its comment is true.

### 2. `after-the-answer` and `before-the-answer`: the corrected twin loses a saved change

- **Where:** `right/old-mill-rounds/src/RoundPage.vue`, line 66 (the button "Change"), together with
  `right/old-mill-rounds/src/StopForm.vue`, `emit('saved', saved);`. The same in both cases.
- **What is wrong:** "Change" on another stop stays usable while a save runs. It gives the form a new
  `:key`, so Vue removes the old form, and a removed component emits nothing any more. The save goes
  through, `replace` never runs, and the list keeps the old value. Tried in the browser: 9 loaves saved,
  another stop opened during the save. `right` still shows 2 loaves, both `fault` twins show 9.
- **Why:** this is a second real fault, and it stands in the twin that must have none.
  `ARCH-CACHE-REFRESH-1`: "The fault is a save (create, change or delete) after which the copy on the
  screen stays as it was, because nothing refreshes it." The remediation of the tested rule also says:
  "confirm that the parent shows the right value each time".
- **Correction:** one form at a time, in the `RoundPage.vue` of all four folders:

  ```html
  <button type="button" :disabled="editing !== null" @click="editing = stop">
    Change
  </button>
  ```

Both corrections were tried together on a copy. In all four twins the sum is then right in the two
situations above, and the planted faults behave as their keys say: after a refused save and Cancel,
`before-the-answer/fault` shows 9 loaves and the three others 2. `vue-tsc` reports nothing, every marker
of the keys still fits, and all 12 tests of `prove_rule_cases.rs` pass with the whole batch.

## Cases that are right

- `JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1/same-condition`: right.
- `JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1/group-too-large`: right.
- `JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1/clock-by-the-minute`: right.
- `JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1/clock-with-seconds`: right.
- `JAVASCRIPT-ANGULAR-REACTIVE-FORMS-1`: right. Angular 22.3.4 still warns about the field.
- `JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1`: right.
- `JAVASCRIPT-ANGULAR-SMART-PRESENTATIONAL-PATTERN-1`: right.
- `JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1`: right.
- `JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1`: right. Three visits give three notices in `fault`, one in
  `right`. `form.markAsDirty()` after a failed save looks like a change that OnPush misses, but the
  button comes back: Angular's own directives on the form watch that state.
- `JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1/same-question`: right.
- `JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1/one-parameter-short`: right.
- `JAVASCRIPT-VUE-COMPOSITION-SCRIPT-SETUP-1`: right.
- `JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1`: right. Five letters in the note sort the members five times in
  `fault` and never in `right`.
- `JAVASCRIPT-VUE-NO-DIRECT-DOM-1`: right. Editing the remark during the save does switch the button on
  again.

## The questions file

All 11 points are real, and the proposals fit the texts of the rules and the code of the tests. Nothing
to correct.
