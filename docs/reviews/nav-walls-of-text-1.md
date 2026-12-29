Cloud review (Navigation walls of text)
Head: 2fc4a7ded3ccfd5a614aec1bff8353d994772aa9
VERDICT: CHANGES

Reviewed: the difference to `dcead2839` (settings overlay 2): the long texts in `42f7da958`, and the two small
commits after it (`f5afe1b13`, `2fc4a7ded`). The folding itself is solid. The faults are about which texts fold and
where the first sentence ends.

## Must fix

1. **Refusals of the app fold and hide what to do.** `crates/ui/src/cockpit/scan/banners_panels.rs` (`preflight-refusal-text`,
   `scan-resume-refusal`), `saved_inspections.rs`, `scan_results.rs`.
   - Scenario: a client engagement with the rule index on, **Start**. The page shows "This is a client engagement,
     so the agent finder's rule index is refused: it is experimental and stays on internal runs ..." and **Show all 71
     words**. Hidden: "Nothing was read and no model was called. Set Rule index to Off in Inspection settings ... or
     turn off Client engagement". So a person sees that it failed, but not that nothing was spent and not
     the way out. The same happens when a saved run is resumed.
   - The offer to go on with a saved inspection of many repositories (I used 24) is cut in the list of names.
     Hidden: how many parts remain and what finishing should cost.
   - The text of the compliance warning is wrapped too (`compliance-warning-text`), while the guide and the design
     page say that these warnings are always in sight. I saw no such warning with more than 60 words, but
     nothing keeps one from being folded.
   - The tests for the two refusals now use `words_shown`, which also reads hidden text. So they no longer say
     that the fix is on the page.
   - Smallest repair: show the app's own refusals, warnings and offers whole, as before. They are short enough. Fold only
     what a rule, a model or a tool wrote. Let the two tests read visible text only.
2. **The first sentence ends too early.** `crates/ui-core/src/long_text.rs`, `sentence_ends`.
   - "1. Move the call to the server. ..." shows only "1.". "It breaks where the caller sends a list, e.g. Safari ..." ends
     at "e.g.". The same with "vs." and "U.S.". The rule library has such a text (RUBY-RAILS-SCOPES-1).
   - A text that begins with a block of code shows only the three backticks.
   - These read as a complete, senseless sentence. Smallest repair: no end of a sentence after a number at the beginning of a
     line, after a known short form or inside a link, and a lead of fewer than about 4 words takes the next
     sentence along. Test: these five.
3. **A sentence that is cut at a line break looks complete.** Same file, `lead_of`.
   - The lead ends at the first line break, also in the middle of a sentence, and there is no "...". `is_wrapped_prose`
     joins only lines of about the same length. In the rule library this hits 70 of about 2,060 long texts, for example
     ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1.
   - Smallest repair: when the lead does not end with the mark of an ended sentence, show "..." as it is done at
     the limit of 50 words. Test: a text whose first line ends in the middle of a sentence.

## Later

1. **A first sentence that the second one takes back.** "This is safe. Unless the table is public, in which case everyone can
   read it. ..." shows only "This is safe." I made this text up. In the rule library 1 of about 2,060 long texts goes on with such a
   word ("But the property only holds if ..."), so it is rare there. A model can write it at any time. It goes well with
   must-fix 2: when the next sentence begins with Unless, Except, But or However, it belongs to the lead.
2. A Japanese text says "Show all 1 words". Count characters where a text has no blanks, or say "Show all".
3. The first line of a block of code that is indented loses its indentation.
4. A rule opened from a text **in the settings** stands over them, but the keyboard stays in the settings underneath,
   and the page has two elements with the id `overlay-panel`.
5. A rule id that this version does not know says "Reading the rule…" for a moment before it says so.
6. The page search and marking with the mouse do not find the closed part. **Copy** takes everything. `hidden="until-found"`
   may be a way.
7. In the areas that a screen reader speaks at once (`role="alert"`), the words of the buttons are read out too.
8. A half typed text in the list of kept texts is folded as well. **Copy** has all of it.

## What I looked for and did not find

- Severity, the reason why a row is held and a stale decision are always whole.
- Every word can be reached with the keyboard. A text that is open stays open when the table is read again, when the row
  is decided and when another window changes a row.
- 30,000 rows with long texts: 2.6 to 2.9 seconds from row to row in a debug build, as before.
- Links, code and a list inside a text come out right when it is open.
- The client package, the server, the rules and the prompts are not touched. Only the screens and the docs are.
- The two later commits are right: in a narrow window only the project name is cut, and the hint no longer promises an
  Esc that does nothing.

## How I checked

- Read the whole difference.
- **Click-throughs of my own**: odd texts in the side pane (numbered, short forms, Japanese, code, long links), what stays
  open after a decision and a new read of the table, the keyboard alone, the rule window from a text and from the
  settings, copy and search, 30,000 rows. A scan of the whole rule library for first sentences that end wrongly.
- **All tests** of `camerata-ui` (2,517) and `camerata-ui-core` (1,602) pass on a clean checkout. Clippy, the format check and the
  guard scripts are clean.
- **The author's click-throughs** near this change (long texts, the one table, exports, refusals, saved inspections, the
  screens): 84 have run and pass. The rest of that list was still running when I wrote this. If one fails, I add it here.
- **Do the tests notice a fault?** I put in eleven faults in four rounds and ran the unit tests near them. Five were noticed: a
  lower limit of words, the way back from a second rule, a full stop inside code, a list that hides one line too many and
  a copy that takes nothing. Six were not:
  - the list of places in the rules window shows only its first five, with nothing to open. **This one hides places, so it
    deserves a test.**
  - a notice that is being read goes away by itself
  - the text in `table_extras.rs` and the reason in the side pane stand whole again (two faults)
  - the notes of an inspection come as one block
  - the hover over "why" loses its hint to the side pane

  I did not run the click-throughs against these faults, so one of them may still notice some.

Not run: the reference pictures, macOS and a release build. I looked at the narrow window only in the author's click-through.
