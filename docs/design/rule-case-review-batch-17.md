# Second reading of the rule cases, batch 17

Read on `origin/claude/rule-cases-17` at `5e232801f`: 12 rules, 14 cases. Nine cases are right and five
need a correction. Every planted fault is a fault by its rule's words, at the place the key names, and
every corrected side follows the remediation. What is wrong are second faults that stand in both sides.
None of them touches a key, a marker or a severity.

Paths below are inside `crates/cli/tests/fixtures/prove-rule/cases/`. Each correction goes into `fault`
and `right` alike. With all of them made on a copy, both sides still compile, and the free tests pass
except the one that compares the shrinking list, which no batch commits.

## Right

- `UI-UTC-DATES-1`
- `JAVASCRIPT-REACT-EFFECT-CLEANUP-1`
- `JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1`
- `JAVASCRIPT-REACT-RULES-OF-HOOKS-1` (run in Chromium: the fault side throws "Rendered more hooks than
  during the previous render", the right side shows the plan)
- `JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1/number-and-time` (run in Node)
- `JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1/sale-on-its-way` (run in Node: the sale stays marked as
  waiting). The text gives low its own reason, which a request doesn't have, so medium at least is right.
- `JAVASCRIPT-REDUX-NO-STATE-MUTATION-1` (run in Node)
- `JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1` (run in Node, with a reload)
- `JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1`

## Needs a correction

### JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1

File `gallowglass-playhouse/src/app/season-page.ts`.

**1. The curtain time is shown on the viewer's clock.** Line 65 in `fault`, 66 in `right`:
`{{ show.curtainAt | date: "EEEE d MMMM, HH:mm" : "Europe/London" }}`.

- **Why:** Angular's date pipe takes no zone by name. Its documentation says of `timezone`: "A timezone
  offset (such as `'+0430'`)". A name can't be parsed, and `timezoneToOffset` then falls back to the
  local zone without an error. Run with 22.3.4 and the clock of New York, 19:30 in London is shown as
  14:30, the same as with no zone at all. `UI-UTC-DATES-1` allows a time of a place only when it is
  "shown on the clock of that place".
- **Correction:** format it with `Intl.DateTimeFormat`, which knows the names.
  - Take `DatePipe` out of the import in line 1 and out of `imports` of `EveningCard`.
  - Beside the other constants:

    ```ts
    const CURTAIN = new Intl.DateTimeFormat("en-GB", {
      dateStyle: "full",
      timeStyle: "short",
      timeZone: "Europe/London",
    });
    ```

  - In `EveningCard`:
    `protected readonly curtain = computed(() => CURTAIN.format(new Date(this.evening().curtainAt)));`
  - In the template, `{{ curtain() }}` in place of the old expression. Leave the paragraph on three
    lines. On one line the look-alike comes too close to the planted place, and
    `the_look_alike_is_clear_of_the_planted_place` fails.

**2. The answer for one evening is shown under another.** Lines 164 and 165 in `fault`, 167 and 168 in
`right`: `next: () => this.state.set("done"),` and `error: () => this.state.set("failed"),`.

- **Why:** when somebody reserves evening A and chooses evening B before the answer is there, the
  `linkedSignal` goes back to "open" and A's answer then sets it to "done". Under the title of B the box
  says "Your seats wait at the box office". Tried with the signals of 22.3.4. `UI-STALE-RESPONSE-1`
  names this: a request with a value that changes ("the selected record") that "puts whichever answer
  arrives into the same place on the screen".
- **Correction:** in `reserve()`, keep the evening and compare it:

  ```ts
  const evening = this.evening();
  const body: Reservation = { eveningId: evening.id, seats: this.count() };
  this.http.post("/api/reservations", body).subscribe({
    next: () => evening === this.evening() && this.state.set("done"),
    error: () => evening === this.evening() && this.state.set("failed"),
  });
  ```

### JAVASCRIPT-ANGULAR-LAZY-LOADING-ROUTES-1

**1. The time of a visit is shown on the viewer's clock.** `stillwater-physio/src/main.ts`, line 31 in
`fault`, 29 in `right`: `{{ visit.startsAt | date: "HH:mm" : "Europe/Dublin" }}`.

- **Why:** the same as above. The name of the zone is ignored without an error. It also stands inside the
  page that the key calls a correct look-alike.
- **Correction:** take out the import of `DatePipe` and the line `imports: [DatePipe],`. Add

  ```ts
  const CLOCK = new Intl.DateTimeFormat("en-IE", { timeStyle: "short", timeZone: "Europe/Dublin" });
  ```

  and in `TodayPage`

  ```ts
  protected timeOf(visit: Visit): string {
    return CLOCK.format(new Date(visit.startsAt));
  }
  ```

  and write `{{ timeOf(visit) }}` in the template.

**2. Two pages state something false while they load and after a failed load.**

- `stillwater-physio/src/calendar/calendar-page.ts`, line 50: `<li>Closed</li>`. The list of slots is
  empty then, so all six days say "Closed", also below "The week could not be loaded".
  **Correction:** `<li>{{ slots.hasValue() ? "Closed" : "Not known yet" }}</li>`.
- `stillwater-physio/src/billing/billing-page.ts`, line 22: the page says that €0.00 is still to come
  in, for the same reason.
  **Correction:** put the paragraph into `@if (invoices.hasValue()) { … }` and take
  `defaultValue: []` (lines 74 to 76) out of the resource, because with a default `hasValue()` is true
  while it loads.

This is mild, and no rule of the batch names it. It is a real mistake all the same.

### JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1

**A repair that is added while the bag is handed in is lost.** `cordwainer-repairs/src/app/counter.ts`,
line 70 in both sides: `this.inside.set([]);`.

- **Why:** `handIn()` sends the lines of the moment and empties the bag after the answer. The rows stay
  usable meanwhile, so a line put in between is neither sent nor kept, and the page says that the ticket
  was made. `ARCH-MAIN-PATH-COMPLETE-1` calls a step a fault that "loses what the person entered". It
  counts most in `right`, where the rows and the panel share one bag. Found by reading, not by running.
- **Correction:** take out only what was sent.

  ```ts
  const sent = this.inside();
  const lines = sent.map(({ repair, pairs, note }) => ({
  ```

  and, in place of line 70,
  `this.inside.update((lines) => lines.filter((line) => !sent.includes(line)));`

### JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1, `way-to-sign-in` and `week-turned`

**The lint command can't run.** `ledgebrook-climbing/package.json`, line 9, in both sides of both cases:
`"lint": "eslint ."`.

- **Why:** neither ESLint nor the plugin is among the dependencies, although the code turns
  `react-hooks/exhaustive-deps` off for one line. A project whose setup turns on neither check for hooks
  is a fault of its own in `UI-REACT-HOOKS-LINT-1`.
- **Correction:** add `"eslint": "10.17.0"` and `"eslint-plugin-react-hooks": "7.1.1"` to
  `devDependencies`. The two fit together by the plugin's `peerDependencies`.

The code and the keys of both cases are right. Low is the text's own word for a router. A week that
changes with a click has no part in that reason, and the model is shown "at most medium" with the rule,
so medium for the other case is not stricter than the text.

## The questions file

All seven questions are real, and the proposals fit. None needs a correction.
