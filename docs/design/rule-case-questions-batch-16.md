# Questions and notes: batch 16

Notes of the writer of batch 16 for the second reader and for the owner of the rules. No rule was
changed. Each point names what I did meanwhile, so nothing here waits for an answer.

## Rules whose text left something open

### UI-ERROR-BOUNDARY-1

> One app is one problem, medium when the screen goes blank and low when a page that is built into the
> framework replaces the app, as in Next.js.

Next.js always has its own page, so the two severities can't stand in the same Next.js app. The pair
uses React Router instead: `createBrowserRouter` puts the router's own page ("Unexpected Application
Error!") in the place of the app, and `<BrowserRouter>` lets the screen go blank. I checked this in
the code of version 8.5.5. The text doesn't say that a router counts as a "framework", and a reader who
doesn't know the router's own page would rate the mild case medium.

Proposal: name the case in the text, "as in Next.js or in a React Router app made with
`createBrowserRouter`".

The rule places its finding at the file that starts the app. The planted place is that whole file, so
the correct look-alike (a widget in the pages of other companies) stands in another file.

### UI-REACT-HOOKS-LINT-1

The text doesn't say at which file the finding stands. I accept the whole ESLint configuration and the
whole `package.json` of the app. A finding at a component of the same app would count as wrong.

Proposal: add "Place the finding at the lint configuration, or at `package.json` when there is none."

### UI-SHARED-STATE-1

The text says "low at most", also when the two places decide where an order goes. In my case the
shelves can belong to one branch and the order to another, which costs a customer a wasted trip. By
the text it is low, and the key says so. A model may well rate it medium.

Proposal: say "low at most, also when the two values end up in an order". The second reader prefers this
to leaving the text as it is.

### UI-QUERY-LIBRARY-1

The rule is a choice of the project without a default way, and an inspection still selects it by
itself, so it has a case. The model is shown every accepted way and is told to report "a mix of the
ways with no reason for it" (`crates/server/src/choice_rules.rs`). The case is such a mix: two parts of
one page read the jobs through the library and a third loads the same jobs by hand.

The text names no severity, so the key has none.

### UI-IMAGE-COMPONENT-1

The text of the rule names no severity. "low" stands only in a comment of the file and in
`max_severity`, so the key has none.

One of the ways that the rule accepts contradicts its first option. The first says: "Only a mix is
reported: the app has such a component and some screens show the same kind of picture in another way."
The last says: "The app has an image component of its own, and screens may use it or show pictures in
another way." The model is told that every way is right, so it can excuse the planted fault with the
last one. The case follows the first option, which is the default.

Proposal: limit the last way to an app that says that its screens are still moving over, or drop it.

## How the pairs are built

A pair has to have the same `right` side. Four pairs therefore hold the same fault at two places of one
file: the mild case has it at the harmless place and does the serious place right, and the other way
round. These are UI-OPTIMISTIC-UNDO-1 (a mark as read, a delete), UI-SIDE-EFFECTS-1 (the title of the
page, a counted visit), UI-STABLE-LIST-KEYS-1 (fields bound to their record, rows with a state of their
own) and UI-STALE-RESPONSE-1 (numbers to read, a patient to pick). UI-PUBLIC-PAGES-IN-HTML-1 works the
same way: the price list of one page, the wrapper around all pages.

UI-OPTIMISTIC-UNDO-1 has a severity between the two (medium, for a setting or a moved task) that no case
covers, because the brief asks for the mildest and the most serious one.

## Checked with the real tools

- Every app in TypeScript passes the type check on both sides with the TypeScript version of its
  `package.json`, the templates of Vue and Angular included. The app in plain JavaScript
  (UI-SIDE-EFFECTS-1) was linted and not type checked.
- UI-PUBLIC-PAGES-IN-HTML-1 was built with Next.js: the HTML holds no table in the mild case, no main
  content on any page in the serious one, and both in `right`.
- UI-REACT-HOOKS-LINT-1: ESLint shows the two checks on in `right` and off in `fault`. Biome with
  `"react": "recommended"` reports a wrong hook call and an incomplete list in a scratch file.
- The recommended set of version 7 of the React hooks plugin reports `set-state-in-effect` in the two
  effects of UI-PUBLIC-PAGES-IN-HTML-1 that read the browser's storage, on both sides. UI-STATE-SHAPE-1
  allows exactly that ("state that an effect fills from outside React"), so I left it.

## After the second reading

I checked both points of `rule-case-review-batch-16.md` in the running app and agree with them. All four
copies of UI-STALE-RESPONSE-1 are corrected: the patient can't be changed while a call is being saved,
and each visit carries its own message. There is nothing in the review that I disagree with.

I then read all 18 cases once more for a fault that stands in both twins. These were corrected in every
copy of the case. The ones marked * were seen in a browser before and after the change:

- UI-IMAGE-COMPONENT-1: the photo could be changed while the question was being sent.
- UI-OPTIMISTIC-UNDO-1: text that was typed while a notice was being saved got lost, and so did a second
  notice opened for a change. A published notice that couldn't be loaded was missing without a word.
- UI-REACT-HOOKS-LINT-1: an order typed while the one before was being saved was emptied with it.
- UI-SHARED-PRIMITIVE-1: "Next" showed a ferry that had left*, a second press sent the refund twice*, and
  a failure was not shown once the menu was closed*. The planted place in `Tickets.tsx` is one line
  longer in the key.
- UI-SHARED-STATE-1: what was added while the order was being sent was thrown away with the basket*.
- UI-SIDE-EFFECTS-1: a press on "Pause" before the recording had loaded was reported as a failure*.
- UI-STABLE-LIST-KEYS-1: "The quote is saved" stayed after a later change*.
- UI-STATE-SHAPE-1: a failure of the server was shown as an unknown voucher, and the code was sent in
  other letters than the ones that were checked.

UI-ERROR-BOUNDARY-1, UI-PUBLIC-PAGES-IN-HTML-1 and UI-QUERY-LIBRARY-1 needed no change.

Left as it is: a booking or an order that runs into its time limit is reported as not saved, although the
server may have received it. No rule of this batch asks about that, and a correct answer needs a server
that recognizes a repeated request, which these apps don't show.
