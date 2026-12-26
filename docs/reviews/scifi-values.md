# Review: theme values, preview and converter

## Second look

Reviewed: only the difference `7d0750498..3ef63dbe3` of `claude/scifi-values`, now at
`3ef63dbe3f1085f7d3ccab99a4741528f5f5186b`.

**VERDICT: APPROVE.** Must-fixes 1 and 3 to 6 are done as I meant them, today's look stays equal, and I
found nothing that broke. The small points below can wait for the step they name.

| Must-fix | Done? | What I saw |
|---|---|---|
| 1. Test accepts a converted file | Yes | All 27 theme tests pass before and after converting, for the base, the trunk and the table branch. |
| 2. Note for the merge | Yes | It is in the document. On `claude/bombe-3d` exactly the three named machine rows still fail, converted or not. |
| 3. Converter stops | Yes | See the next table. |
| 4. `data-look` on `<html>` | Yes | In the plan and at `css_variables`. The blocks are now written for `:root[data-look=...]`, with a test. |
| 5. Stripes of held rows | Yes | Two named values. I looked at both new looks: the stripes are plain to see. |
| 6. AA in the new looks | Yes | The sentence is corrected, the pairs are added, carried rows are dimmed by colour. Measured again, see below. |

**Today's look stays equal** (tips of 2026-12-26). Checked with the script's own check, `theme-compare.cjs`
with 42,719 elements on 110 gallery pages, and my two checks from the first look. A second run gives the
same bytes, and no new name is needed.

| `style.rs` of | Places changed | Differences |
|---|---:|---:|
| `feat/audit-report-export` (`3b069f1a`) | 5,905 | 0 |
| `feat/one-singular-table` (`2425144f`) | 5,922 | 0 |
| `claude/bombe-3d` (`0046362b`) | 5,885 | 0 |

**My four examples**

| Example | Now |
|---|---|
| `--accent` set inside `.b` | Stops and names the rule |
| `:root` inside `@media` | Stops and names the rule |
| A colour in a quoted `url("...")` | Left alone, looks the same |
| `color: #dc2626 foo` | Stops: "'foo' does not belong there" |

`#f00a` and `url(#name)` no longer crash. What the script skips, it now counts and says.

**Contrast on the gallery pages, 16,086 texts per run.** The sci-fi look went from 8 to 24 faint texts to
0, and to 14 over the brightest background. The light look went from 56 to 42.

**The planted breaks nobody noticed, 25 repeated with the preview written again each time.** 14 are caught
now: all three near duplicate breaks, the layer order, the invisible control edge, focus ring and hover
light, the blue selected edge, four mixed-up severity or decision colours, a screen that still shifts
with reduced motion, and the table library's selected colour. Still not noticed:

- a look's key renamed, and the light look calling itself dark. Worth one short test before step 5: a
  saved choice would be lost, and scroll bars and fields would turn dark;
- the sci-fi ground of a selected table cell made solid orange (`chorale-row-selected-bg`). No pair has
  text on it. Worth a pair before step 2;
- a sign swapped for another free one, a key's edge invisible, a time of 0.05s, disabled text invisible,
  a library badge colour, a value marked "not there today", an unnamed rule of `style.rs`, and the
  preview's rule for a disabled button. Fine to leave.

**Small points, none blocks the merge**

1. **The answer "No stripes" in the document does not work as written.** With both values `transparent`,
   `tests.rs:508` still fails, because it wants the two to differ. *Fix:* also name that check in the
   table. The other two answers work as written; I tried all three.
2. **The converter still says "Every declaration says the same" for some slips:** two colours in one
   `background`, a missing comma in a shading, `padding: 8px 4`, a negative padding, a misspelt
   `transition`. `theme-compare.cjs` finds them, but not inside
   `@media (min-width: 1101px) and (max-width: 1320px)`, which `style.rs` has: it looks only at 1440 and
   700 wide. *Fix:* add a run at 1200. I ran one: the three files are equal there too.
3. **The 42 faint texts of the light look** are "Unresolved" and the rank in candidate rows of the queue
   (4.3), because `.queue-row.row-candidate` fades to 90%. **The 14 in sci-fi** are the "QC" marker (4.3),
   `text-soft` on `divider`. *Fix:* before step 5 and step 9, which measure this anyway.

**Checks run:** `cargo test -p camerata-ui-core` (1,392 passed), `scripts/test-theme-convert.sh`,
`cargo fmt --check` and clippy with warnings as errors for the crate, all green. The branch merges without
conflict with the trunk, the table, the Bombe and `claude/nav-core`. The preview stands still with reduced
motion, its new loading row too. No leaks, game names or long dashes in the difference.

**Not checked this time:** the `ui` unit tests on a converted file, the running app and its window on a
Mac, and the new looks over the real 3D machine. As before, I put the new table colours into the gallery
by hand.

---

# First look

Reviewed: `claude/scifi-values` at `7d0750498635a42f8d543f7ef909a48c40f74274`, base `ab166bff0`.

**VERDICT: CHANGES.** Values, preview and contrast math are sound, and the converter keeps today's
look on all three branches. Points 1 to 3 belong in this branch before it merges; 4 to 6 before the
step they name.

## The converter keeps its promise today

| `style.rs` of (tips of 2026-12-26) | Places changed | Differences |
|---|---:|---:|
| `feat/audit-report-export` (`3b069f1a`) | 5,905 | 0 |
| `feat/one-singular-table` (`6843b6b7`) | 5,922 | 0 |
| `claude/bombe-3d` (`0046362b`) | 5,885 | 0 |

Checked by its own `check`, by `theme-compare.cjs` (every rule, 42,719 elements on 110 gallery pages)
and by two checks of mine that share no code: another CSS parser, and one page with an element for
99% of the selectors, so that rules also override each other. A second run gives the same bytes.

## Must fix

1. **Step 1 turns this branch's own test red.** `style_source_tests.rs:205`
   (`every_variable_of_the_stylesheet_has_a_name_here`) fails on every converted `style.rs`: it does
   not know the new `--cam-` names. *Fix:* also accept `v.css_name()` for `Root` values and the name of
   every `NEAR` row. Tried: 19 of 19 theme tests pass before and after converting.
2. **It fails after the 3D Bombe merges.** `motion.rs:87, 91, 99` point at rules that
   `claude/bombe-3d` deletes, so `today_is_what_the_stylesheet_says` fails. *Fix:* whoever merges second
   makes the three rows `new_here(...)` with the values of the 3D machine.
3. **"Every declaration says the same" is also printed when the look changes.** Today's three files
   have none of these cases, but the script is meant for later ones (`theme-convert.py:165, 169, 541`):
   - `.b { --accent: red } .b .a { color: var(--accent) }` loses the red. `theme-compare.cjs` passes it.
   - A `:root` inside `@media` is taken as the value everywhere.
   - A colour inside a quoted `url("...")` becomes a `var()`, which does not work there.
   - `color: #dc2626 foo` was ignored before and now resets the colour. `theme-compare.cjs` passes it.

   *Fix:* stop with a message when an old variable is set outside the plain `:root`, leave quoted text
   alone, and compare the whole sheet in one page as well as rule by rule.
4. **Before step 4: `data-look` must stand on `<html>`.** About 1,250 places still read old names such
   as `--ink`, which are worked out on `:root`. With `data-look` on a `div`, a chip in the light look is
   near white on white. *Fix:* say so in the plan (line 117) and at `css_variables`, and test it.
5. **Before a new look is offered: held rows lose their stripes.** Both stripe colours fall into
   `danger-fill` (`near.rs:242`), and the edge takes the critical edge's colour. Only the word and a
   wider edge are left. *Fix:* two named values for the stripes.
6. **"All text reaches AA in the new looks" (document, line 32) is not true yet.** On the gallery pages
   8 to 24 of 16,086 texts are too faint in sci-fi and 56 in light, mostly in rows drawn at 65% opacity
   (`.row-carried`: 3.9 and 2.7). *Fix:* add the missing pairs below, and dim those rows by colour.

## The five open choices: none is locked in

- **Menu fades:** both ways are only values.
- **High is yellow:** four values. Orange again would trip the test that keeps it for the selection.
- **Critical is red in the light look:** five values in `findings.rs`. `#A3262A` reaches 5.3 to 6.5 on
  every kind of row. It also ends a clash: the converted app draws a red bar beside a blue badge, and
  that blue is the focus colour too. The document still recommends blue (line 135).
- **Fonts:** one list, and a font of our own can follow.
- **The 38 places:** easy to repair, but they are pairs of names, not places. On the gallery pages
  about 900 texts are too faint today. Not on the list: the count on the active tab (2.2), "4 held"
  (2.3) and "164 sites" (2.9) on a group line. An empty list will not mean done.

## What the probes showed

- **Contrast math:** right. My own formula gives the published values and all 38 known ones. Real pairs
  without a test: rows at 65%, held rows, a selected row one points at (sci-fi 3.0 if both lights add
  up), a panel in a panel (sci-fi `text-faint` 4.0), badges outside the table, focus on anything but
  the page, the focus ring, and disabled text (which WCAG exempts).
- **Severity:** the word is always there. With red-green blindness critical, high and medium stay apart
  in sci-fi. In light, medium, low and info share one text colour and high is close. Signs solve that,
  but they come in step 5, after the light look in step 4.
- **Decisions:** today only the words tell confirmed, false positive and ignored (accepted) apart. In
  the new looks a few still match: false positive and put back in sci-fi with red-green blindness,
  "debt now" and "stale" in light. Step 5 promises signs for decisions; no such value exists.
- **Motion:** with reduced motion the preview stands still. Nothing flashes. The 24 animation lines the
  converter leaves alone still run until step 3.
- **What it skips:** it reports animations, the machine and the table's names. It is silent about
  negative margins (10), `calc()`, named colours, `hsl()` and capitals (`8PX`, `RGBA`). `#f00a` and
  `url(#name)` end in a Python error.
- **36 breaks on purpose.** No test noticed: a near duplicate changed, deleted or moved, two background
  layers swapped, an unnamed rule in `style.rs`, a lost rule of the preview. Noticed only until the
  preview is regenerated: low coloured like critical, confirmed like false positive, the selected edge
  in blue, an invisible control edge, focus ring or hover light, screens still shifting with reduced
  motion, today's table colours.
- **Names and leaks:** no game, client, local path, hardware name or long dash, and nothing in the
  preview that I recognise.

## Order of the steps

Today's look stays the default throughout. The branch merges without conflict with the table, the
Bombe and `claude/nav-core`. I suggest:

- Convert after navigation story E4, when no open branch edits `style.rs`. Of the 544 `ui` unit tests I
  ran on the converted table branch, five fail, each only because it searches for the old text. They
  are in `gallery/export_states`, `gallery/tree_states`, `review_settings` and `scan/held_rows_tests.rs`.
- Step 5 before step 4, so the light look starts with its signs.
- Navigation story E2 already builds sliding screens, the overlay and reduced motion, and E1 the row of
  keys. Step 7 and half of step 3 should only turn those into values.
- The light look stands over a dark machine until step 8, and `window-brightest` guards the wrong end
  there: a light look needs a darkest value.

## Later

- Four selected things turn yellow, not orange, in sci-fi: `.spine-item.sel`, `.onboard-path.on`,
  `.uow-phase-tab.active`, `.clarify-q-option.on`. A fixed colour is not read as "selected".
- The loading shimmer (`.tree-skel-row`) becomes one flat colour in both new looks.
- After step 1, a check that `convert` finds nothing left would keep new fixed colours out.
- `table.rs:8` says step 3 of the plan; it is step 2.

## Questions for the owner

1. Should the light look wait until every severity has its sign? *Recommendation: yes.*
2. Should held rows keep their stripes in the new looks? *Recommendation: yes*, they work without colour.
3. In sci-fi, yellow means High, escalated, new, outlier, "debt now" and every warning. Should escalated
   get its own look? *Recommendation: yes*, a filled light blue marker, and High keeps yellow.

## Checks run, and what was not checked

Green on the reviewed branch: `cargo test -p camerata-ui-core` (1,384), `scripts/test-theme-convert.sh`,
`cargo fmt --check` and clippy with warnings as errors for the crate.

Not checked: the other 1,727 `ui` unit tests on a converted file, the running app, its window on a
Mac, click-through and image tests, the new looks over the real 3D machine, and the narrow fonts, not
installed here. For the gallery trial I put the new looks' table colours in by hand, because step 2
does not exist yet.
