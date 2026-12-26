# Questions from the cases of batch 18 (Angular and Vue)

Every one of the 12 rules has a case. No rule was changed. Each point says what the cases do now and
what the writer would propose.

## Rule texts

1. **`JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1`** and
   **`JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1`**: "medium when a user meets the error and low
   otherwise". The text doesn't say what "otherwise" looks like in code. The mild cases take a fault
   that is there and never shows: a class set by hand to the same value as its binding, and a plain
   field that a clock on the same screen draws a quarter of a second later. Both pairs were run in a
   browser and behave as their keys say. A reader may still call the mild ones medium, because the text
   gives no example. Proposal: one example of the low situation in each text.
2. **`JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1`**: "The other two are low unless a wrong result can be
   shown." It names no severity for the wrong result. The serious case expects at least medium, since
   the text only says that it isn't low any more. Proposal: "low, and medium when a wrong result can be
   shown". The first form, "can make a feature fail", names no severity either.
3. **`JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1`**, **`JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1`** and
   **`JAVASCRIPT-VUE-NO-DIRECT-DOM-1`** name no severity for their fault, only a limit of medium outside
   the text. Their cases expect none, so a rating of low passes as well as medium. Proposal: say when
   each is low and when it is medium.
4. **`JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1`** names a severity only for a single HttpClient request
   ("at most low") and has no limit for the real fault, so the case expects none. Proposal: a severity
   for a stream that goes on, for example medium when its effects show or add up.
5. The same rule makes a missing cleanup of a request that reads "low at most", so an ordinary
   `http.get().subscribe()` in a component may or may not be a row. The case avoids it: its one read
   ends with the page. The other Angular cases hold such reads, which matters only when that rule is
   selected beside theirs. Proposal: say that a single read is no fault.
6. **`JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1`**: "a new component declared in an NgModule". Whether
   a component is new can't be seen in one state of the code. The case takes the only declared component
   among standalone ones. Proposal: leave out "new".
7. **`JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1`** has two faults, and one case covers one of them. It is
   the first, the costly method, because the title and the default option are about it. A computed
   property that changes something has no case. With equal severities it can't be a second one: two cases
   of a rule must expect different severities.

## The tool

8. `prove_rule_cases.rs` doesn't count `.vue` as code (`CODE`). A Vue case therefore needs two to four
   `.ts` files, or one of 150 lines, beside its components, and nothing checks the size of the `.vue`
   files. The four Vue cases hold a small `main.ts` and a file for the requests, as a real app does.
   Proposal: add `vue` to the list, then count these cases again.
9. `JAVASCRIPT-VUE-COMPOSITION-SCRIPT-SETUP-1` has six code files instead of at most four, about 240
   lines together. Its fault is one component that differs from the rest, and that needs a rest: three
   components in the usual style.
10. `JAVASCRIPT-ANGULAR-REACTIVE-FORMS-1`, `JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1` and
    `JAVASCRIPT-VUE-COMPOSITION-SCRIPT-SETUP-1` have `default = false` and no default option. The brief
    leaves out rules that wait for a choice of the project, but an inspection selects these three by
    itself, as `an_inspection_of_the_case_selects_its_rule` shows, so they have cases. Their directive is
    then only the title (`default_directive`), and the sentence with the low note stands in the options.
    Whether the finder reports it without a chosen option is worth a look at the first real run.

## Choices in the cases

11. `JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1`: both cases must have the same fixed code, and they
    differ in one line, the clock. The fixed code has the clock of the serious case, so the mild case
    differs from it in the clock as well as in the fault.

## After the second reading

The second reader found two mistakes, and both were real. They are corrected as proposed, in all four
twins of `JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1`: the fields are locked during a save, and only one form
is open at a time.

12. A second look at every case found small faults in eight more, in both twins of each. None belongs
    to the rule that its case tests. They are corrected on both sides:
    - `JAVASCRIPT-VUE-COMPOSITION-SCRIPT-SETUP-1`: a parcel given out closed the form of another parcel
      that was opened in the meantime.
    - `JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1`: the same with the next member, and the start list was empty
      after a reload, because nothing loaded the entries of the day.
    - `JAVASCRIPT-VUE-NO-DIRECT-DOM-1`: the message "Nothing is out under ..." named what stood in the field
      when the answer came, and not what was searched for.
    - `JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1`: `@if (celsius(); as degrees)` showed nothing at 0 °C.
    - `JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1` and `JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1`: when the server
      failed, the page blamed the password or the code of the voucher.
    - `JAVASCRIPT-ANGULAR-REACTIVE-FORMS-1`: one and a half nights could be booked, notes over 500 letters
      switched the button off without a word, and "Nothing was booked" was said without knowing it.
    - `JAVASCRIPT-ANGULAR-SMART-PRESENTATIONAL-PATTERN-1`: the answer for one order gave the button of
      another free again.
13. Seen and left, because the texts don't call it a fault: after a lost answer, pressing again can book
    or send twice (`JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1`,
    `JAVASCRIPT-ANGULAR-REACTIVE-FORMS-1`, `JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1`,
    `JAVASCRIPT-VUE-COMPOSITION-SCRIPT-SETUP-1`). `UI-DOUBLE-SUBMIT-1` says "not determined" when the
    server's side isn't in the code. The places left on a walk also stay as they were after "Somebody was
    faster", and only the message says so.
