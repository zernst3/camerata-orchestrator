# Questions from the rule cases, batch 17

Twelve rules: dates, React, Redux and Angular. All twelve have a case and two of them a pair, and an
inspection selects all twelve by itself. This file holds what came up while writing them and the
defaults that were taken. No rule was changed. No model has read a case yet.

The three that matter most:

1. `JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1` and `JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1` say of their own
   finding that it is no fault. A model that reports nothing there has read the text well too.
2. `JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1` gives low to its mild side and nothing to its serious one.
3. `JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1` tells the model low for one situation, and the medium of the
   other stands only in a field.

## The rules

### JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1: a note, and only for components that are new

- **Sentences:** "This is a habit and not a fault, because both styles work. Worth a note is only that new
  components for the same kind of work are written now as functions and now as classes. The files often
  don't show which component is new. Then the answer is "not determined"."
- **Why:** the text allows one finding and calls it no fault. It gives no severity. An inspection reads
  files and not their history, so "new" can be seen only where the code says it.
- **Proposal:** name the severity ("a low note"), or give the rule `deviation_ceiling = "low"` as
  `JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1` has. `default = false` stands in the file, and an inspection
  selects the rule all the same. If it was meant to be off, `opt_in_only` is the field that does it.
- **In the case:** the head of the file lists what each release added, and the three cards of one release
  are two functions and a class. The key expects no severity.

### JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1: one reducer by hand, or an app that is moving

- **Sentences:** "At most a low note is due when an app that otherwise uses Toolkit has a single reducer
  written by hand with action constants and a switch." and, among the things that are never reported, "an
  app that is moving from one style to the other and has both".
- **Why:** the last old reducer of an app that has nearly moved looks the same as a single one that was
  written by hand. Code doesn't show which it is.
- **Proposal:** "one reducer by hand is a note, two or more are an app that is moving".
- **In the case:** one reducer with one action beside two slices and an RTK Query API. The key expects low
  at most. The reducer is that small because the two sides may differ in eight lines.

### JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1: nothing says how severe a request is

- **Sentence:** "Reading the clock or making a random id in a reducer breaks the same rule and is low,
  because it only shows when actions are run again."
- **Why:** the reason given for low doesn't hold for a request, a write to storage or a dispatch, so those
  are above low. How far above isn't said, and the rule has no `max_severity`.
- **Proposal:** "Every other effect is medium", and `max_severity = "medium"` as its neighbour
  `JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1` has.
- **In the cases:** a pair. The mild one is low, the serious one accepts medium and above.

### JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1: the medium stands only in a field

- **Sentence:** "A left out value that in practice stays the same while the page is open, such as a
  router, a translation function or a client object, is low severity."
- **Why:** the text names low and no severity for a value that does change. That one follows from
  `max_severity = "medium"` and the comment beside it.
- **Proposal:** add "Any other left out value is medium."
- **In the cases:** a pair, a router (low) and the chosen week (medium).
- **Also open:** ESLint reports both planted lines with `react-hooks/exhaustive-deps`, and the one of
  `JAVASCRIPT-REACT-RULES-OF-HOOKS-1` with `react-hooks/rules-of-hooks`. `prove-rule` leaves the automatic
  checks out, so this doesn't touch the proof.

### JAVASCRIPT-ANGULAR-LAZY-LOADING-ROUTES-1: low or medium, with no line between them

- **Sentence:** "Worth a low or medium note is only a large feature that is bundled while comparable
  features of the same app load on demand."
- **Why:** two severities and nothing in the code that tells them apart, so there is no pair. "Large" has
  no measure either.
- **Proposal:** "medium when the feature brings a library of its own that no other first page needs, low
  otherwise".
- **In the case:** one case, low to medium. The bundled page is the longest and the only one that imports a
  chart library, so its size can be seen in the code.

### UI-UTC-DATES-1: two severities that belong to two different things

- **Sentence:** "The same kind of time formatted differently on several screens is low severity and only a
  matter of upkeep."
- **Why:** low is for another situation than the three marked faults, and the option "Each screen formats
  times itself" calls that situation legitimate. The marked faults have no severity in the text, only the
  field `max_severity = "medium"`. The same fault can't be shown mild and serious.
- **Proposal:** "The three faults are medium", and leave the low sentence out or move it to the option.
- **In the case:** one case, a plain date that is moved by a day, with no severity in the key.

### JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1: a low note that is no fault

- **Sentence:** "A Date or another such value in state that stays in memory is a habit that the Redux guide
  advises against. It is at most a low note and no fault."
- **Why:** it names a severity for something that isn't a fault. A mild case would expect a finding that
  the text doesn't ask for, and as a look-alike it would fail a model that writes the allowed note.
- **Proposal:** "It is no fault and isn't reported."
- **In the case:** one case and no Date in memory anywhere. The look-alike is a Set that a transform turns
  into a list and back.

### The five others

`JAVASCRIPT-REACT-RULES-OF-HOOKS-1`, `JAVASCRIPT-REDUX-NO-STATE-MUTATION-1`,
`JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1` and `JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1`
have a clear fault and no severity in the text for it, so their keys expect none.
`JAVASCRIPT-REACT-EFFECT-CLEANUP-1` says medium only in its fields (`min_severity` and `max_severity`).
Its key expects medium, which those limits enforce anyway, so it proves nothing about the model's rating.

## How the cases were checked

- Both sides of every case compile against the versions in their `package.json`, the Angular ones with
  strict templates. The two JavaScript ones were read by the same compiler without type checks.
- The Redux cases were run in Node with a made-up server. The changed trip leaves the store with the old
  state object, the saved Date comes back as a text and `getTime` fails, and the sale that the reducer
  sends stays marked as waiting. The fixed sides do none of this.
- After the second reading, the Angular and React cases were run in Chromium with a made-up server, both
  sides, before and after the corrections. `JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1` was compiled and linted
  and not run.

## After the second reading

The review is `docs/design/rule-case-review-batch-17.md` on `claude/rule-cases-16`. Each of its points was
checked against the code, the rule and the library, and all of them are right. Every correction stands in
`fault` and `right` alike. No marker, severity or planted fault changed.

### Where the correction differs from the review

- **`JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1`:** the two packages alone don't make `npm run lint` work. ESLint
  10 stops with "couldn't find an eslint.config.* file", and `typescript-eslint` 8.77.0 takes TypeScript
  below 6.1 only. Both cases now have an `eslint.config.mjs`, `typescript-eslint` and TypeScript 6.0.3
  in place of 7.1.2. The fixed sides lint without a word, the fault sides with one warning, the planted line.
- **`JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1`:** "Take out" is switched off as well while the bag is
  handed in. A line taken out in that time was sent all the same.
- **`JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1`:** the comparison stands in a method of its own,
  because the answer now also loads the season again (below).

### Second faults that the review didn't name

- **`JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1`:** after a reservation the card kept the old seats, "Seats
  left" where "Last seats" was right (`ARCH-CACHE-REFRESH-1`). The season is loaded again now, and the
  seats with it. The note in the key also says now what the planted fault does in a browser: the
  requests never stop, and the seats never show.
- **`UI-UTC-DATES-1`:** the form kept its values when the page went to another patient that was already
  loaded, so a date typed for a cat stood on the page of a dog. It has a `key` now. What was typed while a
  save ran was emptied unsaved, so the fields are off in that time.
- **`JAVASCRIPT-REACT-RULES-OF-HOOKS-1`:** the note to the neighbour was emptied the same way. The field is
  off while it is sent.
- **`JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1`:** a card that broke for one hive stayed broken for the next
  one, and the litres typed for one hive stood on the other. The cards have the hive as their `key`.
- **`JAVASCRIPT-REACT-EFFECT-CLEANUP-1`:** the board said "Nothing to cook" before the first list had come,
  also without a connection. It says "Waiting for the tickets" now.

### Left as it is

- **No linter in the other React projects:** `UI-REACT-HOOKS-LINT-1` calls a React project without any linter
  a fault of low severity. That is true of every React case in this batch except the pair above. It is an
  automatic check, which `prove-rule` leaves out, and a linter in the case of
  `JAVASCRIPT-REACT-RULES-OF-HOOKS-1` would report the planted line. Proposal: decide it once for all
  batches.
