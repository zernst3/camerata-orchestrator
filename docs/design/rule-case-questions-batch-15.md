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
  that asks for more than two of its classes can give. The first one, a function of more than 250
  lines with several jobs, hardly fits into a file of at most 300 lines. The third one, a switch
  between two jobs, stays without a case.
- **`UI-DOWNLOAD-NEEDED-CODE-1`:** the finder's rule is about more than React, so this case is a Nuxt
  app. The free check doesn't count `.vue` files as code (`CODE` in `prove_rule_cases.rs`), so it
  counts three files where there are five. Proposal: add `vue`, `svelte` and `astro` to that list,
  and let such an app have five files.
- **`SPIRIT-OPTIMIZE-1`:** "One database query for each row belongs to SQL-DB-NPLUSONE-1 and is
  pointed out here only when that convention isn't on this list." A proof has one rule on the list,
  so any query in a loop would be a second fault here. The case has none.
