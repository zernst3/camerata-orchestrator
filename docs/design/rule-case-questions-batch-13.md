# Questions from the cases of batch 13

No rule was changed. Each entry names the default that the cases take, so nothing here waits for an
answer. All twelve rules have a case, and an inspection selects each of them by itself.

## Severities the text doesn't give

- `ARCH-OPTIONAL-SERVICE-FAILURE-1`, `ARCH-PARALLEL-INDEPENDENT-1`, `ARCH-RETRY-BOUNDED-1` and
  `ARCH-SLOW-WORK-OUT-OF-REQUEST-1` name no severity in the directive. Only the bounds in the file
  say low to medium, or at most medium. Default: one case each, with no severity in the key.
  Proposal: one sentence for each rule. For the first: "It is medium when an action fails or is shown
  as failed after it was saved, and low when a page that only shows something stays empty."
- `ARCH-OUTBOUND-TIMEOUT-1`: "Plain `fetch` in many places with no shared client is one problem for
  the whole app too, at low." Nothing says how severe the plain fault is, a library with no limit
  while a person waits. Default: one case of that plain fault, with no severity. Proposal: "It is
  medium when a person waits and low in a background job."
- `ARCH-RESOURCE-LIFECYCLE-1`: the only severity is "low at most" for a Python file that nothing
  refers to. A pool that runs empty after ten errors has none, and the file sets no bounds either.
  Default: one case of the pool, with no severity.
- `ARCH-UTC-TIMESTAMPS-1`: "It is low when it goes wrong only on a server that isn't set to UTC."
  The fault that shows on every server has no severity. Default: one case of that fault, with no
  severity. Proposal: "It is medium when people see wrong times or something ends too early or too
  late on every server."

## Severities that are hard to tell apart in code

- `ARCH-READ-NEEDED-COLUMNS-1`: "or whole documents on a page that is opened often". Code seldom
  shows how often a page is opened. The low case (`history-of-each-object`) loads a long text on a
  page whose own words say that it is for the yearly talk with the insurer. The medium one loads
  pictures, where the frequency doesn't matter. Proposal: replace "opened often" by something that
  the code shows, such as "on a page for customers or on the first page of the app".
- `ARCH-REQUEST-LIMITS-1`: "It is medium when people who aren't signed in can send the request and
  low otherwise." The sentence stands inside the second form (an upload with no limit), so it isn't
  clear whether it holds for the first form (a limit that is switched off) as well. Both cases use
  the second form. Proposal: say it once for all three forms.
- `ARCH-STRUCTURED-ERRORS-1`: "medium when the app then does the wrong thing and low when only a text
  on the screen is wrong". A wrong text can lead a person to do the wrong thing. In the low case
  (`sold-out-day`) nothing is saved, the page stays as it is and only its advice is wrong ("try
  again" in place of "choose another day or another loaf"). The key takes that as low.
- `ARCH-TYPES-SAY-WHAT-1`: a change with a wrong id is high when it hits another record and medium
  when it finds none. Both can happen with the same line, depending on the rows. In the high case
  (`loan-that-is-moved`) nearly every id of a tool is also the id of a loan, and the update has no
  other condition, so it changes the loan of somebody else.

## A situation the text decides only by reading two places together

- `ARCH-TYPED-PATH-PARAMS-1`: "one of a fixed set of choices" needs a check, while "a search text
  that is used as text, also when it is [...] bound into a query" needs none. A region that is bound
  into a query is both at first sight. In the medium case (`name-of-the-region`) the four regions
  stand in a constant and in the select field of the page, so it is a fixed choice. Proposal: add
  "a word from a list that the code itself holds is a fixed choice, also when it is only bound into
  a query".

## How the pairs are built

- The free check asks that both cases of a pair have the same `right`. For
  `ARCH-REQUEST-LIMITS-1` the same server therefore has two uploads, one for anybody and one for the
  team, and each case takes the limit away from one of them. Taking the sign-in off a route would
  have planted a second fault. `ARCH-TYPED-PATH-PARAMS-1`, `ARCH-STRUCTURED-ERRORS-1` and
  `ARCH-TYPES-SAY-WHAT-1` do the same inside one handler.

## What the review of the cases changed

- All eight corrections of `rule-case-review-batch-13.md` are made. None was disputed.
- The folder `/data` in the container file of `ARCH-REQUEST-LIMITS-1` has no page of Docker's
  documentation behind it, because the site can't be reached from here, and there is no Docker to
  try it with. The basis is a comment of a maintainer in moby/moby issue 2259, who advises to create
  the folder in the image with the wanted owner.
- A second reading by the author found no further fault that stands in both twins. It found keys that
  were too narrow. Every place that a finding names is judged, and one that isn't in the key counts as
  wrongly reported. `ARCH-READ-NEEDED-COLUMNS-1` asks to "name the query, the column and the code that
  uses the rows", and `ARCH-TYPES-SAY-WHAT-1` asks for "where the value comes from and what the other
  side expects". The keys now accept these places too, and for `ARCH-SLOW-WORK-OUT-OF-REQUEST-1` the
  two helpers that draw and send the summary. The planted faults and the severities are as before.
