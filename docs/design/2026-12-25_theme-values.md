# Theme values: what the app's look is made of, three looks, and the way there

Written 2026-12-25 for [#1177](https://github.com/zernst3/camerata-orchestrator/issues/1177) (the
sci-fi look), [#208](https://github.com/zernst3/camerata-orchestrator/issues/208) (shared values) and
[#210](https://github.com/zernst3/camerata-orchestrator/issues/210) (the light Cantus Works look and
the selector). Nothing in the running app uses any of it yet.

| What | Where |
|---|---|
| The values: 240 names, each with today's, the sci-fi and the light value | `crates/ui-core/src/theme_values/` |
| Their tests | `theme_values/tests.rs`, `theme_values/style_source_tests.rs` |
| The converter and its test | `scripts/theme-convert.py`, `scripts/test-theme-convert.sh` |
| The comparison in a real browser | `scripts/theme-compare.cjs` |
| The preview, one page with a switch | [`theme-preview/index.html`](theme-preview/index.html), open it in a browser |

## 1. What is decided and what is a proposal

- **Today** is exactly what the app shows now. A test compares every value with `style.rs`.
- **Sci-fi** is a proposal as a whole. It follows the owner's rules and mockups in #1177: no box
  around what isn't selected, light from the left, orange only for the selection, small spaced
  headings, a screen that steps back under an overlay. Names, pictures, sounds and fonts of any
  existing work are not used.
- **Cantus Works** takes 111 of its 240 values from the brand guide in this repository
  (`2026-10-27_pdf-brand-guide.md`). Each names its brand colour in the code, and a test looks it up
  in the guide. The other 129 are marked as a proposal there, because a guide for a printed report
  says nothing about hover, warnings or a table.
- **A theme changes only the look.** Text sizes and spacing are the same in all three, and a test
  holds that. In the preview only the width of a word and its button differs, by the font.

## 2. What the tests hold, and one place where the answer is no

Every look has every name. In the two new looks **every pair of names the tests know** reaches the
contrast of WCAG AA: 4.5 for text, 3 for lines and signs that carry a meaning. The pairs are the texts,
severities, decisions and markers on the page, on a panel, on a panel in a panel, on an overlay, and on
a table line at rest, pointed at, selected, held and carried, over the darkest and the brightest
background. Severities also differ by a sign and by the word.

**That is not yet "all text in the app".** Which names really meet on a screen is only seen there. The
review measured 16,086 texts on the gallery pages with an earlier state of these values: 8 to 24 per
run were too faint in the sci-fi look and 56 in the light one, mostly the carried lines at 65%
opacity. Those have their own colour now, and the pairs behind the rest were added. It was not measured
again. Steps 5 and 9 measure it on the pages themselves.

- Words of a control that is switched off are left out, as WCAG allows. So is the soft ring outside the
  focus line: the line itself reaches 3 wherever the keyboard can be.
- **A selected line one points at shows only the light of the selection.** Both lights together would
  bring some words down to 3.0. The preview does it that way, and step 6 has to.

**Today's look does not reach AA for 51 pairs of names.** It is kept as it is, so the test lists them
and fails when one is added. A pair is no place: the review counted about 900 texts on the gallery pages
that are too faint today, and some are on no list, such as the count on the active tab (2.2), "4 held"
(2.3) and "164 sites" (2.9) on a group line. An empty list would not mean that everything is readable.
The clear ones: the decision words on the selected table line (2.2 to 2.6), white on the amber button
(2.9) and on the green one (3.3), and the red "held" word on the selected line (1.8). Step 3 repairs
them, if the owner agrees.

The tests also notice when a severity looks like a graver one, two decisions share a colour, the light
of the selection, the pointer or the keyboard is gone, today's table differs from the library's dark
style, a near duplicate is changed by hand, or the preview loses a rule.

What the drawn background adds behind today's text while it turns was not measured. For the 3D
background there are two values: behind text it may never be lighter than `window-brightest` nor
darker than `window-darkest`. The first matters in a dark look, the second in the light one.

If another change edits a value of `style.rs` that has a name here, the test
`today_is_what_the_stylesheet_says` fails and says which. The repair is one line: write the new value
into the table. New colours without a name break nothing before the conversion. After it,
`scripts/theme-convert.py left` finds them.

**For whoever merges second, this branch or the 3D machine** (`claude/bombe-3d`): three rows in
`motion.rs`, `machine-cabinet`, `machine-drum-face` and `machine-shadow`, name rules of the drawn
machine as their source, and the 3D machine deletes those rules. The test above then fails. The repair:
write the three as `new_here(...)` with the values the 3D machine starts with.

## 3. What the reading of `style.rs` turned up

1. **The tables don't listen to our variables.** They use the library's dark theme, and it sets its
   `--chorale-*` colours on the table itself. That wins over nearly all of the 35 we set on `:root`. Checked in the
   browser: we ask for amber group headers and get the library's blue `#263246`. Only the four values
   in the rule with `!important` arrive. Today's set therefore holds what one really sees.
2. **Nothing respects "reduce motion".** The app has no rule for that system setting.
3. **Three variables are used and never set:** `--paper-raise` (7 uses), `--bad` (4 without a
   replacement) and `--warn` (falls back to a second amber). Those places show no colour or the
   colour around them.
4. **Leftovers of an old light look:** pale grounds such as `#fef2f2`, `#fffbeb` and `#eef6f0` with
   dark text on a dark page. In the new looks they fall into the message colours.
5. **All decisions share one green.** To give each its own colour, the table needs one class per
   decision (step 4).
6. **Most values are near duplicates.** 348 colours are used 953 times, among them 12 reds for the
   same kind of text and 21 faint reds behind it.

## 4. The converter

```bash
scripts/theme-convert.py names --write
```

names every value that is new in `style.rs` (it writes only `near.rs`),

```bash
scripts/theme-convert.py convert --in-place
```

rewrites the file, and

```bash
node scripts/theme-compare.cjs OLD_STYLE_RS crates/ui/src/style.rs GALLERY_FOLDER
```

compares both in a browser. With `--out FILE` in place of `--in-place` it writes a copy.

It reads what each place is for: which property, whether the rule is about pointing, the keyboard or
a selection, whether it is a button or a panel. So the one amber of today becomes `action`,
`hover-outline`, `focus` or `selected`, which are four different colours in the sci-fi look. A value
that is close to a named one becomes a near duplicate: exact today, the named value in the new looks.
The stripes of a held line, the light that runs over a loading line and the ground of something
selected keep names of their own.

It writes nothing and says why when

- a value has no name yet, or a single declaration says something else than before;
- an old variable such as `--accent` is also set inside a rule, or in a second `:root` for narrow
  windows: one value cannot stand for both;
- a value has a slip in it, such as `color: #dc2626 foo`. The browser ignores it today and would not
  any more once a variable stands in it.

Quoted text and addresses in `url()` are never touched. `scripts/theme-convert.py left` says whether
anything is left to convert and fails if so. `theme-compare.cjs` now also puts an element for every
selector on one page and compares it under the whole stylesheet, wide, and narrow with reduced motion:
only there does one rule override another.

**Proven on a copy** of `style.rs` as of `ab166bff0`:

- 5,885 places changed, every declaration says the same with the variables written out;
- in Chromium all 2,761 rules, each laid on an element, 2,750 elements under the whole stylesheet, and
  all 42,787 elements of 110 gallery pages compute to the same styles. For 7 selectors no element was
  made, those with `:has()`, `:nth-child()` or `:not(:last-child)`; the first comparison covers them;
- a second run changes nothing, and the `style.rs` of `feat/one-singular-table` and of
  `claude/bombe-3d` need no new name;
- the tests of `ui-core` pass before and after the conversion;
- with the sci-fi and the light values put into the converted copy, the triage tree and the findings
  screen already show the new looks, except for the tables (finding 1, step 2).

**Left as it is, on purpose:** widths, heights and places, 24 animations by name, 10 negative margins,
16 lengths in `calc()`, the 105 colours of the drawn machine (the 3D background replaces it) and the
table names outside `:root`. Also left, though `style.rs` has none today: colours by name such as
`red`, `hsl()` and its like, and numbers with their unit in capitals. The script counts what it leaves
and says so. The terminal's colours are in `terminal.rs`, not in `style.rs`.

## 5. The build plan

After the first version and story E4 of the new navigation, the last one. Step 1 waits until no open
branch edits `style.rs`: it touches almost every line. One pull request each, in this order. Every step
runs format, clippy, the tests of `ui-core` and `ui`, and the image tests at 1440 and 1000 wide, as
[#1661](https://github.com/zernst3/camerata-orchestrator/issues/1661) asks.

**What the navigation already builds:** story E1 the row of keys, story E2 the sliding screens, the
overlay that lets the screen step back, and reduced motion for them. This plan builds none of it again,
it only turns their fixed values into the shared ones.

| Step | What it does | How it proves itself |
|---|---|---|
| 1. Convert | Run `names`, look at the new ones, run `convert --in-place`. Five tests of `ui` search for the old text and look for the names instead: `gallery/export_states`, `gallery/tree_states`, `review_settings` and `scan/held_rows_tests.rs` hold them. | `check` and `theme-compare` find no difference, and `left` finds nothing left; it runs with the script tests from then on. **No picture changes.** |
| 2. Tables | Tables take our values through the library's custom theme, and the `!important` rule goes. Today's values are the ones seen now. A carried line gets the rule for `row-carried-text`. | No picture changes. A test that a table has every `--chorale-*` name from our set. Click-through: hover, selection, keyboard. |
| 3. Calm and contrast | The 24 animations that go by name stop with reduced motion too. The faint texts of today's look are repaired. | A test with the setting on finds nothing running. The faint texts are measured on the gallery pages, not only on the list of pairs. The changed pictures are shown. |
| 4. Decisions and signs | Each decision takes its own value, and each severity and decision its sign. The nine signs for decisions are not among the values yet and are added here. | Today's pictures stay. A picture of all badges on every kind of line, in every look, also as people with red-green blindness see it. |
| 5. Selector and light look | Settings gets the choice, kept per person. `<html>` carries `data-look`, see below. The Cantus Works look is the first to choose from. Until step 8 it shows no machine, because the drawn one is dark. | Every image test runs in both looks. The contrast of every text is measured on the gallery pages. Click-through: choose, restart, still chosen; a damaged setting falls back to today. |
| 6. The light on a line | One band across the whole line. The library paints the selected ground on every cell again, so a band that fades out needs a hook there: first an issue in the library. Pointing at a selected line adds no second light. The column names stay nearly solid, because lines scroll under them. | Pictures of hover, selection and both at once in every look; the table's click-through with each look on. |
| 7. Screens and overlays | The times, distances and tints story E2 wrote become values. | No picture changes in today's look. With reduced motion nothing moves, in every look. |
| 8. Background | The one 3D machine ([#1176](https://github.com/zernst3/camerata-orchestrator/issues/1176)) takes the four values: cabinet, drum face, light, shadow strength. The light look gets its machine. | A picture in every look. A measurement that it stays between `window-darkest` and `window-brightest`, also while it turns. |
| 9. Sci-fi look | It appears in the selector. The row of keys and the menu's light are already there from the navigation; the look only colours them. | Every image test in all three looks, and the contrast measured as in step 5. The same click-throughs pass with each look on. Positions of the main parts are equal in all three. |
| 10. Tidy up | Near duplicates that nobody can tell apart become one value in today's look too. The terminal takes the shared values. | The changed pictures are shown side by side. |

**`data-look` has to stand on `<html>`.** About 1,250 places read an old name such as `--ink`, and those
are worked out on `:root`. With `data-look` on a `div` inside the page they keep today's colours, and a
chip of the light look has nearly white words on white. `css_variables` says so, and the preview's
blocks are written for `:root[data-look="..."]`, so they do nothing anywhere else.

**Why the signs come before the light look:** its medium, low and info share one text colour, and
"tech debt now" and "out of date" are both brown. In the sci-fi look "false positive" and "put back" meet
for people with red-green blindness. A sign settles all of these.

Steps 6 to 8 can go side by side once 5 is in. The number of image tests grows with every look, so
step 5 also measures how long they take and splits them if needed.

## 6. Questions for the owner

1. **In the menu: does the light fade in on the line one points at, or does a bar slide along?** Both
   are in the preview, at the top. *Recommendation: fade.* It is the same everywhere, in the menu,
   the table and overlays, and nothing runs across the screen when the mouse crosses the menu.
2. **In the sci-fi look orange means "selected" and nothing else. May high findings be yellow there,
   and the escalated marker light blue?** Today both are orange or amber. If both turn yellow, yellow
   means too much. *Recommendation: yes to both.* The preview still shows escalated in yellow.
3. **In the light look, are critical findings red, or the bright blue of the client report?**
   *Recommendation: red.* The blue is also the colour of the line around what the keyboard is on, and a
   critical line would have a blue badge beside the red bar of a held one. The preview still shows the
   blue, because the brand guide has no red.
4. **Held lines have red stripes today. Do they keep them in the new looks?** *Recommendation: yes,
   fainter,* as in the preview. They tell a held line without colour.
5. **May today's look change a little for readability (step 3)?** *Recommendation: yes*, as a step of
   its own with pictures of before and after.

Each answer changes only values in `crates/ui-core/src/theme_values/findings.rs`, followed by the
command that writes the preview again:

| Answer | What to write |
|---|---|
| Escalated in light blue, sci-fi | `marker-escalated-fill` and `marker-escalated-edge`: `#8fcaff` |
| Critical in red, light | `severity-critical` and `-edge`: `#A3262A`; `-fill`: `#FAECEC`; `-line`: `rgba(163,38,42,0.45)`; `-row`: `rgba(163,38,42,0.03)`; each as `proposal(...)` |
| No stripes | `row-held-stripe` and `row-held-stripe-low`: `transparent` in the new looks, and take the first out of the test of what has to show |

The first two were tried with the tests, and every pair stays readable.

Decided here unless the owner objects: the light look waits until every severity and decision has its
sign, and the sci-fi look starts with the narrow fonts a computer already has. Nothing is downloaded, so
it looks a little different on each system. A font of our own can be chosen after seeing it in the app.

## 7. What was not checked

- The app itself was not run with a new look. The trial used the gallery pages with the converted
  copy, in Chromium on Linux. The app's own window on a Mac draws with another engine.
- The tests of `crates/ui` were not run here against a converted `style.rs`. The review ran them: five
  fail, only because they search for the old text (step 1).
- The contrast of the texts on the gallery pages was not measured again after the last changes.
- The narrow fonts of the sci-fi look are not on the machine that made the pictures, so the preview
  was seen with a wider font than it will have on a Mac.
- The background in the preview is a flat stand-in for the 3D machine.

## 8. The list

Counted by `scripts/theme-convert.py list`, which prints this part again for any `style.rs`. "Uses"
counts the places the converter gives the name to. No uses means that the app has the value elsewhere
(in the table library) or doesn't have the thing yet. A near duplicate is another value used for the
same purpose.

| What | Different values | Uses |
|---|---:|---:|
| Colours | 348 | 953 |
| Font lists | 11 | 155 |
| Spacing | 34 | 2322 |
| Letter spacing | 13 | 121 |
| Durations | 20 | 162 |
| Corners | 21 | 410 |
| Text sizes | 23 | 909 |
| Shadows | 93 | 155 |

### Text, surfaces and lines

| Name | What it is for | Today | Uses | Near duplicates, with uses |
|---|---|---|---:|---|
| `text` | The text one reads: names, sentences, table cells. | `#f1ede9` | 1 |  |
| `text-heading` | Titles and headings. | `#f1ede9` | 0 |  |
| `text-soft` | Second to the main text: descriptions, labels of a field. | `#c2b7ad` | 1 | `#b7b1a5` 1, `#d8d3c8` 1, `#ece9e3` 1, `#f4f1ea` 1 |
| `text-faint` | Third: hints, counts, what is not there. | `#8c8075` | 1 | `#6c6862` 2, `#6b7280` 1 |
| `text-label` | The small heading over a section. | `#b07803` | 1 |  |
| `text-disabled` | The words of a control that is switched off. | `#8c8075` | 0 |  |
| `text-on-solid` | Words on a filled button or a filled message. | `#fff` | 30 | `#1a1816` 1 |
| `ground` | The lowest layer of a page and what sits directly on it. | `#1a1816` | 1 |  |
| `window` | The whole window, behind everything. | `radial-gradient(circle at center, #242220 0%, #121110 100%)` | 1 |  |
| `window-brightest` | The brightest the background may get behind text. The 3D background has to stay under it, also while it runs. | `#242220` | 0 |  |
| `window-darkest` | The darkest the background may get behind text, which is what matters in a light look. | `#121110` | 0 |  |
| `page-tint` | One layer over the background so that text on a page can be read. | `rgba(20,18,17,0.66)` | 1 |  |
| `side-tint` | The denser layer under a side panel. | `rgba(20,18,17,0.92)` | 2 | `rgba(26,24,22,0.78)` 4, `rgba(26,24,22,0.5)` 3, `rgba(20,18,17,0.97)` 2, `rgba(26,24,22,0.55)` 2, `rgba(16,13,11,0.1)` 1, `rgba(22,20,18,0.65)` 1, `rgba(26,24,22,0.72)` 1, `rgba(26,24,22,0.92)` 1 |
| `panel` | A group of things that belong together, on the page. | `rgba(26,24,22,0.78)` | 114 |  |
| `panel-solid` | Something that lies over the page and must not show it: a menu, a small dialog. | `#16130f` | 1 | `#2e2a25` 5, `#1d1913` 4, `#57534e` 4, `#fef2f2` 3, `#fffbeb` 3, `#1b1a18` 2, `#f0fdf4` 2, `#1a1715` 1, `#1a1917` 1, `#1b1813` 1, `#2c2a24` 1, `#e2e8f0` 1, `#e2f1e7` 1, `#e8f5e9` 1, `#ece9e3` 1, `#eef4fb` 1, `#eef6f0` 1, `#f0faf3` 1, `#fff5f5` 1, `#ffffff` 1 |
| `well` | Set into the page: code, a log, the inside of a field. | `#11100f` | 10 | `#16130f` 5, `#120f0c` 2, `#111110` 1, `#15140f` 1 |
| `control` | A button at rest, and the lighter end of its shading. | `#2a2825` | 7 | `#242220` 4, `#333028` 4, `#2e2d2a` 3, `#2f1a1a` 2, `#3a3834` 1 |
| `control-low` | The darker end of a button's shading. | `#1c1a18` | 7 | `#1f1010` 2, `#11100f` 1, `#1b1a18` 1 |
| `control-quiet` | A chip, a tab or a small choice at rest. | `rgba(26,24,22,0.78)` | 36 |  |
| `control-line` | The edge of a button at rest. | `#3a3530` | 5 | `#0c0b0a` 5, `#4a4540` 5, `#0b0a0a` 2, `#2e2d2a` 1, `#e2e8f0` 1 |
| `control-quiet-line` | The edge of a chip, a tab or a small choice at rest. | `#2e2a25` | 46 |  |
| `field-line` | The edge of a field one types in. | `#2e2a25` | 44 |  |
| `panel-line` | A line all the way around a panel. | `#2e2a25` | 173 | `#16130f` 1, `#1b1a18` 1, `#2e2d2a` 1, `#dedad3` 1 |
| `divider` | A line between two parts. | `#2e2a25` | 98 | `#0b0a0a` 2, `#2e2d2a` 1, `#d1d5db` 1 |
| `divider-soft` | A line between two rows of the same list. | `#252220` | 1 |  |
| `shade` | The dark side of something that stands out. | `rgba(0,0,0,0.5)` | 0 | `rgba(0,0,0,0.22)` 2, `rgba(0,0,0,0.25)` 2, `#00000033` 1, `rgba(0,0,0,0.02)` 1, `rgba(0,0,0,0.08)` 1, `rgba(0,0,0,0.18)` 1, `rgba(0,0,0,0.2)` 1, `rgba(0,0,0,0.35)` 1, `rgba(0,0,0,0.4)` 1, `rgba(0,0,0,0.55)` 1, `rgba(0,0,0,0.7)` 1, `rgba(0,0,0,0.75)` 1 |
| `sheen` | The thin light on the upper edge of something that stands out. | `rgba(255,255,255,0.04)` | 6 | `rgba(255,255,255,0)` 6, `rgba(255,255,255,0.1)` 3, `rgba(255,255,255,0.05)` 2, `rgba(255,255,255,0.25)` 2, `rgba(255,255,255,0.06)` 1, `rgba(255,255,255,0.07)` 1, `rgba(255,255,255,0.08)` 1, `rgba(255,255,255,0.12)` 1, `rgba(255,255,255,0.35)` 1 |
| `loading` | A row that is still loading. | `rgba(140,128,117,.10)` | 2 |  |
| `loading-light` | The light that runs over a row while it loads. | `rgba(140,128,117,.22)` | 1 |  |
| `key-text` | A key in the row of keys at the bottom. | `#c2b7ad` | 0 |  |
| `key-line` | The edge around a key in the row of keys. | `#2e2a25` | 0 |  |

### Actions, hover, focus, selected and messages

| Name | What it is for | Today | Uses | Near duplicates, with uses |
|---|---|---|---:|---|
| `action` | The filled button one is meant to press. | `#ca8a04` | 31 |  |
| `action-low` | The darker end of a filled button's shading. | `#b07803` | 5 | `#7a5200` 7, `#a16207` 2 |
| `action-text` | Words that do something or stand out: a link, a count. | `#ca8a04` | 24 |  |
| `action-text-low` | The quieter form of such words. | `#b07803` | 55 |  |
| `action-line` | A line that points something out without selecting it. | `#ca8a04` | 55 | `#b07803` 7, `#efd9d0` 6, `#e5c9bd` 4 |
| `action-fill` | A faint ground that points something out. | `rgba(202,138,4,0.12)` | 73 | `rgba(202,138,4,0.3)` 2, `rgba(200,105,74,0.22)` 1, `rgba(200,105,74,0.28)` 1, `rgba(200,105,74,0.34)` 1, `rgba(202,138,4,0.35)` 1 |
| `hover-action` | The filled button while one points at it. | `#b07803` | 13 | `#dba012` 4 |
| `hover-text` | Words while one points at them. | `#b07803` | 19 | `#ca8a04` 3 |
| `hover-outline` | The edge of a control while one points at it. | `#ca8a04` | 33 | `#b07803` 9 |
| `hover-edge` | A bar on one side while one points at something. | `#ca8a04` | 0 | `#b07803` 1 |
| `hover-fill` | The ground of something while one points at it. | `rgba(202,138,4,0.12)` | 10 |  |
| `focus` | The line around what the keyboard is on. | `#ca8a04` | 13 | `#4a90e2` 5, `#b07803` 2, `#ea580c` 1 |
| `focus-ring` | The soft ring outside that line. | `rgba(202,138,4,0.12)` | 9 | `rgba(234,88,12,0.35)` 1 |
| `selected` | The ground of the one thing that is selected, where it is a button or a tab. | `#ca8a04` | 15 |  |
| `selected-low` | The same ground where it has to be one colour, because it is one end of a shading. | `#ca8a04` | 0 |  |
| `selected-fill-low` | The faint ground of what is selected where it is one end of a shading. | `rgba(80,50,0,0.6)` | 1 | `rgba(202,138,4,0.12)` 4, `rgba(202,138,4,0.55)` 1, `rgba(202,138,4,0.7)` 1, `rgba(30,20,0,0.55)` 1, `rgba(40,25,0,0.35)` 1, `rgba(40,25,0,0.5)` 1, `rgba(60,40,0,0.65)` 1, `rgba(80,50,0,0.45)` 1 |
| `selected-text` | Words on that ground. | `#fff` | 15 |  |
| `selected-fill` | The ground of the selected line of a list. | `rgba(202,138,4,0.12)` | 8 | `rgba(202,138,4,0.18)` 1, `rgba(217,158,22,0.18)` 1, `rgba(40,32,0,0.65)` 1 |
| `selected-ink` | Words of the selected thing where it has no ground of its own. | `#ca8a04` | 2 | `#b07803` 4 |
| `selected-outline` | The edge all the way around what is selected. | `#ca8a04` | 28 | `#b07803` 1 |
| `selected-edge` | The bar on one side of what is selected. | `#ca8a04` | 5 | `#d99e16` 1, `#ea580c` 1 |
| `selected-glow` | Light around the bar of what is selected. | `none` | 0 |  |
| `good` | Words that say something is right or done. | `#4ade80` | 14 | `#2f8f5b` 12, `#166534` 3, `#15803d` 2, `#2e7d32` 2, `#14532d` 1, `#2f7d3f` 1, `#86efac` 1, `#99f6e4` 1 |
| `good-strong` | The stronger form, for a sign or a bar. | `#16a34a` | 20 | `#2f8f5b` 5, `#14532d` 1, `#22c55e` 1 |
| `good-solid` | A filled button or badge that says so. | `#16a34a` | 8 | `#15803d` 1, `#22c55e` 1, `#2f8f5b` 1 |
| `good-fill` | The faint ground under such words. | `rgba(22,163,74,0.18)` | 7 | `rgba(22,163,74,0.1)` 4, `rgba(22,163,74,0.12)` 2, `#bbf7d0` 1, `#dcfce7` 1, `rgba(22,163,74,0.08)` 1, `rgba(22,163,74,0.15)` 1, `rgba(22,163,74,0.35)` 1, `rgba(22,163,74,0.6)` 1, `rgba(34,139,87,0.18)` 1, `rgba(34,197,94,0.08)` 1, `rgba(60,138,76,0.1)` 1, `rgba(92,138,92,0.32)` 1 |
| `good-line` | The edge of such a message. | `rgba(22,163,74,0.35)` | 3 | `rgba(22,163,74,0.4)` 2, `#166534` 1, `#86efac` 1, `#a3d9b1` 1, `#a5d6a7` 1, `#bbf7d0` 1, `#c5e3ce` 1, `rgba(22,163,74,0.28)` 1, `rgba(22,163,74,0.3)` 1, `rgba(34,197,94,0.35)` 1, `rgba(60,138,76,0.4)` 1 |
| `warn` | Words that ask for attention. | `#fbbf24` | 18 | `#92400e` 10, `#b45309` 7, `#b8860b` 3, `#854d0e` 2, `#78350f` 1, `#7a5b00` 1, `#8a4f1d` 1, `#a86a12` 1, `#b06a2e` 1, `#b07d22` 1 |
| `warn-strong` | The stronger form, for a sign or a bar. | `#ea580c` | 21 | `#d4a017` 2, `#d9a441` 2, `#b45309` 1, `#c08a2e` 1, `rgba(202,138,4,0.3)` 1, `rgba(202,138,4,0.35)` 1 |
| `warn-solid` | A filled button or badge that asks for attention. | `#d9a441` | 2 | `#fde68a` 6, `#ea580c` 3, `#c98a1a` 1, `#ca8a04` 1, `#d97a06` 1 |
| `warn-fill` | The faint ground under such words. | `rgba(202,138,4,0.10)` | 9 | `rgba(202,138,4,0.14)` 4, `rgba(202,138,4,0.08)` 3, `rgba(202,138,4,0.18)` 2, `rgba(202,138,4,0.22)` 2, `rgba(217,158,22,0.18)` 2, `#fef3c7` 1, `#fef9c3` 1, `rgba(192,138,46,0.14)` 1, `rgba(201,138,26,0.1)` 1, `rgba(202,138,4,0.05)` 1, `rgba(202,138,4,0.06)` 1, `rgba(202,138,4,0.12)` 1, `rgba(202,138,4,0.15)` 1, `rgba(202,138,4,0.3)` 1, `rgba(217,119,6,0.1)` 1, `rgba(217,119,6,0.18)` 1, `rgba(217,158,22,0.1)` 1, `rgba(234,88,12,0.15)` 1, `rgba(253,230,138,0.28)` 1 |
| `warn-line` | The edge of such a message. | `rgba(202,138,4,0.35)` | 6 | `#fde68a` 5, `rgba(202,138,4,0.3)` 5, `rgba(202,138,4,0.4)` 4, `rgba(202,138,4,0.45)` 4, `rgba(202,138,4,0.5)` 3, `#fcd34d` 2, `#c98a1a` 1, `#f59e0b` 1, `rgba(202,138,4,0.28)` 1, `rgba(217,119,6,0.4)` 1, `rgba(217,158,22,0.45)` 1, `rgba(234,88,12,0.4)` 1 |
| `danger` | Words that say something is wrong or cannot be undone. | `#f87171` | 13 | `#c0392b` 12, `#b91c1c` 4, `#9a3526` 3, `#7f1d1d` 2, `#b0432e` 2, `#d4332b` 2, `#ef4444` 2, `#b3261e` 1, `#b42318` 1, `#b4452f` 1, `#fca5a5` 1 |
| `danger-strong` | The stronger form, for a sign or a bar. | `#dc2626` | 37 | `#d4332b` 3, `#8f1d1d` 2, `#b4452f` 2, `rgba(220,38,38,0.5)` 2, `#450a0a` 1, `#b0432e` 1, `rgba(100,10,10,0.7)` 1, `rgba(80,10,10,0.6)` 1 |
| `danger-solid` | A filled button that cannot be undone. | `#b91c1c` | 2 | `#dc2626` 6, `#991b1b` 3, `#7f1d1d` 2, `#c0392b` 2, `#d4332b` 2 |
| `danger-fill` | The faint ground under such words. | `rgba(220,38,38,0.10)` | 4 | `rgba(220,38,38,0.08)` 5, `rgba(176,67,46,0.2)` 3, `rgba(176,67,46,0.12)` 2, `rgba(212,51,43,0.08)` 2, `rgba(220,38,38,0.14)` 2, `#3f0f0a` 1, `#fecaca` 1, `#fee2e2` 1, `rgba(154,53,38,0.12)` 1, `rgba(176,67,46,0.14)` 1, `rgba(176,67,46,0.18)` 1, `rgba(176,67,46,0.22)` 1, `rgba(185,28,28,0.45)` 1, `rgba(192,57,43,0.1)` 1, `rgba(212,51,43,0.1)` 1, `rgba(220,38,38,0.06)` 1, `rgba(220,38,38,0.12)` 1, `rgba(220,38,38,0.15)` 1, `rgba(220,38,38,0.22)` 1 |
| `danger-line` | The edge of such a message. | `rgba(220,38,38,0.4)` | 2 | `#c0392b` 7, `#b91c1c` 3, `#d4332b` 3, `#e3b7ac` 3, `#fecaca` 2, `#b42318` 1, `#d9b3ad` 1, `#dc2626` 1, `#f5c0c0` 1, `#fca5a5` 1, `rgba(154,53,38,0.45)` 1, `rgba(176,67,46,0.3)` 1, `rgba(185,28,28,0.4)` 1, `rgba(185,28,28,0.5)` 1, `rgba(212,51,43,0.45)` 1, `rgba(220,38,38,0.28)` 1, `rgba(220,38,38,0.45)` 1 |
| `info` | Words that only tell. | `#7ca8e0` | 6 | `#2f5f9e` 2, `#60a5fa` 2, `#1e3a8a` 1, `#1e40af` 1, `#2563eb` 1, `#334155` 1, `#4a5da0` 1, `#93c5fd` 1 |
| `info-solid` | A filled sign or bar that only tells. | `#4a90e2` | 1 |  |
| `info-fill` | The faint ground under such words. | `rgba(47,95,158,0.18)` | 3 | `rgba(47,95,158,0.2)` 2, `rgba(74,144,226,0.12)` 2, `#bfdbfe` 1, `#dbeafe` 1, `rgba(120,170,255,0.28)` 1, `rgba(120,170,255,0.62)` 1, `rgba(15,23,42,0.06)` 1, `rgba(37,99,235,0.18)` 1, `rgba(47,95,158,0.22)` 1, `rgba(59,130,246,0.06)` 1, `rgba(59,130,246,0.08)` 1, `rgba(59,130,246,0.1)` 1, `rgba(74,144,226,0.08)` 1, `rgba(91,111,176,0.12)` 1 |
| `info-line` | The edge of such a message. | `rgba(59,130,246,0.35)` | 2 | `#4a90e2` 3, `#2f5f9e` 1, `#5b6fb0` 1, `#5eead4` 1, `#93c5fd` 1, `#bfdbfe` 1, `#c2d4ec` 1, `rgba(47,95,158,0.4)` 1 |
| `question` | Words about something that is still open. | `#c4b5fd` | 3 | `#6a1b9a` 1, `#6a4aa0` 1, `#c084fc` 1 |
| `question-fill` | The faint ground under such words. | `rgba(167,139,250,0.12)` | 0 | `#f3e8ff` 1, `rgba(107,33,168,0.2)` 1, `rgba(122,91,176,0.12)` 1 |
| `question-line` | The edge of such a message. | `#a78bfa` | 2 | `#7a5bb0` 1, `#ce93d8` 1 |

### Severity, decisions and markers

| Name | What it is for | Today | Uses | Near duplicates, with uses |
|---|---|---|---:|---|
| `severity-critical` | The word on a critical badge. | `#fca5a5` | 1 |  |
| `severity-critical-fill` | The ground of a critical badge. | `rgba(220,38,38,.18)` | 1 |  |
| `severity-critical-line` | The edge of a critical badge. | `rgba(220,38,38,.5)` | 1 |  |
| `severity-critical-edge` | The bar at the start of a critical row. | `#dc2626` | 0 |  |
| `severity-critical-row` | The faint ground of a critical row. | `rgba(212,51,43,0.06)` | 1 |  |
| `row-held-stripe` | The stronger stripe across a row held from the export. | `rgba(220,38,38,0.26)` | 1 |  |
| `row-held-stripe-low` | The fainter stripe between two of those. | `rgba(220,38,38,0.10)` | 1 |  |
| `row-carried-opacity` | How much of a carried row is left. | `.65` | 1 |  |
| `row-carried-text` | The words of a carried row. | `#d4d4d4` | 0 |  |
| `severity-critical-sign` | The sign before the word. | `""` | 0 |  |
| `severity-high` | The word on a high badge. | `#fdba74` | 1 |  |
| `severity-high-fill` | The ground of a high badge. | `rgba(234,88,12,.18)` | 1 |  |
| `severity-high-line` | The edge of a high badge. | `rgba(234,88,12,.5)` | 1 |  |
| `severity-high-edge` | The bar of a high finding. | `#ea580c` | 0 |  |
| `severity-high-sign` | The sign before the word. | `""` | 0 |  |
| `severity-medium` | The word on a medium badge. | `#fde68a` | 1 |  |
| `severity-medium-fill` | The ground of a medium badge. | `rgba(202,138,4,.18)` | 1 |  |
| `severity-medium-line` | The edge of a medium badge. | `rgba(202,138,4,.5)` | 1 |  |
| `severity-medium-edge` | The bar of a medium finding. | `#ca8a04` | 0 |  |
| `severity-medium-sign` | The sign before the word. | `""` | 0 |  |
| `severity-low` | The word on a low badge. | `#c2b7ad` | 0 |  |
| `severity-low-fill` | The ground of a low badge. | `rgba(140,128,117,.18)` | 1 |  |
| `severity-low-line` | The edge of a low badge. | `#2e2a25` | 1 |  |
| `severity-low-edge` | The bar of a low finding. | `#8c8075` | 0 |  |
| `severity-low-sign` | The sign before the word. | `""` | 0 |  |
| `severity-info` | The word on a badge that only informs. | `#c2b7ad` | 0 |  |
| `severity-info-fill` | The ground of a badge that only informs. | `rgba(140,128,117,.18)` | 0 |  |
| `severity-info-line` | The edge of a badge that only informs. | `#2e2a25` | 0 |  |
| `severity-info-edge` | The bar of a finding that only informs. | `#8c8075` | 0 |  |
| `severity-info-sign` | The sign before the word. | `""` | 0 |  |
| `badge-fill` | The ground of a badge that says nothing special. | `rgba(140,128,117,0.18)` | 3 | `rgba(140,128,117,0.1)` 1, `rgba(200,190,180,0.5)` 1 |
| `decision-undecided` | No decision yet. | `#8c8075` | 0 |  |
| `decision-confirmed` | Confirmed. | `#16a34a` | 1 |  |
| `decision-ignored` | Ignored. | `#16a34a` | 0 |  |
| `decision-false-positive` | False positive. | `#16a34a` | 0 |  |
| `decision-debt-now` | Tech debt, now. | `#16a34a` | 0 |  |
| `decision-debt-later` | Tech debt, later. | `#16a34a` | 0 |  |
| `decision-merged` | Merged into another finding. | `#16a34a` | 0 |  |
| `decision-put-back` | Put back after the engine dropped it. | `#16a34a` | 0 |  |
| `decision-stale` | The code changed after the decision. | `#ea580c` | 1 |  |
| `marker-escalated-fill` | The ground of the escalated marker. | `#ca8a04` | 1 |  |
| `marker-escalated-text` | The word on the escalated marker. | `#1a1816` | 1 |  |
| `marker-escalated-edge` | The bar of an escalated row. | `#ca8a04` | 1 |  |
| `marker-candidate` | Below the line for escalation. | `#ca8a04` | 1 |  |
| `marker-held` | Held from the export. | `#dc2626` | 1 |  |
| `marker-outlier` | Differs from the rest of its group. | `#ea580c` | 1 |  |
| `marker-new` | New since the decision. | `#ea580c` | 1 |  |
| `marker-stale-fill` | The ground of the stale and the moved marker. | `#3a3530` | 1 |  |
| `marker-edited` | Edited by the reviewer. | `#16a34a` | 1 |  |

### The table

| Name | What it is for | Today | Uses | Near duplicates, with uses |
|---|---|---|---:|---|
| `chorale-surface` | The table, and the cells that stay while it scrolls. | `rgba(22,19,15,0.78)` | 0 |  |
| `chorale-text` | Words in a cell. | `#d4d4d4` | 0 |  |
| `chorale-text-muted` | The page count and the labels of the bar. | `#a0a0a0` | 0 |  |
| `chorale-text-subtle` | The empty table and the counts of a group. | `#8a8a8a` | 0 |  |
| `chorale-text-disabled` | A control of the table that is switched off. | `#6b6b6b` | 0 |  |
| `chorale-border` | The lines that hold the table together. | `#3c3c3c` | 0 |  |
| `chorale-divider` | The line between two rows. | `#2e2e2e` | 0 |  |
| `chorale-separator-color` | The line under a cell. | `#2e2a25` | 0 |  |
| `chorale-header-bg` | Behind the column names. It must cover the rows that scroll under it. | `rgba(16,13,11,0.88)` | 0 |  |
| `chorale-toolbar-bg` | Behind the bar of the table and its page buttons. | `rgba(16,13,11,0.88)` | 0 |  |
| `chorale-row-bg` | A row at rest. | `rgba(22,19,15,0.60)` | 0 |  |
| `chorale-row-hover-bg` | A row one points at. The library has the name but does not use it yet. | `#2a2d2e` | 0 |  |
| `chorale-row-selected-bg` | The selected row. The library paints it on the row and again on every cell. | `#264f78` | 0 |  |
| `chorale-row-selected-divider` | The line under a selected row. | `#3a5a80` | 0 |  |
| `chorale-accent` | The library's own signs and edges: sorting, the open and close arrow. | `#64a4ec` | 0 |  |
| `chorale-accent-contrast` | Words on a ground of that colour. | `#10243e` | 0 |  |
| `chorale-accent-strong` | The line under the bar for several selected rows. | `#4d7fd6` | 0 |  |
| `chorale-active-cell-outline` | Around the cell or the group the keyboard is on. | `#3794ff` | 0 |  |
| `chorale-range-bg` | Over a range of selected cells. | `rgba(55,148,255,0.18)` | 0 |  |
| `chorale-input-bg` | Inside a field of the table. | `#3c3c3c` | 0 |  |
| `chorale-input-border` | Around a field of the table. | `#4f4f4f` | 0 |  |
| `chorale-popover-bg` | Behind a list the table opens. | `#252526` | 0 |  |
| `chorale-popover-shadow` | Under a list the table opens. | `0 2px 8px rgba(0,0,0,0.6)` | 0 |  |
| `chorale-frozen-shadow-color` | Beside the columns that stay. | `rgba(0,0,0,0.55)` | 0 |  |
| `chorale-frozen-divider-shadow` | The whole shadow beside the columns that stay. | `3px 0 4px -2px rgba(0,0,0,0.5)` | 0 |  |
| `chorale-button-bg` | A page button. | `#2d2d30` | 0 |  |
| `chorale-button-disabled-bg` | A page button that is switched off. | `#2a2a2a` | 0 |  |
| `chorale-group-header-bg` | Behind the name of a group of rows. | `#263246` | 0 |  |
| `chorale-group-header-border` | The line under the name of a group. | `#3a4a66` | 0 |  |
| `chorale-error` | What is wrong with a value typed into the table. | `#f48771` | 0 |  |
| `chorale-badge-green-bg` | The ground of a green badge. | `#1c3d31` | 0 |  |
| `chorale-badge-green-text` | The word on a green badge. | `#6ee7b7` | 0 |  |
| `chorale-badge-yellow-bg` | The ground of a yellow badge. | `#3d3320` | 0 |  |
| `chorale-badge-yellow-text` | The word on a yellow badge. | `#fcd34d` | 0 |  |
| `chorale-badge-red-bg` | The ground of a red badge. | `#421c1c` | 0 |  |
| `chorale-badge-red-text` | The word on a red badge. | `#fca5a5` | 0 |  |
| `chorale-badge-gray-bg` | The ground of a gray badge. | `#34373c` | 0 |  |
| `chorale-badge-gray-text` | The word on a gray badge. | `#d1d5db` | 0 |  |
| `chorale-badge-default-bg` | The ground of a badge without a colour. | `#3a3d41` | 0 |  |
| `chorale-badge-default-text` | The word on a badge without a colour. | `#e5e7eb` | 0 |  |
| `chorale-badge-orange-bg` | The ground of an orange badge. Today the library's light one shows on the dark table. | `#ffedd5` | 0 |  |
| `chorale-badge-orange-text` | The word on an orange badge. | `#9a3412` | 0 |  |
| `chorale-badge-blue-bg` | The ground of a blue badge. Today the library's light one shows on the dark table. | `#dbeafe` | 0 |  |
| `chorale-badge-blue-text` | The word on a blue badge. | `#1e40af` | 0 |  |
| `chorale-badge-purple-bg` | The ground of a purple badge. Today the library's light one shows on the dark table. | `#ede9fe` | 0 |  |
| `chorale-badge-purple-text` | The word on a purple badge. | `#5b21b6` | 0 |  |
| `table-backdrop` | A soft dark place under the table where the background is busy. | `rgba(26,24,22,0.78)` | 1 |  |
| `table-frame` | The line around the whole table. | `#2e2a25` | 1 |  |
| `table-head-text` | The names of the columns. | `#d4d4d4` | 0 |  |
| `row-hover-band` | The light on a row one points at. | `rgba(255,255,255,0.03)` | 1 |  |
| `row-hover-edge` | The bar at the start of a row one points at. | `transparent` | 0 |  |
| `row-selected-band` | The light on the selected row. | `#264f78` | 0 |  |
| `row-selected-text` | Words on the selected row. | `#d4d4d4` | 0 |  |
| `row-selected-edge` | The bar at the start of the selected row. | `transparent` | 0 |  |

### Type, spacing, corners and shadows

| Name | What it is for | Today | Uses | Near duplicates, with uses |
|---|---|---|---:|---|
| `font-text` | Everything one reads. | `"Inter", "Camerata Sans Fallback", system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif` | 1 | `-apple-system,blinkmacsystemfont,"Camerata Sans Fallback",system-ui,sans-serif` 1 |
| `font-title` | Titles and the names on buttons and tabs. | `"Courier Prime", ui-monospace, monospace` | 7 |  |
| `font-code` | Code, paths and ids. | `ui-monospace, SFMono-Regular, Menlo, monospace` | 114 | `ui-monospace,"SFMono-Regular",consolas,monospace` 9, `"Courier Prime",ui-monospace,sfmono-regular,menlo,monospace` 3, `ui-monospace,monospace` 2 |
| `heading-case` | Whether a heading is in capitals. | `none` | 0 |  |
| `label-case` | Whether the small heading over a section is in capitals. | `uppercase` | 76 |  |
| `heading-spacing` | Between the letters of a heading. | `-.02em` | 2 | `-0.01em` 5, `-0.017em` 1 |
| `label-spacing` | Between the letters of a small heading. | `.04em` | 27 | `0.05em` 14, `0.06em` 10, `0.03em` 8, `0.07em` 5, `0.08em` 3, `0.02em` 1, `0.14em` 1 |
| `table-head-spacing` | Between the letters of a column name. More would not fit the columns. | `.02em` | 2 | `0.03em` 2, `0.05em` 1 |
| `control-spacing` | Between the letters on a button, a tab and a menu line. | `.02em` | 9 | `0.03em` 8, `0.05em` 8, `0.04em` 7, `0.01em` 2, `0.06em` 2 |
| `size-mark` | The marker chips of a row. | `10px` | 40 | `10.5px` 41, `9.5px` 4, `9px` 3 |
| `size-label` | Small headings and counts. | `11px` | 109 | `11.5px` 65 |
| `size-small` | Table cells and hints. | `12px` | 222 | `12.5px` 141 |
| `size-body` | Running text and buttons. | `13px` | 159 | `13.5px` 26 |
| `size-lead` | The first line of a section. | `14px` | 40 | `15px` 12, `14.5px` 5 |
| `size-field` | The large fields and buttons of a form. | `16px` | 12 | `17px` 6, `15.5px` 5, `16.5px` 1 |
| `size-heading` | The name of a section. | `18px` | 5 | `19px` 3, `20px` 3, `17.5px` 2 |
| `size-figure` | A number that stands alone. | `22px` | 2 |  |
| `size-title` | The title of a page. | `34px` | 2 |  |
| `space-1` | The smallest step: inside a chip. | `2px` | 111 | `3px` 66, `1px` 43 |
| `space-2` | Between a sign and its word. | `4px` | 200 | `5px` 68 |
| `space-3` | Between small things in a row. | `6px` | 271 | `7px` 64 |
| `space-4` | Between buttons. | `8px` | 372 | `9px` 92 |
| `space-5` | Inside a table cell or a small panel. | `10px` | 323 | `11px` 52 |
| `space-6` | Between the parts of a panel. | `12px` | 223 | `14px` 128, `13px` 11 |
| `space-7` | Inside a panel. | `16px` | 130 | `18px` 44, `20px` 33, `15px` 3, `17px` 1 |
| `space-8` | Between sections. | `24px` | 20 | `22px` 17, `28px` 10, `26px` 5 |
| `space-9` | Around a page. | `32px` | 4 | `40px` 6, `30px` 5, `180px` 2, `44px` 2, `80px` 2, `112px` 1, `118px` 1, `48px` 1, `56px` 1, `88px` 1 |
| `corner-small` | Chips, fields and the edge of a table. | `5px` | 33 | `6px` 43, `4px` 29, `3px` 14, `2px` 1 |
| `corner-medium` | Buttons and cards. | `8px` | 81 | `10px` 46, `7px` 28, `9px` 24 |
| `corner-large` | Large panels and dialogs. | `12px` | 9 | `11px` 3, `18px` 3, `20px` 3, `14px` 2, `16px` 2, `28px` 1, `36px` 1 |
| `corner-pill` | Round at both ends. | `999px` | 52 | `99px` 1 |
| `raise-panel` | Under a panel. | `0 1px 2px rgba(0,0,0,.18), 0 10px 30px rgba(0,0,0,.28)` | 1 | `0 8px 28px rgba(0,0,0,0.18)` 2, `0 10px 28px rgba(0,0,0,0.45),inset 0 1px 0 rgba(255,255,255,0.04)` 1, `0 10px 28px rgba(0,0,0,0.55),inset 0 1px 0 rgba(255,255,255,0.04)` 1, `0 12px 30px rgba(0,0,0,0.65),inset 0 1px 0 rgba(255,255,255,0.04),inset 0 -1px 3px rgba(0,0,0,0.45)` 1, `0 6px 18px rgba(0,0,0,0.12)` 1, `0 6px 18px rgba(0,0,0,0.35),inset 0 1px 0 rgba(255,255,255,0.06)` 1, `0 6px 20px rgba(0,0,0,0.25)` 1, `0 8px 24px rgba(0,0,0,0.5)` 1 |
| `raise-over` | Under something that lies over the page. | `0 15px 40px rgba(0,0,0,0.75), inset 0 2px 0 rgba(255,255,255,0.05)` | 1 | `0 15px 40px rgba(0,0,0,0.65),inset 0 1px 0 rgba(255,255,255,0.04),inset 0 -1px 3px rgba(0,0,0,0.35)` 1 |
| `raise-control` | Under a button. | `0 2px 6px rgba(0,0,0,0.45), inset 0 1px 0 rgba(255,255,255,0.06)` | 1 | `0 3px 8px rgba(0,0,0,0.45),inset 0 1px 0 rgba(255,255,255,0.12)` 3, `0 2px 4px rgba(0,0,0,0.4)` 2, `0 2px 5px rgba(0,0,0,0.4)` 2, `1px 1px 3px rgba(0,0,0,0.5)` 2, `0 -2px 10px rgba(0,0,0,0.15)` 1, `0 1px 3px rgba(0,0,0,0.45)` 1, `0 2px 10px rgba(0,0,0,0.35)` 1, `0 2px 5px rgba(0,0,0,0.4),inset 0 1px 0 rgba(255,255,255,0.05)` 1, `0 2px 6px rgba(0,0,0,0.18),inset 0 1px 0 rgba(255,255,255,0.04)` 1, `0 2px 6px rgba(0,0,0,0.22)` 1, `0 2px 6px rgba(0,0,0,0.45)` 1, `0 3px 10px rgba(0,0,0,0.28)` 1, `0 3px 8px rgba(0,0,0,0.4),inset 0 1px 0 rgba(255,255,255,0.12)` 1, `0 3px 8px rgba(0,0,0,0.5),inset 0 1px 0 rgba(255,255,255,0.15)` 1, `0 4px 10px rgba(0,0,0,0.5),inset 0 1px 0 rgba(255,255,255,0.08)` 1, `0 4px 12px rgba(0,0,0,0.35)` 1, `0 4px 12px rgba(0,0,0,0.35),inset 0 1px 0 rgba(255,255,255,0.05)` 1, `0 4px 14px rgba(0,0,0,0.3),inset 0 1px 0 rgba(255,255,255,0.04)` 1, `0 4px 14px rgba(0,0,0,0.35),inset 0 1px 0 rgba(255,255,255,0.04)` 1, `0 4px 15px rgba(0,0,0,0.55)` 1, `0 4px 16px rgba(0,0,0,0.55)` 1, `0 5px 14px rgba(0,0,0,0.5)` 1, `0 5px 14px rgba(0,0,0,0.5),inset 0 1px 0 rgba(255,255,255,0.14)` 1, `0 5px 14px rgba(0,0,0,0.55),inset 0 1px 0 rgba(255,255,255,0.14)` 1 |
| `raise-pressed` | A button while it is pressed. | `0 1px 3px rgba(0,0,0,0.4), inset 0 2px 5px rgba(0,0,0,0.5)` | 2 | `0 1px 3px rgba(0,0,0,0.4)` 1 |
| `sink-field` | Inside a field. | `inset 0 2px 4px rgba(0,0,0,0.7)` | 1 | `inset 0 1.5px 3px rgba(0,0,0,0.3)` 1, `inset 0 1px 0 rgba(255,255,255,0.06)` 1, `inset 0 1px 1px rgba(0,0,0,0.2)` 1, `inset 0 2px 6px rgba(0,0,0,0.7)` 1 |
| `glow-heading` | Light around a title. | `none` | 0 |  |
| `glow-button` | Behind the words on a filled button. | `0 1px 2px rgba(0,0,0,0.5)` | 4 | `0 1px 2px rgba(0,0,0,0.4)` 1 |

### Motion, screens, overlays and the machine

| Name | What it is for | Today | Uses | Near duplicates, with uses |
|---|---|---|---:|---|
| `time-touch` | The answer to a press. | `.15s` | 52 | `0.12s` 13, `0.1s` 1, `150ms` 1 |
| `time-hover` | The answer to pointing at something. | `.25s` | 18 | `0.2s` 19, `0.22s` 8, `0.3s` 5, `0.18s` 1 |
| `time-move` | Something that slides or grows. | `.6s` | 5 | `0.4s` 2, `0.5s` 2, `0.9s` 1 |
| `curve` | How a change starts and lands. | `cubic-bezier(.22,.61,.36,1)` | 1 |  |
| `row-light-time` | The light of a row coming and going. | `0s` | 0 |  |
| `menu-bar-time` | The bar that slides from one menu line to the next, if the owner picks it. | `0s` | 0 |  |
| `menu-bar-curve` | How that bar starts and lands. | `cubic-bezier(.22,.61,.36,1)` | 0 |  |
| `screen-in-time` | A screen coming in. | `0s` | 0 |  |
| `screen-out-time` | A screen going out. | `0s` | 0 |  |
| `screen-shift` | From how far to the side a screen comes in. | `0px` | 0 |  |
| `overlay-in-time` | An overlay coming in. | `0s` | 0 |  |
| `overlay-out-time` | An overlay going out. | `0s` | 0 |  |
| `overlay-shift` | From how far to the side an overlay comes in. | `0px` | 0 |  |
| `overlay-tint` | Over the screen while an overlay is open. | `rgba(27,26,24,.34)` | 2 | `rgba(27,26,24,0.45)` 2, `rgba(16,13,11,0.28)` 1 |
| `overlay-blur` | What an overlay does to the screen under it. | `none` | 0 |  |
| `recede-opacity` | How much of the screen is left while an overlay is open. | `1` | 0 |  |
| `recede-scale` | How far the screen steps back. | `1` | 0 |  |
| `recede-shift` | How far the screen moves aside. | `0px` | 0 |  |
| `machine-cabinet` | 3D background: the body of the machine. | `#121110` | 0 |  |
| `machine-drum-face` | 3D background: the face of a drum. | `#732218` | 0 |  |
| `machine-light` | 3D background: the one light. | `#ffe2b0` | 0 |  |
| `machine-shadow` | 3D background: how strong the shadows are, from 0 to 1. | `0.95` | 0 |  |
| `machine-veil` | How much the background is covered while nothing runs. | `0.28` | 1 |  |
| `machine-veil-running` | How much the background is covered while something runs. | `0.10` | 1 |  |

### Every value as it stands in the file

**Colours:** `#ffffff` 49, `#c0392b` 21, `#fbbf24` 19, `#2f8f5b` 18, `#4ade80` 15, `#f87171` 15, `rgba(0,0,0,0.5)` 15, `rgba(0,0,0,0.4)` 14, `#dc2626` 13, `rgba(255,255,255,0.04)` 13, `#fde68a` 12, `#11100f` 11, `#2e2a25` 11, `#92400e` 10, `#b91c1c` 10, `#d4332b` 10, `#4a90e2` 9, `rgba(202,138,4,0.1)` 9, `rgba(202,138,4,0.3)` 9, `#16130f` 8, `#b45309` 8, `#ea580c` 8, `rgba(0,0,0,0.45)` 8, `rgba(202,138,4,0.35)` 8, `rgba(22,163,74,0.18)` 8, `#1c1a18` 7, `#2a2825` 7, `#7a5200` 7, `rgba(0,0,0,0.35)` 7, `rgba(26,24,22,0.78)` 7, `#2e2d2a` 6, `#3a3530` 6, `#7ca8e0` 6, `#7f1d1d` 6, `#eae3db` 6, `#efd9d0` 6, `rgba(255,255,255,0)` 6, `#0c0b0a` 5, `#242220` 5, `#4a4540` 5, `#991b1b` 5, `#ca8a04` 5, `rgba(0,0,0,0.18)` 5, `rgba(0,0,0,0.55)` 5, `rgba(220,38,38,0.08)` 5, `rgba(220,38,38,0.1)` 5, `rgba(255,255,255,0.05)` 5, `rgba(255,255,255,0.06)` 5, `rgba(255,255,255,0.12)` 5, `#0b0a0a` 4, `#166534` 4, `#1a1816` 4, `#1b1a18` 4, `#1d1913` 4, `#333028` 4, `#3c3b37` 4, `#57534e` 4, `#78716c` 4, `#a16207` 4, `#d9a441` 4, `#dba012` 4, `#e5c9bd` 4, `#f97316` 4, `rgba(0,0,0,0.6)` 4, `rgba(0,0,0,0.7)` 4, `rgba(140,128,117,0.18)` 4, `rgba(202,138,4,0.14)` 4, `rgba(202,138,4,0.18)` 4, `rgba(202,138,4,0.4)` 4, `rgba(202,138,4,0.45)` 4, `rgba(202,138,4,0.5)` 4, `rgba(22,163,74,0.1)` 4, `rgba(22,163,74,0.35)` 4, `#15803d` 3, `#16a34a` 3, `#2f5f9e` 3, `#64748b` 3, `#854d0e` 3, `#9a3526` 3, `#b0432e` 3, `#b42318` 3, `#b4452f` 3, `#b8860b` 3, `#c4b5fd` 3, `#cbd5e1` 3, `#e3b7ac` 3, `#fca5a5` 3, `#fecaca` 3, `#fef2f2` 3, `#fffbeb` 3, `rgba(0,0,0,0.22)` 3, `rgba(0,0,0,0.25)` 3, `rgba(0,0,0,0.9)` 3, `rgba(140,128,117,0.1)` 3, `rgba(176,67,46,0.2)` 3, `rgba(202,138,4,0.08)` 3, `rgba(217,158,22,0.18)` 3, `rgba(220,38,38,0.5)` 3, `rgba(255,255,255,0.1)` 3, `rgba(26,24,22,0.5)` 3, `rgba(47,95,158,0.18)` 3, `#120f0c` 2, `#121110` 2, `#14532d` 2, `#1a1917` 2, `#1a1918` 2, `#1f1010` 2, `#22c55e` 2, `#2e2b27` 2, `#2e7d32` 2, `#2f1a1a` 2, `#443f38` 2, `#60a5fa` 2, `#6c6862` 2, `#86efac` 2, `#8c8075` 2, `#8f1d1d` 2, `#93c5fd` 2, `#a78bfa` 2, `#bbf7d0` 2, `#bfdbfe` 2, `#c2410c` 2, `#c98a1a` 2, `#d4a017` 2, `#e2e8f0` 2, `#ece9e3` 2, `#ef4444` 2, `#f0fdf4` 2, `#fcd34d` 2, `rgba(0,0,0,0.12)` 2, `rgba(0,0,0,0.15)` 2, `rgba(0,0,0,0.2)` 2, `rgba(0,0,0,0.28)` 2, `rgba(0,0,0,0.3)` 2, `rgba(0,0,0,0.65)` 2, `rgba(0,0,0,0.75)` 2, `rgba(0,0,0,0.95)` 2, `rgba(16,13,11,0.88)` 2, `rgba(176,67,46,0.12)` 2, `rgba(20,18,17,0.92)` 2, `rgba(20,18,17,0.97)` 2, `rgba(202,138,4,0.12)` 2, `rgba(202,138,4,0.22)` 2, `rgba(212,51,43,0.08)` 2, `rgba(22,163,74,0.12)` 2, `rgba(22,163,74,0.4)` 2, `rgba(22,19,15,0.86)` 2, `rgba(220,38,38,0.14)` 2, `rgba(220,38,38,0.18)` 2, `rgba(220,38,38,0.4)` 2, `rgba(255,255,255,0.08)` 2, `rgba(255,255,255,0.14)` 2, `rgba(255,255,255,0.25)` 2, `rgba(26,24,22,0.55)` 2, `rgba(27,26,24,0.34)` 2, `rgba(27,26,24,0.45)` 2, `rgba(47,95,158,0.2)` 2, `rgba(59,130,246,0.35)` 2, `rgba(74,144,226,0.12)` 2, `#00000033` 1, `#090807` 1, `#0e0c0b` 1, `#111110` 1, `#15140f` 1, `#151413` 1, `#1a1715` 1, `#1b1813` 1, `#1c0a00` 1, `#1e3a8a` 1, `#1e40af` 1, `#1f1b17` 1, `#25221e` 1, `#252220` 1, `#2563eb` 1, `#272421` 1, `#292522` 1, `#2c2a24` 1, `#2d2925` 1, `#2f7d3f` 1, `#334155` 1, `#3a3834` 1, `#3f0f0a` 1, `#3f1712` 1, `#400f08` 1, `#450a0a` 1, `#450c05` 1, `#451a03` 1, `#4a5da0` 1, `#5b6fb0` 1, `#5eead4` 1, `#6a1b9a` 1, `#6a4aa0` 1, `#6b5a3e` 1, `#6b7280` 1, `#732218` 1, `#78350f` 1, `#7a5b00` 1, `#7a5bb0` 1, `#7e1e12` 1, `#8a4f1d` 1, `#8f7956` 1, `#99f6e4` 1, `#a3d9b1` 1, `#a5d6a7` 1, `#a86a12` 1, `#b06a2e` 1, `#b07803` 1, `#b07d22` 1, `#b3261e` 1, `#b59f6b` 1, `#b7b1a5` 1, `#c084fc` 1, `#c08a2e` 1, `#c2b7ad` 1, `#c2d4ec` 1, `#c5b694` 1, `#c5e3ce` 1, `#ce93d8` 1, `#d1d5db` 1, `#d8d3c8` 1, `#d97a06` 1, `#d99e16` 1, `#d9b3ad` 1, `#dbeafe` 1, `#dcfce7` 1, `#dedad3` 1, `#e2f1e7` 1, `#e5d9bd` 1, `#e8f5e9` 1, `#eab308` 1, `#ecdcb7` 1, `#eef4fb` 1, `#eef6f0` 1, `#f0faf3` 1, `#f1ede9` 1, `#f3e8ff` 1, `#f4f1ea` 1, `#f59e0b` 1, `#f5c0c0` 1, `#fbf7ee` 1, `#fdba74` 1, `#fee2e2` 1, `#fef3c7` 1, `#fef9c3` 1, `#fff5f5` 1, `rgba(0,0,0,0.02)` 1, `rgba(0,0,0,0.08)` 1, `rgba(0,0,0,0.8)` 1, `rgba(100,10,10,0.7)` 1, `rgba(107,33,168,0.2)` 1, `rgba(120,170,255,0.28)` 1, `rgba(120,170,255,0.62)` 1, `rgba(122,91,176,0.12)` 1, `rgba(140,128,117,0.15)` 1, `rgba(140,128,117,0.22)` 1, `rgba(15,23,42,0.06)` 1, `rgba(154,53,38,0.12)` 1, `rgba(154,53,38,0.45)` 1, `rgba(16,13,11,0.1)` 1, `rgba(16,13,11,0.28)` 1, `rgba(16,13,11,0.9)` 1, `rgba(176,67,46,0.14)` 1, `rgba(176,67,46,0.18)` 1, `rgba(176,67,46,0.22)` 1, `rgba(176,67,46,0.3)` 1, `rgba(185,28,28,0.4)` 1, `rgba(185,28,28,0.45)` 1, `rgba(185,28,28,0.5)` 1, `rgba(192,138,46,0.14)` 1, `rgba(192,57,43,0.1)` 1, `rgba(20,18,17,0.66)` 1, `rgba(200,105,74,0.22)` 1, `rgba(200,105,74,0.28)` 1, `rgba(200,105,74,0.34)` 1, `rgba(200,190,180,0.5)` 1, `rgba(201,138,26,0.1)` 1, `rgba(202,138,4,0.05)` 1, `rgba(202,138,4,0.06)` 1, `rgba(202,138,4,0.15)` 1, `rgba(202,138,4,0.2)` 1, `rgba(202,138,4,0.28)` 1, `rgba(202,138,4,0.55)` 1, `rgba(202,138,4,0.7)` 1, `rgba(212,51,43,0.06)` 1, `rgba(212,51,43,0.1)` 1, `rgba(212,51,43,0.45)` 1, `rgba(217,119,6,0.1)` 1, `rgba(217,119,6,0.18)` 1, `rgba(217,119,6,0.4)` 1, `rgba(217,158,22,0.1)` 1, `rgba(217,158,22,0.45)` 1, `rgba(22,163,74,0.08)` 1, `rgba(22,163,74,0.15)` 1, `rgba(22,163,74,0.28)` 1, `rgba(22,163,74,0.3)` 1, `rgba(22,163,74,0.6)` 1, `rgba(22,19,15,0.6)` 1, `rgba(22,19,15,0.78)` 1, `rgba(22,20,18,0.65)` 1, `rgba(220,38,38,0.06)` 1, `rgba(220,38,38,0.12)` 1, `rgba(220,38,38,0.15)` 1, `rgba(220,38,38,0.22)` 1, `rgba(220,38,38,0.26)` 1, `rgba(220,38,38,0.28)` 1, `rgba(220,38,38,0.45)` 1, `rgba(234,88,12,0.15)` 1, `rgba(234,88,12,0.18)` 1, `rgba(234,88,12,0.35)` 1, `rgba(234,88,12,0.4)` 1, `rgba(234,88,12,0.5)` 1, `rgba(239,68,68,0.85)` 1, `rgba(245,158,11,0.25)` 1, `rgba(245,158,11,0.3)` 1, `rgba(245,158,11,0.65)` 1, `rgba(245,158,11,0.8)` 1, `rgba(253,230,138,0.28)` 1, `rgba(255,255,255,0.03)` 1, `rgba(255,255,255,0.07)` 1, `rgba(255,255,255,0.15)` 1, `rgba(255,255,255,0.2)` 1, `rgba(255,255,255,0.35)` 1, `rgba(255,255,255,0.4)` 1, `rgba(255,255,255,0.65)` 1, `rgba(26,24,22,0.72)` 1, `rgba(26,24,22,0.92)` 1, `rgba(30,20,0,0.55)` 1, `rgba(34,139,87,0.18)` 1, `rgba(34,197,94,0.08)` 1, `rgba(34,197,94,0.35)` 1, `rgba(37,99,235,0.18)` 1, `rgba(40,25,0,0.35)` 1, `rgba(40,25,0,0.5)` 1, `rgba(40,32,0,0.65)` 1, `rgba(47,95,158,0.22)` 1, `rgba(47,95,158,0.4)` 1, `rgba(59,130,246,0.06)` 1, `rgba(59,130,246,0.08)` 1, `rgba(59,130,246,0.1)` 1, `rgba(60,138,76,0.1)` 1, `rgba(60,138,76,0.4)` 1, `rgba(60,40,0,0.65)` 1, `rgba(74,144,226,0.08)` 1, `rgba(80,10,10,0.6)` 1, `rgba(80,50,0,0.45)` 1, `rgba(80,50,0,0.6)` 1, `rgba(91,111,176,0.12)` 1, `rgba(92,138,92,0.32)` 1

**Font lists:** `ui-monospace,sfmono-regular,menlo,monospace` 115, `inherit` 13, `ui-monospace,"SFMono-Regular",consolas,monospace` 9, `"Courier Prime",ui-monospace,monospace` 7, `"Courier Prime",ui-monospace,sfmono-regular,menlo,monospace` 3, `"Camerata Sans Fallback"` 2, `ui-monospace,monospace` 2, `"Inter","Camerata Sans Fallback",system-ui,-apple-system,blinkmacsystemfont,"Segoe UI",roboto,helvetica,arial,sans-serif` 1, `-apple-system,blinkmacsystemfont,"Camerata Sans Fallback",system-ui,sans-serif` 1, `var(--font-mono,monospace)` 1, `var(--mono,ui-monospace,monospace)` 1

**Spacing:** `8px` 373, `10px` 324, `6px` 271, `12px` 224, `4px` 200, `16px` 132, `14px` 128, `2px` 111, `9px` 92, `5px` 68, `3px` 67, `7px` 64, `11px` 52, `18px` 44, `1px` 43, `20px` 35, `24px` 21, `22px` 17, `13px` 11, `28px` 10, `40px` 6, `26px` 5, `30px` 5, `32px` 4, `15px` 3, `180px` 2, `44px` 2, `80px` 2, `112px` 1, `118px` 1, `17px` 1, `48px` 1, `56px` 1, `88px` 1

**Letter spacing:** `0.04em` 34, `0.05em` 23, `0.03em` 18, `0.06em` 13, `0.02em` 12, `-0.01em` 5, `0.07em` 5, `0.08em` 3, `-0.02em` 2, `0` 2, `0.01em` 2, `-0.017em` 1, `0.14em` 1

**Durations:** `0.15s` 54, `0.2s` 20, `0.25s` 19, `0.12s` 13, `0.6s` 10, `0.22s` 9, `0.3s` 8, `0.4s` 5, `0.5s` 5, `0.8s` 4, `0.18s` 3, `0.55s` 2, `0.7s` 2, `0.9s` 2, `0.1s` 1, `0.36s` 1, `1.1s` 1, `1.3s` 1, `1.4s` 1, `1s` 1

**Corners:** `8px` 81, `999px` 52, `10px` 46, `6px` 46, `5px` 32, `4px` 30, `50%` 30, `7px` 28, `9px` 24, `3px` 14, `12px` 8, `11px` 3, `18px` 3, `20px` 3, `14px` 2, `16px` 2, `1px` 2, `28px` 1, `2px` 1, `36px` 1, `99px` 1

**Text sizes:** `12px` 222, `13px` 159, `12.5px` 141, `11px` 109, `11.5px` 65, `10.5px` 41, `10px` 41, `14px` 40, `13.5px` 26, `15px` 12, `16px` 12, `17px` 6, `14.5px` 5, `15.5px` 5, `18px` 5, `9.5px` 4, `19px` 3, `20px` 3, `9px` 3, `17.5px` 2, `22px` 2, `34px` 2, `16.5px` 1

**Shadows:** `var(--shadow-card)` 15, `var(--shadow-pop)` 13, `none` 9, `0 0 0 3px var(--accent-wash)` 8, `inset 3px 0 0 var(--accent)` 6, `0 1px 2px rgba(0,0,0,0.5)` 4, `0 0 0 2px var(--accent-wash)` 3, `0 3px 8px rgba(0,0,0,0.45),inset 0 1px 0 rgba(255,255,255,0.12)` 3, `inset 0 0 0 2px #4a90e2` 3, `0 0 0 1px var(--accent)` 2, `0 0 0 4px var(--accent-wash)` 2, `0 1px 3px rgba(0,0,0,0.4),inset 0 2px 5px rgba(0,0,0,0.5)` 2, `0 2px 4px rgba(0,0,0,0.4)` 2, `0 2px 5px rgba(0,0,0,0.4)` 2, `0 8px 28px rgba(0,0,0,0.18)` 2, `1px 1px 3px rgba(0,0,0,0.5)` 2, `0 -2px 10px rgba(0,0,0,0.15)` 1, `0 0 0 2px color-mix(in srgb,var(--accent)28%,transparent)` 1, `0 0 0 2px var(--accent),0 0 0 6px var(--accent-wash),0 0 18px rgba(202,138,4,0.35)` 1, `0 0 12px #f97316` 1, `0 0 15px #f97316,0 0 5px #f97316,inset 0 1px 0 rgba(255,255,255,0.4)` 1, `0 0 20px rgba(239,68,68,0.85),0 4px 10px rgba(0,0,0,0.6)` 1, `0 0 25px rgba(245,158,11,0.65),0 0 10px rgba(245,158,11,0.3),inset 0 0 12px rgba(245,158,11,0.25)` 1, `0 0 5px rgba(202,138,4,0.7)` 1, `0 0 5px rgba(22,163,74,0.6)` 1, `0 0 5px rgba(234,88,12,0.35),inset 0 2px 4px rgba(0,0,0,0.7)` 1, `0 0 6px rgba(202,138,4,0.55)` 1, `0 0 8px rgba(202,138,4,0.3)` 1, `0 10px 26px rgba(200,105,74,0.34)` 1, `0 10px 28px rgba(0,0,0,0.45),inset 0 1px 0 rgba(255,255,255,0.04)` 1, `0 10px 28px rgba(0,0,0,0.55),inset 0 1px 0 rgba(255,255,255,0.04)` 1, `0 12px 30px rgba(0,0,0,0.65),inset 0 1px 0 rgba(255,255,255,0.04),inset 0 -1px 3px rgba(0,0,0,0.45)` 1, `0 12px 34px rgba(92,138,92,0.32)` 1, `0 15px 40px rgba(0,0,0,0.65),inset 0 1px 0 rgba(255,255,255,0.04),inset 0 -1px 3px rgba(0,0,0,0.35)` 1, `0 16px 40px rgba(0,0,0,0.75),inset 0 1px 0 rgba(255,255,255,0.06),0 0 0 1px var(--accent-ink)` 1, `0 1px 2px rgba(0,0,0,0.4)` 1, `0 1px 3px rgba(0,0,0,0.4)` 1, `0 1px 3px rgba(0,0,0,0.45)` 1, `0 2px 10px rgba(0,0,0,0.35)` 1, `0 2px 5px rgba(0,0,0,0.4),inset 0 1px 0 rgba(255,255,255,0.05)` 1, `0 2px 6px rgba(0,0,0,0.18),inset 0 1px 0 rgba(255,255,255,0.04)` 1, `0 2px 6px rgba(0,0,0,0.22)` 1, `0 2px 6px rgba(0,0,0,0.45)` 1, `0 2px 6px rgba(0,0,0,0.45),inset 0 1px 0 rgba(255,255,255,0.06)` 1, `0 2px 8px rgba(202,138,4,0.3)` 1, `0 35px 90px rgba(0,0,0,0.95),inset 0 0 120px rgba(0,0,0,0.95)` 1, `0 3px 10px rgba(0,0,0,0.28)` 1, `0 3px 8px rgba(0,0,0,0.4),inset 0 1px 0 rgba(255,255,255,0.12)` 1, `0 3px 8px rgba(0,0,0,0.5),inset 0 1px 0 rgba(255,255,255,0.15)` 1, `0 4px 10px rgba(0,0,0,0.5),inset 0 1px 0 rgba(255,255,255,0.08)` 1, `0 4px 12px rgba(0,0,0,0.35)` 1, `0 4px 12px rgba(0,0,0,0.35),inset 0 1px 0 rgba(255,255,255,0.05)` 1, `0 4px 14px rgba(0,0,0,0.3),inset 0 1px 0 rgba(255,255,255,0.04)` 1, `0 4px 14px rgba(0,0,0,0.35),inset 0 1px 0 rgba(255,255,255,0.04)` 1, `0 4px 15px rgba(0,0,0,0.55)` 1, `0 4px 16px rgba(0,0,0,0.55)` 1, `0 4px 8px rgba(0,0,0,0.6),inset 0 1px 0 rgba(255,255,255,0.2),inset 0 -1px 2px rgba(0,0,0,0.4)` 1, `0 5px 12px rgba(22,163,74,0.35)` 1, `0 5px 14px rgba(0,0,0,0.5)` 1, `0 5px 14px rgba(0,0,0,0.5),inset 0 1px 0 rgba(255,255,255,0.14)` 1, `0 5px 14px rgba(0,0,0,0.55),inset 0 1px 0 rgba(255,255,255,0.14)` 1, `0 5px 14px rgba(185,28,28,0.45)` 1, `0 6px 16px rgba(200,105,74,0.22)` 1, `0 6px 18px rgba(0,0,0,0.12)` 1, `0 6px 18px rgba(0,0,0,0.35),inset 0 1px 0 rgba(255,255,255,0.06)` 1, `0 6px 18px rgba(200,105,74,0.28)` 1, `0 6px 20px rgba(0,0,0,0.25)` 1, `0 8px 24px rgba(0,0,0,0.5)` 1, `3px 0 8px rgba(0,0,0,0.6),inset -1px 0 2px rgba(0,0,0,0.4)` 1, `inset 0 -2px 0 var(--accent)` 1, `inset 0 -2px 0 var(--danger-color)` 1, `inset 0 0 2px rgba(0,0,0,0.15)` 1, `inset 0 1.5px 3px rgba(0,0,0,0.3)` 1, `inset 0 1px 0 rgba(255,255,255,0.06)` 1, `inset 0 1px 1px rgba(0,0,0,0.2)` 1, `inset 0 1px 3px rgba(0,0,0,0.8)` 1, `inset 0 2px 10px rgba(0,0,0,0.9)` 1, `inset 0 2px 4px rgba(0,0,0,0.7)` 1, `inset 0 2px 6px rgba(0,0,0,0.7)` 1, `inset 0 3px 6px rgba(0,0,0,0.4),0 2px 4px rgba(0,0,0,0.6)` 1, `inset 0 3px 8px rgba(0,0,0,0.9),0 2px 4px rgba(0,0,0,0.5)` 1, `inset 0 4px 15px rgba(0,0,0,0.9)` 1, `inset 3px 0 0 0 #d4332b` 1, `inset 3px 0 0 0 #d9a441` 1, `inset 3px 0 0 var(--cv-sev)` 1, `inset 3px 0 0 var(--danger-color)` 1, `inset 3px 0 0 var(--danger-color),inset 6px 0 0 var(--accent)` 1, `inset 4px 0 0 0 #d4332b` 1, `inset 4px 0 0 0 #d4332b,inset 0 -1px 0 0 var(--chorale-separator-color,rgba(0,0,0,0.25))!important` 1, `inset 4px 0 0 0 #d99e16` 1, `inset 7px 0 0 0 #8f1d1d` 1, `inset 7px 0 0 0 #8f1d1d,inset 0 -1px 0 0 var(--chorale-separator-color,rgba(0,0,0,0.25))!important` 1, `var(--glass-shadow)` 1
