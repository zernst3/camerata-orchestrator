# Review of batch 16 by the second reader

Read: the 18 cases of `origin/claude/rule-cases-16` at `0a0a6d20f`, beside the texts of their 12 rules,
and the batch's questions file. **16 cases are right, 2 need a correction.** Both belong to
UI-STALE-RESPONSE-1 and need the same two changes, because their `right` sides are the same code.

## Cases that are right

- UI-ERROR-BOUNDARY-1 `router-page-instead`: right. With broken data the router's own page appears.
- UI-ERROR-BOUNDARY-1 `whole-screen-empty`: right. With the same data the screen is empty.
- UI-IMAGE-COMPONENT-1: right.
- UI-OPTIMISTIC-UNDO-1 `read-mark`: right.
- UI-OPTIMISTIC-UNDO-1 `deleted-notice`: right.
- UI-PUBLIC-PAGES-IN-HTML-1 `price-list`: right. The built HTML has the headline and no table.
- UI-PUBLIC-PAGES-IN-HTML-1 `around-all-pages`: right. The three pages I looked at have no headline and
  no text in the built HTML.
- UI-QUERY-LIBRARY-1: right.
- UI-REACT-HOOKS-LINT-1: right. In a scratch file Biome reports both hook faults in the office app, and
  ESLint reports them in the counter app only in `right`.
- UI-SHARED-PRIMITIVE-1: right. The repository's own search for copies finds the planted places in
  `fault` and nothing in `right`.
- UI-SHARED-STATE-1: right.
- UI-SIDE-EFFECTS-1 `name-in-the-tab`: right.
- UI-SIDE-EFFECTS-1 `counted-visits`: right.
- UI-STABLE-LIST-KEYS-1 `fields-of-the-work`: right.
- UI-STABLE-LIST-KEYS-1 `hints-for-the-driver`: right.
- UI-STATE-SHAPE-1: right.

## Cases that need a correction

UI-STALE-RESPONSE-1 `numbers-of-a-month` and `patient-to-call`. Each change goes into all four copies of
`penhallow-physio-desk/src/front-desk.ts` (`fault` and `right` of both cases). The line numbers are the
same in all four.

### 1. A second real fault: the answer for one patient is shown beside another

Lines 207 and 228 to 234, in both twins of both cases.

**What is wrong.** The desk picks Ann and presses "Ask to call back". While that runs it picks Bob, which
sets the status back to "open". Then the answer for Ann arrives, and "A therapist will call today."
stands under Bob, for whom nothing was sent. I saw this in the built app of `right`.

**Why.** The rule: "The fault is code that sends a request with a value that changes quickly (a search
text, a filter, a sort order, a page number, the selected record) and puts whichever answer arrives into
the same place on the screen, with nothing that cancels the earlier request or drops its answer". The
patient is the selected record and `status` is the one place. The request is a save and not a search,
so not every reader would report it here. One who does is right, and the key would count that as wrong.

**Correction.** Replace line 207

```html
    <patient-picker (picked)="patient.set($event); status.set('open')" />
```

with

```html
    <fieldset [disabled]="status() === 'saving'">
      <patient-picker (picked)="patient.set($event); status.set('open')" />
    </fieldset>
```

The rule calls this correct: "a control that is switched off until the answer is there". Comparing the
patient's id before the status is set would be weaker, because a failed save for Ann would then be told
to nobody.

### 2. The look-alike isn't correct: arrivals share one message

Lines 159 to 162, in both twins of both cases. The look-alike is `arrivals-saved-side-by-side`.

**What is wrong.** The note in the key says "an answer changes only its own row". That holds for the row
but not for `problem`, which every answer overwrites. When the arrival of one patient fails and that of
another is saved a moment later, `this.problem.set("")` takes the message about the first one away. I saw
this in the built app of `right`: the message is gone and the first arrival is still not saved.

**Why.** It is again "whichever answer arrives" in "the same place on the screen". The lines follow
directly on the look-alike's place, so a finding about them counts against the model although it is true.

**Correction.** Keep the failure with its own visit, so that the note becomes true.

Line 20:

```ts
type Visit = { id: string; time: string; patient: string; therapist: string; arrived: boolean; unsaved?: boolean };
```

After line 119, inside the same `@else`:

```html
            @if (visit.unsaved) {
              <span role="alert">This was not saved. Please press the button again.</span>
            }
```

Lines 159 to 162:

```ts
      .subscribe(({ id, saved }) =>
        this.visits.update((all) =>
          all.map((v) => (v.id === id ? { ...v, arrived: v.arrived || saved, unsaved: !saved } : v)),
        ),
      );
```

`problem` stays for the visits that could not be loaded. The keys need no change: every marker still
stands once in its file.

I tried both corrections in a copy. The Angular build passes, both situations above are gone, and all 12
tests in `prove_rule_cases.rs` pass with the 12 rules taken off a local copy of `without-case.txt`.

## The questions file

- UI-ERROR-BOUNDARY-1: a real question, and the proposal is right. The router's page is the one the file
  describes.
- UI-REACT-HOOKS-LINT-1: a real question, and the proposal is right.
- UI-SHARED-STATE-1: a real question. Of the two proposals I would take the second, "low at most, also
  when the two values end up in an order", because it settles the doubt in the text itself.
- UI-QUERY-LIBRARY-1: a note, and it is correct. `choice_rules.rs` has the quoted sentence.
- UI-IMAGE-COMPONENT-1: a real question, and the proposal is right. The last way allows exactly what the
  first one reports.

## What was checked with tools

Both sides of all 18 cases build with the versions in their `package.json`, and the TypeScript, Vue and
Angular code passes a strict type check. Most apps have no `tsconfig.json`, and the Angular app has no
`angular.json`, so I used settings of my own for these. The faults of UI-ERROR-BOUNDARY-1,
UI-PUBLIC-PAGES-IN-HTML-1 and UI-REACT-HOOKS-LINT-1 were seen in a run, as was the correct side of
UI-STALE-RESPONSE-1. The faults of the other rules were judged by reading.
