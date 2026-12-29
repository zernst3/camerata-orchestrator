Cloud review (Navigation walls of text)
Head: a577c276188f9093978f02cae2b744de36370375
VERDICT: APPROVE

Reviewed: the difference to `2fc4a7ded` and the three must-fixes of `nav-walls-of-text-1.md`. All three are repaired, and
nothing new came with them.

## The must-fixes

1. **What the app says itself is whole.** Refusals, warnings, errors, offers, notices and the notes of an inspection are drawn with
   `RuleWords` and `WholeList`. I went through every place that still folds: a rule, a model, a tool or a person wrote each
   of them. The tests of the two refusals read the page as it stands. A long message in the corner is whole and waits until it is
   closed.
2. **The first sentence ends where it ends.** The five texts of the review are right now, and so are lists, several short sentences,
   an emphasised sentence and "Is it safe? Yes, it is."
3. **A line that ends inside a sentence says so** with "…". A test holds this for the whole rule library.

Also repaired from "Later": a sentence that is taken back keeps the next one, Japanese shows "Show all" without a number, code
keeps its first indent, and a rule opened over the settings has the keyboard.

## Later

1. More short forms: "Prof. Doe wrote it for St." ends there. "Prof", "St", "No", "Sec", "Eq" and "Nr" are missing from the list. A form
   that is missing shows a sentence that looks finished too early, one that is too many only makes the lead longer.
2. "It is safe to ignore this one. Only if the table is public can others read it." shows only the first sentence. "Only" may
   belong to `TAKES_BACK`.
3. The time to fold grows with the square of the number of `[` in one line. 200,000 of them take 45 seconds in a debug build. No text I
   know comes near that, 10,000 characters take no time. Looking for the end of a link only within some hundred characters
   would settle it.
4. The guard reads the names of the classes. A note of the app without one of its nine words can fold again without a test
   noticing. I tried it with `node-stale-note`.

## How I checked

- Read the whole difference.
- **All tests** of `camerata-ui` (2,523) and `camerata-ui-core` (1,609) pass. Clippy and the format check are clean.
- **46 of the author's click-throughs** near this change pass (long texts, refusals, saved inspections, exports, the engine check).
- **My own click-throughs** pass: odd texts in the side pane, what stays open, the keyboard, the rule window from a text and from
  the settings, the refusal of the rule index, reasons why a row is held. With 30,000 rows it takes 2.6 to 2.9 seconds from
  row to row in a debug build, as before.
- **Do the tests notice a fault?** I put in seven. Noticed: no "…" at a broken line, a lead of one word, a long message that goes away
  by itself and the folded offer of a saved inspection. Not noticed: the note `node-stale-note` folds again, the notes of an inspection
  show only five lines, and the list of places in the rules window ends after five without a button. For the last two, the
  new tests look at the component and not at the place that uses it.

Not run: the reference pictures, macOS and a release build.
