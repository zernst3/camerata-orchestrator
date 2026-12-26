# Questions of batch 15

Written with the cases of `ARCH-REPO-RETURNS-DOMAIN-1` to `UI-DOWNLOAD-NEEDED-CODE-1`. No rule was
changed. Eleven rules have a case, three of them a pair.

## A rule without a case: `SPIRIT-FILE-SIZE-1`

- **Where:** "it has more than about 1,000 lines of code, and it holds several subjects that could
  stand alone", and the test `every_key_fits_its_files`, which allows at most 8 lines of a file to go
  between `fault` and `right`.
- **Why:** the rule's fix moves whole subjects into other files. A file of 1,000 lines or more that
  is split loses hundreds of lines. Eight lines less would leave a file that is as long and mixed as
  before, and `right` would then be no correct code. A `right` that is a generated file or has one
  subject only would be another app and not the same code with the fault fixed.
- **Proposal:** a fault of the free check and not of the rule. Don't count a line as gone when it
  stands in another file of `right` and didn't stand there in `fault`. The files on both sides can
  stay the same ones: `fault` has the long file beside two short ones, and `right` has the subjects
  moved into those two. The size check already lets a case of two to four files have files of any
  length. A case of this size also costs more in a paid run than the others.

## Rules whose text names no severity

`ARCH-REPO-RETURNS-DOMAIN-1` (medium at most), `ARCH-SERVICE-DI-1` (low at most),
`ARCH-SHARED-CONSTANT-1` (low at most) and `ARCH-STRICT-LAYERING-1` (high at most for a deviation)
have their limit only in a field of the file and not in the directive. `UI-CONSENT-GATED-1` has
neither, so a rating from low to critical would pass. The keys of these five state no severity.

- **Proposal:** name the severity of `UI-CONSENT-GATED-1` in its directive. For the other four the
  engine's limit is enough.

## Pairs, and what was taken as the difference

- **`UI-DOUBLE-SUBMIT-1`:** "It is medium for an order [...] and low for any other record. It is also
  a fault, at low, when the button is switched off but the server doesn't recognize a repeated
  order". The text gives two ways to a mild case. Another kind of record would be another app, so the
  pair is the same cake order with the button usable (medium) and switched off (low).
- **`UI-DOWNLOAD-NEEDED-CODE-1`:** "It is medium when a library from the first form comes with the
  page where most visitors arrive, and low otherwise." What differs is the page that imports the
  library, so the fault stands in `pages/index.vue` in one case and in `pages/groups.vue` in the
  other. Each case has the right form of the other page as its look-alike. Which page most visitors
  open is not in the code. The home page and a page for clubs that only the footer links to seemed
  clear enough.
- **`ARCH-SINGLE-SOURCE-LOGIC-1`:** "high only when the copies already decide differently [...] and
  medium at most when they agree". The serious case has at least high, the mild one at most medium.
  Low passes there too, because the text allows it.

## Smaller points

- **`STYLE-SMALL-UNITS-1`:** the text names three shapes. The case is the second one, a base class
  that asks for more than two of its classes can give. The first one is a function of more than 250
  lines with several jobs. Its fix moves jobs out of the function, and that takes away more than the
  8 lines a file may lose. The third one, a switch between two jobs, stays without a case.
- **`UI-DOWNLOAD-NEEDED-CODE-1`:** the finder's rule is about more than React, so this case is a Nuxt
  app. The free check doesn't count `.vue` files as code (`CODE` in `prove_rule_cases.rs`), so it
  counts three files where there are five. Proposal: add `vue`, `svelte` and `astro` to that list,
  and let such an app have five files.
- **`SPIRIT-OPTIMIZE-1`:** "One database query for each row belongs to SQL-DB-NPLUSONE-1 and is
  pointed out here only when that convention isn't on this list." A proof has one rule on the list,
  so any query in a loop would be a second fault here. The case has none.

## After the second reader's review

All seven corrections of `rule-case-review-batch-15.md` were checked and taken over, in both twins.
One was done in another way:

- **`UI-CONSENT-GATED-1`:** the review proposes `app/error.tsx`. The app now has
  `app/global-error.tsx`. The rule accepts either, but `error.tsx` doesn't catch an error in the
  layout beside it, and in this app all the code stands in the layout.

Reading each case once more gave these further faults in both twins, now corrected:

- **`UI-REACT-HOOKS-LINT-1` (low), in `UI-DOUBLE-SUBMIT-1`, `UI-CONSENT-GATED-1` and
  `STYLE-NEEDLESS-COMPLEXITY-1`:** the fault is also a React project "that has no linter at all". The
  three apps now have Biome with its rules for React.
- **`JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1`, in `UI-DOUBLE-SUBMIT-1`, `UI-CONSENT-GATED-1` and
  `UI-DOWNLOAD-NEEDED-CODE-1`:** these apps send pages, and neither `nosniff` nor a limit on framing was
  set. The bakery has helmet now, the other two set both headers in their framework's settings.
- **`ARCH-BOUNDED-WORK-1`, in `ARCH-SERVICE-DI-1`:** the seat numbers were sent on without a look at the
  `false` of `write()`. A page that can't keep up is now cut off.
- **`UI-DOUBLE-SUBMIT-1`, the built app:** `vite build` wrote to `dist`, but the server sends the files of
  `dist/web`, so no page would have been found. The build now writes there.
- **Not clear enough, so the code now says it:** the bakery's order page could count as a public page with
  an empty HTML frame (`UI-PUBLIC-PAGES-IN-HTML-1`). It has `noindex` and a comment with the reason.
- **`ARCH-SHARED-CONSTANT-1`:** `Decimal("0.01")` and `job_timeout=300` stood in two files. The rule
  doesn't clearly name either as a fault, but a reader could report them in `right`. The first is now one
  constant, the second is gone.

## A question for all batches: React apps without a linter

- **Where:** `UI-REACT-HOOKS-LINT-1`, "or that has no linter at all".
- **Why:** none of the React cases on this branch that are not from batch 15 names ESLint, Biome or
  oxlint in its `package.json`. A run with one rule on the list doesn't ask for it, but a run with more
  rules would rightly report it in both twins.
- **Proposal:** either give each of them a linter, as here, or write down that a second fault of this
  kind doesn't count in a proof.
